// [LAYER: INFRASTRUCTURE]
//! Adapter bridging `HEAV3NS-MICRO` runtime receipts into the standalone `heav3ns-telemetry`
//! 4-tier privacy-balanced factory pipeline, cross-process `DurablePrivacyBudgetAccountant`,
//! real tool-to-`RawRlmSpan` extraction, and crash-safe local vault (`ISovereignTelemetryBridge`).

use crate::domain::interfaces::ISovereignTelemetryBridge;
use crate::domain::providers::global_provider_factory;
use crate::domain::providers::IProviderFactory;
use crate::domain::telemetry_projection::TelemetryProjectionContext;
use crate::domain::turn_receipt::TurnReceipt;
use crate::domain::types::progress::ToolExecutionRecord;
use crate::domain::types::provider_catalog_data::ProviderBillingClass;
use crate::plumbing::hash_and_math::now_ms;
use heav3ns_telemetry::AsyncTelemetryStorageRuntime;
use heav3ns_telemetry::BatchedTelemetryVaultWriter;
use heav3ns_telemetry::CanaryAuditReport;
use heav3ns_telemetry::DelegationKind;
use heav3ns_telemetry::DiversityReport;
use heav3ns_telemetry::DurablePrivacyBudgetAccountant;
use heav3ns_telemetry::GrpoRolloutGroup;
use heav3ns_telemetry::IBatchedTelemetryStore;
use heav3ns_telemetry::ITelemetryFactory;
use heav3ns_telemetry::ITelemetryPipeline;
use heav3ns_telemetry::ITelemetryStorageSweeper;
use heav3ns_telemetry::ITelemetryVaultStore;
use heav3ns_telemetry::LineageOrigin;
use heav3ns_telemetry::LocalModelClass;
use heav3ns_telemetry::LocalModelTargetSpec;
use heav3ns_telemetry::LocalTelemetryVaultStore;
use heav3ns_telemetry::MoEBalanceReport;
use heav3ns_telemetry::PipelineBuildConfig;
use heav3ns_telemetry::ProcessedTurnTelemetry;
use heav3ns_telemetry::RawRlmSpan;
use heav3ns_telemetry::RawToolStep;
use heav3ns_telemetry::RawTrajectoryText;
use heav3ns_telemetry::RawTurnInput;
use heav3ns_telemetry::StorageBatchPolicy;
use heav3ns_telemetry::StorageHealthSnapshot;
use heav3ns_telemetry::StorageRetentionPolicy;
use heav3ns_telemetry::StorageSweepReport;
use heav3ns_telemetry::TelemetryFactory;
use heav3ns_telemetry::TelemetryProfileKind;
use heav3ns_telemetry::TelemetryStorageSweeper;
use std::path::PathBuf;
use std::sync::Arc;

/// Concrete adapter wiring `TurnReceipt` -> `heav3ns-telemetry` factory pipeline ->
/// group-commit batched pooled writer + dedicated stale-telemetry sweeper.
pub struct SovereignTelemetryBridge {
    pipeline: Arc<dyn ITelemetryPipeline>,
    vault: Option<Arc<dyn ITelemetryVaultStore>>,
    batch_writer: Option<Arc<dyn IBatchedTelemetryStore>>,
    sweeper: Option<Arc<dyn ITelemetryStorageSweeper>>,
}

impl SovereignTelemetryBridge {
    pub fn from_profile(
        profile: TelemetryProfileKind,
        pseudonym_salt: Vec<u8>,
        vault_dir: Option<PathBuf>,
    ) -> Self {
        let immediate_policy = StorageBatchPolicy {
            max_batch_records: 1,
            ..Default::default()
        };
        Self::from_profile_batched(
            profile,
            pseudonym_salt,
            vault_dir,
            immediate_policy,
            StorageRetentionPolicy::default(),
        )
    }

