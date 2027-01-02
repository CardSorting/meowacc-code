// [LAYER: CORE]
use crate::core::cua_factory::DesktopCuaFactory;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::ISwarmIntelligenceConsultant;
use crate::domain::types::overlay_types::DesktopBridgeRequest;
use crate::domain::types::runtime::{CancellationToken, ExecutionAuthorityLevel};
use crate::domain::types::spatial_types::SpatialActionContract;
use crate::domain::types::swarm_intelligence_types::SwarmConsultationRequest;
use crate::domain::types::tool_schedule::ScheduledToolCall;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::plumbing::cua_factory::{is_cua_observation_action, MAX_CUA_BATCH_STEPS};
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::text_tokens::canonical_tool_name;
use serde_json::{json, Map, Value};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

pub const MAX_UNLOCKED_DEFERRED_TOOLS: usize = 8;
pub const MAX_DECLARATIVE_BATCH_STEPS: usize = MAX_CUA_BATCH_STEPS;

impl ToolRegistry {
    /// Records a deferred specialist tool in the bounded 8-slot LRU active schema window (`Codewhale tool_search` eviction invariant).
    pub fn touch_unlocked_lru(&self, spec_name: &'static str) {
        let mut unlocked = self
            .unlocked_tools
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut lru = self.unlocked_lru.lock().unwrap_or_else(|e| e.into_inner());
        let mut evicted = self.evicted_tools.lock().unwrap_or_else(|e| e.into_inner());

        lru.retain(|&n| n != spec_name);
        lru.push(spec_name);
        unlocked.insert(spec_name);
        evicted.retain(|&n| n != spec_name);

        while lru.len() > MAX_UNLOCKED_DEFERRED_TOOLS {
            let oldest = lru.remove(0);
            unlocked.remove(oldest);
            if !evicted.contains(&oldest) {
                evicted.push(oldest);
            }
        }
    }

    /// Searches deferred specialist tools by keyword/name and unlocks matching schemas into the 8-slot LRU set.
    pub fn search_and_unlock_tools(&self, query: &str, limit: usize, forbid_swarm: bool) -> Value {
        let capped_limit = limit.clamp(1, MAX_UNLOCKED_DEFERRED_TOOLS);
        let terms: Vec<String> = query
            .split(|c: char| c.is_whitespace() || c == ',' || c == '|')
            .map(|t| t.trim().to_ascii_lowercase())
            .filter(|t| !t.is_empty())
            .collect();

        let mut scored: Vec<(usize, &'static str, &'static str)> = Vec::new();
        for spec in self.list_specs() {
            if spec.is_core || self.is_tool_forbidden(spec.name, forbid_swarm) {
                continue;
            }
            let hay_name = spec.name.to_ascii_lowercase();
            let hay_desc = spec.description.to_ascii_lowercase();
            let mut score = 0usize;
            if terms.is_empty() {
                score = 1;
            } else {
                for term in &terms {
                    if hay_name == *term {
                        score += 20;
                    } else if hay_name.contains(term) {
                        score += 10;
                    } else if hay_desc.contains(term) {
                        score += 4;
                    }
                }
            }
            if score > 0 {
                scored.push((score, spec.name, spec.description));
            }
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));

        let top_matches: Vec<_> = scored.into_iter().take(capped_limit).collect();
        for (_, name, _) in top_matches.iter().rev() {
            self.touch_unlocked_lru(name);
        }
        let mut unlocked_now = Vec::with_capacity(top_matches.len());
        for (_, name, desc) in top_matches {
            unlocked_now.push(json!({
                "name": name,
                "description": desc,
            }));
        }

