// [LAYER: CORE]
use crate::core::engine::AgentEngine;
use crate::core::request_queue::{discover_skills_cached, PromptComposer};
use crate::core::session_store::SessionCompactor;
use crate::domain::compaction::ContextBudgetInfo;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::prefix_and_manifest::{PrefixFingerprint, RequestManifest};
use crate::domain::pricing_and_taxonomy::ProviderTokenUsage;
use crate::domain::prompt_spec::{ModelPromptFamily, SystemPromptSpec};
use crate::domain::types::messages::{estimate_messages_tokens, Role, SessionMessage};
use crate::domain::types::posture_types::ExecutionPosture;
use crate::domain::types::provider_registry::{
    infer_wire_dialect_from_endpoint, lookup_provider_descriptor,
    resolve_model_aware_wire_and_model, WireDialect,
};
use crate::domain::types::runtime::ExecutionAuthorityLevel;
use crate::plumbing::text_tokens::estimate_text_tokens;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Structured telemetry snapshot of system prompt composition, KV-cache prefix, sticky tool routing, posture, and context window headroom.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextInspectionSnapshot {
    pub profile: String,
    pub agent_profile: String,
    pub methodology: String,
    pub ci_gate_enabled: bool,
    pub model_name: String,
    pub model_family: String,
    pub provider: String,
    pub posture: String,
    pub cache_prefix_hash: String,
    pub prefix_pin_status: String,
    pub billing_estimate: String,
    pub static_prefix_tokens: usize,
    pub dynamic_workspace_tokens: usize,
    pub system_total_tokens: usize,
    pub tool_active_count: usize,
    pub tool_total_count: usize,
    pub tool_schema_tokens: usize,
    pub tool_full_schema_tokens: usize,
    pub unlocked_specialist_tools: Vec<String>,
    pub evicted_specialist_tools: Vec<String>,
    pub deferred_specialist_tools: Vec<String>,
    pub memory_entries: usize,
    pub memory_tokens: usize,
    pub history_messages: usize,
    pub rolling_summaries: usize,
    pub history_tokens: usize,
    pub context_window_tokens: usize,
    pub available_input_tokens: usize,
    pub reserved_output_tokens: usize,
    pub safety_margin_tokens: usize,
    pub used_input_tokens: usize,
    pub headroom_tokens: usize,
    pub signed_headroom_tokens: i64,
    pub utilization_pct: f64,
    pub compaction_trigger_tokens: usize,
    pub joyzoning_detected: bool,
    pub manifests: Vec<String>,
    pub skills_discovered: usize,
    pub governance_sources: Vec<String>,
    pub governance_warnings: Vec<String>,
}