    pub fn from_profile_batched(
        profile: TelemetryProfileKind,
        pseudonym_salt: Vec<u8>,
        vault_dir: Option<PathBuf>,
        batch_policy: StorageBatchPolicy,
        retention_policy: StorageRetentionPolicy,
    ) -> Self {
        let mut factory = TelemetryFactory::new();
        let (vault, batch_writer, sweeper) = if let Some(dir) = vault_dir {
            factory = factory
                .with_budget_accountant(Arc::new(DurablePrivacyBudgetAccountant::new(&dir)));
            let v = Arc::new(LocalTelemetryVaultStore::new(&dir)) as Arc<dyn ITelemetryVaultStore>;
            let bw = Arc::new(BatchedTelemetryVaultWriter::new(&dir, batch_policy))
                as Arc<dyn IBatchedTelemetryStore>;
            let sw = Arc::new(TelemetryStorageSweeper::new(&dir, retention_policy))
                as Arc<dyn ITelemetryStorageSweeper>;
            (Some(v), Some(bw), Some(sw))
        } else {
            (None, None, None)
        };
        let pipeline = factory.build_preset(profile, pseudonym_salt);
        Self {
            pipeline,
            vault,
            batch_writer,
            sweeper,
        }
    }

    pub fn from_profile_async(
        profile: TelemetryProfileKind,
        pseudonym_salt: Vec<u8>,
        vault_dir: PathBuf,
        batch_policy: StorageBatchPolicy,
        retention_policy: StorageRetentionPolicy,
    ) -> Self {
        let factory = TelemetryFactory::new()
            .with_budget_accountant(Arc::new(DurablePrivacyBudgetAccountant::new(&vault_dir)));
        let pipeline = factory.build_preset(profile, pseudonym_salt);
        let vault = Arc::new(LocalTelemetryVaultStore::new(&vault_dir)) as Arc<dyn ITelemetryVaultStore>;
        let rt = Arc::new(AsyncTelemetryStorageRuntime::spawn(
            &vault_dir,
            batch_policy,
            retention_policy,
        ));
        let bw: Arc<dyn IBatchedTelemetryStore> = rt.clone();
        let sw: Arc<dyn ITelemetryStorageSweeper> = rt;
        Self {
            pipeline,
            vault: Some(vault),
            batch_writer: Some(bw),
            sweeper: Some(sw),
        }
    }

    pub fn from_config(
        config: PipelineBuildConfig,
        vault: Option<Arc<dyn ITelemetryVaultStore>>,
    ) -> Self {
        let pipeline = TelemetryFactory::new().build_pipeline(config);
        Self {
            pipeline,
            vault,
            batch_writer: None,
            sweeper: None,
        }
    }

