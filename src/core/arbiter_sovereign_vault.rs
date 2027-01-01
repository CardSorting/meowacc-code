// [LAYER: CORE]
//! Sovereign Trinity Native Vault (`G103`–`G110`) implementing constitutional Separation of Powers:
//! - **Arbiter (Keeper of Truth · Disaster Recovery · Ledger Guardian · Rewind Chief · Undo Dungeon Master)**:
//!   `dr_status`, `dr_snapshot`, `dr_scrub`, `dr_recover`, `dr_containment`,
//!   `rewind_status`, `rewind_checkpoint`, `rewind_restore`, `rewind_undo`, `rewind_redo`, `rewind_prune`,
//!   `cas_snapshot`, `cas_diff`, `cas_restore`, `cas_prune`,
//!   `ledger_audit`, `firewall_audit`, `firewall_freeze_bot`.
//! - **Project Manager (Creator of Laws through Documentation)**:
//!   `pm_codify_law` (codifies binding project laws/ADRs into Blackboard + Roadmap + `/docs` alignment).
//! - **MAJO CEO (Executor of the World)**:
//!   Full read visibility into Truth & Law; CANNOT self-certify or override Arbiter DR/Rewind/Undo Truth.

use crate::core::tool_registry::ToolRegistry;
use crate::domain::types::autopilot_types::{
    EscalationGateKind, DEFAULT_ARBITER_BOT_ID, DEFAULT_CEO_BOT_ID, DEFAULT_PM_BOT_ID,
};
use crate::domain::types::handoff_ledger_types::HandoffLedgerStatus;
use crate::domain::types::storage_dr_types::DrSnapshotTier;
use crate::plumbing::hash_and_math::lock_unpoison;
use crate::plumbing::titan_firewall::sha256_hex;
use serde_json::{json, Map, Value};
use std::path::Path;

fn require_arbiter_truth_authority(owner: &str, action: &str) -> Result<(), String> {
    if owner == DEFAULT_ARBITER_BOT_ID || owner == "studio-main" {
        Ok(())
    } else {
        Err(format!(
            "ARBITER_TRUTH_ROLE_REQUIRED: Action '{action}' belongs exclusively to Arbiter (Keeper of Truth / DR / Rewind Chief / Undo Dungeon Master) or human operator; denied for '{owner}'."
        ))
    }
}

fn require_pm_law_authority(owner: &str, action: &str) -> Result<(), String> {
    if matches!(owner, DEFAULT_PM_BOT_ID | DEFAULT_CEO_BOT_ID | "studio-main") {
        Ok(())
    } else {
        Err(format!(
            "PM_LAW_ROLE_REQUIRED: Action '{action}' belongs to Project Manager (Creator of Laws through Documentation) or CEO; denied for '{owner}'."
        ))
    }
}

impl ToolRegistry {
    /// Dispatches Sovereign Vault actions routed from `bot_coordinate`.
    /// Returns `Some(Result)` if `action` is handled here, or `None` to fall through.
    pub(crate) fn try_dispatch_sovereign_vault_action(
        &self,
        action: &str,
        args: &Map<String, Value>,
        _cwd: &Path,
    ) -> Option<Result<(Value, bool), String>> {
        let owner = self.bot_owner_id();
        match action {
            "dr_status" => Some(self.vault_dr_status()),
            "dr_snapshot" => Some(self.vault_dr_snapshot(&owner, args)),
            "dr_scrub" => Some(self.vault_dr_scrub(&owner)),
            "dr_recover" => Some(self.vault_dr_recover(&owner, args)),
            "dr_containment" => Some(self.vault_dr_containment(&owner, args)),
            "rewind_status" => Some(self.vault_rewind_status()),
            "rewind_checkpoint" => Some(self.vault_rewind_checkpoint(&owner, args)),
            "rewind_restore" => Some(self.vault_rewind_restore(&owner, args)),
            "rewind_undo" => Some(self.vault_rewind_undo_or_redo(&owner, args, false)),
            "rewind_redo" => Some(self.vault_rewind_undo_or_redo(&owner, args, true)),
            "rewind_prune" => Some(self.vault_rewind_prune(&owner, args)),
            "cas_snapshot" => Some(self.vault_cas_snapshot(&owner, args)),
            "cas_diff" => Some(self.vault_cas_diff(args)),
            "cas_restore" => Some(self.vault_cas_restore(&owner, args)),
            "cas_prune" => Some(self.vault_cas_prune(&owner, args)),
            "ledger_audit" => Some(self.vault_ledger_audit(args)),
            "firewall_audit" => Some(self.vault_firewall_audit()),
            "firewall_freeze_bot" => Some(self.vault_firewall_freeze_bot(&owner, args)),
            "pm_codify_law" => Some(self.vault_pm_codify_law(&owner, args)),
            "compress_context" => Some(self.vault_compress_context(args)),
            "pool_status" => Some(self.vault_pool_status(&owner, args)),
            "pool_query" => Some(self.vault_pool_query(&owner, args)),
            "pool_retrieve" => Some(self.vault_pool_retrieve(&owner, args)),
            "pool_sweep" => Some(self.vault_pool_sweep(&owner, args)),
            _ => None,
        }
    }

