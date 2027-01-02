// [LAYER: CORE]
//! Unified `browser_use` <-> `CuaSessionBridge` & `CuaSnapshotLedger` Orchestration Hook.
//!
//! Eliminates the split-brain gap where `browser_use` previously bypassed `CuaSessionBridge`:
//! - Enforces deterministic anti-duplicate / anti-triple-work admission (`CuaClaimGuard`) across
//!   mutating web actions (`click`, `fill`, `select_option`, `upload_file`, `navigate`, `scroll`, `press`).
//! - Uses active page surface + `stateHash`-backed `ui_tree_revision` so identical labels on
//!   different pages NEVER collide while duplicate clicks on the same unchanged page short-circuit.
//! - Maps epistemic `transitionVerdict` (`verified_transition`, `precondition_blocked`, `verified_no_op`)
//!   directly into exact `CuaActionFinality` tiers (`PredicateVerified` vs `DeltaObserved` vs `Aborted`).

use crate::core::cua_batch_operation::{step_targets_raw_som_id_only, BatchOutcomeAccumulator};
use crate::core::cua_factory::browser_factory::{BrowserCuaFactory, CuaOperationContext};
use crate::core::cua_unified_orchestrator::CuaClaimGuard;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::cua_session_lease::{CuaOwnershipVerdict, DEFAULT_CUA_LEASE_TTL_MS};
use crate::domain::interfaces::runtime_port::try_core_runtime;
use crate::domain::interfaces::IBotJobDispatcher;
use crate::domain::types::cua_settlement_types::CuaActionFinality;
use crate::domain::types::runtime::{CancellationToken, ExecutionPosture};
use crate::plumbing::cua_focus_trap::{extract_focus_and_trap_from_snapshot, is_point_outside_focus_trap, FocusTrapKind, FocusTrapState};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::titan_firewall::sha256_hex;
use serde_json::{json, Map, Value};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::Instant;

fn browser_surface_id(url: &str, fallback_win: &str) -> String {
    let clean = url.trim().split('#').next().unwrap_or("").trim();
    if clean.is_empty() {
        if fallback_win.trim().is_empty() {
            "browser:active".to_string()
        } else {
            format!("browser:{}", fallback_win.trim())
        }
    } else {
        format!("browser:{}", &sha256_hex(clean.as_bytes())[..12])
    }
}

fn browser_target_key(act: &str, args: &Map<String, Value>) -> String {
    if act == "drag" {
        let f = serde_json::to_string(&json!([
            args.get("from"), args.get("from_a11y_ref"), args.get("from_som_id"), args.get("from_label"), args.get("from_selector"),
            args.get("to"), args.get("to_a11y_ref"), args.get("to_som_id"), args.get("to_label"), args.get("to_selector"),
            args.get("modifiers")
        ])).unwrap_or_default();
        return format!("drag:{}", &sha256_hex(f.as_bytes())[..12]);
    }
    if let Some(u) = args.get("url").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
        return format!("url:{}", &sha256_hex(u.as_bytes())[..12]);
    }
    if let Some(aref) = args.get("a11y_ref").or_else(|| args.get("a11yRef")).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
        return format!("a11y:{}", crate::plumbing::web_a11y_tree::normalize_a11y_ref(aref));
    }
    if let Some(role) = args.get("role").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
        let nm = args.get("name").or_else(|| args.get("label")).and_then(Value::as_str).map(str::trim).unwrap_or("");
        let lm = args.get("landmark").and_then(Value::as_str).map(str::trim).unwrap_or("");
        return format!("role:{}:{}:{}", role.to_ascii_lowercase(), nm.to_ascii_lowercase(), lm.to_ascii_lowercase());
    }
    if let Some(lbl) = args
        .get("name")
        .or_else(|| args.get("label"))
        .or_else(|| args.get("field_label"))
        .or_else(|| args.get("selector"))
        .or_else(|| args.get("element_id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return format!("web:{}", lbl.to_ascii_lowercase());
    }
    if let Some(sid) = args.get("som_id").or_else(|| args.get("somId")).and_then(Value::as_u64).filter(|&n| n > 0) {
        return format!("som:{sid}");
    }
    if let (Some(x), Some(y)) = (args.get("x").and_then(Value::as_f64), args.get("y").and_then(Value::as_f64)) {
        if x > 0.0 || y > 0.0 {
            return format!("xy:{:.0},{:.0}", x.round(), y.round());
        }
    }
    act.to_string()
}

