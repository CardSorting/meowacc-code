// [LAYER: CORE]
//! Unified CUA Action Dispatcher, Epistemic Settlement Classifier Bridge, Display Snapshot
//! Revision Synchronizer, and Fail-Closed `plan_form`/`fill_form` Executor (`< 250` lines).

use crate::core::cua_unified_orchestrator::CuaClaimGuard;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::types::cua_settlement_types::CuaActionFinality;
use crate::domain::types::overlay_types::DesktopBridgeRequest;
use crate::domain::types::runtime::CancellationToken;
use crate::plumbing::cua_form_planner::{
    extract_form_entities, normalize_form_title, plan_form_actions, FormElement, FormEntity,
    FormPlanAction,
};
use crate::plumbing::cua_wire_fastpath::{classify_cua_execution_outcome, CuaOutcomeTier};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use serde_json::{json, Map, Value};
use std::sync::atomic::{AtomicU64, Ordering};

impl ToolRegistry {
    /// Synchronizes current `display_state` active window elements into `CuaSnapshotLedger`
    /// so post-mutation `ui_tree_revision` advances across `computer_use`, `spatial_interact`,
    /// `fill_form`, `verify_state`, and `orchestrate`.
    pub(crate) fn sync_display_snapshot_revision(&self) -> u64 {
        let scope_key = self.cua_scope_key();
        let (win_id, elements) = {
            let disp = lock_unpoison(&self.display_state);
            let active = disp
                .windows
                .iter()
                .find(|w| w.id == disp.active_window_id)
                .or_else(|| disp.windows.first());
            match active {
                Some(w) => (w.id.clone(), w.elements.clone()),
                None => return 0,
            }
        };
        let (stored, _, _, _) = lock_unpoison(&self.cua_snapshot_ledger)
            .record_snapshot(&scope_key, 0, &win_id, elements, false);
        stored.ui_tree_revision
    }

