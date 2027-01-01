// [LAYER: DOMAIN]

/// Off-lock group-commit IEEE CRC32 forensic action event journal contract (ADR-0023).
pub trait IActionEventJournal: Send + Sync {
    fn append_event(
        &self,
        event: crate::domain::types::journal_types::ActionEventRecord,
    ) -> Result<crate::domain::types::journal_types::JournalWriteOutcome, String>;
    fn append_event_async(
        &self,
        event: crate::domain::types::journal_types::ActionEventRecord,
    ) -> Result<crate::domain::types::journal_types::JournalWriteOutcome, String>;
    fn flush_sync(&self) -> Result<u64, String>;
    fn highest_seq(&self) -> u64;
    fn mark_stream_finalized(
        &self,
        stream_id: &str,
    ) -> Result<crate::domain::types::journal_types::JournalWriteOutcome, String>;
    fn replay_stream(
        &self,
        stream_id: &str,
    ) -> Vec<crate::domain::types::journal_types::ActionEventRecord>;
    fn recovery_report(&self) -> crate::domain::types::journal_types::JournalRecoveryReport;
    fn audit(&self) -> Result<crate::domain::types::journal_types::JournalAuditReport, String>;
}

/// Tiered SHA-256 Disaster Recovery, forensic quarantine scrubber & containment switches (ADR-0022).
pub trait IStorageDrManager: Send + Sync {
    fn create_snapshot(
        &self,
        source_rel_path: &str,
        tier: crate::domain::types::storage_dr_types::DrSnapshotTier,
        reason: &str,
    ) -> Result<crate::domain::types::storage_dr_types::DrSnapshotRecord, String>;
    fn list_snapshots(
        &self,
    ) -> Result<Vec<crate::domain::types::storage_dr_types::DrSnapshotRecord>, String>;
    fn scrub_storage(
        &self,
    ) -> Result<crate::domain::types::storage_dr_types::StorageScrubReport, String>;
    fn recover_from_snapshot(
        &self,
        snapshot_key: &str,
    ) -> Result<crate::domain::types::storage_dr_types::DrSnapshotRecord, String>;
    fn containment_posture(
        &self,
    ) -> crate::domain::types::storage_dr_types::StorageContainmentPosture;
    fn set_containment_overrides(
        &self,
        safe_mode: bool,
        disable_compression: bool,
        disable_sharding: bool,
    ) -> crate::domain::types::storage_dr_types::StorageContainmentPosture;
}

/// OS Keychain / Credential Vault contract (`PC-04`, ported from `HEAV3NS-OVER`).
pub trait ISecretVault: Send + Sync {
    fn backend_name(&self) -> &'static str;
    fn store_secret(&self, account: &str, secret: &str) -> Result<(), String>;
    fn get_secret(&self, account: &str) -> Result<Option<String>, String>;
    fn delete_secret(&self, account: &str) -> Result<bool, String>;
}

/// Durable 4-heap priority-FIFO job queue contract (`ADR-0021`, ported from `HEAV3NS-OVER`).
pub trait IJobQueue: Send + Sync {
    fn create_queue(
        &self,
        name: &str,
        paused: bool,
    ) -> Result<crate::domain::types::queue_telemetry_types::QueueSummary, String>;
    fn add(
        &self,
        queue_name: &str,
        data: serde_json::Value,
        options: crate::domain::types::queue_types::QueueJobOptions,
    ) -> Result<crate::domain::types::queue_job_types::QueueJobRecord, String>;
    fn add_bulk(
        &self,
        items: Vec<crate::domain::types::queue_ops_types::QueueAddItem>,
    ) -> Result<Vec<crate::domain::types::queue_job_types::QueueJobRecord>, String>;
    fn claim_ready(
        &self,
        queue_name: &str,
        worker_id: &str,
        limit: usize,
        lease_duration_ms: u64,
    ) -> Result<Vec<crate::domain::types::queue_ops_types::QueueClaimedJob>, String>;
    fn claim_fair(
        &self,
        worker_id: &str,
        limit: usize,
        lease_duration_ms: u64,
    ) -> Result<Vec<crate::domain::types::queue_ops_types::QueueClaimedJob>, String>;
    fn renew_lease(&self, id: &str, token: &str, lease_duration_ms: u64) -> Result<bool, String>;
    fn complete_claim(
        &self,
        id: &str,
        token: &str,
        result: Option<serde_json::Value>,
    ) -> Result<bool, String>;
    fn complete_batch(
        &self,
        items: &[(String, String, Option<serde_json::Value>)],
    ) -> Result<usize, String>;
    fn fail_claim(
        &self,
        id: &str,
        token: &str,
        error_name: &str,
        error_message: &str,
        error_code: Option<String>,
    ) -> Result<bool, String>;
    fn fail_batch(
        &self,
        items: &[(String, String, String, String, Option<String>)],
    ) -> Result<usize, String>;
    fn release_claims(
        &self,
        claims: &[(String, String)],
        restore_attempts: bool,
    ) -> Result<usize, String>;
    fn promote_due(&self, queue_name: Option<&str>) -> Result<usize, String>;
    fn recover_expired(&self, queue_name: Option<&str>, limit: usize) -> Result<usize, String>;
    fn pause(&self, queue_name: &str) -> Result<bool, String>;
    fn resume(&self, queue_name: &str) -> Result<bool, String>;
    fn retry(
        &self,
        id: &str,
        delay_ms: u64,
    ) -> Result<(bool, Option<crate::domain::types::queue_job_types::QueueJobRecord>), String>;
    fn retry_failed_batch(
        &self,
        queue_name: Option<&str>,
        limit: usize,
        delay_ms: u64,
    ) -> Result<usize, String>;
    fn cancel(&self, id: &str) -> Result<bool, String>;
    fn delete(&self, id: &str) -> Result<bool, String>;
    fn prune(&self, retention_ms: Option<u64>, batch_size: usize) -> Result<usize, String>;
    fn get_job(&self, id: &str) -> Option<crate::domain::types::queue_job_types::QueueJobRecord>;
    fn list_jobs(
        &self,
        query: &crate::domain::types::queue_ops_types::QueueJobQuery,
    ) -> Result<Vec<crate::domain::types::queue_job_types::QueueJobSummary>, String>;
    fn list_job_records(
        &self,
        query: &crate::domain::types::queue_ops_types::QueueJobQuery,
    ) -> Result<Vec<crate::domain::types::queue_job_types::QueueJobRecord>, String>;
    fn acquire_lock(
        &self,
        resource: &str,
        owner: &str,
        ttl_ms: u64,
    ) -> Result<Option<crate::domain::types::queue_lock_types::QueueResourceLock>, String>;
    fn heartbeat_lock(
        &self,
        resource: &str,
        owner: &str,
        token: &str,
        ttl_ms: u64,
    ) -> Result<bool, String>;
    fn release_lock(&self, resource: &str, owner: &str, token: &str) -> Result<bool, String>;
    fn force_release_lock(&self, resource: &str) -> Result<bool, String>;
    fn list_locks(&self) -> Vec<crate::domain::types::queue_lock_types::QueueResourceLock>;
    fn audit_and_heal(
        &self,
    ) -> Result<crate::domain::types::queue_lock_types::QueueIntegrityReport, String>;
    fn overview(&self) -> crate::domain::types::queue_telemetry_types::QueueOverview;
    fn flush(&self) -> Result<(), String>;
}

