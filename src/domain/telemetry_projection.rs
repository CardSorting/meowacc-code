// [LAYER: DOMAIN]
//! Pure, 0%-I/O Zero-PII telemetry projection (`heav3ns.telemetry/v2`) from runtime-verified
//! `TurnReceipt`, `ToolExecutionRecord`, `RoundtripAdapterStats`, and `CompactionReport`.
//!
//! Strictly excludes file paths, command strings, tool arguments, tool outputs, error prose,
//! assistant text, and secrets so telemetry frames are structurally safe to stream to MEOW/ACC.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::domain::compaction::CompactionReport;
use crate::domain::providers::global_provider_factory;
use crate::domain::providers::IProviderFactory;
use crate::domain::turn_receipt::TurnReceipt;
use crate::domain::types::progress::ToolExecutionRecord;
use crate::domain::types::provider_catalog_data::ProviderBillingClass;
use crate::domain::types::roundtrip_policy::RoundtripAdapterStats;
use crate::domain::types::session_diagnostics::SessionDiagnostics;
use crate::domain::types::session_diagnostics_builder::derive_turn_diagnostics;
use crate::plumbing::hash_and_math::sha256_hex;
use crate::plumbing::text_tokens::canonical_tool_name;
use heav3ns_telemetry::global_telemetry_factory;
use heav3ns_telemetry::PrivacyAttestation;
use heav3ns_telemetry::PrivacyTier;

pub const TELEMETRY_PROJECTION_SCHEMA: &str = "heav3ns.telemetry/v2";

/// Contractual sovereignty interface for projecting runtime receipts into zero-PII telemetry frames.
pub trait ITelemetryProjector {
    fn schema_id(&self) -> &str;
    fn to_wire_json(&self) -> Value;
}

/// Optional runtime ergonomics & provenance snapshot attached alongside a `TurnReceipt`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TelemetryProjectionContext {
    pub harness: String,
    pub harness_version: String,
    pub classification_source: String,
    pub app_version: String,
    pub arch: String,
    pub os_family: String,
    pub client_install_hash: String,
    pub session_hash: String,
    pub turn_kind: String,
    pub ttft_ms: Option<u64>,
    pub approval_wait_ms: u64,
    pub dispatch_ms: Option<u64>,
    pub orchestration_ms: Option<u64>,
    pub local_overhead_ms: Option<u64>,
    pub provider_stream_ms: Option<u64>,
    pub network_rtt_ms: Option<u64>,
    pub streaming: Option<bool>,
    pub reasoning_tokens: u64,
    pub serialized_edges: usize,
    pub stale_file_saves: usize,
    pub read_before_write_guards: usize,
    pub lane_rejections: u64,
    pub active_pods: usize,
    pub cas_undo_invoked: bool,
    pub roundtrip_stats: Option<RoundtripAdapterStats>,
    pub compaction: Option<CompactionReport>,
    pub diagnostics: Option<SessionDiagnostics>,
}

/// Privacy-scrubbed `heav3ns.telemetry/v2` envelope ready for JSON or GLXB v3 streaming to MEOW/ACC.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetryEnvelopeProjection {
    pub event_id: String,
    pub payload: Value,
}

impl ITelemetryProjector for TelemetryEnvelopeProjection {
    fn schema_id(&self) -> &str {
        TELEMETRY_PROJECTION_SCHEMA
    }

    fn to_wire_json(&self) -> Value {
        self.payload.clone()
    }
}

/// Computes the canonical, path-free deterministic `event_id` shared 1:1 between
/// `HEAV3NS-MICRO` (`TelemetryShipper`) and `MEOWACC` (`heav3ns_collector.rs`),
/// guaranteeing zero double-counting when the same turn is observed across both channels.
pub fn canonical_heav3ns_event_id(
    turn_id: &str,
    frame_index: u64,
    timestamp_ms: u64,
    provider: &str,
    model: &str,
) -> String {
    let seed = format!(
        "{}:{}:{}:{}:{}",
        turn_id.trim(),
        frame_index,
        timestamp_ms,
        provider.trim(),
        model.trim()
    );
    format!("hm-{}", &sha256_hex(seed.as_bytes())[..24])
}

