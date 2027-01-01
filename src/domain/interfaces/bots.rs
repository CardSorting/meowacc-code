// [LAYER: DOMAIN]
//! Contractual sovereignty interfaces for persistent local Bot Roster storage (`IBotRosterStore`)
//! and per-bot shared-computer job dispatch + Kanban projection (`IBotJobDispatcher`).

use crate::domain::types::autopilot_types::AutopilotSnapshot;
use crate::domain::types::blackboard_types::{
    BlackboardContract, BlackboardMutationRecord, BlackboardSnapshot,
};
use crate::plumbing::docs_grounder::GroundedDocsBrief;
use crate::domain::types::bot_kanban_types::{BotKanbanColumn, BotKanbanSnapshot};
use crate::domain::types::bot_types::{BotJobPayload, BotProfile, BotRoutineSpec};
use crate::domain::types::messages::SessionMessage;
use crate::domain::types::queue_job_types::QueueJobRecord;
use crate::domain::types::queue_lock_types::QueueResourceLock;
use crate::domain::types::context_bridge_types::{
    BridgeWorkRecord, ProjectContextBridgeSnapshot, WorkClaimDisposition,
};
use crate::domain::types::studio_project_types::{DirectChatSessionRecord, StudioProjectRecord};

/// Durable JSONB-backed store for named local bots, their recurring routines, and persistent
/// conversation threads under `<workspace>/.heav3ns/bots/` (`G8`, `G10`).
pub trait IBotRosterStore: Send + Sync {
    fn list_bots(&self) -> Vec<BotProfile>;
    fn get_bot(&self, bot_id: &str) -> Option<BotProfile>;
    fn upsert_bot(&self, bot: BotProfile) -> Result<BotProfile, String>;
    fn delete_bot(&self, bot_id: &str) -> Result<bool, String>;
    fn upsert_routine(&self, routine: BotRoutineSpec) -> Result<BotRoutineSpec, String>;
    fn record_routine_outcome(
        &self,
        bot_id: &str,
        routine_id: &str,
        succeeded: bool,
        next_run_at_ms: Option<u64>,
        error: Option<String>,
    ) -> Result<Option<BotRoutineSpec>, String>;
    fn load_thread(&self, bot_id: &str) -> Vec<SessionMessage>;
    fn append_thread_message(&self, bot_id: &str, message: SessionMessage) -> Result<(), String>;
    fn replace_thread(&self, bot_id: &str, messages: &[SessionMessage]) -> Result<(), String>;
    fn delete_thread(&self, _bot_id: &str) -> Result<bool, String> {
        Ok(false)
    }
    /// Sweeps orphaned `direct-*.jsonb` / `project-*.jsonb` thread files not present in
    /// `retained_thread_keys` and bounds quarantine files (`*.corrupt.*`).
    fn sweep_orphaned_session_threads(
        &self,
        _retained_thread_keys: &std::collections::BTreeSet<String>,
    ) -> (usize, usize) {
        (0, 0)
    }
}

/// Contractual sovereignty marker for the concrete `BotRosterStore` adapter.
pub trait IBotRosterStoreAdapter: IBotRosterStore {}

/// Orchestrator coordinating shared-computer multi-bot job scheduling, fenced `computer:gui`
/// arbitration, and bidirectional Kanban projection (`G4`, `G5`, `G7`, `G9`).
pub trait IBotJobDispatcher: Send + Sync {
    fn enqueue_bot_job(
        &self,
        payload: BotJobPayload,
        priority: i32,
        delay_ms: u64,
        max_attempts: u32,
        idempotency_key: Option<String>,
    ) -> Result<QueueJobRecord, String>;
    fn kanban_snapshot(
        &self,
        bot_filter: Option<&str>,
        offset: usize,
        limit: usize,
        human_override_active: bool,
    ) -> BotKanbanSnapshot;
    fn move_kanban_card(&self, job_id: &str, target: BotKanbanColumn) -> Result<bool, String>;
    fn acquire_gui_lease(&self, owner: &str, ttl_ms: u64) -> Result<Option<QueueResourceLock>, String>;
    fn verify_gui_lock_token(&self, token: &str) -> bool;
    fn verify_gui_lock_token_and_epoch(&self, token: &str, fencing_epoch: Option<u64>) -> bool {
        let _ = fencing_epoch;
        self.verify_gui_lock_token(token)
    }
    fn active_gui_lock_owner(&self) -> Option<(String, u64)> {
        None
    }
    fn human_take_over_gui(&self, reason: &str) -> Result<bool, String>;
    fn resume_gui_lane(&self) -> Result<bool, String>;
}