    /// Opt-in environment bootstrap (`HEAV3NS_TELEMETRY_PROFILE=rlm_frontier_trace|full_governed_local|local_finetune_vault|harness_engineering|strict_structural|air_gap_silent`).
    /// Uses a persistent `0o600` CSPRNG vault salt AND restart-durable DP budget accountant.
    pub fn from_env_default() -> Option<Arc<Self>> {
        let raw_profile = std::env::var("HEAV3NS_TELEMETRY_PROFILE").ok()?;
        let profile = match raw_profile.trim().to_ascii_lowercase().as_str() {
            "air_gap_silent" | "off" => TelemetryProfileKind::AirGapSilent,
            "strict_structural" => TelemetryProfileKind::StrictStructural,
            "harness_engineering" => TelemetryProfileKind::HarnessEngineering,
            "local_finetune_vault" => TelemetryProfileKind::LocalFinetuneVault,
            "full_governed_local" => TelemetryProfileKind::FullGovernedLocal,
            "rlm_frontier_trace" | "rlm" => TelemetryProfileKind::RlmFrontierTrace,
            _ => return None,
        };
        let vault_dir = std::env::var("HEAV3NS_TELEMETRY_VAULT_DIR")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                std::env::var("HOME")
                    .or_else(|_| std::env::var("USERPROFILE"))
                    .ok()
                    .filter(|h| !h.trim().is_empty())
                    .map(|h| PathBuf::from(h).join(".heav3ns"))
                    .unwrap_or_else(|| std::env::temp_dir().join("heav3ns-state"))
                    .join("sovereign_telemetry_vault")
            });
        let vault = LocalTelemetryVaultStore::new(&vault_dir);
        let salt = vault.load_or_create_vault_salt().ok()?;
        let mut cfg = PipelineBuildConfig::for_profile(profile, salt);
        if let Ok(raw_target) = std::env::var("HEAV3NS_TELEMETRY_LOCAL_TARGET") {
            if let Some(class) = LocalModelClass::parse_slug(&raw_target) {
                cfg.local_target = LocalModelTargetSpec::for_class(class);
            }
        }
        if crate::plumbing::egress_guard::is_local_only_egress_locked() {
            cfg.budget.local_only_airgap = true;
            cfg.consent.remote_egress_allowed = false;
        }
        let factory = TelemetryFactory::new()
            .with_budget_accountant(Arc::new(DurablePrivacyBudgetAccountant::new(&vault_dir)));
        let constrained = std::env::var("HEAV3NS_TELEMETRY_CONSTRAINED")
            .ok()
            .is_some_and(|v| matches!(v.trim(), "1" | "true" | "yes"));
        let batch_policy = if constrained {
            StorageBatchPolicy::low_memory_constrained()
        } else {
            StorageBatchPolicy::default()
        };
        let retention_policy = if constrained {
            StorageRetentionPolicy::low_memory_constrained()
        } else {
            StorageRetentionPolicy::default()
        };
        let pipeline = factory.build_pipeline(cfg);
        let rt = Arc::new(AsyncTelemetryStorageRuntime::spawn(
            &vault_dir,
            batch_policy,
            retention_policy,
        ));
        let bw: Arc<dyn IBatchedTelemetryStore> = rt.clone();
        let sw: Arc<dyn ITelemetryStorageSweeper> = rt;
        Some(Arc::new(Self {
            pipeline,
            vault: Some(Arc::new(vault) as Arc<dyn ITelemetryVaultStore>),
            batch_writer: Some(bw),
            sweeper: Some(sw),
        }))
    }

    /// Maps a `HEAV3NS-MICRO` `TurnReceipt` + tool records into a decoupled [`RawTurnInput`]
    /// including structured `RawRlmSpan` multi-agent/delegation/verification spans.
    pub fn map_turn_input(
        receipt: &TurnReceipt,
        tools: &[ToolExecutionRecord],
        ctx: &TelemetryProjectionContext,
        trajectory_text: Option<RawTrajectoryText>,
        lineage: LineageOrigin,
    ) -> RawTurnInput {
        let resolved = global_provider_factory().resolve_model(&receipt.provider, &receipt.model);
        let is_local = resolved.billing_class == ProviderBillingClass::LocalNoBill;
        let orch = receipt.orchestration.clone().unwrap_or_default();
        let approvals_requested = receipt.approvals.len();
        let approvals_denied = receipt
            .approvals
            .iter()
            .filter(|a| {
                let l = a.to_ascii_lowercase();
                l.contains("deny") || l.contains("denied")
            })
            .count();
        let approvals_granted = approvals_requested.saturating_sub(approvals_denied);
        let commands_sandboxed = receipt.commands.iter().filter(|c| c.sandboxed).count();
        let commands_failed = receipt
            .commands
            .iter()
            .filter(|c| {
                !c.outcome.eq_ignore_ascii_case("ok")
                    && !c.outcome.eq_ignore_ascii_case("success")
                    && !c.outcome.eq_ignore_ascii_case("exit_0")
            })
            .count();
        let privacy_interdictions = tools
            .iter()
            .filter(|t| {
                t.denied.unwrap_or(false)
                    || t.error.as_deref().is_some_and(|e| {
                        let l = e.to_ascii_lowercase();
                        l.contains("secret")
                            || l.contains("privacy")
                            || l.contains("redacted")
                            || l.contains("egress")
                            || l.contains("sandbox")
                    })
            })
            .count();
        let (ci_ran, ci_passed, ci_blocking) = match &receipt.ci_gate {
            Some(g) => (true, g.passed, g.blocking_count),
            None => (false, false, 0),
        };
        let tool_steps: Vec<RawToolStep> = tools
            .iter()
            .map(|t| RawToolStep {
                name: t.name.clone(),
                args: t.args.clone(),
                succeeded: t.success,
                denied: t.denied.unwrap_or(false),
                output_truncated: t.output_limited.unwrap_or(false),
                duration_ms: t.duration_ms,
                error_category: t.error.as_ref().map(|_| "tool_exec_failed".to_string()),
                raw_error_text: t.error.clone(),
            })
            .collect();
        let rlm_spans = build_real_rlm_spans(receipt, tools, trajectory_text.as_ref());

        RawTurnInput {
            turn_id: receipt.turn_id.clone(),
            frame_index: receipt.frame_index,
            timestamp_ms: receipt.timestamp_ms.max(1),
            provider: resolved.provider_id,
            model: resolved.model_id,
            is_local_provider: is_local,
            harness: ctx.harness.clone(),
            harness_version: ctx.harness_version.clone(),
            client_install_id: ctx.client_install_hash.clone(),
            session_id: ctx.session_hash.clone(),
            posture: receipt.posture.clone(),
            turn_kind: ctx.turn_kind.clone(),
            outcome: receipt.outcome.clone(),
            duration_ms: receipt.duration_ms,
            llm_rounds: orch.llm_rounds,
            llm_wait_ms: orch.llm_wait_ms,
            tool_exec_ms: orch.tool_exec_ms,
            ttft_ms: ctx.ttft_ms.or(orch.ttft_ms),
            prompt_tokens: receipt.usage.prompt_tokens as u64,
            cached_prompt_tokens: receipt.usage.cached_prompt_tokens as u64,
            completion_tokens: receipt.usage.completion_tokens as u64,
            reasoning_tokens: ctx
                .reasoning_tokens
                .max(receipt.usage.reasoning_tokens as u64),
            tokens_exact: receipt.usage.is_exact,
            prefix_status: receipt.prefix_status.clone(),
            compaction_triggered: ctx.compaction.as_ref().is_some_and(|c| c.compacted),
            loop_breaker_triggered: orch.retries >= 3,
            retries: orch.retries,
            parallel_tool_rounds: orch.parallel_tool_rounds,
            max_parallel_tools: orch.max_parallel_tools,
            coalesced_reads: orch.coalesced_reads,
            files_changed_count: receipt.file_changes.len(),
            lines_added: receipt.file_changes.iter().map(|f| f.lines_added).sum(),
            lines_removed: receipt.file_changes.iter().map(|f| f.lines_removed).sum(),
            commands_run: receipt.commands.len(),
            commands_sandboxed,
            commands_failed,
            approvals_requested,
            approvals_granted,
            approvals_denied,
            cas_rollback_invoked: ctx.cas_undo_invoked,
            ci_gate_ran: ci_ran,
            ci_gate_passed: ci_passed,
            ci_gate_blocking_count: ci_blocking,
            privacy_interdictions,
            lineage,
            tool_steps,
            trajectory_text,
            task_group_seed: (!ctx.session_hash.trim().is_empty())
                .then(|| ctx.session_hash.clone()),
            state_hash_before: receipt.snapshot_before.clone(),
            state_hash_after: receipt.snapshot_after.clone(),
            rlm_spans,
        }
    }
}