impl AgentEngine {
    pub fn inspect_context_snapshot(&self, sample_prompt: &str) -> ContextInspectionSnapshot {
        let cfg = self.config_snapshot();
        let posture = self.current_posture();
        let soul = Some(
            self.tools()
                .skill_catalog
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .active_soul
                .clone(),
        );
        let authority = if matches!(
            posture,
            ExecutionPosture::AutoReview | ExecutionPosture::FullAccess
        ) {
            ExecutionAuthorityLevel::Autonomous
        } else if matches!(posture, ExecutionPosture::Plan) {
            ExecutionAuthorityLevel::Strict
        } else {
            ExecutionAuthorityLevel::Interactive
        };
        let active_profile = self.active_profile();
        let spec = SystemPromptSpec::for_turn_with_profile(
            &cfg,
            authority,
            soul,
            Some(active_profile.clone()),
        )
        .with_explicit_profile(
            self.profile_explicitly_selected
                .load(std::sync::atomic::Ordering::SeqCst),
        );
        let facts = core_runtime().probe_workspace_cached(self.workspace_root());
        let skills = discover_skills_cached(self.workspace_root());

        let static_prefix = spec.static_prefix(&cfg);
        let dynamic_suffix = spec.dynamic_suffix(&cfg, self.workspace_root(), &facts, &skills);
        let full_system = self
            .pinned_system_prompt
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(|| spec.render(&cfg, self.workspace_root(), &facts, &skills));
        let static_prefix_tokens = estimate_text_tokens(&static_prefix);
        let dynamic_workspace_tokens = estimate_text_tokens(&dynamic_suffix);
        let system_total_tokens = estimate_text_tokens(&full_system);

        let probe = if sample_prompt.trim().is_empty() {
            "inspect workspace"
        } else {
            sample_prompt
        };
        let active_schemas = self
            .tools()
            .peek_tool_schemas_for(probe, self.forbids_swarm_delegation());
        let full_schemas = self.tools().openai_tool_schemas();
        let tool_schema_tokens =
            estimate_text_tokens(&Value::Array(active_schemas.clone()).to_string());
        let tool_full_schema_tokens =
            estimate_text_tokens(&Value::Array(full_schemas.clone()).to_string());

        let unlocked_set: Vec<String> = {
            let guard = self
                .tools()
                .unlocked_lru
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            guard.iter().map(|s| (*s).to_string()).collect()
        };
        let evicted_set: Vec<String> = {
            let guard = self
                .tools()
                .evicted_tools
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            guard.iter().map(|s| (*s).to_string()).collect()
        };
        let mut deferred = Vec::new();
        for s in self.tools().list_specs() {
            if !s.is_core && !unlocked_set.iter().any(|u| u == s.name) {
                deferred.push(s.name.to_string());
            }
        }

        let (memory_entries, memory_tokens) = {
            let mem = self.memory().lock().unwrap_or_else(|e| e.into_inner());
            let count = mem.list_memories().len();
            let toks = mem
                .format_memory_envelope()
                .map(|e| estimate_text_tokens(&e))
                .unwrap_or(0);
            (count, toks)
        };

        let (history_messages, rolling_summaries, history_tokens) = {
            let sess = self.session().lock().unwrap_or_else(|e| e.into_inner());
            let non_sys: Vec<_> = sess
                .messages()
                .iter()
                .filter(|m| m.role != Role::System)
                .cloned()
                .collect();
            let sums = non_sys
                .iter()
                .filter(|m| SessionCompactor::is_checkpoint(m))
                .count();
            let toks = estimate_messages_tokens(&non_sys);
            (non_sys.len(), sums, toks)
        };

        let catalog = core_runtime().pricing_snapshot_catalog();
        let budget = ContextBudgetInfo::calculate_for_model(
            &cfg.provider,
            &cfg.model_name,
            cfg.context_window_tokens,
            cfg.max_output_tokens,
            cfg.reasoning_effort.as_deref(),
            Some(&catalog),
            false,
        );
        let used_input_tokens =
            system_total_tokens + tool_schema_tokens + memory_tokens + history_tokens;
        let headroom_tokens = budget
            .available_input_tokens
            .saturating_sub(used_input_tokens);
        let signed_headroom_tokens =
            (budget.available_input_tokens as i64) - (used_input_tokens as i64);
        let utilization_pct = if budget.available_input_tokens == 0 {
            0.0
        } else {
            ((used_input_tokens as f64 / budget.available_input_tokens as f64) * 1000.0).round()
                / 10.0
        };

        let model_family = ModelPromptFamily::classify(&cfg).as_str().to_string();
        let fp = PrefixFingerprint::from_wire_prefix(&full_system, &active_schemas);
        let cache_prefix_hash = fp.combined_hash;
        let prefix_pin_status = self
            .last_prefix_status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let sample_usage = ProviderTokenUsage {
            prompt_tokens: used_input_tokens,
            completion_tokens: 0,
            cached_prompt_tokens: 0,
            is_exact: false,
            ..Default::default()
        };
        let billing_estimate = self
            .evaluate_billing(
                &cfg.provider,
                &cfg.model_name,
                &cfg.api_endpoint,
                &sample_usage,
            )
            .format_honest();

        ContextInspectionSnapshot {
            profile: spec.profile.as_str().to_string(),
            agent_profile: active_profile.id,
            methodology: active_profile.methodology,
            ci_gate_enabled: active_profile.ci_gate.enabled,
            model_name: cfg.model_name,
            model_family,
            provider: cfg.provider,
            posture: posture.slug().to_string(),
            cache_prefix_hash,
            prefix_pin_status,
            billing_estimate,
            static_prefix_tokens,
            dynamic_workspace_tokens,
            system_total_tokens,
            tool_active_count: active_schemas.len(),
            tool_total_count: full_schemas.len(),
            tool_schema_tokens,
            tool_full_schema_tokens,
            unlocked_specialist_tools: unlocked_set,
            evicted_specialist_tools: evicted_set,
            deferred_specialist_tools: deferred,
            memory_entries,
            memory_tokens,
            history_messages,
            rolling_summaries,
            history_tokens,
            context_window_tokens: budget.context_window_tokens,
            available_input_tokens: budget.available_input_tokens,
            reserved_output_tokens: budget.reserved_output_tokens,
            safety_margin_tokens: budget.safety_margin_tokens,
            used_input_tokens,
            headroom_tokens,
            signed_headroom_tokens,
            utilization_pct,
            compaction_trigger_tokens: budget.compaction_trigger_tokens,
            joyzoning_detected: facts.joyzoning_detected,
            manifests: facts.manifests,
            skills_discovered: skills.len(),
            governance_sources: facts.governance_sources,
            governance_warnings: facts.governance_warnings,
        }
    }