/// Shared persistent multi-bot project blackboard & doc-drift ledger (`G15`, `G16`, `G17`).
pub trait IWorkspaceBlackboard: Send + Sync {
    fn snapshot(&self) -> BlackboardSnapshot;
    fn current_epoch(&self) -> u64;
    fn post_contract(
        &self,
        bot_id: &str,
        category: &str,
        title: &str,
        summary: &str,
        files: Vec<String>,
    ) -> Result<BlackboardContract, String>;
    /// Marks a Blackboard contract (especially a `blocker`) as resolved so it no longer pollutes
    /// active peer deltas or compaction anchors while preserving audit history (`G147`).
    fn resolve_contract(
        &self,
        _id_or_title: &str,
        _bot_id: &str,
        _resolution: &str,
    ) -> Result<BlackboardContract, String> {
        Err("resolve_contract not implemented".to_string())
    }
    fn record_mutation(
        &self,
        bot_id: &str,
        rel_path: &str,
        tool_name: &str,
        summary: &str,
    ) -> Result<BlackboardMutationRecord, String>;
    /// Records multiple workspace mutations in a single atomic epoch bump + single `fsync` (`G157`).
    fn record_mutations_batch(
        &self,
        bot_id: &str,
        mutations: &[(String, String, String)],
    ) -> Result<usize, String> {
        let mut count = 0usize;
        for (rel_path, tool_name, summary) in mutations {
            self.record_mutation(bot_id, rel_path, tool_name, summary)?;
            count += 1;
        }
        Ok(count)
    }
    /// Total duplicate/batched mutations coalesced to avoid Blackboard write storms (`G157`).
    fn coalesced_mutations_count(&self) -> u64 {
        0
    }
    /// Verifies on-disk `blackboard.jsonb` decodability and integrity (`G171`).
    fn verify_integrity(&self) -> serde_json::Value {
        serde_json::json!({ "healthy": true })
    }
    fn mark_docs_synced(&self, bot_id: &str, summary: &str) -> Result<BlackboardSnapshot, String>;
    /// Formats an append-only compact delta of sibling bots' mutations & contracts since `since_epoch`
    /// (preserving KV-cache prefix stability on every turn) (`G15`).
    fn format_delta_for_bot(&self, bot_id: &str, since_epoch: u64) -> Option<(u64, String)>;
    /// Formats a compact pinned contract & doc-drift anchor surviving session compaction (`G17`).
    fn format_compaction_anchor(&self, max_chars: usize) -> Option<String>;
}

/// Contractual sovereignty marker for the concrete `FileWorkspaceBlackboard` adapter.
pub trait IWorkspaceBlackboardAdapter: IWorkspaceBlackboard {}

/// Persistent storage contract for Self-Driving Auto-Pilot missions & escalations (`G24`, `G62`).
pub trait IAutopilotStore: Send + Sync {
    fn load_snapshot(&self) -> AutopilotSnapshot;
    fn save_snapshot(&self, snapshot: &AutopilotSnapshot) -> Result<(), String>;
    fn save_roadmap_markdown(&self, _markdown: &str) -> Result<(), String> {
        Ok(())
    }
}

/// Contractual sovereignty marker for the concrete `FileAutopilotStore` adapter.
pub trait IFileAutopilotStore: IAutopilotStore {}

/// Deterministic workspace documentation grounder contract (`G22`).
pub trait IDocsGrounder: Send + Sync {
    fn build_brief(&self, role: &str, skills: &[String], owned_files: &[String]) -> GroundedDocsBrief;
}

/// Contractual sovereignty marker for the concrete `WorkspaceDocsGrounder` adapter.
pub trait IWorkspaceDocsGrounder: IDocsGrounder {}

/// Durable persistence contract for per-tenant cryptographic bot stream checkpoints (`G182`).
pub trait ITenantStreamStore: Send + Sync {
    /// Loads persisted stream ledgers; returns `(snapshot, quarantined_corrupt_file)`.
    fn load_snapshot(&self) -> (crate::plumbing::tenant_stream_seal::PersistedTenantStreamSnapshot, bool);
    fn save_snapshot(
        &self,
        snapshot: &crate::plumbing::tenant_stream_seal::PersistedTenantStreamSnapshot,
    ) -> Result<(), String>;
}