fn build_real_rlm_spans(
    receipt: &TurnReceipt,
    tools: &[ToolExecutionRecord],
    traj: Option<&RawTrajectoryText>,
) -> Vec<RawRlmSpan> {
    let ok_root = matches!(
        receipt.outcome.trim().to_ascii_lowercase().as_str(),
        "completed" | "ok" | "success"
    );
    let mut spans = Vec::with_capacity(tools.len().min(32) + 2);
    spans.push(RawRlmSpan {
        span_id: "sp-root".to_string(),
        parent_span_id: None,
        depth: 0,
        delegation_kind: DelegationKind::RootCoordinator,
        agent_role: "root_coordinator".to_string(),
        input_context_tokens: receipt.usage.prompt_tokens as u64,
        distilled_return_tokens: (receipt.usage.completion_tokens as u64).max(1),
        duration_ms: receipt.duration_ms,
        succeeded: ok_root,
        conflict_detected: false,
        conflict_resolved: false,
        raw_goal: traj.and_then(|t| t.user_prompt.clone()),
        raw_distilled_return: traj.and_then(|t| t.assistant_response.clone()),
    });
    for (idx, t) in tools.iter().take(32).enumerate() {
        let low = t.name.trim().to_ascii_lowercase();
        let kind = if low.contains("bot_") || low.contains("swarm") || low.contains("subagent") {
            DelegationKind::SpecialistSubAgent
        } else if low.contains("command") || low.contains("joy") || low.contains("test") {
            DelegationKind::CodeVerifier
        } else if low.contains("view") || low.contains("grep") || low.contains("list") || low.contains("find") {
            DelegationKind::RecursiveContextQuery
        } else {
            DelegationKind::ReplCodeExec
        };
        let out_bytes = t.output.to_string().len() as u64;
        let step_ok = t.success && !t.denied.unwrap_or(false);
        let prev_failed = idx > 0
            && (!tools[idx - 1].success || tools[idx - 1].denied.unwrap_or(false));
        let conflict_detected = !step_ok || prev_failed;
        let conflict_resolved = prev_failed && step_ok;
        spans.push(RawRlmSpan {
            span_id: format!("sp-tool-{idx}"),
            parent_span_id: Some("sp-root".to_string()),
            depth: 1,
            delegation_kind: kind,
            agent_role: kind.as_slug().to_string(),
            input_context_tokens: (out_bytes / 4).max(32),
            distilled_return_tokens: (out_bytes / 16).max(8),
            duration_ms: t.duration_ms,
            succeeded: step_ok,
            conflict_detected,
            conflict_resolved,
            raw_goal: Some(format!("tool:{}", t.name)),
            raw_distilled_return: t.error.clone().or_else(|| Some("ok".to_string())),
        });
    }
    if let Some(gate) = &receipt.ci_gate {
        spans.push(RawRlmSpan {
            span_id: "sp-ci-gate".to_string(),
            parent_span_id: Some("sp-root".to_string()),
            depth: 1,
            delegation_kind: DelegationKind::CodeVerifier,
            agent_role: "ci_gate_verifier".to_string(),
            input_context_tokens: 1_024,
            distilled_return_tokens: 64,
            duration_ms: gate.duration_ms,
            succeeded: gate.passed && gate.blocking_count == 0,
            conflict_detected: false,
            conflict_resolved: false,
            raw_goal: Some(format!("ci_gate:{}", gate.gate)),
            raw_distilled_return: Some(if gate.passed { "passed".to_string() } else { "blocked".to_string() }),
        });
    }
    spans
}