/// Contractual sovereignty marker for the concrete `BroccoliJobQueue` adapter.
pub trait IBroccoliJobQueue: IJobQueue {}

/// Domain contract for Per-Bot Bounded, Swept, Compressed `GLXB` v2 JSONB Sharded Context Pools (`G119`–`G126`).
pub trait IBotContextPoolStore: Send + Sync {
    fn ingest_batches(
        &self,
        bot_id: &str,
        batches: Vec<crate::domain::types::context_pool_types::ContextPoolBatchRecord>,
    ) -> Result<crate::domain::types::context_pool_types::BotContextPoolManifest, String>;
    fn query_batches(
        &self,
        bot_id: &str,
        query: &str,
        limit: usize,
    ) -> Result<Vec<crate::domain::types::context_pool_types::ContextPoolBatchRecord>, String>;
    fn retrieve_batch(
        &self,
        bot_id: &str,
        batch_id: &str,
    ) -> Result<Option<crate::domain::types::context_pool_types::ContextPoolBatchRecord>, String>;
    fn pool_status(
        &self,
        bot_id: &str,
    ) -> crate::domain::types::context_pool_types::BotContextPoolManifest;
    fn list_all_pools(
        &self,
    ) -> Vec<crate::domain::types::context_pool_types::BotContextPoolManifest>;
    fn sweep_pool(
        &self,
        bot_id: &str,
        max_age_ms: u64,
        max_batches: usize,
        max_bytes: usize,
    ) -> Result<serde_json::Value, String>;
    fn sweep_all_pools(
        &self,
        max_age_ms: u64,
        max_batches: usize,
        max_bytes: usize,
    ) -> Result<serde_json::Value, String>;
    fn verify_all_shards_integrity(&self) -> serde_json::Value;
    /// Removes orphaned `direct-*` / `project-*` context pool directories not in
    /// `retained_thread_keys` and reclaims idle in-memory per-bot locks.
    fn sweep_orphaned_session_pools(
        &self,
        _retained_thread_keys: &std::collections::BTreeSet<String>,
    ) -> usize {
        0
    }
}

/// Contractual sovereignty marker for the concrete `BotContextPoolStore` adapter (`SPI-107`).
pub trait IBotContextPoolStoreAdapter: IBotContextPoolStore {}

/// Report emitted by `ISovereignBucketSyncer::sync_vault_dir`.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SovereignBucketSyncReport {
    pub files_scanned: usize,
    pub files_uploaded: usize,
    pub files_deduplicated: usize,
    pub files_skipped_unchanged: usize,
    pub files_blocked_by_firewall: usize,
    pub bytes_uploaded: usize,
}

/// Backend & admin-only sync contract pushing firewall-verified sovereign telemetry vault
/// segments into MEOW/ACC's private R2 bucket (`/api/admin/sovereign-telemetry/sync`).
pub trait ISovereignBucketSyncer: Send + Sync {
    fn sync_vault_dir(
        &self,
        vault_dir: &std::path::Path,
        namespace_prefix: &str,
        target_class: &str,
        max_files: usize,
    ) -> Result<SovereignBucketSyncReport, String>;
}