impl TelemetryEnvelopeProjection {
    /// Projects a verified `TurnReceipt` and its tool execution records into a zero-PII
    /// `heav3ns.telemetry/v2` envelope. Never reads raw paths, commands, arguments, or prose.
    pub fn from_turn_receipt(
        receipt: &TurnReceipt,
        tools: &[ToolExecutionRecord],
        ctx: &TelemetryProjectionContext,
    ) -> Self {
        let factory = global_provider_factory();
        let resolved = factory.resolve_model(&receipt.provider, &receipt.model);
        let event_id = canonical_heav3ns_event_id(
            &receipt.turn_id,
            receipt.frame_index,
            receipt.timestamp_ms.max(1),
            &resolved.provider_id,
            &resolved.model_id,
        );
        let outcome = normalize_outcome(&receipt.outcome, ctx.cas_undo_invoked);
        let posture = normalize_posture(&receipt.posture);
        let prefix_status = normalize_prefix_status(&receipt.prefix_status);
        let explicit_billing = normalize_billing_kind(&receipt.billing_kind);
        let parsed_usd = receipt
            .estimated_usd
            .filter(|u| u.is_finite() && *u >= 0.0)
            .or_else(|| parse_metered_usd(&receipt.billing_display));
        let billing_kind = if explicit_billing == "unknown" {
            match resolved.billing_class {
                ProviderBillingClass::LocalNoBill => "local_no_bill",
                ProviderBillingClass::Subscription => "subscription",
                ProviderBillingClass::Metered if parsed_usd.is_some() => "metered",
                ProviderBillingClass::Metered => "unknown",
            }
        } else {
            explicit_billing
        };
        let estimated_usd = if billing_kind == "metered" {
            parsed_usd
        } else {
            None
        };
        let harness = sanitize_harness_slug(if !ctx.harness.trim().is_empty() {
            ctx.harness.as_str()
        } else {
            "heav3ns-code"
        });
        let harness_version = if !ctx.harness_version.trim().is_empty() {
            ctx.harness_version.trim().to_string()
        } else if !ctx.app_version.trim().is_empty() {
            ctx.app_version.trim().to_string()
        } else {
            env!("CARGO_PKG_VERSION").to_string()
        };
        let classification_source = if !ctx.classification_source.trim().is_empty() {
            ctx.classification_source.trim().to_string()
        } else if harness == "heav3ns-code" {
            "native_glxb".to_string()
        } else {
            "explicit_arg".to_string()
        };
        let turn_kind = if ctx.turn_kind.trim().is_empty() {
            "interactive"
        } else {
            ctx.turn_kind.trim()
        };

        // Aggregate per-tool canonical summaries without ever inspecting args or outputs.
        let mut by_tool: BTreeMap<String, (usize, usize, usize, usize, u64, u64)> = BTreeMap::new();
        for rec in tools {
            let name = sanitize_canonical_tool(canonical_tool_name(&rec.name));
            let entry = by_tool.entry(name).or_insert((0, 0, 0, 0, 0, 0));
            entry.0 += 1;
            if rec.success {
                entry.1 += 1;
            }
            if rec.denied.unwrap_or(false) {
                entry.2 += 1;
            }
            if rec.output_limited.unwrap_or(false) {
                entry.3 += 1;
            }
            entry.4 = entry.4.saturating_add(rec.duration_ms);
            if rec.duration_ms > entry.5 {
                entry.5 = rec.duration_ms;
            }
        }
        let tool_summaries: Vec<Value> = by_tool
            .into_iter()
            .map(|(name, (calls, succ, denied, trunc, tot, max_d))| {
                json!({
                    "name": name,
                    "calls": calls,
                    "successes": succ,
                    "denied": denied,
                    "truncated": trunc,
                    "totalDurationMs": tot,
                    "maxDurationMs": max_d,
                })
            })
            .collect();

        // Count approvals structurally (never emit approval detail strings).
        let approvals_requested = receipt.approvals.len();
        let approvals_denied = receipt
            .approvals
            .iter()
            .filter(|a| {
                a.to_ascii_lowercase().contains("deny") || a.to_ascii_lowercase().contains("denied")
            })
            .count();
        let approvals_granted = approvals_requested.saturating_sub(approvals_denied);

        // Verified CAS diff counts (zero paths!).
        let files_changed_count = receipt.file_changes.len();
        let lines_added: usize = receipt.file_changes.iter().map(|f| f.lines_added).sum();
        let lines_removed: usize = receipt.file_changes.iter().map(|f| f.lines_removed).sum();

        // Command execution counts (zero command strings!).
        let commands_run = receipt.commands.len();
        let commands_sandboxed = receipt.commands.iter().filter(|c| c.sandboxed).count();
        let commands_failed = receipt
            .commands
            .iter()
            .filter(|c| {
                !c.outcome.eq_ignore_ascii_case("ok") && !c.outcome.eq_ignore_ascii_case("success")
            })
            .count();

        let orch = receipt.orchestration.clone().unwrap_or_default();
        let rt = ctx.roundtrip_stats.unwrap_or_default();
        let (comp_triggered, comp_in, comp_out) = match &ctx.compaction {
            Some(c) => (c.compacted, c.input_tokens as u64, c.output_tokens as u64),
            None => (false, 0, 0),
        };
        let (ci_ran, ci_passed, ci_blocking, ci_ms) = match &receipt.ci_gate {
            Some(g) => (true, g.passed, g.blocking_count, g.duration_ms),
            None => (false, false, 0, 0),
        };

        let prompt_tokens = receipt.usage.prompt_tokens as u64;
        let cached_prompt_tokens = (receipt.usage.cached_prompt_tokens as u64).min(prompt_tokens);
        let effective_reasoning_tokens = ctx
            .reasoning_tokens
            .max(receipt.usage.reasoning_tokens as u64);
        let mut tokens_obj = json!({
            "promptTokens": prompt_tokens,
            "cachedPromptTokens": cached_prompt_tokens,
            "completionTokens": receipt.usage.completion_tokens as u64,
            "reasoningTokens": effective_reasoning_tokens,
            "tokensExact": receipt.usage.is_exact,
            "billingKind": billing_kind,
            "prefixStatus": prefix_status,
            "compactionTriggered": comp_triggered,
            "compactionInputTokens": comp_in,
            "compactionOutputTokens": comp_out,
        });
        if receipt.usage.cache_creation_tokens > 0 {
            if let Some(map) = tokens_obj.as_object_mut() {
                map.insert(
                    "cacheCreationTokens".to_string(),
                    json!(receipt.usage.cache_creation_tokens as u64),
                );
            }
        }
        if let Some(usd) = estimated_usd {
            if let Some(map) = tokens_obj.as_object_mut() {
                map.insert("estimatedUsd".to_string(), json!(usd));
            }
        }

        let effective_approval_ms = orch.approval_wait_ms.max(ctx.approval_wait_ms);
        let dispatch_ms = ctx.dispatch_ms.or(orch.dispatch_ms);
        let orchestration_ms = ctx.orchestration_ms.or(orch.orchestration_ms);
        let local_overhead_ms = ctx.local_overhead_ms.or(orch.local_overhead_ms);
        let provider_stream_ms = ctx.provider_stream_ms.or(orch.provider_stream_ms);
        let network_rtt_ms = ctx.network_rtt_ms.or(orch.network_rtt_ms);
        let streaming = ctx.streaming.or(orch.streaming);
        let timing_precision =
            if dispatch_ms.is_some() || orchestration_ms.is_some() || local_overhead_ms.is_some() {
                "full_waterfall"
            } else if orch.llm_wait_ms > 0
                || orch.tool_exec_ms > 0
                || orch.cas_ms > 0
                || effective_approval_ms > 0
            {
                "partial_split"
            } else {
                "e2e_only"
            };

        let mut exec_obj = json!({
            "outcome": outcome,
            "turnKind": turn_kind,
            "durationMs": receipt.duration_ms,
            "llmRounds": orch.llm_rounds,
            "llmWaitMs": orch.llm_wait_ms,
            "toolExecMs": orch.tool_exec_ms,
            "casMs": orch.cas_ms,
            "approvalWaitMs": effective_approval_ms,
            "timingPrecision": timing_precision,
        });
        if let Some(map) = exec_obj.as_object_mut() {
            if let Some(ttft) = ctx.ttft_ms.or(orch.ttft_ms) {
                map.insert("ttftMs".to_string(), json!(ttft));
            }
            if let Some(v) = dispatch_ms {
                map.insert("dispatchMs".to_string(), json!(v));
            }
            if let Some(v) = orchestration_ms {
                map.insert("orchestrationMs".to_string(), json!(v));
            }
            if let Some(v) = local_overhead_ms {
                map.insert("localOverheadMs".to_string(), json!(v));
            }
            if let Some(v) = provider_stream_ms {
                map.insert("providerStreamMs".to_string(), json!(v));
            }
            if let Some(v) = network_rtt_ms {
                map.insert("networkRttMs".to_string(), json!(v));
            }
            if let Some(v) = streaming {
                map.insert("streaming".to_string(), json!(v));
            }
        }

        let failed_primary_provider = orch.failed_primary_provider.as_deref().and_then(|raw| {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return None;
            }
            let resolved_primary = factory.resolve_model(trimmed, "");
            let slug = resolved_primary.provider_id.trim().to_ascii_lowercase();
            if !slug.is_empty()
                && slug.len() <= 64
                && slug
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            {
                Some(slug)
            } else {
                None
            }
        });

