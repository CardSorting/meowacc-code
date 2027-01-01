// [LAYER: CORE]
//! Unified Computer-Use Orchestrator Strategy & Session-Context Bridge Integration:
//! - Connects `VirtualDisplayState`, `CuaSnapshotLedger`, `CuaCapabilityGate`, `AutoRollPlan`,
//!   `VisualContextRing`, `BehavioralKnowledgeStore`, `CuaSessionBridge`, and (when ProjectScoped)
//!   `IProjectContextBridge` into one coherent, tenant-isolated context packet (`build_unified_cua_context_packet`).
//! - Enforces deterministic anti-duplicate / anti-triple-work admission (`claim_cua_mutating_action`)
//!   and fenced, hash-chained settlement (`settle_cua_mutating_action`) across mutating CUA and
//!   spatial actions.
//! - Reconciles desktop knowledge facts, handles human-override external drift invalidation, and
//!   seals session finality (`reconcile_cua_session` / `finalize_cua_session`).

use crate::core::tool_registry::ToolRegistry;
use crate::domain::cua_session_bridge::{CuaReconciliationReport, CuaSessionBridge};
use crate::domain::types::cua_settlement_types::{
    CuaActionClaim, CuaActionFinality, CuaClaimDisposition, CuaKnowledgeStatus,
};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use serde_json::{json, Map, Value};

/// Panic-safe & async-cancel-safe RAII guard for an active `CuaActionClaim`.
/// If dropped without calling `.settle(...)` (e.g., due to async future cancellation, early `?`,
/// or panic), `Drop` immediately aborts the claim in `CuaSessionBridge` and persists the abort
/// receipt so sibling bots NEVER suffer a 120-second zombie lockout.
pub(crate) struct CuaClaimGuard<'a> {
    registry: &'a ToolRegistry,
    claim: CuaActionClaim,
    settled: bool,
}

impl<'a> CuaClaimGuard<'a> {
    pub(crate) fn claim(&self) -> &CuaActionClaim {
        &self.claim
    }

    pub(crate) fn settle(
        mut self,
        success: bool,
        delta_count: usize,
        predicate_verified: bool,
        summary: &str,
    ) {
        self.settled = true;
        self.registry.settle_cua_mutating_action(
            &self.claim,
            success,
            delta_count,
            predicate_verified,
            summary,
        );
    }

    /// Marks the action outcome `UnknownAmbiguous` (e.g. post-dispatch timeout / lost ack)
    /// so blind replay is blocked until state is inspected and explicitly reconciled.
    pub(crate) fn settle_ambiguous(mut self, summary: &str) {
        self.settled = true;
        self.registry
            .settle_cua_mutating_action_ambiguous(&self.claim, summary);
    }
}

impl Drop for CuaClaimGuard<'_> {
    fn drop(&mut self) {
        if !self.settled {
            self.settled = true;
            self.registry.settle_cua_mutating_action(
                &self.claim,
                false,
                0,
                false,
                "aborted_on_drop_or_cancel",
            );
        }
    }
}

impl ToolRegistry {
    /// Persists the current multi-scope `CuaSessionBridge` snapshot via `ICuaSessionPersistence`
    /// using a monotonic version captured under the bridge lock so concurrent writers can NEVER
    /// overwrite a newer persisted epoch with a stale snapshot (zero TOCTOU lost-update race).
    pub(crate) fn persist_cua_session_bridge(&self) {
        let Some(store) = lock_unpoison(&self.cua_session_persistence).clone() else {
            return;
        };
        let (ver, scopes) = {
            let br = lock_unpoison(&self.cua_session_bridge);
            let v = self
                .cua_persist_version
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
                .saturating_add(1);
            (v, br.export_scopes())
        };
        let _ = store.save_scopes_versioned(ver, &scopes);
    }