    // ── Disaster Recovery (Arbiter) ───────────────────────────────────────────

    fn vault_dr_status(&self) -> Result<(Value, bool), String> {
        let dr = lock_unpoison(&self.storage_dr)
            .clone()
            .ok_or("IStorageDrManager is not attached to this engine")?;
        let posture = dr.containment_posture();
        let snapshots = dr.list_snapshots().unwrap_or_default();
        let highest_seq = lock_unpoison(&self.action_journal)
            .clone()
            .map(|j| j.highest_seq())
            .unwrap_or(0);
        Ok((
            json!({
                "ok": true,
                "containmentPosture": posture,
                "snapshotCount": snapshots.len(),
                "snapshots": snapshots,
                "actionJournalHighestSeq": highest_seq
            }),
            false,
        ))
    }

    fn vault_dr_snapshot(&self, owner: &str, args: &Map<String, Value>) -> Result<(Value, bool), String> {
        require_arbiter_truth_authority(owner, "dr_snapshot")?;
        let dr = lock_unpoison(&self.storage_dr)
            .clone()
            .ok_or("IStorageDrManager is not attached to this engine")?;
        let raw_source = args
            .get("sourcePath")
            .or_else(|| args.get("path"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("dr_snapshot requires 'sourcePath'")?;
        // StorageDrManager roots paths inside the external workspace runtime dir; accept both `.heav3ns/foo` and `foo`.
        let source_path = raw_source
            .trim_start_matches("./")
            .strip_prefix(".heav3ns/")
            .unwrap_or(raw_source);
        let tier = args
            .get("tier")
            .and_then(Value::as_str)
            .and_then(DrSnapshotTier::parse_label)
            .unwrap_or(DrSnapshotTier::Manual);
        let reason = args
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or("Arbiter DR snapshot");
        let rec = dr.create_snapshot(source_path, tier, reason)?;
        Ok((json!({ "ok": true, "snapshot": rec }), false))
    }

    fn vault_dr_scrub(&self, owner: &str) -> Result<(Value, bool), String> {
        require_arbiter_truth_authority(owner, "dr_scrub")?;
        let dr = lock_unpoison(&self.storage_dr)
            .clone()
            .ok_or("IStorageDrManager is not attached to this engine")?;
        let report = dr.scrub_storage()?;
        Ok((json!({ "ok": true, "scrubReport": report }), false))
    }

    fn vault_dr_recover(&self, owner: &str, args: &Map<String, Value>) -> Result<(Value, bool), String> {
        require_arbiter_truth_authority(owner, "dr_recover")?;
        let dr = lock_unpoison(&self.storage_dr)
            .clone()
            .ok_or("IStorageDrManager is not attached to this engine")?;
        let key = args
            .get("snapshotKey")
            .or_else(|| args.get("id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("dr_recover requires 'snapshotKey'")?;
        let rec = dr.recover_from_snapshot(key)?;
        self.titan_firewall.bump_workspace_epoch();
        Ok((json!({ "ok": true, "recovered": rec }), false))
    }

    fn vault_dr_containment(&self, owner: &str, args: &Map<String, Value>) -> Result<(Value, bool), String> {
        require_arbiter_truth_authority(owner, "dr_containment")?;
        let dr = lock_unpoison(&self.storage_dr)
            .clone()
            .ok_or("IStorageDrManager is not attached to this engine")?;
        let cur = dr.containment_posture();
        let safe_mode = args.get("safeMode").and_then(Value::as_bool).unwrap_or(cur.safe_mode_active);
        let disable_comp = args
            .get("disableCompression")
            .and_then(Value::as_bool)
            .unwrap_or(cur.compression_disabled);
        let disable_shard = args
            .get("disableSharding")
            .and_then(Value::as_bool)
            .unwrap_or(cur.sharding_disabled);
        let updated = dr.set_containment_overrides(safe_mode, disable_comp, disable_shard);
        Ok((json!({ "ok": true, "containmentPosture": updated }), false))
    }

    // ── Rewind Chief & Undo Dungeon Master (Journal + CAS) ────────────────────

    fn invalidate_post_rewind_caches(&self) {
        self.titan_firewall.bump_workspace_epoch();
        if let Ok(mut c) = self.cache.lock() {
            c.clear();
        }
        if let Ok(mut rt) = self.read_tracker.lock() {
            rt.reset_stamps();
        }
    }

    fn vault_rewind_status(&self) -> Result<(Value, bool), String> {
        let j_status = lock_unpoison(&self.journal).rewind_status();
        let cas_info = lock_unpoison(&self.workspace_cas).clone().map(|cas_arc| {
            let cas = lock_unpoison(&cas_arc);
            json!({
                "snapshotCount": cas.snapshots().len(),
                "earliestSnapshotId": cas.earliest_snapshot_id(),
                "latestSnapshotId": cas.latest_snapshot_id(),
            })
        });
        Ok((
            json!({
                "ok": true,
                "workspaceEpoch": self.titan_firewall.workspace_epoch(),
                "journal": j_status,
                "cas": cas_info
            }),
            false,
        ))
    }

    fn vault_rewind_checkpoint(&self, owner: &str, args: &Map<String, Value>) -> Result<(Value, bool), String> {
        require_arbiter_truth_authority(owner, "rewind_checkpoint")?;
        let label = args
            .get("label")
            .or_else(|| args.get("title"))
            .and_then(Value::as_str)
            .unwrap_or("arbiter_checkpoint");
        let cp_id = lock_unpoison(&self.journal).create_checkpoint(label);
        Ok((
            json!({
                "ok": true,
                "checkpointId": cp_id,
                "label": label,
                "workspaceEpoch": self.titan_firewall.workspace_epoch()
            }),
            false,
        ))
    }

    fn vault_rewind_restore(&self, owner: &str, args: &Map<String, Value>) -> Result<(Value, bool), String> {
        require_arbiter_truth_authority(owner, "rewind_restore")?;
        let cp_id = args
            .get("checkpointId")
            .or_else(|| args.get("id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("rewind_restore requires 'checkpointId'")?;
        let force = args.get("force").and_then(Value::as_bool).unwrap_or(false);
        let res = lock_unpoison(&self.journal).restore_checkpoint_checked(cp_id, force);
        if res.rolled_back_count > 0 {
            self.invalidate_post_rewind_caches();
        }
        Ok((json!({ "ok": res.errors.is_empty(), "result": res }), false))
    }

    fn vault_rewind_undo_or_redo(
        &self,
        owner: &str,
        args: &Map<String, Value>,
        redo: bool,
    ) -> Result<(Value, bool), String> {
        require_arbiter_truth_authority(owner, if redo { "rewind_redo" } else { "rewind_undo" })?;
        let force = args.get("force").and_then(Value::as_bool).unwrap_or(false);
        let res = if redo {
            lock_unpoison(&self.journal).redo_last()
        } else {
            lock_unpoison(&self.journal).rollback_last_checked(force)
        };
        if res.rolled_back_count > 0 {
            self.invalidate_post_rewind_caches();
        }
        Ok((json!({ "ok": res.errors.is_empty(), "result": res }), false))
    }

    fn vault_rewind_prune(&self, owner: &str, args: &Map<String, Value>) -> Result<(Value, bool), String> {
        require_arbiter_truth_authority(owner, "rewind_prune")?;
        let max_age_ms = args.get("maxAgeMs").and_then(Value::as_u64).unwrap_or(3_600_000);
        let max_cps = args.get("maxCheckpoints").and_then(Value::as_u64).unwrap_or(32) as usize;
        let report = lock_unpoison(&self.journal).prune_stale_checkpoints(max_age_ms, max_cps);
        Ok((json!({ "ok": true, "pruned": report }), false))
    }

    fn vault_cas_snapshot(&self, owner: &str, args: &Map<String, Value>) -> Result<(Value, bool), String> {
        require_arbiter_truth_authority(owner, "cas_snapshot")?;
        let cas_arc = lock_unpoison(&self.workspace_cas)
            .clone()
            .ok_or("IWorkspaceSnapshotCas is not attached to this engine")?;
        let label = args.get("label").and_then(Value::as_str).unwrap_or("arbiter_cas_snapshot");
        let turn = args.get("turn").and_then(Value::as_u64).unwrap_or(0);
        let snap_id = lock_unpoison(&cas_arc).capture_snapshot(label, turn)?;
        Ok((json!({ "ok": true, "snapshotId": snap_id, "label": label }), false))
    }

    fn vault_cas_diff(&self, args: &Map<String, Value>) -> Result<(Value, bool), String> {
        let cas_arc = lock_unpoison(&self.workspace_cas)
            .clone()
            .ok_or("IWorkspaceSnapshotCas is not attached to this engine")?;
        let cas = lock_unpoison(&cas_arc);
        let base_id = args
            .get("baseSnapshotId")
            .and_then(Value::as_str)
            .or_else(|| cas.earliest_snapshot_id())
            .ok_or("cas_diff requires 'baseSnapshotId' (or an existing CAS snapshot)")?;
        let target_id = args.get("targetSnapshotId").and_then(Value::as_str);
        let (receipts, diff) = cas.diff_between(base_id, target_id)?;
        Ok((
            json!({ "ok": true, "baseSnapshotId": base_id, "targetSnapshotId": target_id, "changes": receipts, "diff": diff }),
            false,
        ))
    }

    fn vault_cas_restore(&self, owner: &str, args: &Map<String, Value>) -> Result<(Value, bool), String> {
        require_arbiter_truth_authority(owner, "cas_restore")?;
        let cas_arc = lock_unpoison(&self.workspace_cas)
            .clone()
            .ok_or("IWorkspaceSnapshotCas is not attached to this engine")?;
        let snap_id = args
            .get("snapshotId")
            .or_else(|| args.get("id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("cas_restore requires 'snapshotId'")?;
        let restored = lock_unpoison(&cas_arc).restore_full_snapshot(snap_id)?;
        self.invalidate_post_rewind_caches();
        Ok((json!({ "ok": true, "snapshotId": snap_id, "restoredFiles": restored }), false))
    }

    fn vault_cas_prune(&self, owner: &str, args: &Map<String, Value>) -> Result<(Value, bool), String> {
        require_arbiter_truth_authority(owner, "cas_prune")?;
        let cas_arc = lock_unpoison(&self.workspace_cas)
            .clone()
            .ok_or("IWorkspaceSnapshotCas is not attached to this engine")?;
        let max_age_ms = args.get("maxAgeMs").and_then(Value::as_u64).unwrap_or(3_600_000);
        let keep_min = args.get("keepMinSnapshots").and_then(Value::as_u64).unwrap_or(8) as usize;
        let stats = lock_unpoison(&cas_arc).prune_stale_snapshots(max_age_ms, keep_min)?;
        Ok((json!({ "ok": true, "stats": stats }), false))
    }

    // ── Ledger Guardian & Keeper of Truth ─────────────────────────────────────

    fn vault_ledger_audit(&self, args: &Map<String, Value>) -> Result<(Value, bool), String> {
        let mission_id = args.get("missionId").and_then(Value::as_str);
        let mut discrepancies: Vec<String> = Vec::new();
        let fw = self.titan_firewall.snapshot();
        if !fw.frozen_bots.is_empty() {
            discrepancies.push(format!("FROZEN_BOTS_ACTIVE: {:?}", fw.frozen_bots));
        }
        if !fw.pending_bypasses.is_empty() {
            discrepancies.push(format!(
                "PENDING_FIREWALL_BYPASSES: {}",
                fw.pending_bypasses.len()
            ));
        }
        let bb = lock_unpoison(&self.blackboard).clone().map(|b| b.snapshot());
        if let Some(ref b) = bb {
            if b.code_mutations_since_doc_sync > 0 {
                discrepancies.push(format!(
                    "BLACKBOARD_DOC_DRIFT: {} code mutation(s) unsynced",
                    b.code_mutations_since_doc_sync
                ));
            }
        }
        let mut active_scopes = 0usize;
        let mut scope_violations = 0usize;
        let mut active_phase = None;
        if let Some(ap) = lock_unpoison(&self.autopilot).clone() {
            let snap = ap.snapshot();
            let target_mid = mission_id.map(str::to_string).or(snap.active_mission_id);
            if let Some(m) = target_mid
                .as_deref()
                .and_then(|id| snap.missions.iter().find(|m| m.id == id))
            {
                for entry in &m.handoff_ledger {
                    if entry.status == HandoffLedgerStatus::Active {
                        active_scopes += 1;
                        if !m.active_job_ids.contains(&entry.job_id) {
                            discrepancies.push(format!(
                                "ORPHANED_LEDGER_SCOPE: '{}' job '{}' is Active in ledger but absent from mission active_job_ids",
                                entry.id, entry.job_id
                            ));
                        }
                    }
                    if !entry.scope_violations.is_empty() {
                        scope_violations += entry.scope_violations.len();
                        discrepancies.push(format!(
                            "LEDGER_SCOPE_VIOLATIONS: '{}' ({}) recorded {} violation(s)",
                            entry.id,
                            entry.target_bot_id,
                            entry.scope_violations.len()
                        ));
                    }
                }
                active_phase = m
                    .phase_plan
                    .as_ref()
                    .and_then(|p| p.active_phase())
                    .map(|p| p.id.clone());
            }
        }
        let highest_seq = lock_unpoison(&self.action_journal)
            .clone()
            .map(|j| j.highest_seq())
            .unwrap_or(0);
        let dr_safe_mode = lock_unpoison(&self.storage_dr)
            .clone()
            .map(|d| d.containment_posture().safe_mode_active)
            .unwrap_or(false);
        if dr_safe_mode {
            discrepancies.push("STORAGE_DR_SAFE_MODE_ACTIVE".to_string());
        }
        let pool_integrity = lock_unpoison(&self.context_pool)
            .clone()
            .map(|p| p.verify_all_shards_integrity());
        if let Some(ref pi) = pool_integrity {
            if !pi["healthy"].as_bool().unwrap_or(true) {
                discrepancies.push(format!(
                    "CONTEXT_POOL_SHARD_CORRUPTION: {}",
                    pi["corruptShards"]
                ));
            }
        }
        let looping_integrity = lock_unpoison(&self.looping_engineer)
            .clone()
            .map(|l| l.verify_store_integrity());
        if let Some(ref li) = looping_integrity {
            if !li["healthy"].as_bool().unwrap_or(true) {
                discrepancies.push(format!(
                    "LOOPING_STORE_CORRUPTION: {}",
                    li["corruptFiles"]
                ));
            }
        }
        let exec_integrity = lock_unpoison(&self.autopilot)
            .clone()
            .and_then(|ap| ap.executive_governance())
            .map(|ex| ex.verify_ledger_integrity());
        if let Some(ref ei) = exec_integrity {
            if !ei["healthy"].as_bool().unwrap_or(true) {
                discrepancies.push(format!(
                    "EXEC_DIRECTIVE_LEDGER_CORRUPTION: {}",
                    ei["discrepancies"]
                ));
            }
            if ei["staleMandates"]
                .as_array()
                .is_some_and(|a| !a.is_empty())
            {
                discrepancies.push(format!(
                    "EXEC_STALE_MANDATES_PRESENT: {}",
                    ei["staleMandates"]
                ));
            }
        }
        let epoch = self.titan_firewall.workspace_epoch();
        let digest_input = format!(
            "epoch={epoch}|seq={highest_seq}|scopes={active_scopes}|viol={scope_violations}|disc={}",
            discrepancies.join(";")
        );
        let truth_digest = sha256_hex(digest_input.as_bytes());
        Ok((
            json!({
                "ok": true,
                "healthy": discrepancies.is_empty(),
                "truthDigest": truth_digest,
                "workspaceEpoch": epoch,
                "actionJournalHighestSeq": highest_seq,
                "drSafeModeActive": dr_safe_mode,
                "activePhase": active_phase,
                "activeLedgerScopes": active_scopes,
                "scopeViolations": scope_violations,
                "contextPoolIntegrity": pool_integrity,
                "loopingEngineerIntegrity": looping_integrity,
                "executiveGovernanceIntegrity": exec_integrity,
                "discrepancies": discrepancies
            }),
            false,
        ))
    }

    fn vault_firewall_audit(&self) -> Result<(Value, bool), String> {
        let snap = self.titan_firewall.snapshot();
        Ok((json!({ "ok": true, "firewall": snap }), false))
    }

    fn vault_firewall_freeze_bot(
        &self,
        owner: &str,
        args: &Map<String, Value>,
    ) -> Result<(Value, bool), String> {
        require_arbiter_truth_authority(owner, "firewall_freeze_bot")?;
        let target = args
            .get("targetBotId")
            .or_else(|| args.get("botId"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("firewall_freeze_bot requires 'targetBotId'")?;
        if target == DEFAULT_ARBITER_BOT_ID {
            return Err("ARBITER_SELF_FREEZE_DENIED: Arbiter cannot freeze itself.".to_string());
        }
        let reason = args
            .get("reason")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("firewall_freeze_bot requires non-empty 'reason'")?;
        self.titan_firewall.freeze_bot(target, reason);
        if let Some(bb) = lock_unpoison(&self.blackboard).clone() {
            let _ = bb.post_contract(
                owner,
                "blocker",
                &format!("Arbiter Froze Rogue Bot '{target}'"),
                reason,
                Vec::new(),
            );
        }
        if let Some(ap) = lock_unpoison(&self.autopilot).clone() {
            if let Some(mid) = ap.snapshot().active_mission_id {
                let _ = ap.raise_escalation(
                    &mid,
                    owner,
                    EscalationGateKind::ApprovalGate,
                    &format!("Arbiter (Keeper of Truth) froze '{target}'"),
                    reason,
                    Some(format!(
                        "Review Arbiter ledger_audit and call firewall.unfreezeBot(botId=\"{target}\") only after remediation."
                    )),
                );
            }
        }
        Ok((
            json!({
                "ok": true,
                "frozenBotId": target,
                "reason": reason,
                "firewall": self.titan_firewall.snapshot()
            }),
            false,
        ))
    }

    // ── Project Manager: Creator of Laws through Documentation ────────────────

    fn vault_pm_codify_law(
        &self,
        owner: &str,
        args: &Map<String, Value>,
    ) -> Result<(Value, bool), String> {
        require_pm_law_authority(owner, "pm_codify_law")?;
        let law_id = args
            .get("lawId")
            .or_else(|| args.get("title"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("pm_codify_law requires 'lawId' (or 'title')")?;
        // GEN-3 Separation of Powers: PM operational/docs conventions may NEVER impersonate CEO directives!
        if owner != DEFAULT_CEO_BOT_ID
            && owner != "studio-main"
            && crate::plumbing::executive_governance::is_impersonating_executive_law_id(law_id)
        {
            return Err(format!(
                "EXEC_LAW_IMPERSONATION_DENIED: PM documentation law ID '{law_id}' uses a reserved executive prefix (EO-/COMM-/MANDATE-). Only CEO may issue Executive Orders, Commissions, or Mandates."
            ));
        }
        let law_text = args
            .get("lawText")
            .or_else(|| args.get("summary"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("pm_codify_law requires 'lawText' (or 'summary')")?;
        let parent_order_ref = args
            .get("orderId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let parent_comm_ref = args
            .get("commissionId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let files: Vec<String> = args
            .get("files")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default();
        let law_digest = sha256_hex(format!("{law_id}:{law_text}").as_bytes());
        let authority_tier = if owner == DEFAULT_CEO_BOT_ID || owner == "studio-main" {
            "executive_annotated_doc_convention"
        } else {
            "operational_doc_convention"
        };
        let parent_suffix = match (parent_order_ref, parent_comm_ref) {
            (Some(o), Some(c)) => format!(" | refs={o},{c}"),
            (Some(o), None) => format!(" | ref={o}"),
            (None, Some(c)) => format!(" | ref={c}"),
            (None, None) => String::new(),
        };
        let contract = if let Some(bb) = lock_unpoison(&self.blackboard).clone() {
            Some(bb.post_contract(
                owner,
                "docs",
                &format!("PM LAW [{law_id}]"),
                &format!("{law_text} (tier={authority_tier}{parent_suffix}, digest={})", &law_digest[..12]),
                files.clone(),
            )?)
        } else {
            None
        };
        let brief_digest = lock_unpoison(&self.autopilot)
            .clone()
            .map(|ap| ap.docs_brief("PM Law Codification", &["docs".to_string()], &files).digest);
        Ok((
            json!({
                "ok": true,
                "lawId": law_id,
                "authorityTier": authority_tier,
                "parentOrderId": parent_order_ref,
                "parentCommissionId": parent_comm_ref,
                "lawDigest": law_digest,
                "docsBriefDigest": brief_digest,
                "contract": contract
            }),
            false,
        ))
    }

    /// Native batched & stitched PromptCompressor tool open to ALL bots (`G118`):
    /// Archives verbatim source in spillover LRU and returns compressed U-shaped pyramid.
    fn vault_compress_context(&self, args: &Map<String, Value>) -> Result<(Value, bool), String> {
        let text = args
            .get("text")
            .or_else(|| args.get("prompt"))
            .or_else(|| args.get("detail"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or("compress_context requires non-empty 'text' (or 'prompt')")?;
        let token_budget = args
            .get("tokenBudget")
            .or_else(|| args.get("maxContextTokens"))
            .and_then(Value::as_u64)
            .unwrap_or(4_000)
            .clamp(256, 64_000) as usize;
        let archive = args.get("archiveSpill").and_then(Value::as_bool).unwrap_or(true);
        let spill_id = if archive {
            Some(lock_unpoison(&self.governor).archive_prompt_spill(text))
        } else {
            None
        };
        let res = crate::plumbing::prompt_compressor::compress_and_stitch_prompt(
            text,
            &crate::plumbing::prompt_compressor::PromptCompressionOptions {
                token_budget,
                spill_id,
                ..Default::default()
            },
        );
        Ok((serde_json::to_value(res).unwrap_or(json!({})), false))
    }

    // ── Per-Bot Sharded GLXB v2 Compressed Context Pools (`G119`–`G126`) ──────

    fn resolve_pool_target_bot(&self, owner: &str, args: &Map<String, Value>) -> Result<String, String> {
        let requested = args
            .get("targetBotId")
            .or_else(|| args.get("botId"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        match requested {
            None => Ok(owner.to_string()),
            Some(target) if target == owner => Ok(target.to_string()),
            Some(target)
                if matches!(
                    owner,
                    DEFAULT_ARBITER_BOT_ID | DEFAULT_CEO_BOT_ID | DEFAULT_PM_BOT_ID | "studio-main"
                ) =>
            {
                Ok(target.to_string())
            }
            Some(target) => Err(format!(
                "CONTEXT_POOL_ISOLATION_DENIED: Specialist '{owner}' cannot access another bot's unique context pool ('{target}')."
            )),
        }
    }

    fn vault_pool_status(&self, owner: &str, args: &Map<String, Value>) -> Result<(Value, bool), String> {
        let pool = lock_unpoison(&self.context_pool)
            .clone()
            .ok_or("IBotContextPoolStore is not attached to this engine")?;
        if args.get("allPools").and_then(Value::as_bool).unwrap_or(false) {
            if !matches!(
                owner,
                DEFAULT_ARBITER_BOT_ID | DEFAULT_CEO_BOT_ID | DEFAULT_PM_BOT_ID | "studio-main"
            ) {
                return Err("CONTEXT_POOL_ISOLATION_DENIED: Only Arbiter, CEO, or PM may list all bot context pools.".to_string());
            }
            let all = pool.list_all_pools();
            return Ok((json!({ "ok": true, "poolCount": all.len(), "pools": all }), false));
        }
        let target = self.resolve_pool_target_bot(owner, args)?;
        let manifest = pool.pool_status(&target);
        Ok((json!({ "ok": true, "pool": manifest }), false))
    }

    fn vault_pool_query(&self, owner: &str, args: &Map<String, Value>) -> Result<(Value, bool), String> {
        let pool = lock_unpoison(&self.context_pool)
            .clone()
            .ok_or("IBotContextPoolStore is not attached to this engine")?;
        let target = self.resolve_pool_target_bot(owner, args)?;
        let query = args.get("query").and_then(Value::as_str).unwrap_or("");
        let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(8) as usize;
        let matches = pool.query_batches(&target, query, limit)?;
        Ok((
            json!({
                "ok": true,
                "botId": target,
                "count": matches.len(),
                "batches": matches
            }),
            false,
        ))
    }

    fn vault_pool_retrieve(&self, owner: &str, args: &Map<String, Value>) -> Result<(Value, bool), String> {
        let pool = lock_unpoison(&self.context_pool)
            .clone()
            .ok_or("IBotContextPoolStore is not attached to this engine")?;
        let target = self.resolve_pool_target_bot(owner, args)?;
        let batch_id = args
            .get("batchId")
            .or_else(|| args.get("id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("pool_retrieve requires 'batchId'")?;
        let rec = pool.retrieve_batch(&target, batch_id)?;
        Ok((json!({ "ok": rec.is_some(), "botId": target, "batch": rec }), false))
    }

    fn vault_pool_sweep(&self, owner: &str, args: &Map<String, Value>) -> Result<(Value, bool), String> {
        let pool = lock_unpoison(&self.context_pool)
            .clone()
            .ok_or("IBotContextPoolStore is not attached to this engine")?;
        let max_age = args
            .get("maxAgeMs")
            .and_then(Value::as_u64)
            .unwrap_or(crate::domain::types::context_pool_types::DEFAULT_CONTEXT_BATCH_TTL_MS);
        let max_batches = args
            .get("maxBatches")
            .and_then(Value::as_u64)
            .unwrap_or(crate::domain::types::context_pool_types::DEFAULT_MAX_BATCHES_PER_BOT_POOL as u64)
            as usize;
        let max_bytes = args
            .get("maxBytes")
            .and_then(Value::as_u64)
            .unwrap_or(crate::domain::types::context_pool_types::DEFAULT_MAX_BYTES_PER_BOT_POOL as u64)
            as usize;
        if args.get("allPools").and_then(Value::as_bool).unwrap_or(false) {
            require_arbiter_truth_authority(owner, "pool_sweep(allPools=true)")?;
            let report = pool.sweep_all_pools(max_age, max_batches, max_bytes)?;
            return Ok((report, false));
        }
        let target = self.resolve_pool_target_bot(owner, args)?;
        let report = pool.sweep_pool(&target, max_age, max_batches, max_bytes)?;
        Ok((json!({ "ok": true, "sweep": report }), false))
    }
}