    /// Builds a zero-side-effect `RequestManifest` (`heav3ns.request_manifest/v1`) without mutating session or unlocking tools!
    pub fn build_request_manifest(&self, sample_prompt: &str) -> RequestManifest {
        let cfg = self.config_snapshot();
        let posture = self.current_posture();
        let soul = Some(
            self.tools()
                .skill_catalog
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .active_soul
                .clone(),
        );
        let authority = if matches!(
            posture,
            ExecutionPosture::AutoReview | ExecutionPosture::FullAccess
        ) {
            ExecutionAuthorityLevel::Autonomous
        } else if matches!(posture, ExecutionPosture::Plan) {
            ExecutionAuthorityLevel::Strict
        } else {
            ExecutionAuthorityLevel::Interactive
        };
        let active_profile = self.active_profile();
        let spec = SystemPromptSpec::for_turn_with_profile(
            &cfg,
            authority,
            soul,
            Some(active_profile.clone()),
        )
        .with_explicit_profile(
            self.profile_explicitly_selected
                .load(std::sync::atomic::Ordering::SeqCst),
        );

        // Read-only tool schema projection (does not mutate unlocked_lru)
        let probe = if sample_prompt.trim().is_empty() {
            "inspect workspace"
        } else {
            sample_prompt
        };
        let tools_wire = self
            .tools()
            .peek_tool_schemas_for(probe, self.forbids_swarm_delegation());
        let tool_toks = estimate_text_tokens(&Value::Array(tools_wire.clone()).to_string());
        let pinned = self
            .pinned_system_prompt
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();

        let msgs = {
            let mut sess = self
                .session()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            if !sample_prompt.trim().is_empty() {
                sess.add_message(SessionMessage::new(Role::User, sample_prompt.trim()));
            }
            let mem = self.memory().lock().unwrap_or_else(|e| e.into_inner());
            let (m, _) = PromptComposer::compose_with_posture(
                &cfg,
                self.workspace_root(),
                &sess,
                &mem,
                tool_toks,
                &spec,
                posture,
                pinned.as_deref(),
            );
            m
        };

        let base_wire = lookup_provider_descriptor(&cfg.provider)
            .map(|d| d.wire_dialect)
            .unwrap_or_else(|| infer_wire_dialect_from_endpoint(&cfg.api_endpoint));
        let (model_wire, wire_model) = resolve_model_aware_wire_and_model(
            &cfg.provider,
            &cfg.model_name,
            &cfg.api_endpoint,
            base_wire,
        );
        let active_wire = cfg
            .wire_dialect
            .as_deref()
            .and_then(WireDialect::parse_override)
            .unwrap_or(model_wire);
        let status = self
            .last_prefix_status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let eff_effort = crate::domain::pricing_and_taxonomy::resolve_adaptive_reasoning_effort(
            cfg.reasoning_effort.as_deref(),
            sample_prompt,
            1,
            false,
        );
        let catalog = core_runtime().pricing_snapshot_catalog();
        let eff_ctx = crate::domain::compaction::resolve_effective_context_window(
            &cfg.provider,
            &cfg.model_name,
            cfg.context_window_tokens,
            Some(&catalog),
        );
        RequestManifest::build(
            &wire_model,
            posture,
            &msgs,
            &tools_wire,
            eff_ctx,
            &status,
        )
        .with_route_metadata(
            &cfg.provider,
            active_wire.as_str(),
            &cfg.api_endpoint,
            Some(eff_effort.as_str()),
        )
    }
}