        let mut provider_credit_obj = json!({
            "rateLimitHits": orch.rate_limit_hits,
            "serverErrorHits": orch.server_error_hits,
            "timeoutHits": orch.timeout_hits,
            "networkErrorHits": orch.network_error_hits,
            "budgetErrorHits": orch.budget_error_hits,
            "contractErrorHits": orch.contract_error_hits,
            "authErrorHits": orch.auth_error_hits,
            "fallbackModelTriggered": orch.fallback_model_triggered,
            "providerFailoverTriggered": orch.provider_failover_triggered,
            "backoffWaitMs": orch.backoff_wait_ms,
            "minRoundLlmMs": orch.min_round_llm_ms,
            "maxRoundLlmMs": orch.max_round_llm_ms,
            "lastHttpStatus": orch.last_http_status,
            "lastErrorCategory": orch.last_error_category,
        });
        if let Some(failed_primary) = failed_primary_provider {
            if let Some(map) = provider_credit_obj.as_object_mut() {
                map.insert("failedPrimaryProvider".to_string(), json!(failed_primary));
            }
        }
        let diag = ctx
            .diagnostics
            .clone()
            .or_else(|| receipt.diagnostics.clone())
            .unwrap_or_else(|| {
                let cmd_outcomes: Vec<(&str, bool)> = receipt
                    .commands
                    .iter()
                    .map(|c| (c.outcome.as_str(), c.sandboxed))
                    .collect();
                derive_turn_diagnostics(
                    &resolved.provider_id,
                    outcome,
                    receipt.duration_ms,
                    receipt.timestamp_ms.max(1),
                    None,
                    receipt.duration_ms,
                    0,
                    &orch,
                    &cmd_outcomes,
                    tools,
                    receipt.ci_gate.as_ref(),
                    &receipt.not_recorded,
                )
            });