    /// Unified single-source-of-truth guard settlement mapping epistemic verdicts (`verified_transition`,
    /// `verified_no_op`, `precondition_blocked`, `inconclusive`, `SuspectedNoop`, `stateChanged`)
    /// into exact `CuaActionFinality` tiers across `computer_use`, `browser_use`, and `spatial_interact`.
    pub(crate) fn settle_cua_guard_from_payload(
        &self,
        guard: CuaClaimGuard<'_>,
        payload: &Value,
        default_ok: bool,
        default_reason: &str,
    ) -> &'static str {
        match classify_cua_execution_outcome(payload, default_ok, default_reason) {
            (CuaOutcomeTier::PredicateVerified, deltas, reason) => {
                guard.settle(true, deltas, true, reason);
                CuaActionFinality::PredicateVerified.as_str()
            }
            (CuaOutcomeTier::DeltaObserved, deltas, reason) => {
                guard.settle(true, deltas, false, reason);
                CuaActionFinality::DeltaObserved.as_str()
            }
            (CuaOutcomeTier::UnknownAmbiguous, _, reason) => {
                guard.settle_ambiguous(reason);
                CuaActionFinality::UnknownAmbiguous.as_str()
            }
            (CuaOutcomeTier::Aborted, _, reason) => {
                guard.settle(false, 0, false, reason);
                CuaActionFinality::Aborted.as_str()
            }
        }
    }

    /// Promotes the latest settled `DeltaObserved` claim in this scope to `PredicateVerified`.
    pub(crate) fn promote_cua_predicate_verified(
        &self,
        window_title: &str,
        predicate_summary: &str,
    ) -> Option<String> {
        let scope_key = self.cua_scope_key();
        let bot_id = self.bot_owner_id();
        let (_, _, _, ui_rev, _) = self.current_cua_surface_coordinates();
        let promoted = lock_unpoison(&self.cua_session_bridge)
            .promote_latest_to_predicate_verified(
                &scope_key,
                &bot_id,
                window_title,
                ui_rev,
                predicate_summary,
                now_ms(),
            );
        if promoted.is_some() {
            self.persist_cua_session_bridge();
        }
        promoted
    }

    /// Atomically flushes `CuaSessionBridge` (versioned JSONB) during `RuntimeLifecycleGate` drain.
    pub(crate) fn flush_cua_state_for_drain(&self) -> Result<(), String> {
        if let Some(store) = lock_unpoison(&self.cua_session_persistence).clone() {
            let (cv, enc_opt, fallback) = {
                let br = lock_unpoison(&self.cua_session_bridge);
                let v = self
                    .cua_persist_version
                    .fetch_add(1, Ordering::SeqCst)
                    .saturating_add(1);
                match store.encode_scopes_borrowed(br.scopes_ref())? {
                    Some(bytes) => (v, Some(bytes), None),
                    None => (v, None, Some(br.export_scopes())),
                }
            };
            if let Some(bytes) = enc_opt {
                store.save_encoded_scopes_versioned(cv, &bytes)?;
            } else if let Some(cs) = fallback {
                store.save_scopes_versioned(cv, &cs)?;
            }
        }
        Ok(())
    }

    /// Dispatches unified CUA orchestration, reconciliation, finality, and bounded dedup status actions.
    pub(crate) fn dispatch_cua_unified_action(
        &self,
        act: &str,
        args: &Map<String, Value>,
    ) -> Option<Result<Value, String>> {
        if let Some(lease_res) = self.dispatch_cua_lease_action(act, args) {
            return Some(lease_res);
        }
        match act {
            "context_packet" | "session_context" | "orchestrator_context" => {
                Some(Ok(self.build_unified_cua_context_packet()))
            }
            "reconcile_knowledge" | "reconcile_session" => {
                let force_abort = args
                    .get("force_abort")
                    .or_else(|| args.get("forceAbort"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let report = self.reconcile_cua_session(force_abort);
                Some(Ok(serde_json::to_value(report).unwrap_or(Value::Null)))
            }
            "finalize_session" | "settle_finality" => {
                let summary = args
                    .get("summary")
                    .or_else(|| args.get("goal"))
                    .and_then(Value::as_str)
                    .unwrap_or("CUA session finalized");
                let report = self.finalize_cua_session(summary);
                Some(Ok(serde_json::to_value(report).unwrap_or(Value::Null)))
            }
            "dedup_status" | "settlement_status" => {
                let scope_key = self.cua_scope_key();
                let include_all = args
                    .get("include_all")
                    .or_else(|| args.get("includeAll"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let max_items = if include_all { usize::MAX } else { 24 };
                let br = lock_unpoison(&self.cua_session_bridge);
                let snap = br.snapshot_scope(&scope_key);
                let valid = br.verify_chain(&scope_key);
                let seal_verified = br.verify_finality_seal(&scope_key);
                let total_claims = snap.claims.len();
                let total_facts = snap.facts.len();
                let claims_slice = &snap.claims[total_claims.saturating_sub(max_items)..];
                let facts_slice = &snap.facts[total_facts.saturating_sub(max_items)..];
                Some(Ok(json!({
                    "scopeKey": scope_key,
                    "epoch": snap.epoch,
                    "chainValid": valid,
                    "chainHead": snap.chain_head,
                    "finalitySealHash": snap.finality_seal_hash,
                    "finalitySealVerified": seal_verified,
                    "dedupHitsSaved": snap.dedup_hits_saved,
                    "totalClaims": total_claims,
                    "totalFacts": total_facts,
                    "claims": claims_slice,
                    "facts": facts_slice,
                    "receiptsCount": snap.receipts.len()
                })))
            }
            _ => None,
        }
    }

    /// Executes `plan_form` / `fill_form` with partial-failure `UnknownAmbiguous` anti-replay protection
    /// and automatic `CuaSnapshotLedger` revision synchronization on completion.
    pub(crate) async fn dispatch_cua_form_action(
        &self,
        act: &str,
        args: &Map<String, Value>,
        cancel_token: Option<&CancellationToken>,
    ) -> Result<Value, String> {
        let allow_submit = args
            .get("allow_submit")
            .or_else(|| args.get("submit"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mut entities: Vec<FormEntity> = args
            .get("entities")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        if entities.is_empty() {
            if let Some(raw) = args.get("raw_text").or_else(|| args.get("text")).and_then(Value::as_str) {
                entities = extract_form_entities(raw);
            }
        }
        let (form_title, elements) = {
            let disp = lock_unpoison(&self.display_state);
            let active = disp
                .windows
                .iter()
                .find(|w| w.id == disp.active_window_id)
                .or_else(|| disp.windows.first());
            match active {
                Some(w) => {
                    let els: Vec<FormElement> = w
                        .elements
                        .iter()
                        .enumerate()
                        .map(|(idx, e)| FormElement {
                            index: idx,
                            element_token: format!("s{:08x}:{idx}", disp.frame_seq.max(1)),
                            role: e.role.clone(),
                            title: e.label.clone(),
                            value: Some(e.value.clone()),
                        })
                        .collect();
                    (w.title.clone(), els)
                }
                None => (String::new(), Vec::new()),
            }
        };
        let decisions = plan_form_actions(&elements, &entities, allow_submit)
            .map_err(|e| e.to_string())?;
        let mut executed = Vec::new();
        let mut settlement_claim_id = None;
        if act == "fill_form" {
            let guard = match self.claim_cua_mutating_action("fill_form", args) {
                Ok(g) => g,
                Err(dedup) => return Ok(dedup),
            };
            settlement_claim_id = Some(guard.claim().claim_id.clone());
            let live_bridge = self.desktop_bridge().filter(|b| b.is_connected());
            for d in &decisions {
                let step_res: Result<Option<Value>, String> = match d.action {
                    FormPlanAction::Fill => {
                        if let Some(val) = d.entity_index.and_then(|i| entities.get(i)) {
                            if let Some(ref bridge) = live_bridge {
                                static FORM_SEQ: AtomicU64 = AtomicU64::new(1);
                                let req = DesktopBridgeRequest {
                                    request_id: format!("form-fill-{}-{}", now_ms(), FORM_SEQ.fetch_add(1, Ordering::Relaxed)),
                                    action: "fill".to_string(),
                                    params: json!({ "som_id": d.element.index + 1, "text": val.value, "delivery_mode": "background_preferred" }),
                                    timeout_ms: 5_000,
                                    exclude_overlay_self: true,
                                    gui_lock_token: self.active_gui_lock_token().map(|(t, _)| t),
                                    fencing_epoch: self.active_gui_lock_token().map(|(_, e)| e),
                                };
                                let b_clone = std::sync::Arc::clone(bridge);
                                let c_clone = cancel_token.cloned();
                                let resp = tokio::task::spawn_blocking(move || b_clone.execute_native(req, c_clone.as_ref()))
                                    .await
                                    .map_err(|e| format!("fill_form bridge join error: {e}"))??;
                                if !resp.ok { Err(resp.error.unwrap_or_else(|| "fill_form native step failed".into())) } else { Ok(Some(resp.payload)) }
                            } else {
                                lock_unpoison(&self.display_state)
                                    .execute_action(&json!({ "action": "fill", "som_id": d.element.index + 1, "text": val.value }))
                                    .map(Some)
                            }
                        } else {
                            Ok(None)
                        }
                    }
                    FormPlanAction::Check | FormPlanAction::Click => {
                        if let Some(ref bridge) = live_bridge {
                            static FORM_CLICK_SEQ: AtomicU64 = AtomicU64::new(1);
                            let req = DesktopBridgeRequest {
                                request_id: format!("form-click-{}-{}", now_ms(), FORM_CLICK_SEQ.fetch_add(1, Ordering::Relaxed)),
                                action: "click".to_string(),
                                params: json!({ "som_id": d.element.index + 1, "delivery_mode": "background_preferred" }),
                                timeout_ms: 5_000,
                                exclude_overlay_self: true,
                                gui_lock_token: self.active_gui_lock_token().map(|(t, _)| t),
                                fencing_epoch: self.active_gui_lock_token().map(|(_, e)| e),
                            };
                            let b_clone = std::sync::Arc::clone(bridge);
                            let c_clone = cancel_token.cloned();
                            let resp = tokio::task::spawn_blocking(move || b_clone.execute_native(req, c_clone.as_ref()))
                                .await
                                .map_err(|e| format!("fill_form bridge join error: {e}"))??;
                            if !resp.ok { Err(resp.error.unwrap_or_else(|| "fill_form native click failed".into())) } else { Ok(Some(resp.payload)) }
                        } else {
                            lock_unpoison(&self.display_state)
                                .execute_action(&json!({ "action": "click", "som_id": d.element.index + 1 }))
                                .map(Some)
                        }
                    }
                    FormPlanAction::RequireApproval | FormPlanAction::Skip => Ok(None),
                };
                match step_res {
                    Ok(Some(p)) => executed.push(p),
                    Ok(None) => {}
                    Err(err) => {
                        if !executed.is_empty() {
                            guard.settle_ambiguous(&format!("fill_form_partial_after_{}: {err}", executed.len()));
                        }
                        return Err(err);
                    }
                }
            }
            let _ = self.sync_display_snapshot_revision();
            guard.settle(!executed.is_empty(), executed.len(), false, &format!("fill_form:{}", normalize_form_title(&form_title)));
        }
        Ok(json!({
            "action": act,
            "formTitle": normalize_form_title(&form_title),
            "allowSubmit": allow_submit,
            "decisions": decisions,
            "executedCount": executed.len(),
            "settlementClaimId": settlement_claim_id,
            "executed": executed
        }))
    }
}