    /// Resolves multi-modality target arguments (`element_id`, `som_id`, `element_token`, or
    /// `(x, y)` hit-test inside active window bounds) to ONE canonical `target_key` (`el:<id>`)
    /// so sibling bots using different addressing modes still deduplicate cleanly.
    fn resolve_canonical_cua_target_key(&self, act: &str, args: &Map<String, Value>) -> String {
        let explicit_id = args
            .get("element_id")
            .or_else(|| args.get("target_id"))
            .or_else(|| args.get("selector"))
            .or_else(|| args.get("ref"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let som_id = args.get("som_id").and_then(Value::as_u64).map(|n| n as u32);
        let xy = args
            .get("x")
            .and_then(Value::as_f64)
            .zip(args.get("y").and_then(Value::as_f64));
        {
            let disp = lock_unpoison(&self.display_state);
            if let Some(win) = disp
                .windows
                .iter()
                .find(|w| w.id == disp.active_window_id)
                .or_else(|| disp.windows.first())
            {
                if let Some(eid) = explicit_id {
                    if let Some(el) = win.elements.iter().find(|e| e.id.eq_ignore_ascii_case(eid)) {
                        return format!("el:{}", el.id.to_ascii_lowercase());
                    }
                    return format!("el:{}", eid.to_ascii_lowercase());
                }
                if let Some(sid) = som_id {
                    if let Some(el) = win.elements.iter().find(|e| e.som_id == sid) {
                        return format!("el:{}", el.id.to_ascii_lowercase());
                    }
                    return format!("som:{sid}");
                }
                if let Some((px, py)) = xy {
                    if let Some(el) = win
                        .elements
                        .iter()
                        .filter(|e| {
                            let (x, y, w, h) = (
                                e.bounds[0] as f64,
                                e.bounds[1] as f64,
                                e.bounds[2] as f64,
                                e.bounds[3] as f64,
                            );
                            w > 0.0 && h > 0.0 && px >= x && px <= x + w && py >= y && py <= y + h
                        })
                        .min_by_key(|e| {
                            (e.bounds[2].max(1) as i64).saturating_mul(e.bounds[3].max(1) as i64)
                        })
                    {
                        return format!("el:{}", el.id.to_ascii_lowercase());
                    }
                    return format!("xy:{:.0},{:.0}", px.round(), py.round());
                }
            }
        }
        explicit_id
            .map(|e| format!("el:{}", e.to_ascii_lowercase()))
            .or_else(|| {
                args.get("element_token")
                    .or_else(|| args.get("elementToken"))
                    .or_else(|| args.get("label"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .or_else(|| som_id.map(|n| format!("som:{n}")))
            .or_else(|| xy.map(|(x, y)| format!("xy:{:.0},{:.0}", x.round(), y.round())))
            .or_else(|| {
                args.get("x")
                    .and_then(Value::as_str)
                    .zip(args.get("y").and_then(Value::as_str))
                    .map(|(sx, sy)| format!("xy:{},{}", sx.trim(), sy.trim()))
            })
            .unwrap_or_else(|| act.to_string())
    }

    fn canonical_cua_payload_string(args: &Map<String, Value>) -> Option<String> {
        crate::plumbing::cua_factory::extract_canonical_cua_payload(args)
    }
    /// Returns this registry's canonical tenant context scope key
    /// (`"direct:<id>"`, `"project:<id>"`, or `"workspace:global"`).
    pub fn cua_scope_key(&self) -> String {
        CuaSessionBridge::canonical_scope_key(&lock_unpoison(&self.context_scope_key))
    }

    /// Sets this registry's tenant context scope key during `AgentEngine::fork_bot_lane`.
    pub fn set_context_scope_key(&self, scope_key: impl Into<String>) {
        *lock_unpoison(&self.context_scope_key) =
            CuaSessionBridge::canonical_scope_key(&scope_key.into());
    }

    /// Extracts the owning `project_id` ONLY when this registry is strictly `ProjectScoped`
    /// (`"project:<id>"`), guaranteeing zero bleed into `DirectPrivate` or sibling projects.
    pub fn cua_scoped_project_id(&self) -> Option<String> {
        let key = self.cua_scope_key();
        key.strip_prefix("project:")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    }

    /// Snapshots active desktop `(app_name, window_id, window_title, ui_tree_revision, element_count)`.
    pub fn current_cua_surface_coordinates(&self) -> (String, String, String, u64, usize) {
        let (app, win_id, win_title, elem_count) = {
            let disp = lock_unpoison(&self.display_state);
            let active = disp
                .windows
                .iter()
                .find(|w| w.id == disp.active_window_id)
                .or_else(|| disp.windows.first());
            match active {
                Some(w) => (w.app.clone(), w.id.clone(), w.title.clone(), w.elements.len()),
                None => (
                    "none".to_string(),
                    disp.active_window_id.clone(),
                    String::new(),
                    0,
                ),
            }
        };
        let ui_rev = lock_unpoison(&self.cua_snapshot_ledger)
            .current_revision_any_pid(&win_id)
            .unwrap_or(0);
        (app, win_id, win_title, ui_rev, elem_count)
    }

    /// Builds a single unified, scope-isolated CUA Context Packet aggregating every connected
    /// computer-use subsystem (Display, Snapshot Ledger, Capability Gate, Auto-Roll Phase,
    /// Visual Context Ring, Behavioral Knowledge, CUA Settlement Bridge, and Project Bridge).
    pub fn build_unified_cua_context_packet(&self) -> Value {
        let scope_key = self.cua_scope_key();
        let bot_id = self.bot_owner_id();
        let (app, win_id, win_title, ui_rev, elem_count) = self.current_cua_surface_coordinates();
        let frame_seq = lock_unpoison(&self.display_state).frame_seq;
        let obs = self.computer_orchestrator.observe();

        let (gate_mode, manifest_active, manifest_approved, owned_pids) = {
            let g = lock_unpoison(&self.cua_capability_gate);
            (
                g.mode.as_str().to_string(),
                g.manifest.is_some(),
                g.manifest_approved,
                g.driver_owned_pids.len(),
            )
        };
        let phase_anchor = lock_unpoison(&self.auto_roll_plan)
            .as_ref()
            .and_then(|p| p.prompt_anchor_summary());
        let visual_frames = lock_unpoison(&self.visual_context_ring).len();
        let (learned_patterns, learned_procedures) = {
            let ks = lock_unpoison(&self.behavioral_store);
            (ks.list_patterns().len(), ks.list_procedures().len())
        };

        let (scope_snap, chain_valid, seal_verified) = {
            let br = lock_unpoison(&self.cua_session_bridge);
            (br.snapshot_scope(&scope_key), br.verify_chain(&scope_key), br.verify_finality_seal(&scope_key))
        };
        let active_claims = scope_snap.claims.iter().filter(|c| c.in_progress).count();
        let settled_claims = scope_snap
            .claims
            .iter()
            .filter(|c| !c.in_progress && c.finality.blocks_duplicate_work())
            .count();
        let finalized_claims = scope_snap
            .claims
            .iter()
            .filter(|c| c.finality == CuaActionFinality::Finalized)
            .count();
        let active_facts: Vec<Value> = scope_snap
            .facts
            .iter()
            .rev()
            .filter(|f| {
                matches!(
                    f.status,
                    CuaKnowledgeStatus::Active | CuaKnowledgeStatus::UserOverridden
                )
            })
            .take(8)
            .map(|f| {
                json!({
                    "factKey": f.fact_key,
                    "revision": f.revision,
                    "status": f.status,
                    "value": f.value,
                    "app": f.app_name,
                    "uiTreeRevision": f.ui_tree_revision
                })
            })
            .collect();
        let superseded_facts = scope_snap
            .facts
            .iter()
            .filter(|f| f.status == CuaKnowledgeStatus::Superseded)
            .count();

        let project_bridge_summary = self.cua_scoped_project_id().and_then(|pid| {
            let pb = lock_unpoison(&self.project_bridge).clone()?;
            let snap = pb.snapshot_for_project(&pid);
            let valid = pb.verify_settlement_chain(&pid);
            Some(json!({
                "projectId": pid,
                "epoch": snap.epoch,
                "chainValid": valid,
                "finalitySealHash": snap.finality_seal_hash,
                "dedupHitsSaved": snap.dedup_hits_saved,
                "knowledgeCount": snap.knowledge_entries.len(),
                "workRecordsCount": snap.work_records.len()
            }))
        });

        json!({
            "scopeKey": scope_key,
            "botOwnerId": bot_id,
            "desktopBridgeConnected": self.desktop_bridge().is_some_and(|b| b.is_connected()),
            "browserBridgeConnected": self.browser_bridge().is_some_and(|b| b.is_connected()),
            "display": {
                "activeWindowId": win_id,
                "activeApp": app,
                "activeWindowTitle": win_title,
                "frameSeq": frame_seq,
                "layoutEpoch": obs.layout_epoch,
                "elementCount": elem_count,
                "modalDetected": obs.modal_detected,
                "activeFocusId": obs.active_focus_id
            },
            "snapshotLedger": {
                "uiTreeRevision": ui_rev
            },
            "capabilityGate": {
                "mode": gate_mode,
                "manifestActive": manifest_active,
                "manifestApproved": manifest_approved,
                "ownedPidCount": owned_pids
            },
            "autoRollPhaseAnchor": phase_anchor,
            "visualContextRingFrames": visual_frames,
            "behavioralKnowledge": {
                "patternsCount": learned_patterns,
                "proceduresCount": learned_procedures
            },
            "sessionBridge": {
                "epoch": scope_snap.epoch,
                "chainValid": chain_valid,
                "chainHead": scope_snap.chain_head,
                "finalitySealHash": scope_snap.finality_seal_hash,
                "finalitySealed": scope_snap.finality_seal_hash.is_some(),
                "finalitySealVerified": seal_verified,
                "activeLease": scope_snap.active_lease,
                "crossProcessLease": crate::domain::interfaces::runtime_port::try_core_runtime().and_then(|rt| rt.inspect_cross_process_desktop_lease()),
                "dedupHitsSaved": scope_snap.dedup_hits_saved,
                "staleWritesRejected": scope_snap.stale_writes_rejected,
                "conflictsReconciled": scope_snap.conflicts_reconciled,
                "activeClaims": active_claims,
                "settledClaims": settled_claims,
                "finalizedClaims": finalized_claims,
                "unresolvedAmbiguousCount": scope_snap.claims.iter().filter(|c| c.finality == CuaActionFinality::UnknownAmbiguous).count(),
                "activeFactsCount": active_facts.len(),
                "supersededFactsCount": superseded_facts,
                "receiptsCount": scope_snap.receipts.len(),
                "recentFacts": active_facts
            },
            "projectBridge": project_bridge_summary,
            "orchestratorStrategy": self.synthesize_cua_orchestrator_strategy(&scope_snap, chain_valid, elem_count, obs.modal_detected)
        })
    }

    /// Deterministic anti-duplicate / anti-triple-work admission gate for mutating CUA & spatial actions.
    /// Returns `Ok(CuaClaimGuard)` (panic/cancel-safe RAII) when granted, or `Err(short_circuit_json)`
    /// when an equivalent action at the same `(app, window, canonical_target, payload, ui_tree_revision)`
    /// is already in-progress or settled.
    pub(crate) fn claim_cua_mutating_action(
        &self,
        act: &str,
        args: &Map<String, Value>,
    ) -> Result<CuaClaimGuard<'_>, Value> {
        let allow_dup = args
            .get("allow_duplicate")
            .or_else(|| args.get("allowDuplicate"))
            .or_else(|| args.get("force_repeat"))
            .or_else(|| args.get("forceRepeat"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let scope_key = self.cua_scope_key();
        let bot_id = self.bot_owner_id();
        self.validate_cua_claim_ownership_gates(&scope_key, &bot_id, args)?;
        let (disp_app, disp_win, _, ui_rev, _) = self.current_cua_surface_coordinates();
        let app_name = args
            .get("app")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&disp_app);
        let window_id = args
            .get("window_id")
            .or_else(|| args.get("windowId"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&disp_win);
        let target_key = self.resolve_canonical_cua_target_key(act, args);
        let surface_rev = lock_unpoison(&self.cua_snapshot_ledger)
            .current_revision_any_pid(window_id)
            .unwrap_or(ui_rev);
        let payload_owned = Self::canonical_cua_payload_string(args);
        let payload_text = payload_owned.as_deref();

        let disposition = {
            let mut bridge = lock_unpoison(&self.cua_session_bridge);
            bridge.claim_or_dedup_action(
                &scope_key,
                &bot_id,
                act,
                app_name,
                window_id,
                &target_key,
                payload_text,
                surface_rev,
                allow_dup,
                now_ms(),
            )
        };
        self.persist_cua_session_bridge();
        match disposition {
            CuaClaimDisposition::Claimed(claim) => {
                Ok(CuaClaimGuard { registry: self, claim, settled: false })
            }
            CuaClaimDisposition::AlreadySettled(hit) => {
                Err(json!({
                    "ok": true,
                    "deduplicated": true,
                    "effect": "short_circuited_duplicate",
                    "scopeKey": scope_key,
                    "canonicalClaimId": hit.claim_id,
                    "ownerBotId": hit.owner_bot_id,
                    "finality": hit.finality.as_str(),
                    "uiTreeRevision": hit.ui_tree_revision,
                    "message": format!(
                        "DEDUP_CUA_BRIDGE_HIT: '{}' on '{}' in '{}' (rev {}) already settled by '{}' ({}). Pass allow_duplicate:true or observe a new UI revision to repeat intentionally.",
                        hit.action_name, hit.target_key, hit.app_name, hit.ui_tree_revision, hit.owner_bot_id, hit.finality.as_str()
                    )
                }))
            }
            CuaClaimDisposition::AlreadyInProgress(hit) => {
                Err(json!({
                    "ok": false,
                    "deduplicated": true,
                    "effect": "short_circuited_in_progress",
                    "scopeKey": scope_key,
                    "canonicalClaimId": hit.claim_id,
                    "ownerBotId": hit.owner_bot_id,
                    "fencingEpoch": hit.fencing_epoch,
                    "message": format!(
                        "DEDUP_CUA_IN_PROGRESS: '{}' on '{}' in '{}' is currently being executed by '{}'. Wait for settlement or observe fresh state.",
                        hit.action_name, hit.target_key, hit.app_name, hit.owner_bot_id
                    )
                }))
            }
            CuaClaimDisposition::AmbiguousNeedsReconciliation(hit) => {
                if let Some(rt) = crate::domain::interfaces::runtime_port::try_core_runtime() {
                    rt.publish_cua_guard_presence(
                        "trapped",
                        "ambiguous_quarantine",
                        &format!("Ambiguous Quarantine: '{}' on '{}'", hit.action_name, hit.target_key),
                        "Observe screen and call resolve_ambiguous before retry",
                        Some(crate::plumbing::cua_focus_trap::FocusTrapState::active_guard(
                            crate::plumbing::cua_focus_trap::FocusTrapKind::AmbiguousQuarantine,
                            format!("Unresolved '{}'", hit.claim_id),
                            None,
                            0,
                            1,
                        )),
                        Some(&format!("{scope_key} · Ambiguous Quarantine")),
                    );
                }
                Err(json!({
                "ok": false,
                "ambiguous": true,
                "effect": "reconciliation_required",
                "code": "CUA_AMBIGUOUS_RECONCILIATION_REQUIRED",
                "scopeKey": scope_key,
                "canonicalClaimId": hit.claim_id,
                "ownerBotId": hit.owner_bot_id,
                "uiTreeRevision": hit.ui_tree_revision,
                "message": format!(
                    "CUA_AMBIGUOUS_RECONCILIATION_REQUIRED: prior '{}' on '{}' ended in UnknownAmbiguous state (timeout/lost ack). Inspect current screen state and call resolve_ambiguous or observe a new UI revision before retrying — blind replay is forbidden.",
                    hit.action_name, hit.target_key
                )
            }))
            }
            CuaClaimDisposition::OwnershipRejected(v) => Err(json!({
                "ok": false,
                "effect": "ownership_rejected",
                "scopeKey": scope_key,
                "ownership": v,
                "message": v.human_message()
            })),
        }
    }

    pub(crate) fn settle_cua_mutating_action_ambiguous(&self, claim: &CuaActionClaim, summary: &str) {
        let (_, _, _, post_rev, _) = self.current_cua_surface_coordinates();
        let settled_now = now_ms();
        let _ = lock_unpoison(&self.cua_session_bridge).settle_action(
            &claim.scope_key,
            &claim.claim_id,
            claim.fencing_epoch,
            CuaActionFinality::UnknownAmbiguous,
            0,
            post_rev,
            summary,
            settled_now,
        );
        self.persist_cua_session_bridge();
    }

    /// Settles a fenced CUA claim, updates `BehavioralKnowledgeStore`, and mirrors verified
    /// desktop facts into `IProjectContextBridge` ONLY when strictly `ProjectScoped`.
    pub(crate) fn settle_cua_mutating_action(
        &self,
        claim: &CuaActionClaim,
        success: bool,
        delta_count: usize,
        predicate_verified: bool,
        summary: &str,
    ) {
        let (_, win_id, _, post_rev, _) = self.current_cua_surface_coordinates();
        let finality = if !success {
            CuaActionFinality::Aborted
        } else if predicate_verified {
            CuaActionFinality::PredicateVerified
        } else {
            CuaActionFinality::DeltaObserved
        };
        let settled_now = now_ms();
        let settled = {
            let mut bridge = lock_unpoison(&self.cua_session_bridge);
            bridge.settle_action(
                &claim.scope_key,
                &claim.claim_id,
                claim.fencing_epoch,
                finality,
                delta_count,
                post_rev,
                summary,
                settled_now,
            )
        };
        self.persist_cua_session_bridge();
        let layout_epoch = lock_unpoison(&self.spatial_engine.mediator).layout_epoch;
        if let Ok(mut kstore) = self.behavioral_store.lock() {
            kstore.record_outcome(&claim.target_key, &claim.app_name, success, layout_epoch);
        }
        if let (Ok(rec), Some(pid)) = (settled, self.cua_scoped_project_id()) {
            if rec.finality.blocks_duplicate_work() {
                if let Some(pb) = lock_unpoison(&self.project_bridge).clone() {
                    let fk = format!("cua:{}:{}:{}", rec.app_name, win_id, rec.target_key);
                    let fv = format!("{} settled ({}, rev {}->{}, deltas={}): {}", rec.action_name, rec.finality.as_str(), rec.ui_tree_revision, post_rev, delta_count, summary);
                    let _ = pb.upsert_knowledge_fact(&pid, &fk, &fv, &rec.owner_bot_id, Some(&rec.claim_id), None);
                }
            }
        }
    }

    /// Reconciles CUA claims, stale facts, and chain integrity for a specific scope key.
    pub fn reconcile_cua_scope(&self, scope_key: &str, force_abort_in_progress: bool) -> CuaReconciliationReport {
        let (app, _, _, ui_rev, _) = self.current_cua_surface_coordinates();
        let report = lock_unpoison(&self.cua_session_bridge).reconcile_or_finalize_scope(scope_key, Some(&app), Some(ui_rev), force_abort_in_progress, None, now_ms());
        self.persist_cua_session_bridge();
        report
    }

    /// Reconciles CUA claims, stale facts, and chain integrity for this registry's tenant scope.
    pub fn reconcile_cua_session(&self, force_abort_in_progress: bool) -> CuaReconciliationReport {
        let scope_key = self.cua_scope_key();
        self.reconcile_cua_scope(&scope_key, force_abort_in_progress)
    }

    /// Finalizes a specific CUA scope key, sealing verified work with a SHA-256 finality seal.
    pub fn finalize_cua_scope(&self, scope_key: &str, summary: &str) -> CuaReconciliationReport {
        let (app, _, _, ui_rev, _) = self.current_cua_surface_coordinates();
        let report = lock_unpoison(&self.cua_session_bridge).reconcile_or_finalize_scope(scope_key, Some(&app), Some(ui_rev), true, Some(summary), now_ms());
        self.persist_cua_session_bridge();
        if let (Some(pid), Some(seal)) = (
            scope_key.strip_prefix("project:").filter(|s| !s.is_empty()),
            report.finality_seal_hash.as_deref(),
        ) {
            if let Some(pb) = lock_unpoison(&self.project_bridge).clone() {
                let _ = pb.upsert_knowledge_fact(
                    pid,
                    "cua:session_finality",
                    &format!(
                        "CUA session finalized ({} claims, {} dedup saved): {}",
                        report.finalized_claims_count, report.dedup_hits_saved, summary
                    ),
                    &self.bot_owner_id(),
                    None,
                    Some(seal),
                );
            }
        }
        report
    }

    /// Finalizes this tenant scope's CUA session, sealing verified work with a SHA-256 finality
    /// seal and mirroring the seal into `IProjectContextBridge` when `ProjectScoped`.
    pub fn finalize_cua_session(&self, summary: &str) -> CuaReconciliationReport {
        let scope_key = self.cua_scope_key();
        self.finalize_cua_scope(&scope_key, summary)
    }

    /// Invalidates in-flight claims and marks active CUA facts `UserOverridden` across ALL active
    /// scopes on the shared physical desktop when a human physically takes over input.
    pub fn notify_cua_human_override(&self, reason: &str) -> usize {
        let aborted = lock_unpoison(&self.cua_session_bridge).on_human_override_drift(
            None,
            reason,
            now_ms(),
        );
        self.persist_cua_session_bridge();
        aborted
    }

    /// Marks settled claims in this scope `ExternalDrift` and active facts `Stale` when Rewind/undo
    /// rolls back a turn so corrected retries are never falsely deduplicated.
    pub fn notify_cua_rewind_drift(&self, reason: &str) -> usize {
        let scope_key = self.cua_scope_key();
        let count = lock_unpoison(&self.cua_session_bridge).on_rewind_drift(
            &scope_key,
            reason,
            now_ms(),
        );
        if count > 0 {
            self.persist_cua_session_bridge();
        }
        count
    }

    /// Sweeps orphaned project/direct CUA scopes across BOTH `CuaSessionBridge` AND `CuaSnapshotLedger`
    /// so evicted sessions leave zero lingering snapshot lanes, captures, or ledgers.
    pub fn sweep_orphaned_cua_scopes(
        &self,
        retained_project_ids: &std::collections::BTreeSet<String>,
        retained_thread_keys: &std::collections::BTreeSet<String>,
    ) -> usize {
        let removed = lock_unpoison(&self.cua_session_bridge)
            .sweep_orphaned_scopes(retained_project_ids, retained_thread_keys);
        let _ = lock_unpoison(&self.cua_snapshot_ledger)
            .purge_orphaned_scopes(retained_project_ids, retained_thread_keys);
        if removed > 0 {
            self.persist_cua_session_bridge();
        }
        removed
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
            let (cv, cs) = {
                let br = lock_unpoison(&self.cua_session_bridge);
                let v = self
                    .cua_persist_version
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
                    .saturating_add(1);
                (v, br.export_scopes())
            };
            store.save_scopes_versioned(cv, &cs)?;
        }
        Ok(())
    }

    /// Dispatches unified CUA orchestration, reconciliation, finality, and dedup status actions.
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
                let br = lock_unpoison(&self.cua_session_bridge);
                let snap = br.snapshot_scope(&scope_key);
                let valid = br.verify_chain(&scope_key);
                let seal_verified = br.verify_finality_seal(&scope_key);
                Some(Ok(json!({
                    "scopeKey": scope_key,
                    "epoch": snap.epoch,
                    "chainValid": valid,
                    "chainHead": snap.chain_head,
                    "finalitySealHash": snap.finality_seal_hash,
                    "finalitySealVerified": seal_verified,
                    "dedupHitsSaved": snap.dedup_hits_saved,
                    "claims": snap.claims,
                    "facts": snap.facts,
                    "receiptsCount": snap.receipts.len()
                })))
            }
            _ => None,
        }
    }
}