/// Contractual sovereignty marker for the concrete `FileTenantStreamStore` adapter.
pub trait IFileTenantStreamStore: ITenantStreamStore {}

/// Durable persistence & touchless two-plane containment contract for Studio Projects & Direct Chats.
pub trait IStudioProjectStore: Send + Sync {
    fn deliverables_root_info(&self) -> (String, String);
    fn direct_chat_workspace_dir(&self) -> String;
    fn visible_file_count(&self, workspace_path: &str) -> usize;
    fn visible_deliverables_summary(
        &self,
        workspace_path: &str,
        limit: usize,
    ) -> (usize, Vec<serde_json::Value>);
    fn ensure_project_workspace_healthy(&self, project_id: &str) -> Option<StudioProjectRecord>;
    fn list_projects(&self) -> Vec<StudioProjectRecord>;
    fn get_project(&self, project_id: &str) -> Option<StudioProjectRecord>;
    fn find_project_by_mission_id(&self, mission_id: &str) -> Option<StudioProjectRecord>;
    fn create_project(
        &self,
        title: &str,
        auto_promoted: bool,
        attached_workspace: Option<String>,
    ) -> Result<StudioProjectRecord, String>;
    fn update_project(&self, record: StudioProjectRecord) -> Result<StudioProjectRecord, String>;
    fn rename_project_folder_if_managed(
        &self,
        project_id: &str,
        new_title: &str,
    ) -> Result<StudioProjectRecord, String>;
    fn set_workspace(&self, project_id: &str, workspace_path: &str)
        -> Result<StudioProjectRecord, String>;
    fn archive_project(&self, project_id: &str) -> Result<bool, String>;
    fn list_direct_sessions(&self) -> Vec<DirectChatSessionRecord>;
    fn get_direct_session(&self, session_id: &str) -> Option<DirectChatSessionRecord>;
    fn create_direct_session(&self, title: &str) -> Result<DirectChatSessionRecord, String>;
    fn update_direct_session(
        &self,
        record: DirectChatSessionRecord,
    ) -> Result<DirectChatSessionRecord, String>;
    fn rename_direct_session(
        &self,
        session_id: &str,
        new_title: &str,
    ) -> Result<DirectChatSessionRecord, String>;
    fn archive_direct_session(&self, session_id: &str) -> Result<bool, String>;
    /// Returns all known project + direct-chat thread keys currently tracked in the store.
    fn all_retained_thread_keys(&self) -> std::collections::BTreeSet<String> {
        std::collections::BTreeSet::new()
    }
    /// Runs bounded storage hygiene sweep: prunes excess `.corrupt-*` files, removes orphaned
    /// manifest dirs, removes stale `.majo-rw-probe-*` temp files, and prunes empty orphaned
    /// project placeholders (never deleting any folder containing real user files!).
    fn sweep_storage_hygiene(&self) -> serde_json::Value {
        serde_json::json!({})
    }
}

/// Contractual sovereignty marker for the concrete `StudioProjectStore` adapter.
pub trait IStudioProjectStoreAdapter: IStudioProjectStore {}