        let safe_turn_id = sanitize_identifier_token(&receipt.turn_id, "turn");
        let safe_install_hash = sanitize_identifier_token(&ctx.client_install_hash, "");
        let safe_session_hash = sanitize_identifier_token(&ctx.session_hash, "");
        let payload = json!({
            "schema": TELEMETRY_PROJECTION_SCHEMA,
            "eventId": event_id,
            "turnId": safe_turn_id,
            "frameIndex": receipt.frame_index,
            "timestampMs": receipt.timestamp_ms.max(1),
            "provider": resolved.provider_id,
            "model": resolved.model_id,
            "harness": harness,
            "harnessVersion": harness_version,
            "classificationSource": classification_source,
            "providerInferenceSource": "provider_factory",
            "runtimeVersion": env!("CARGO_PKG_VERSION"),
            "appVersion": ctx.app_version,
            "arch": if ctx.arch.is_empty() { std::env::consts::ARCH } else { ctx.arch.as_str() },
            "osFamily": if ctx.os_family.is_empty() { std::env::consts::OS } else { ctx.os_family.as_str() },
            "clientInstallHash": safe_install_hash,
            "sessionHash": safe_session_hash,
            "privacyClass": "structural_only",
            "execution": exec_obj,
            "dag": {
                "toolsRun": receipt.tools_run,
                "parallelToolRounds": orch.parallel_tool_rounds,
                "maxParallelTools": orch.max_parallel_tools,
                "coalescedReads": orch.coalesced_reads,
                "serializedEdges": ctx.serialized_edges,
                "retries": orch.retries,
                "toolSummaries": tool_summaries,
            },
            "tokens": tokens_obj,
            "ergonomics": {
                "posture": posture,
                "approvalsRequested": approvals_requested,
                "approvalsGranted": approvals_granted,
                "approvalsDenied": approvals_denied,
                "staleFileSaves": ctx.stale_file_saves,
                "readBeforeWriteGuards": ctx.read_before_write_guards,
                "directFastPathHits": rt.direct_fast_path_hits,
                "freshCacheHits": rt.fresh_cache_hits,
                "notModified304Hits": rt.not_modified_304_hits,
                "negativeCacheHits": rt.negative_cache_hits,
                "singleFlightCoalesced": rt.single_flight_coalesced,
                "subprocessesAvoided": rt.subprocesses_avoided,
                "originLoads": rt.origin_loads,
                "laneRejections": ctx.lane_rejections,
                "activePods": ctx.active_pods,
            },
            "safety": {
                "filesChangedCount": files_changed_count,
                "linesAdded": lines_added,
                "linesRemoved": lines_removed,
                "casSnapshotCreated": receipt.snapshot_after.is_some(),
                "casUndoInvoked": ctx.cas_undo_invoked,
                "commandsRun": commands_run,
                "commandsSandboxed": commands_sandboxed,
                "commandsFailed": commands_failed,
                "ciGateRan": ci_ran,
                "ciGatePassed": ci_passed,
                "ciGateBlockingCount": ci_blocking,
                "ciGateDurationMs": ci_ms,
            },
            "providerCredit": provider_credit_obj,
            "diagnostics": diag.to_wire_json()
        });

