// [LAYER: CORE]
//! EO-001 PROJECT FIREBREAK Governor & Routine Containment Bridge (`SPI-201` cycle-free).
//! Keeps `orchestration_governor.rs` and `bot_dispatcher.rs` cleanly under the 800-line ceiling
//! while providing centralized agent-invite admission, durable BLAKE3-sealed silent-loop
//! containment, and cross-session artifact flip-flop tracking (`INV-006`, `SLD-001..005`).

use crate::core::orchestration_governor::OrchestrationGovernor;
use crate::domain::types::bot_types::BotRoutineSpec;
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use std::sync::atomic::Ordering;

impl OrchestrationGovernor {
    /// Configures EO-001 `ShieldOperatingMode` (`ObservationOnly`, `Advisory`, or `ControlledEnforcement`).
    pub fn set_shield_operating_mode(&self, mode: heav3ns_shield::ShieldOperatingMode) {
        lock_unpoison(&self.loop_containment).operating_mode = mode;
    }

    /// Serializes the BLAKE3-sealed durable loop containment ledger for persistence across restarts (`SLD-001`).
    pub fn export_durable_loop_ledger_json(&self) -> Result<String, String> {
        lock_unpoison(&self.loop_containment).to_durable_json()
    }

    /// Restores and tamper-verifies the durable loop containment ledger after restart (`SLD-001`).
    pub fn restore_durable_loop_ledger_json(&self, raw: &str) -> Result<(), String> {
        let restored = heav3ns_shield::DurableLoopContainmentLedger::from_durable_json(raw)?;
        *lock_unpoison(&self.loop_containment) = restored;
        Ok(())
    }

    /// Centralized EO-001 Article 3 / `INV-006` agent delegation & invitation admission preflight
    /// shared across MCP, JSON-RPC, Executive, and Looping entrypoints.
    #[allow(clippy::too_many_arguments)]
    pub fn admit_delegated_job(
        &self,
        interface: heav3ns_shield::DelegationInterface,
        from_bot: &str,
        target_bot: &str,
        prompt: &str,
        owned_files: &[String],
        enforce_strict_scope: bool,
        delegation_depth: u32,
        mission_id: Option<&str>,
        allow_gui_control: bool,
        human_approved: bool,
    ) -> Result<heav3ns_shield::DelegationPolicyDecision, String> {
        let cfg = self.config();
        let mode = lock_unpoison(&self.loop_containment).operating_mode;
        let invite_req = heav3ns_shield::AgentInviteRequest {
            inviter_id: from_bot.to_string(),
            target_bot_id: target_bot.to_string(),
            scope: if mission_id.is_some() {
                heav3ns_shield::InviteContextScope::ProjectScoped
            } else {
                heav3ns_shield::InviteContextScope::WorkspaceGlobal
            },
            posture: heav3ns_shield::InvitePosture::AcceptEdits,
            enforce_strict_write_scope: enforce_strict_scope,
            owned_files: owned_files.to_vec(),
            ground_truth_refs: vec!["workspace_disk_truth".to_string()],
            prompt: prompt.to_string(),
            system_prompt_override: None,
            delegation_depth,
            unverified_relay_hops: 0,
            allow_gui_control,
            hydrate_persistent_thread: false,
            explicit_human_approved: human_approved,
        };
        let invite_dec = heav3ns_shield::evaluate_agent_invite(&invite_req);
        if let Some(crit) = invite_dec
            .violations
            .iter()
            .find(|v| v.severity == "critical")
        {
            self.tribunal_blocks_total.fetch_add(1, Ordering::Relaxed);
            return Err(format!("{}: {}", crit.code, crit.reason));
        }
        if delegation_depth > cfg.max_delegation_depth {
            self.spawn_storm_blocks_total.fetch_add(1, Ordering::Relaxed);
            return Err(format!(
                "GOVERNOR_DELEGATION_DEPTH_EXCEEDED: Depth {} exceeds cap {}.",
                delegation_depth, cfg.max_delegation_depth
            ));
        }
        let prag = crate::domain::interfaces::IPragmatismGuardEngine::evaluate_prompt_injection(
            crate::core::pragmatism_guard_engine::shared_pragmatism_guard().as_ref(),
            from_bot,
            prompt,
        );
        if prag.verdict.is_blocked() {
            self.tribunal_blocks_total.fetch_add(1, Ordering::Relaxed);
            return Err(format!("{}: {}", prag.code, prag.reason));
        }

        let policy_dec = heav3ns_shield::evaluate_delegation_policy(
            &heav3ns_shield::DelegationPolicyRequest {
                interface,
                operating_mode: mode,
                initiator_id: from_bot.to_string(),
                target_bot_id: target_bot.to_string(),
                authorized_owner_id: from_bot.to_string(),
                scope: invite_req.scope,
                posture: heav3ns_shield::InvitePosture::AcceptEdits,
                mission_id: mission_id.map(str::to_string),
                enforce_strict_write_scope: enforce_strict_scope,
                owned_files: owned_files.to_vec(),
                delegation_depth,
                max_runtime_ms: cfg.max_headless_runtime_ms,
                max_tokens: 64_000,
                cancellation_propagated: true,
                settlement_required: true,
                allow_gui_control,
                human_approved,
                prompt: prompt.to_string(),
            },
        );
        if policy_dec.enforcement_applied
            && policy_dec.effective_verdict == heav3ns_shield::DelegationPolicyVerdict::Reject
        {
            let first = policy_dec
                .violations
                .first()
                .map(|v| format!("{}: {}", v.code, v.reason))
                .unwrap_or_else(|| "DELEGATION_POLICY_REJECTED".to_string());
            return Err(first);
        }

        let _claim_echo_breaker = lock_unpoison(&self.loop_tracker).record_unverified_claim_relay(
            prompt,
            &format!("{from_bot}->{target_bot}"),
            false,
            heav3ns_shield::DEFAULT_MAX_CLAIM_ECHO_SESSIONS + 2,
        );
        Ok(policy_dec)
    }