        let active_deferred: Vec<&'static str> = self
            .unlocked_lru
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let evicted_refs: Vec<&'static str> = self
            .evicted_tools
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        json!({
            "query": query,
            "matchedCount": unlocked_now.len(),
            "unlocked": unlocked_now,
            "activeDeferredTools": active_deferred,
            "evictedToolReferences": evicted_refs,
            "lruCap": MAX_UNLOCKED_DEFERRED_TOOLS,
        })
    }

    /// Executes a declarative `execute_tools` batch (up to 32 steps) using dependency-safe wave parallelism
    /// while preserving full posture, read-before-write, Seatbelt, and secret-redaction enforcement per step.
    pub async fn execute_declarative_batch(
        &self,
        calls_val: &Value,
        stop_on_error: bool,
        cwd: &Path,
        authority: ExecutionAuthorityLevel,
        cancel_token: Option<&CancellationToken>,
    ) -> Result<(Value, bool), String> {
        let items = calls_val.as_array().ok_or_else(|| {
            "execute_tools requires 'calls' to be a non-empty array of { tool, args } objects"
                .to_string()
        })?;
        if items.is_empty() {
            return Err("execute_tools 'calls' array cannot be empty".to_string());
        }
        if items.len() > MAX_DECLARATIVE_BATCH_STEPS {
            return Err(format!(
                "execute_tools exceeds maximum step budget ({} > {})",
                items.len(),
                MAX_DECLARATIVE_BATCH_STEPS
            ));
        }

        let mut scheduled = Vec::with_capacity(items.len());
        for (idx, item) in items.iter().enumerate() {
            let obj = item
                .as_object()
                .ok_or_else(|| format!("execute_tools step #{idx} must be a JSON object"))?;
            let raw_name = obj
                .get("tool")
                .or_else(|| obj.get("name"))
                .or_else(|| obj.get("toolName"))
                .or_else(|| obj.get("tool_name"))
                .or_else(|| obj.get("function"))
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    format!(
                        "execute_tools step #{idx} missing 'tool' string (expected {{\"tool\": \"<name>\", \"args\": {{...}}}})"
                    )
                })?;
            let canonical = canonical_tool_name(raw_name);
            if canonical == "execute_tools" {
                return Err("Nested execute_tools recursion is forbidden".to_string());
            }
            if canonical == "engage_swarm" {
                return Err("engage_swarm cannot be invoked inside execute_tools".to_string());
            }
            let step_args = obj
                .get("args")
                .or_else(|| obj.get("arguments"))
                .or_else(|| obj.get("params"))
                .or_else(|| obj.get("parameters"))
                .or_else(|| obj.get("input"))
                .cloned()
                .unwrap_or_else(|| json!({}));
            scheduled.push(ScheduledToolCall {
                id: format!("batch_step_{}", idx + 1),
                name: raw_name.to_string(),
                args: step_args,
            });
        }

        let (slots, summary) = self
            .execute_batch_meow_raw(&scheduled, cwd, authority, cancel_token, stop_on_error)
            .await;
        let wave_count = self.partition_waves(&scheduled, cwd).len();
        let mut step_outputs = Vec::with_capacity(scheduled.len());
        let mut any_denied = false;

        for rec in slots.into_iter().flatten() {
            if rec.denied == Some(true) {
                any_denied = true;
            }
            let governed = self
                .governor
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .govern_structured(&rec.output);
            let mut step_obj = json!({
                "stepId": rec.call_id,
                "tool": rec.name,
                "success": rec.success,
                "denied": rec.denied.unwrap_or(false),
                "durationMs": rec.duration_ms,
                "error": rec.error,
                "output": governed.output_value,
                "spillId": governed.spill_id,
            });
            if canonical_tool_name(&rec.name) == "run_command" {
                if let Some(cmd) = rec
                    .args
                    .as_ref()
                    .and_then(|a| a.get("command").or_else(|| a.get("CommandLine")))
                    .and_then(Value::as_str)
                {
                    step_obj["command"] = json!(cmd);
                }
                if let Some(sb) = rec.output.get("sandboxed").and_then(Value::as_bool) {
                    step_obj["sandboxed"] = json!(sb);
                }
                if let Some(code) = rec.output.get("exitCode").and_then(Value::as_i64) {
                    step_obj["exitCode"] = json!(code);
                }
            }
            step_outputs.push(step_obj);
        }

        let succeeded = step_outputs
            .iter()
            .filter(|s| s.get("success").and_then(Value::as_bool) == Some(true))
            .count();
        Ok((
            json!({
                "totalRequested": scheduled.len(),
                "executedCount": step_outputs.len(),
                "succeededCount": succeeded,
                "waveCount": wave_count,
                "coalescedCount": summary.intra_batch_coalesced,
                "maxConcurrentObserved": summary.max_concurrent_observed,
                "haltedEarly": summary.halted_early,
                "steps": step_outputs,
            }),
            any_denied,
        ))
    }

    pub(crate) async fn dispatch_computer_use_tool(
        &self,
        args: &Map<String, Value>,
        cancel_token: Option<&CancellationToken>,
    ) -> Result<(Value, bool), String> {
        let mut clean_args = args.clone();
        let act = clean_args
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or("capture")
            .trim()
            .to_ascii_lowercase();

        if let Some(refusal) = self.preprocess_cua_request(&act, &mut clean_args)? {
            return Ok((refusal, false));
        }
        let args = &clean_args;

        let cua_strategy = DesktopCuaFactory::validate_action(&act, args)?;

        if let Some(hardened_out) = self
            .dispatch_cua_hardened_action(&act, args, cancel_token)
            .await?
        {
            return Ok((hardened_out, false));
        }

        // Pointer positioning (`move` / `hover`) is strictly ownership-gated (single-writer cursor
        // invariant) without permanent dedup so returning the cursor after intervening actions works.
        if matches!(act.as_str(), "move" | "hover") {
            if let Err(ownership_payload) = self.validate_cua_claim_ownership_gates(
                &self.cua_scope_key(),
                &self.bot_owner_id(),
                args,
            ) {
                return Ok((ownership_payload, false));
            }
        }
        let is_effective_mutation = cua_strategy.is_effective_mutation(&act, args);
        let claim_act: String = if matches!(act.as_str(), "orchestrate" | "closed_loop") {
            args.get("target_action")
                .or_else(|| args.get("sub_action"))
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "click".to_string())
        } else {
            act.clone()
        };
        let mut active_cua_guard = None;
        if is_effective_mutation {
            match self.claim_cua_mutating_action(&claim_act, args) {
                Ok(guard) => active_cua_guard = Some(guard),
                Err(dedup_payload) => return Ok((dedup_payload, false)),
            }
        }

        if let Some(bridge) = self.desktop_bridge().filter(|b| b.is_connected()) {
            let is_bridge_action = cua_strategy.routes_to_native_bridge(&act);
            if is_bridge_action {
                static BRIDGE_SEQ: AtomicU64 = AtomicU64::new(1);
                let seq = BRIDGE_SEQ.fetch_add(1, Ordering::Relaxed);
                let timeout_ms = args
                    .get("timeoutMs")
                    .and_then(Value::as_u64)
                    .unwrap_or(10_000)
                    .clamp(500, 30_000);
                let (gui_lock_token, fencing_epoch) = match self.active_gui_lock_token() {
                    Some((tok, ep)) => (Some(tok), Some(ep)),
                    None => (None, None),
                };
                let req = DesktopBridgeRequest {
                    request_id: format!("desk-{}-{seq}", now_ms()),
                    action: act.clone(),
                    params: Value::Object(args.clone()),
                    timeout_ms,
                    exclude_overlay_self: true,
                    gui_lock_token,
                    fencing_epoch,
                };
                let cancel_clone = cancel_token.cloned();
                let raw_resp = tokio::task::spawn_blocking(move || {
                    bridge.execute_native(req, cancel_clone.as_ref())
                })
                .await
                .map_err(|e| format!("Native desktop bridge join error: {e}"))?;
                let resp = match raw_resp {
                    Ok(r) => r,
                    Err(e) => {
                        if let Some(guard) = active_cua_guard.take() {
                            let lower = e.to_ascii_lowercase();
                            if lower.contains("timeout") || lower.contains("timed out") {
                                guard.settle_ambiguous(&format!("native_timeout: {e}"));
                            }
                        }
                        return Err(e);
                    }
                };
                if !resp.ok {
                    let err_msg = resp.error.unwrap_or_else(|| {
                        format!("Native desktop action '{act}' failed on macOS host")
                    });
                    if let Some(guard) = active_cua_guard.take() {
                        let lower = err_msg.to_ascii_lowercase();
                        if lower.contains("timeout") || lower.contains("timed out") {
                            guard.settle_ambiguous(&format!("native_timeout: {err_msg}"));
                        }
                    }
                    return Err(err_msg);
                }
                if let Ok(mut disp) = self.display_state.lock() {
                    disp.sync_from_native_observation(&resp.payload);
                }
                let mut out = resp.payload;
                let post_rev = if is_cua_observation_action(&act) {
                    self.postprocess_cua_observation(args, &mut out);
                    out.get("uiTreeRevision").and_then(Value::as_u64).unwrap_or(0)
                } else {
                    self.sync_display_snapshot_revision()
                };
                if let Some(guard) = active_cua_guard.take() {
                    let claim_id = guard.claim().claim_id.clone();
                    let scope_key = guard.claim().scope_key.clone();
                    let finality = self.settle_cua_guard_from_payload(
                        guard,
                        &out,
                        true,
                        &format!("native:{act}"),
                    );
                    if let Some(obj) = out.as_object_mut() {
                        obj.insert("settlementClaimId".to_string(), json!(claim_id));
                        obj.insert("scopeKey".to_string(), json!(scope_key));
                        obj.insert(
                            "cuaSettlement".to_string(),
                            json!({
                                "scopeKey": scope_key,
                                "claimId": claim_id,
                                "finality": finality,
                                "uiTreeRevision": post_rev
                            }),
                        );
                    }
                }
                if let Some(obj) = out.as_object_mut() {
                    obj.entry("backend".to_string())
                        .or_insert_with(|| json!("macos_native_overlay_host"));
                    obj.entry("durationMs".to_string())
                        .or_insert_with(|| json!(resp.duration_ms));
                }
                return Ok((out, false));
            }
        }
        match act.as_str() {
            "orchestrate" | "closed_loop" => {
                let goal = args
                    .get("goal")
                    .or_else(|| args.get("objective"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("Execute computer use operation");
                let contract = SpatialActionContract {
                    action_name: args
                        .get("target_action")
                        .or_else(|| args.get("sub_action"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("click")
                        .to_string(),
                    target_selector: args
                        .get("target_id")
                        .or_else(|| args.get("selector"))
                        .or_else(|| args.get("ref"))
                        .or_else(|| args.get("element_id"))
                        .and_then(|v| v.as_str())
                        .map(String::from),
                    som_id: args
                        .get("som_id")
                        .and_then(|v| v.as_u64())
                        .map(|n| n as u32),
                    delivery_mode: args
                        .get("delivery_mode")
                        .and_then(|v| v.as_str())
                        .unwrap_or("background")
                        .to_string(),
                    payload_text: args
                        .get("text")
                        .or_else(|| args.get("value"))
                        .and_then(|v| v.as_str())
                        .map(String::from),
                    keys: args
                        .get("keys")
                        .or_else(|| args.get("key"))
                        .and_then(|v| v.as_str())
                        .map(String::from),
                    ..SpatialActionContract::default()
                };
                let bridge = self.desktop_bridge().filter(|b| b.is_connected());
                let (tok, ep) = match self.active_gui_lock_token() {
                    Some((t, e)) => (Some(t), Some(e)),
                    None => (None, None),
                };
                let mut val = match self.computer_orchestrator.execute_closed_loop_cycle_with_bridge(
                    goal, &contract, bridge.as_ref(), tok, ep, cancel_token,
                ) {
                    Ok(v) => v,
                    Err(e) => {
                        if let Some(guard) = active_cua_guard.take() {
                            let lower = e.to_ascii_lowercase();
                            if lower.contains("timeout") || lower.contains("timed out") || lower.contains("eof") {
                                guard.settle_ambiguous(&format!("orchestrate_timeout: {e}"));
                            }
                        }
                        return Err(e);
                    }
                };
                let post_rev = self.sync_display_snapshot_revision();
                if let Some(guard) = active_cua_guard.take() {
                    let claim_id = guard.claim().claim_id.clone();
                    let scope_key = guard.claim().scope_key.clone();
                    let finality = self.settle_cua_guard_from_payload(guard, &val, false, goal);
                    if let Some(obj) = val.as_object_mut() {
                        obj.insert("settlementClaimId".to_string(), json!(claim_id));
                        obj.insert("scopeKey".to_string(), json!(scope_key));
                        obj.insert(
                            "cuaSettlement".to_string(),
                            json!({
                                "scopeKey": scope_key,
                                "claimId": claim_id,
                                "finality": finality,
                                "uiTreeRevision": post_rev
                            }),
                        );
                    }
                }
                Ok((val, false))
            }
            "observe" | "env_observe" => {
                let mut val =
                    serde_json::to_value(self.computer_orchestrator.observe()).unwrap_or(Value::Null);
                self.postprocess_cua_observation(args, &mut val);
                Ok((val, false))
            }
            "interpret" | "env_interpret" => {
                let obs = self.computer_orchestrator.observe();
                Ok((self.computer_orchestrator.interpret(&obs), false))
            }
            "consult_swarm" | "swarm_consult" => {
                let goal = args
                    .get("goal")
                    .or_else(|| args.get("objective"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("Environmental interpretation");
                let app = args
                    .get("app")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Heav3nsCode");
                let req = SwarmConsultationRequest::new("consult-cli", goal, app, "Active Window");
                Ok((
                    serde_json::to_value(self.computer_orchestrator.consult(&req))
                        .unwrap_or(Value::Null),
                    false,
                ))
            }
            _ => {
                let val_args = Value::Object(args.clone());
                let mut out = {
                    let mut disp = self
                        .display_state
                        .lock()
                        .map_err(|_| "Display lock poisoned")?;
                    disp.execute_action(&val_args)?
                };
                let post_rev = if matches!(
                    act.as_str(),
                    "capture" | "capture_frame" | "screenshot" | "snapshot" | "list_elements" | "elements" | "som"
                ) {
                    self.postprocess_cua_observation(args, &mut out);
                    out.get("uiTreeRevision").and_then(Value::as_u64).unwrap_or(0)
                } else {
                    self.sync_display_snapshot_revision()
                };
                if let Some(guard) = active_cua_guard.take() {
                    let claim_id = guard.claim().claim_id.clone();
                    let scope_key = guard.claim().scope_key.clone();
                    let finality = self.settle_cua_guard_from_payload(
                        guard,
                        &out,
                        true,
                        &format!("virtual:{act}"),
                    );
                    if let Some(obj) = out.as_object_mut() {
                        obj.insert("settlementClaimId".to_string(), json!(claim_id));
                        obj.insert("scopeKey".to_string(), json!(scope_key));
                        obj.insert(
                            "cuaSettlement".to_string(),
                            json!({
                                "scopeKey": scope_key,
                                "claimId": claim_id,
                                "finality": finality,
                                "uiTreeRevision": post_rev
                            }),
                        );
                    }
                }
                Ok((out, false))
            }
        }
    }

    pub(crate) fn dispatch_skill_forge_tool(
        &self,
        args: &Map<String, Value>,
        cwd: &Path,
    ) -> Result<(Value, bool), String> {
        let action = args
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or("list_dag");
        let val_args = Value::Object(args.clone());
        let mut cat = self
            .skill_catalog
            .lock()
            .map_err(|_| "Skill catalog lock poisoned")?;
        let res = match action {
            "list_dag" | "dag" | "list" => cat.evaluate_dag(),
            "forge" | "create" | "wizard" => cat.forge_skill(&val_args)?,
            "apply_pack" | "power_up" => {
                let id = args
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("computer-use-operator");
                let pack = args
                    .get("pack")
                    .and_then(|v| v.as_str())
                    .unwrap_or("tdd-enforcer");
                cat.apply_power_up_pack(id, pack)?
            }
            "clone" | "fork" => {
                let src = args
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("computer-use-operator");
                let new_id = args
                    .get("prompt")
                    .and_then(|v| v.as_str())
                    .unwrap_or("computer-use-fork");
                cat.clone_skill(src, new_id, None)?
            }
            "lint" => cat.lint_and_autofix_skill(
                args.get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("computer-use-operator"),
                false,
            )?,
            "autofix" | "doctor" => cat.lint_and_autofix_skill(
                args.get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("computer-use-operator"),
                true,
            )?,
            "sync_vault" | "sync" => {
                let mut ingested = Vec::new();
                for (fname, raw) in core_runtime().read_drop_vault_files(cwd) {
                    if let Ok(item) = cat.ingest_multi_format(&fname, &raw) {
                        ingested.push(item);
                    }
                }
                json!({ "syncedCount": ingested.len(), "totalCatalogSkills": cat.nodes.len(), "activeSoul": cat.active_soul.name, "ingested": ingested })
            }
            "export" => {
                let id = args
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("computer-use-operator");
                let fmt = args
                    .get("format")
                    .and_then(|v| v.as_str())
                    .unwrap_or("markdown");
                cat.export_node(id, fmt)?
            }
            "ingest" => {
                let fname = args
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("imported.md");
                let content = args
                    .get("content")
                    .or_else(|| args.get("prompt"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                cat.ingest_multi_format(fname, content)?
            }
            "soul_status" | "soul" => {
                json!({ "activeSoul": cat.active_soul, "competencies": cat.competency_scores })
            }
            other => return Err(format!("Unsupported skill_forge action '{other}'")),
        };
        Ok((res, false))
    }
}