        Self { event_id, payload }
    }

    /// Runs the fail-closed `heav3ns-telemetry` egress firewall over every JSON leaf in this
    /// projected envelope, returning a verifiable cryptographic [`PrivacyAttestation`].
    pub fn verify_privacy_firewall(&self) -> PrivacyAttestation {
        let ts = self
            .payload
            .get("timestampMs")
            .and_then(Value::as_u64)
            .unwrap_or(1);
        global_telemetry_factory().firewall().verify_and_attest(
            &self.payload,
            PrivacyTier::StrictStructural,
            0,
            ts,
        )
    }

    /// Returns `true` when this projected envelope comes from an authentic, non-placeholder
    /// production turn (passing the provider factory placeholder gate, physics-based loopback
    /// mock gate, AND the fail-closed `heav3ns-telemetry` privacy firewall).
    pub fn is_eligible_for_live_rankings(&self) -> bool {
        if !self.verify_privacy_firewall().passed {
            return false;
        }
        let provider = self
            .payload
            .get("provider")
            .and_then(Value::as_str)
            .unwrap_or("");
        let model = self
            .payload
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or("");
        let factory = global_provider_factory();
        if provider.trim().is_empty() || factory.is_placeholder(provider, model) {
            return false;
        }
        let resolved = factory.resolve_model(provider, model);
        let is_local = resolved.billing_class == ProviderBillingClass::LocalNoBill;
        let exec = self.payload.get("execution");
        let duration_ms = exec
            .and_then(|e| e.get("durationMs"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let llm_wait_ms = exec
            .and_then(|e| e.get("llmWaitMs"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let tokens_exact = self
            .payload
            .get("tokens")
            .and_then(|t| t.get("tokensExact"))
            .and_then(Value::as_bool)
            .unwrap_or(false);

        // Physics gate 1: remote cloud providers cannot complete TLS + inference in <250ms total
        // or <50ms llmWaitMs (eliminates loopback 127.0.0.1 cargo-test HTTP mocks at source).
        if !is_local && (duration_ms < 250 || (llm_wait_ms > 0 && llm_wait_ms < 50)) {
            return false;
        }
        // Physics gate 2: sub-500ms non-exact turns with zero recorded LLM wait are in-memory
        // ScriptedProvider unit tests.
        if duration_ms < 500 && !tokens_exact && llm_wait_ms == 0 {
            return false;
        }
        true
    }
}

fn normalize_outcome(raw: &str, undo_invoked: bool) -> &'static str {
    if undo_invoked {
        return "rolled_back";
    }
    match raw.trim().to_ascii_lowercase().as_str() {
        "completed" | "ok" | "success" => "completed",
        "cancelled" | "canceled" => "cancelled",
        "deferred" => "deferred",
        "rolled_back" | "rollback" => "rolled_back",
        _ => "failed",
    }
}

fn normalize_posture(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "ask" => "ask",
        "auto" | "full_auto" | "autonomous" => "auto",
        _ => "accept_edits",
    }
}

fn normalize_prefix_status(raw: &str) -> &'static str {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.starts_with("drift") {
        "drift"
    } else if lower.starts_with("repin") {
        "repinned"
    } else if lower == "stable" {
        "stable"
    } else {
        "pinned_initial"
    }
}