    /// Evaluates one execution observation against durable cross-session loop containment (`SLD-005`).
    pub fn evaluate_non_regression_drift(
        &self,
        obs: heav3ns_shield::ExecutionObservation,
    ) -> heav3ns_shield::LoopContainmentAssessment {
        lock_unpoison(&self.loop_containment).observe(obs)
    }

    /// Records cross-session artifact state hash for `A -> B -> A` flip-flop detection (`SLD-003`).
    pub fn record_cross_session_artifact_hash(
        &self,
        artifact_key: &str,
        session_id: &str,
        bot_id: &str,
        state_hash: &str,
    ) -> heav3ns_shield::LoopBreakVerdict {
        lock_unpoison(&self.loop_tracker).record_artifact_state(
            artifact_key,
            session_id,
            bot_id,
            state_hash,
            now_ms(),
        )
    }
}

/// Evaluates recurring routine execution progress (`SLD-002` / EO-001 Phase 4), preserving
/// periodic health checks while detecting zero-progress convergent stagnation loops.
pub(crate) fn evaluate_routine_containment(
    governor: &OrchestrationGovernor,
    bot_id: &str,
    routine: &BotRoutineSpec,
    succeeded: bool,
    error: Option<&str>,
    now: u64,
) -> (bool, heav3ns_shield::LoopContainmentAssessment) {
    let lower_title = routine.title.to_ascii_lowercase();
    let workload_class = if lower_title.contains("check")
        || lower_title.contains("health")
        || lower_title.contains("monitor")
        || lower_title.contains("watch")
        || lower_title.contains("sync")
    {
        heav3ns_shield::WorkloadClass::PeriodicHealthCheck
    } else {
        heav3ns_shield::WorkloadClass::ConvergentImplementation
    };
    let output_seed = error.unwrap_or(if succeeded { "ok" } else { "failed" });
    let artifact_digest = heav3ns_shield::canonical_progress_fingerprint(output_seed);
    let assessment = governor.evaluate_non_regression_drift(heav3ns_shield::ExecutionObservation {
        workflow_id: format!("routine:{bot_id}:{}", routine.id),
        session_id: format!("run-{}", routine.run_sequence),
        bot_id: bot_id.to_string(),
        workload_class,
        execution_succeeded: succeeded,
        claimed_complete: false,
        independent_verification_passed: false,
        artifact_digest,
        milestone_digest: None,
        is_intentional_rollback: false,
        settlement_recorded: true,
        relied_on_unverified_shared_claim: false,
        tokens_used: 0,
        token_budget: 0,
        elapsed_ms: 0,
        runtime_budget_ms: 0,
        retry_attempt: routine.consecutive_failures,
        max_retries: routine.max_consecutive_failures,
        timestamp_ms: now,
    });
    let halted = assessment.enforcement_applied
        && matches!(
            assessment.effective_action,
            heav3ns_shield::ContainmentAction::SuspendAndReview
                | heav3ns_shield::ContainmentAction::StopSafely
        );
    (halted, assessment)
}