/// Per-project Sovereign Session-Context Bridge & Anti-Duplicate Work Ledger port contract.
pub trait IProjectContextBridge: Send + Sync {
    fn snapshot_for_project(&self, project_id: &str) -> ProjectContextBridgeSnapshot;
    fn record_deliberation_summary(
        &self,
        project_id: &str,
        brief: &str,
        decisions: Vec<String>,
    ) -> Result<u64, String>;
    fn claim_or_dedup_work(
        &self,
        project_id: &str,
        owner_bot_id: &str,
        title: &str,
        artifacts: Vec<String>,
    ) -> Result<WorkClaimDisposition, String>;
    fn complete_work(
        &self,
        project_id: &str,
        record_id: &str,
        owner_bot_id: &str,
        summary: &str,
        artifacts: Vec<String>,
    ) -> Result<BridgeWorkRecord, String>;
    /// Fenced, receipt-backed work settlement preventing zombie/late-settling splits and prose-over-proof lies.
    #[allow(clippy::too_many_arguments)]
    fn complete_work_verified(
        &self,
        project_id: &str,
        record_id: &str,
        owner_bot_id: &str,
        expected_fencing_epoch: Option<u64>,
        turn_receipt_id: Option<&str>,
        workspace_path: Option<&str>,
        summary: &str,
        declared_artifacts: Vec<String>,
        verified_artifact_hashes: std::collections::BTreeMap<String, String>,
    ) -> Result<BridgeWorkRecord, String> {
        let _ = (expected_fencing_epoch, turn_receipt_id, workspace_path, verified_artifact_hashes);
        self.complete_work(project_id, record_id, owner_bot_id, summary, declared_artifacts)
    }
    /// Upserts a canonical keyed fact into the project's knowledge ledger, automatically
    /// superseding any prior `Active` revision for the same `fact_key`.
    fn upsert_knowledge_fact(
        &self,
        project_id: &str,
        fact_key: &str,
        value: &str,
        source_bot_id: &str,
        receipt_turn_id: Option<&str>,
        evidence_hash: Option<&str>,
    ) -> Result<u64, String> {
        let _ = (project_id, fact_key, value, source_bot_id, receipt_turn_id, evidence_hash);
        Ok(0)
    }
    /// Records runtime-verified file changes from an interactive project-lead turn so the
    /// project bridge's artifact hashes and knowledge ledger stay 100% coherent with disk.
    fn record_interactive_receipt(
        &self,
        project_id: &str,
        bot_id: &str,
        turn_receipt_id: &str,
        summary: &str,
        verified_artifact_hashes: std::collections::BTreeMap<String, String>,
    ) -> Result<u64, String> {
        let _ = (project_id, bot_id, turn_receipt_id, summary, verified_artifact_hashes);
        Ok(0)
    }
    /// Reconciles the project's knowledge ledger and work records against live on-disk SHA-256
    /// state, detecting deleted/stale deliverables, external user edits, and orphaned claims.
    fn reconcile_with_workspace(
        &self,
        project_id: &str,
        workspace_path: Option<&str>,
    ) -> Result<crate::domain::types::context_bridge_ledger_types::BridgeReconciliationReport, String> {
        let _ = workspace_path;
        Ok(crate::domain::types::context_bridge_ledger_types::BridgeReconciliationReport {
            project_id: project_id.to_string(),
            chain_valid: true,
            ..Default::default()
        })
    }
    /// Seals Sprint finality at mission closeout: aborts any lingering claims, verifies live
    /// on-disk artifact hashes, promotes verified work to `Finalized`, and seals `finality_seal_hash`.
    fn finalize_sprint(
        &self,
        project_id: &str,
        mission_id: &str,
        workspace_path: Option<&str>,
        summary: &str,
    ) -> Result<crate::domain::types::context_bridge_ledger_types::BridgeReconciliationReport, String> {
        let _ = (mission_id, summary);
        self.reconcile_with_workspace(project_id, workspace_path)
    }
    /// Verifies cryptographic continuity of the project's hash-chained settlement receipt log.
    fn verify_settlement_chain(&self, project_id: &str) -> bool {
        let _ = project_id;
        true
    }
    /// Pre-enqueue anti-duplicate gate for `bot_coordinate(handoff_job | pm_handoff)`: returns
    /// `Some(AlreadyCompleted | AlreadyInProgress)` without creating a claim when an authoritative
    /// deliverable or active sibling work record already covers the requested task/artifacts.
    fn peek_or_record_handoff_dedup(
        &self,
        project_id: &str,
        requester_bot_id: &str,
        title: &str,
        artifacts: &[String],
    ) -> Option<WorkClaimDisposition> {
        let _ = (project_id, requester_bot_id, title, artifacts);
        None
    }
    fn release_aborted_claim(&self, project_id: &str, record_id: &str) -> Result<bool, String>;
    fn format_bridge_delta(
        &self,
        project_id: &str,
        consumer_bot_id: &str,
        since_epoch: u64,
        max_chars: usize,
    ) -> Option<(u64, String)>;
    fn format_compaction_anchor(&self, project_id: &str, max_chars: usize) -> Option<String>;
    fn sweep_orphaned_bridges(&self, retained_project_ids: &std::collections::BTreeSet<String>) -> usize;
}

/// Contractual sovereignty marker for the concrete `FileProjectContextBridge` adapter.
pub trait IProjectContextBridgeAdapter: IProjectContextBridge {}