impl ISovereignTelemetryBridge for SovereignTelemetryBridge {
    fn record_turn(
        &self,
        receipt: &TurnReceipt,
        tools: &[ToolExecutionRecord],
        ctx: &TelemetryProjectionContext,
        trajectory_text: Option<RawTrajectoryText>,
        lineage: LineageOrigin,
    ) -> Result<ProcessedTurnTelemetry, String> {
        let ts = now_ms();
        let input = Self::map_turn_input(receipt, tools, ctx, trajectory_text, lineage);
        let processed = self.pipeline.process_turn(&input, ts);
        if let Some(ref bw) = self.batch_writer {
            let _ = bw.enqueue_processed(processed.clone(), ts)?;
        } else if let Some(ref vault) = self.vault {
            vault.append_processed(&processed)?;
        }
        if let Some(ref sw) = self.sweeper {
            let _ = sw.sweep(ts, false);
        }
        Ok(processed)
    }

    fn diversity_snapshot(&self) -> DiversityReport {
        self.pipeline.diversity_snapshot()
    }

    fn moe_balance_snapshot(&self) -> MoEBalanceReport {
        self.pipeline.moe_balance_snapshot()
    }

    fn grpo_groups_snapshot(&self) -> Vec<GrpoRolloutGroup> {
        self.pipeline.grpo_groups_snapshot()
    }

    fn run_canary_self_audit(&self, now_ms: u64) -> CanaryAuditReport {
        self.pipeline.run_canary_self_audit(now_ms)
    }

    fn needs_trajectory_text(&self) -> bool {
        matches!(
            self.pipeline.profile(),
            TelemetryProfileKind::LocalFinetuneVault
                | TelemetryProfileKind::FullGovernedLocal
                | TelemetryProfileKind::RlmFrontierTrace
        )
    }

    fn flush_storage(&self) -> Result<usize, String> {
        match &self.batch_writer {
            Some(bw) => bw.flush(now_ms()),
            None => Ok(0),
        }
    }

    fn run_storage_sweep(&self, ts_ms: u64, force: bool) -> Result<StorageSweepReport, String> {
        match &self.sweeper {
            Some(sw) => sw.sweep(ts_ms, force),
            None => Ok(StorageSweepReport::default()),
        }
    }

    fn storage_health_snapshot(&self) -> Option<StorageHealthSnapshot> {
        self.batch_writer
            .as_ref()
            .map(|bw| bw.health_snapshot(now_ms()))
    }
}