impl ToolRegistry {
    /// Authoritative single-writer ownership, read-only role, and `computer:gui` lock validation
    /// enforced before EVERY mutating `computer_use`, `browser_use`, `spatial_interact`, or `fill_form` action.
    pub(crate) fn validate_cua_claim_ownership_gates(
        &self,
        scope_key: &str,
        bot_id: &str,
        args: &Map<String, Value>,
    ) -> Result<(), Value> {
        let now = now_ms();
        let in_plan_posture = *lock_unpoison(&self.active_posture) == Some(ExecutionPosture::Plan);
        if self.read_only_cua_observer.load(Ordering::Acquire) || in_plan_posture {
            let reason = if in_plan_posture {
                "execution_posture_plan_read_only"
            } else {
                "read_only_observer_or_planner_role"
            };
            if let Some(rt) = try_core_runtime() {
                rt.publish_cua_guard_presence(
                    "blocked",
                    "guard_fence",
                    "Blocked: Plan / Read-Only Fence",
                    reason,
                    Some(FocusTrapState::active_guard(
                        FocusTrapKind::PlanReadOnlyFence,
                        "Plan / Read-Only Mode",
                        None,
                        0,
                        1,
                    )),
                    Some(&format!("{scope_key} · Plan Read-Only")),
                );
            }
            let v = CuaOwnershipVerdict::RejectedUnauthorizedRole {
                agent_id: bot_id.to_string(),
                reason: reason.to_string(),
            };
            return Err(json!({ "ok": false, "effect": "ownership_rejected", "scopeKey": scope_key, "ownership": v, "message": v.human_message() }));
        }
        if let Some(rt) = try_core_runtime() {
            if let Err(foreign) = rt.validate_cross_process_desktop_lease(bot_id) {
                let v = CuaOwnershipVerdict::RejectedContested {
                    current_owner: format!("pid:{}:{}", foreign.holder_pid, foreign.owner_agent_id),
                    current_task_id: foreign.lease_token,
                    current_scope: foreign.scope_key,
                    current_epoch: foreign.fencing_epoch,
                    expires_at_ms: foreign.expires_at_ms,
                };
                return Err(json!({ "ok": false, "effect": "ownership_rejected", "scopeKey": scope_key, "ownership": v, "message": v.human_message() }));
            }
        }
        if let Some(disp) = lock_unpoison(&self.bot_dispatcher).clone() {
            if disp.is_human_override_active() {
                return Err(json!({
                    "ok": false,
                    "effect": "ownership_rejected",
                    "scopeKey": scope_key,
                    "message": "human_override_active: Desktop/browser mutation blocked while human has control."
                }));
            }
            if let Some((holder, cur_ep)) = disp.active_gui_lock_owner() {
                let valid = self
                    .active_gui_lock_token()
                    .is_some_and(|(tok, ep)| disp.verify_gui_lock_token_and_epoch(&tok, Some(ep)));
                if !valid {
                    let v = CuaOwnershipVerdict::RejectedContested {
                        current_owner: holder,
                        current_task_id: "computer:gui".to_string(),
                        current_scope: scope_key.to_string(),
                        current_epoch: cur_ep,
                        expires_at_ms: now.saturating_add(60_000),
                    };
                    return Err(json!({ "ok": false, "effect": "ownership_rejected", "scopeKey": scope_key, "ownership": v, "message": v.human_message() }));
                }
            }
        }
        let provided_tok = args
            .get("lease_token")
            .or_else(|| args.get("leaseToken"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let provided_ep = args
            .get("fencing_epoch")
            .or_else(|| args.get("fencingEpoch"))
            .and_then(Value::as_u64);
        if let Err(verdict) = lock_unpoison(&self.cua_session_bridge)
            .validate_mutation_ownership(scope_key, bot_id, provided_tok, provided_ep, now)
        {
            return Err(json!({ "ok": false, "effect": "ownership_rejected", "scopeKey": scope_key, "ownership": verdict, "message": verdict.human_message() }));
        }
        Ok(())
    }

    /// Records a browser snapshot / postSnapshot state hash into `CuaSnapshotLedger` AND
    /// synchronizes `SpatialInteractionEngine`'s active scene when display `frame_seq` advances
    /// so `browser_use`, `computer_use`, `spatial_interact`, and `ComputerUseOrchestrator`
    /// operate over ONE coherent unified surface model.
    pub(crate) fn sync_browser_observation_revision(&self, payload: &Value) -> u64 {
        let snap = payload
            .get("postSnapshot")
            .or_else(|| payload.get("latestSnapshot"))
            .or_else(|| payload.get("snapshot"))
            .filter(|v| v.is_object())
            .unwrap_or(payload);
        let url = snap.get("url").and_then(Value::as_str).unwrap_or("");
        let state_hash = snap.get("stateHash").and_then(Value::as_str).unwrap_or("");
        let (_, win_id, _, _, _) = self.current_cua_surface_coordinates();
        let scope_key = self.cua_scope_key();
        let surf = browser_surface_id(url, &win_id);
        let rev = {
            let mut ledger = lock_unpoison(&self.cua_snapshot_ledger);
            let r = if !state_hash.is_empty() {
                ledger.record_surface_digest(0, &surf, state_hash)
            } else {
                ledger.current_revision_any_pid(&surf).unwrap_or(0)
            };
            if !url.trim().is_empty() {
                ledger.record_active_browser_surface(&scope_key, surf.clone(), url.trim().to_string(), r);
            }
            let has_dom_snapshot = !url.trim().is_empty()
                || !state_hash.is_empty()
                || snap.get("focusTrap").is_some()
                || snap.get("interactiveElements").is_some()
                || snap.get("elements").is_some()
                || snap.get("modals").is_some();
            if has_dom_snapshot {
                let (_, focus_trap) = extract_focus_and_trap_from_snapshot(snap, true);
                ledger.record_active_focus_trap(&scope_key, focus_trap);
            }
            r
        };
        if let Ok(disp) = self.display_state.lock() {
            let fresh = crate::core::spatial_engine::SpatialInteractionEngine::extract_scene_from_display(&disp);
            if let Ok(mut med) = self.spatial_engine.mediator.lock() {
                if med.layout_epoch == 0 || med.active_scene.frame_seq != fresh.frame_seq {
                    med.update_scene(fresh);
                }
            }
        }
        rev
    }

    /// Synthesizes a clear, deterministic orchestration strategy from ALL connected CUA subsystems
    /// (live bridges, ownership lease, human override, ambiguous claims, modal state, and finality).
    pub(crate) fn synthesize_cua_orchestrator_strategy(
        &self,
        scope_snap: &crate::domain::cua_session_bridge::CuaScopeLedger,
        chain_valid: bool,
        elem_count: usize,
        modal_detected: bool,
    ) -> Value {
        let unresolved_ambiguous = scope_snap
            .claims
            .iter()
            .filter(|c| c.finality == CuaActionFinality::UnknownAmbiguous)
            .count();
        let settled_verified = scope_snap
            .claims
            .iter()
            .filter(|c| !c.in_progress && c.finality.is_promotable_to_finalized())
            .count();
        let human_override = lock_unpoison(&self.bot_dispatcher)
            .as_ref()
            .is_some_and(|d| d.is_human_override_active());
        let read_only = self.read_only_cua_observer.load(Ordering::Acquire)
            || *lock_unpoison(&self.active_posture) == Some(ExecutionPosture::Plan);
        let active_focus_trap = lock_unpoison(&self.cua_snapshot_ledger)
            .active_focus_trap(&self.cua_scope_key())
            .cloned();
        let trap_active = active_focus_trap.as_ref().is_some_and(|t| t.active);
        let mut blocking_gates: Vec<&'static str> = Vec::new();
        if human_override {
            blocking_gates.push("human_override_active");
        }
        if read_only {
            blocking_gates.push("read_only_observer_or_plan_posture");
        }
        if unresolved_ambiguous > 0 {
            blocking_gates.push("unresolved_ambiguous_claims");
        }
        if !chain_valid {
            blocking_gates.push("settlement_chain_integrity_mismatch");
        }
        if trap_active {
            blocking_gates.push("active_focus_trap");
        }
        let recommended = if human_override {
            "YIELD_TO_HUMAN_OVERRIDE"
        } else if unresolved_ambiguous > 0 {
            "INSPECT_AND_RESOLVE_AMBIGUOUS"
        } else if !chain_valid {
            "RECONCILE_BRIDGE_CHAIN"
        } else if read_only {
            "OBSERVE_ONLY_READ_MODE"
        } else if trap_active {
            "RESOLVE_ACTIVE_FOCUS_TRAP"
        } else if modal_detected {
            "RESOLVE_BLOCKING_MODAL"
        } else if elem_count == 0 {
            "OBSERVE_FRESH_SURFACE"
        } else if settled_verified > 0 && scope_snap.finality_seal_hash.is_none() {
            "ACT_OR_FINALIZE_SESSION"
        } else {
            "ACT_ON_GROUNDED_SURFACE"
        };
        let connected_subsystems = usize::from(self.desktop_bridge().is_some_and(|b| b.is_connected()))
            + usize::from(self.browser_bridge().is_some_and(|b| b.is_connected()))
            + 5; // Display, SnapshotLedger, CapabilityGate, BehavioralStore, CuaSessionBridge
        json!({
            "recommendedNextAction": recommended,
            "blockingGates": blocking_gates,
            "reconciliationRequired": unresolved_ambiguous > 0 || !chain_valid,
            "readyToFinalize": unresolved_ambiguous == 0 && chain_valid && settled_verified > 0,
            "connectedSubsystemsCount": connected_subsystems,
            "readOnlyMode": read_only,
            "humanOverrideActive": human_override,
            "activeFocusTrap": active_focus_trap,
        })
    }

    fn claim_browser_mutating_action(&self, act: &str, args: &Map<String, Value>) -> Result<CuaClaimGuard<'_>, Value> {
        let mut synth = args.clone();
        let (_, win_id, win_title, _, _) = self.current_cua_surface_coordinates();
        let scope_key = self.cua_scope_key();
        let explicit_url = args
            .get("url")
            .or_else(|| args.get("domain"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let surf = if let Some(u) = explicit_url {
            browser_surface_id(u, &win_id)
        } else if let Some((tracked_surf, _, _)) =
            lock_unpoison(&self.cua_snapshot_ledger).active_browser_surface(&scope_key)
        {
            tracked_surf.clone()
        } else {
            browser_surface_id(&win_title, &win_id)
        };
        synth.insert("app".into(), json!("Google Chrome"));
        synth.insert("window_id".into(), json!(surf));
        let tgt = browser_target_key(act, args);
        synth.insert("element_id".into(), json!(tgt));
        if let Some(pay) = crate::plumbing::cua_factory::extract_canonical_cua_payload(args) {
            synth.entry("text".to_string()).or_insert_with(|| json!(pay));
        }
        self.claim_cua_mutating_action(act, &synth)
    }

    /// Executes a `browser_use(action="batch" | "multi_step")` sequentially through the exact
    /// per-step unified guard (`CuaSessionBridge` dedup, focus-trap containment, revision sync,
    /// per-step settlement, and form-fact reconciliation) so:
    /// 1. Individual clicks/fills prior to a batch deduplicate against steps inside the batch.
    /// 2. Partial batch failures keep already-completed steps settled so retries NEVER double-run them!
    async fn dispatch_browser_batch_unified(
        &self,
        args: &Map<String, Value>,
        cwd: &Path,
        cancel_token: Option<&CancellationToken>,
    ) -> Result<(Value, bool), String> {
        if BrowserCuaFactory::requires_mutation_guard("batch", args) {
            if let Err(ownership_err) = self.validate_cua_claim_ownership_gates(
                &self.cua_scope_key(),
                &self.bot_owner_id(),
                args,
            ) {
                return Ok((ownership_err, false));
            }
        }
        let started = Instant::now();
        let steps = args.get("steps").and_then(Value::as_array).cloned().unwrap_or_default();
        let stop_on_missing = args.get("stop_on_missing").and_then(Value::as_bool).unwrap_or(true);
        let stop_on_noop = args.get("stop_on_noop").and_then(Value::as_bool).unwrap_or(false);
        let fast_batch = args.get("fast").and_then(Value::as_bool).unwrap_or(false)
            || args.get("observe_after").or_else(|| args.get("observeAfter")).and_then(Value::as_bool) == Some(false);
        let mut results: Vec<Value> = Vec::with_capacity(steps.len());
        let mut completed = 0usize;
        let mut dedup_skipped = 0usize;
        let mut halted_reason: Option<String> = None;
        let mut acc = BatchOutcomeAccumulator::default();
        let mut any_mutated = false;

        for (idx, item) in steps.iter().enumerate() {
            if cancel_token.is_some_and(CancellationToken::is_cancelled) {
                halted_reason = Some("cancelled".into());
                break;
            }
            let Some(raw_obj) = item.as_object() else { break };
            let mut step_obj = raw_obj.clone();
            if fast_batch && idx + 1 < steps.len() && !step_obj.contains_key("observe_after") && !step_obj.contains_key("observeAfter") {
                step_obj.insert("observe_after".into(), json!(false));
            }
            let step_act = step_obj.get("action").and_then(Value::as_str).unwrap_or("click").trim().to_ascii_lowercase();
            if acc.som_ids_invalidated && step_targets_raw_som_id_only(&step_obj) {
                halted_reason = Some(format!("CUA_BATCH_STALE_SOM_ID: step {idx} targets a numeric som_id after a prior step mutated the page/viewport; inspect latestSnapshot."));
                results.push(json!({ "step": idx, "ok": false, "skipped": true, "error": halted_reason }));
                break;
            }
            match Box::pin(self.dispatch_browser_use_unified(&step_obj, cwd, cancel_token)).await {
                Ok((payload, step_mut)) => {
                    any_mutated |= step_mut;
                    if payload.get("deduplicated").and_then(Value::as_bool) == Some(true)
                        && payload.get("ok").and_then(Value::as_bool) == Some(true)
                    {
                        dedup_skipped += 1;
                        completed += 1;
                        results.push(json!({ "step": idx, "kind": step_act, "ok": true, "deduplicated": true, "result": payload }));
                        continue;
                    }
                    let blocked = matches!(
                        payload.get("effect").and_then(Value::as_str),
                        Some("ownership_rejected" | "focus_trap_blocked" | "reconciliation_required" | "short_circuited_in_progress")
                    );
                    if blocked {
                        let reason = payload.get("message").and_then(Value::as_str).unwrap_or("batch step blocked").to_string();
                        results.push(json!({ "step": idx, "kind": step_act, "ok": false, "result": payload }));
                        halted_reason = Some(reason);
                        break;
                    }
                    let halt = acc.record_step_and_check_halt(idx, &payload, stop_on_missing, stop_on_noop);
                    let ok = halt.is_none();
                    results.push(json!({ "step": idx, "kind": step_act, "ok": ok, "result": payload }));
                    if let Some(reason) = halt {
                        halted_reason = Some(reason);
                        break;
                    }
                    completed += 1;
                }
                Err(err) => {
                    results.push(json!({ "step": idx, "kind": step_act, "ok": false, "error": err }));
                    halted_reason = Some(err);
                    break;
                }
            }
        }

        let mut out = json!({
            "ok": halted_reason.is_none(),
            "action": "batch",
            "totalSteps": steps.len(),
            "completedSteps": completed,
            "deduplicatedSteps": dedup_skipped,
            "haltedReason": halted_reason,
            "outcomeSummary": acc.summary_json(),
            "elapsedMs": started.elapsed().as_millis() as u64,
            "results": results
        });
        if let Some(snap) = acc.latest_snapshot {
            if let Some(o) = out.as_object_mut() { o.insert("latestSnapshot".into(), snap); }
        }
        if halted_reason.is_none() && args.get("snapshot_after").and_then(Value::as_bool).unwrap_or(false) {
            let mut snap_args = Map::new();
            snap_args.insert("action".into(), json!("snapshot"));
            snap_args.insert("max_elements".into(), json!(96));
            if let Ok((snap, _)) = Box::pin(self.dispatch_browser_use_unified(&snap_args, cwd, cancel_token)).await {
                if let Some(o) = out.as_object_mut() { o.insert("snapshot".into(), snap); }
            }
        }
        Ok((out, any_mutated))
    }

    /// Unified `browser_use` dispatcher wiring `CuaOperationFactory` directly into
    /// `CuaSessionBridge`, `CuaSnapshotLedger`, `CuaClaimGuard`, and `IProjectContextBridge`.
    pub(crate) async fn dispatch_browser_use_unified(
        &self,
        args: &Map<String, Value>,
        cwd: &Path,
        cancel_token: Option<&CancellationToken>,
    ) -> Result<(Value, bool), String> {
        let act = args
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("snapshot")
            .trim()
            .to_ascii_lowercase();

        if let Some(unified_res) = self.dispatch_cua_unified_action(&act, args) {
            return unified_res.map(|v| (v, false));
        }

        let op = BrowserCuaFactory::create(args);
        op.validate(args)?;

        if matches!(act.as_str(), "batch" | "multi_step") {
            return self.dispatch_browser_batch_unified(args, cwd, cancel_token).await;
        }

        // Active Focus-Trap Containment Guard: prevents blind coordinate clicks outside an active
        // modal/ARIA dialog/popover unless caller explicitly opts into backdrop dismissal.
        let allow_outside = args
            .get("allowOutsideFocusTrap")
            .or_else(|| args.get("allow_outside_focus_trap"))
            .and_then(Value::as_bool)
            == Some(true);
        if !allow_outside && BrowserCuaFactory::requires_focus_trap_guard(&act) {
            if let (Some(px), Some(py)) = (
                args.get("x").and_then(Value::as_f64),
                args.get("y").and_then(Value::as_f64),
            ) {
                let scope_key = self.cua_scope_key();
                let blocked_trap = {
                    let mut ledger = lock_unpoison(&self.cua_snapshot_ledger);
                    let is_outside = ledger
                        .active_focus_trap(&scope_key)
                        .is_some_and(|t| is_point_outside_focus_trap(t, px, py));
                    if is_outside {
                        ledger.record_focus_trap_blocked_attempt(&scope_key)
                    } else {
                        None
                    }
                };
                if let Some(trap) = blocked_trap {
                    if let Some(rt) = try_core_runtime() {
                        rt.publish_cua_guard_presence(
                            "focus_trapped",
                            &act,
                            &format!("Focus Trap Blocked ({px:.0},{py:.0}) outside '{}'", trap.label),
                            &trap.escape_hint,
                            Some(trap.clone()),
                            Some(&format!("{scope_key} · trap×{}", trap.blocked_attempts)),
                        );
                    }
                    return Ok((
                        json!({
                            "ok": false,
                            "effect": "focus_trap_blocked",
                            "scopeKey": scope_key,
                            "blockedPoint": [px, py],
                            "blockedAttempts": trap.blocked_attempts,
                            "focusTrap": trap,
                            "recommendedEscape": trap.escape_hint,
                            "message": format!(
                                "FOCUS_TRAP_CONTAINMENT_BLOCKED: ({px:.0}, {py:.0}) lies outside active {} '{}'. Click inside containerBounds, press Escape, or pass allowOutsideFocusTrap:true.",
                                trap.kind.as_str(), trap.label
                            ),
                        }),
                        false,
                    ));
                }
            }
        }

        let guard = if BrowserCuaFactory::requires_mutation_guard(&act, args) {
            match self.claim_browser_mutating_action(&act, args) {
                Ok(g) => Some(g),
                Err(dedup_payload) => return Ok((dedup_payload, false)),
            }
        } else {
            None
        };

        let ctx = CuaOperationContext {
            workspace_root: cwd,
            bot_id: self.bot_owner_id(),
            session_id: self.active_session_id(),
            keychain: &self.agent_keychain,
            browser_bridge: self.browser_bridge(),
            display_state: &self.display_state,
            cancel: cancel_token,
        };

        let exec_res = op.execute(&ctx, args).await;
        let (mut payload, mutated) = match exec_res {
            Ok(pair) => pair,
            Err(err) => {
                if let Some(g) = guard {
                    let lower = err.to_ascii_lowercase();
                    if lower.contains("timeout") || lower.contains("timed out") || lower.contains("eof") {
                        g.settle_ambiguous(&format!("ambiguous_timeout: {err}"));
                    }
                }
                return Err(err);
            }
        };
        let post_rev = self.sync_browser_observation_revision(&payload);

        // Zero-plaintext knowledge reconciliation for newly resolved form facts (`request_field` / `remember_fact`)
        // so sibling bots in the same scope know the field is grounded without duplicate user prompts.
        if matches!(
            act.as_str(),
            "request_field" | "ask_missing_field" | "remember_fact" | "store_form_fact"
        ) && (payload.get("stored").and_then(Value::as_bool) == Some(true)
            || payload.get("alreadyStored").and_then(Value::as_bool) == Some(true))
        {
            if let Some(canon_key) = payload.get("canonicalKey").and_then(Value::as_str) {
                let plane = payload
                    .get("storagePlane")
                    .and_then(Value::as_str)
                    .unwrap_or("vault_or_pool");
                let domain = payload
                    .get("domainScope")
                    .or_else(|| args.get("domain"))
                    .and_then(Value::as_str)
                    .unwrap_or("global");
                let fk = format!("cua:form_fact:{domain}:{canon_key}");
                let fv = format!("Resolved form field '{canon_key}' via {plane} (zero-plaintext metadata)");
                let _ = lock_unpoison(&self.cua_session_bridge).record_fact(
                    &self.cua_scope_key(),
                    &fk,
                    &fv,
                    &self.bot_owner_id(),
                    "Google Chrome",
                    post_rev,
                    crate::domain::types::cua_settlement_types::CuaKnowledgeStatus::Active,
                    now_ms(),
                );
                self.persist_cua_session_bridge();
            }
        }

        if let Some(g) = guard {
            let claim_id = g.claim().claim_id.clone();
            let scope_key = g.claim().scope_key.clone();
            let finality_label = self.settle_cua_guard_from_payload(g, &payload, true, &act);
            if let Some(o) = payload.as_object_mut() {
                o.insert(
                    "cuaSettlement".into(),
                    json!({
                        "scopeKey": scope_key,
                        "claimId": claim_id,
                        "finality": finality_label,
                        "uiTreeRevision": post_rev
                    }),
                );
            }
        }

        Ok((payload, mutated))
    }

    /// Dispatches authoritative single-writer lease lifecycle & ambiguous-resolution operations
    /// across both `computer_use` and `browser_use`.
    pub(crate) fn dispatch_cua_lease_action(
        &self,
        act: &str,
        args: &Map<String, Value>,
    ) -> Option<Result<Value, String>> {
        let scope_key = self.cua_scope_key();
        let bot_id = self.bot_owner_id();
        let now = now_ms();
        match act {
            "lease_acquire" | "acquire_lease" => {
                // Human desktop takeover (`holder: "human"` or `viewer_id` present) must revoke active
                // agent authority in CuaSessionBridge + cross-process lease AND fall through to
                // VirtualDisplayState::execute_action so `human_has_control` gating stays unified.
                let is_human_takeover = args.get("holder").and_then(Value::as_str) == Some("human")
                    || args.get("viewer_id").is_some();
                if is_human_takeover {
                    let _ = lock_unpoison(&self.cua_session_bridge)
                        .revoke_session_lease(&scope_key, None, "human_takeover_lease_acquire", now);
                    if let Some(rt) = try_core_runtime() {
                        let _ = rt.release_cross_process_desktop_lease("", None);
                    }
                    let _ = self.notify_cua_human_override("human_lease_acquire");
                    return None;
                }
                let task_id = args.get("task_id").or_else(|| args.get("taskId")).and_then(Value::as_str).unwrap_or("cua-task");
                let ttl_ms = args.get("ttl_ms").or_else(|| args.get("ttlMs")).and_then(Value::as_u64).unwrap_or(DEFAULT_CUA_LEASE_TTL_MS);
                let allow_reacq = args.get("reacquire").and_then(Value::as_bool).unwrap_or(false);
                let res = lock_unpoison(&self.cua_session_bridge)
                    .acquire_session_lease(&scope_key, &bot_id, task_id, ttl_ms, allow_reacq, now);
                if let Ok(ref lease) = res {
                    if let Some(rt) = try_core_runtime() {
                        if let Err(err_msg) = rt.acquire_cross_process_desktop_lease(
                            &lease.owner_agent_id,
                            &lease.scope_key,
                            &lease.lease_token,
                            lease.fencing_epoch,
                            ttl_ms,
                        ) {
                            let _ = lock_unpoison(&self.cua_session_bridge)
                                .revoke_session_lease(&scope_key, Some(&bot_id), "cross_process_contested", now);
                            self.persist_cua_session_bridge();
                            return Some(Ok(json!({ "ok": false, "effect": "ownership_rejected", "message": err_msg })));
                        }
                    }
                }
                self.persist_cua_session_bridge();
                Some(Ok(match res {
                    Ok(lease) => json!({ "ok": true, "lease": lease }),
                    Err(v) => json!({ "ok": false, "effect": "ownership_rejected", "ownership": v, "message": v.human_message() }),
                }))
            }
            "lease_renew" | "renew_lease" => {
                let tok = args.get("lease_token").or_else(|| args.get("leaseToken")).and_then(Value::as_str).unwrap_or("");
                let ep = args.get("fencing_epoch").or_else(|| args.get("fencingEpoch")).and_then(Value::as_u64).unwrap_or(0);
                let ttl_ms = args.get("ttl_ms").or_else(|| args.get("ttlMs")).and_then(Value::as_u64).unwrap_or(DEFAULT_CUA_LEASE_TTL_MS);
                let res = lock_unpoison(&self.cua_session_bridge)
                    .renew_session_lease(&scope_key, &bot_id, tok, ep, ttl_ms, now);
                self.persist_cua_session_bridge();
                Some(Ok(match res {
                    Ok(lease) => json!({ "ok": true, "lease": lease }),
                    Err(v) => json!({ "ok": false, "effect": "ownership_rejected", "ownership": v, "message": v.human_message() }),
                }))
            }
            "lease_handoff" | "handoff_lease" => {
                let tok = args.get("lease_token").or_else(|| args.get("leaseToken")).and_then(Value::as_str).unwrap_or("");
                let ep = args.get("fencing_epoch").or_else(|| args.get("fencingEpoch")).and_then(Value::as_u64).unwrap_or(0);
                let to_agent = args.get("to_agent").or_else(|| args.get("toAgent")).and_then(Value::as_str).unwrap_or("");
                let to_task = args.get("to_task").or_else(|| args.get("toTask")).and_then(Value::as_str).unwrap_or("handoff-task");
                let ttl_ms = args.get("ttl_ms").or_else(|| args.get("ttlMs")).and_then(Value::as_u64).unwrap_or(DEFAULT_CUA_LEASE_TTL_MS);
                let res = lock_unpoison(&self.cua_session_bridge)
                    .handoff_session_lease(&scope_key, &bot_id, tok, ep, to_agent, to_task, ttl_ms, now);
                if let Ok(ref lease) = res {
                    if let Some(rt) = try_core_runtime() {
                        let _ = rt.acquire_cross_process_desktop_lease(&lease.owner_agent_id, &lease.scope_key, &lease.lease_token, lease.fencing_epoch, ttl_ms);
                    }
                }
                self.persist_cua_session_bridge();
                Some(Ok(match res {
                    Ok(lease) => json!({ "ok": true, "lease": lease }),
                    Err(v) => json!({ "ok": false, "effect": "ownership_rejected", "ownership": v, "message": v.human_message() }),
                }))
            }
            "lease_revoke" | "revoke_lease" | "lease_release" => {
                if act == "lease_release"
                    && args.get("actor").and_then(Value::as_str) == Some("human")
                {
                    return None;
                }
                let reason = args.get("reason").and_then(Value::as_str).unwrap_or("explicit_release");
                let revoked = lock_unpoison(&self.cua_session_bridge)
                    .revoke_session_lease(&scope_key, None, reason, now);
                if revoked {
                    if let Some(rt) = try_core_runtime() {
                        let _ = rt.release_cross_process_desktop_lease("", None);
                    }
                }
                self.persist_cua_session_bridge();
                Some(Ok(json!({ "ok": true, "revoked": revoked, "scopeKey": scope_key })))
            }
            "terminate_session" => {
                let reason = args.get("reason").and_then(Value::as_str).unwrap_or("session_terminated");
                let aborted = lock_unpoison(&self.cua_session_bridge)
                    .terminate_session(&scope_key, reason, now);
                if let Some(rt) = try_core_runtime() {
                    let _ = rt.release_cross_process_desktop_lease("", None);
                }
                self.persist_cua_session_bridge();
                Some(Ok(json!({ "ok": true, "terminated": true, "abortedClaims": aborted, "scopeKey": scope_key })))
            }
            "lease_status" => {
                let snap = lock_unpoison(&self.cua_session_bridge).snapshot_scope(&scope_key);
                Some(Ok(json!({ "ok": true, "scopeKey": scope_key, "epoch": snap.epoch, "activeLease": snap.active_lease })))
            }
            "resolve_ambiguous" => {
                let claim_id = args.get("claim_id").or_else(|| args.get("claimId")).and_then(Value::as_str);
                let succeeded = args.get("observed_succeeded").or_else(|| args.get("observedSucceeded")).and_then(Value::as_bool).unwrap_or(false);
                let evidence = args.get("evidence").or_else(|| args.get("summary")).and_then(Value::as_str).unwrap_or("Post-inspection reconciliation");
                let (_, _, _, cur_rev, _) = self.current_cua_surface_coordinates();
                let resolved = lock_unpoison(&self.cua_session_bridge)
                    .resolve_ambiguous_claim(&scope_key, claim_id, succeeded, cur_rev, evidence, now);
                self.persist_cua_session_bridge();
                Some(Ok(json!({ "ok": true, "resolvedCount": resolved, "claimId": claim_id, "observedSucceeded": succeeded, "scopeKey": scope_key })))
            }
            "verify_finality" => {
                let br = lock_unpoison(&self.cua_session_bridge);
                let snap = br.snapshot_scope(&scope_key);
                let chain_valid = br.verify_chain(&scope_key);
                let seal_valid = br.verify_finality_seal(&scope_key);
                Some(Ok(json!({ "ok": seal_valid, "scopeKey": scope_key, "chainValid": chain_valid, "finalitySealVerified": seal_valid, "finalitySealHash": snap.finality_seal_hash })))
            }
            _ => None,
        }
    }
}