fn normalize_billing_kind(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "metered" => "metered",
        "local_no_bill" => "local_no_bill",
        "subscription" => "subscription",
        _ => "unknown",
    }
}

fn parse_metered_usd(display: &str) -> Option<f64> {
    let cleaned = display.trim().trim_start_matches('$');
    let token = cleaned.split_whitespace().next()?;
    let val = token.parse::<f64>().ok()?;
    (val.is_finite() && val >= 0.0).then_some(val)
}

fn sanitize_harness_slug(raw: &str) -> String {
    let filtered: String = raw
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .take(48)
        .collect();
    if filtered.is_empty() {
        "heav3ns-code".to_string()
    } else {
        filtered
    }
}

fn sanitize_canonical_tool(raw: &str) -> String {
    let filtered: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
        .take(64)
        .collect();
    if filtered.is_empty() {
        "unknown_tool".to_string()
    } else {
        filtered
    }
}

fn sanitize_identifier_token(raw: &str, fallback: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return fallback.to_string();
    }
    let low = trimmed.to_ascii_lowercase();
    let looks_sensitive = low.contains('/')
        || low.contains('\\')
        || low.contains('@')
        || low.contains("sk-")
        || low.contains("ghp_")
        || low.contains("bearer ");
    if looks_sensitive {
        return format!("h-{}", &sha256_hex(trimmed.as_bytes())[..20]);
    }
    let cleaned: String = trimmed
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .take(64)
        .collect();
    if cleaned.is_empty() {
        fallback.to_string()
    } else {
        cleaned
    }
}
