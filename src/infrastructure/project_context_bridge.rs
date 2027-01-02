// [LAYER: INFRASTRUCTURE]
//! Durable per-project Sovereign Session-Context Bridge (`FileProjectContextBridge` /
//! `IProjectContextBridge`) stored invisibly under `<runtime_dir>/project_bridges/<project_id>.jsonb`.
//!
//! Guarantees:
//! - Strictly isolated per `project_id` (zero bleed into Direct Chat or sibling projects).
//! - Deterministic anti-duplicate/triple-work admission (`claim_or_dedup_work`) matching both
//!   canonical work signatures AND overlapping target artifacts.
//! - Compact KV-cache-safe delta formatting (`format_bridge_delta`) and compaction anchors.
//! - Bounded in-memory cache (`MAX_CACHED_BRIDGES = 64`), atomic `0o600` writes, corrupt-file
//!   quarantine (`<= 8` files), and orphan sweeping when projects are evicted.

use crate::domain::interfaces::{IProjectContextBridge, IProjectContextBridgeAdapter, IStorageDrManager};
use crate::domain::types::context_bridge_ledger_types::{verify_settlement_chain_strict, BridgeReconciliationReport, KnowledgeStatus, SettlementReceiptKind, WorkFinality};
use crate::domain::types::context_bridge_types::{artifacts_overlap, normalize_artifact_key, normalize_work_signature, normalize_work_title, BridgeWorkRecord, BridgeWorkStatus, ProjectContextBridgeSnapshot, WorkClaimDisposition, MAX_BRIDGE_DECISIONS, MAX_BRIDGE_WORK_RECORDS};
use crate::infrastructure::project_bridge_reconciler::{append_settlement_receipt, hash_workspace_artifact_on_disk, prune_work_records_safely, reconcile_snapshot_with_workspace, upsert_knowledge_fact_unlocked};
use crate::infrastructure::user_deliverables_dir::prune_excess_quarantine_files;
use crate::infrastructure::workspace_state_dir::{resolve_workspace_runtime_dir, write_atomic_private};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use meow_joy::plumbing::jsonb::{decode_jsonb_or_json, encode_jsonb_document};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const MAX_CACHED_BRIDGES: usize = 64;
const MAX_SUMMARY_CHARS: usize = 260;
const STALE_IN_PROGRESS_CLAIM_MS: u64 = 15 * 60 * 1_000;
static WORK_RECORD_SEQ: AtomicU64 = AtomicU64::new(1);

fn sanitize_project_slug(raw: &str) -> String {
    let clean: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .take(64)
        .collect();
    let trimmed = clean.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "default-project".to_string()
    } else {
        trimmed
    }
}

fn clip(raw: &str, max: usize) -> String {
    raw.trim().chars().take(max).collect()
}

/// Concrete persistent per-project Session-Context Bridge adapter (`IProjectContextBridge`).
pub struct FileProjectContextBridge {
    root: PathBuf,
    dr: Option<Arc<dyn IStorageDrManager>>,
    cache: Mutex<BTreeMap<String, ProjectContextBridgeSnapshot>>,
    write_lock: Mutex<()>,
}

impl FileProjectContextBridge {
    pub fn open_for_workspace(workspace_root: &Path, dr: Option<Arc<dyn IStorageDrManager>>) -> Self {
        let root = resolve_workspace_runtime_dir(workspace_root).join("project_bridges");
        Self {
            root,
            dr,
            cache: Mutex::new(BTreeMap::new()),
            write_lock: Mutex::new(()),
        }
    }

    fn bridge_path(&self, slug: &str) -> PathBuf {
        self.root.join(format!("{slug}.jsonb"))
    }

    fn encode_snap(&self, snap: &ProjectContextBridgeSnapshot) -> Result<Vec<u8>, String> {
        let raw_fallback = self.dr.as_ref().is_some_and(|d| {
            let p = d.containment_posture();
            p.safe_mode_active || p.compression_disabled
        });
        if raw_fallback {
            serde_json::to_vec(snap).map_err(|e| format!("project bridge JSON encode failed: {e}"))
        } else {
            encode_jsonb_document(snap).map(|(b, _)| b)
        }
    }

    fn load_unlocked(&self, slug: &str) -> ProjectContextBridgeSnapshot {
        {
            let cache = lock_unpoison(&self.cache);
            if let Some(existing) = cache.get(slug) {
                return existing.clone();
            }
        }
        let path = self.bridge_path(slug);
        let loaded = match fs::read(&path) {
            Ok(bytes) => match decode_jsonb_or_json::<ProjectContextBridgeSnapshot>(&bytes) {
                Ok(snap) => snap,
                Err(_) => {
                    let q = path.with_extension(format!("jsonb.corrupt-{}", now_ms()));
                    let _ = fs::rename(&path, q);
                    let _ = prune_excess_quarantine_files(&self.root, 8);
                    ProjectContextBridgeSnapshot {
                        project_id: slug.to_string(),
                        ..Default::default()
                    }
                }
            },
            Err(_) => ProjectContextBridgeSnapshot {
                project_id: slug.to_string(),
                ..Default::default()
            },
        };
        let mut cache = lock_unpoison(&self.cache);
        if cache.len() >= MAX_CACHED_BRIDGES && !cache.contains_key(slug) {
            if let Some(oldest_key) = cache
                .iter()
                .min_by_key(|(_, s)| s.updated_at_ms)
                .map(|(k, _)| k.clone())
            {
                cache.remove(&oldest_key);
            }
        }
        cache.insert(slug.to_string(), loaded.clone());
        loaded
    }

    fn persist_unlocked(&self, slug: &str, snap: &ProjectContextBridgeSnapshot) -> Result<(), String> {
        fs::create_dir_all(&self.root)
            .map_err(|e| format!("Failed creating project_bridges dir: {e}"))?;
        let encoded = self.encode_snap(snap)?;
        write_atomic_private(&self.bridge_path(slug), &encoded)?;
        let mut cache = lock_unpoison(&self.cache);
        if cache.len() >= MAX_CACHED_BRIDGES && !cache.contains_key(slug) {
            if let Some(oldest_key) = cache
                .iter()
                .min_by_key(|(_, s)| s.updated_at_ms)
                .map(|(k, _)| k.clone())
            {
                cache.remove(&oldest_key);
            }
        }
        cache.insert(slug.to_string(), snap.clone());
        Ok(())
    }
}

impl IProjectContextBridge for FileProjectContextBridge {
    fn snapshot_for_project(&self, project_id: &str) -> ProjectContextBridgeSnapshot {
        let slug = sanitize_project_slug(project_id);
        let _guard = lock_unpoison(&self.write_lock);
        self.load_unlocked(&slug)
    }

    fn record_deliberation_summary(
        &self,
        project_id: &str,
        brief: &str,
        decisions: Vec<String>,
    ) -> Result<u64, String> {
        let slug = sanitize_project_slug(project_id);
        let _guard = lock_unpoison(&self.write_lock);
        let mut snap = self.load_unlocked(&slug);
        snap.project_id = slug.clone();
        snap.epoch = snap.epoch.saturating_add(1);
        let _delib_provenance = heav3ns_shield::EpistemicState::Provisional;
        let clean_brief = clip(&heav3ns_shield::strip_trojan_unicode(brief), 600);
        if !clean_brief.is_empty() {
            snap.brief = clean_brief.clone();
            let _ = upsert_knowledge_fact_unlocked(&mut snap, "scope:brief", &clean_brief, "team-builder", None, None, KnowledgeStatus::Active);
        }
        for raw in decisions {
            let clean = clip(&heav3ns_shield::strip_trojan_unicode(&raw), 200);
            if clean.is_empty() { continue; }
            // Keyed decision syntax `key: value` automatically supersedes older revisions of the same key!
            if let Some((k_part, v_part)) = clean.split_once(':') {
                let k_trim = k_part.trim();
                let v_trim = v_part.trim();
                if k_trim.len() >= 2 && k_trim.len() <= 40 && !v_trim.is_empty() {
                    let _ = upsert_knowledge_fact_unlocked(&mut snap, &format!("decision:{k_trim}"), v_trim, "team-builder", None, None, KnowledgeStatus::Active);
                }
            }
            if !snap.deliberation_decisions.iter().any(|d| d.eq_ignore_ascii_case(&clean)) {
                snap.deliberation_decisions.push(clean);
            }
        }
        if snap.deliberation_decisions.len() > MAX_BRIDGE_DECISIONS {
            let overflow = snap.deliberation_decisions.len() - MAX_BRIDGE_DECISIONS;
            snap.deliberation_decisions.drain(0..overflow);
        }
        snap.updated_at_ms = now_ms();
        self.persist_unlocked(&slug, &snap)?;
        Ok(snap.epoch)
    }

    fn claim_or_dedup_work(
        &self,
        project_id: &str,
        owner_bot_id: &str,
        title: &str,
        artifacts: Vec<String>,
    ) -> Result<WorkClaimDisposition, String> {
        let slug = sanitize_project_slug(project_id);
        let clean_title = clip(title, 140);
        if clean_title.is_empty() {
            return Err("BRIDGE_WORK_TITLE_EMPTY: work title cannot be empty".to_string());
        }
        let clean_owner = clip(owner_bot_id, 64);
        let clean_artifacts: Vec<String> = artifacts
            .into_iter()
            .map(|a| normalize_artifact_key(&a))
            .filter(|a| !a.is_empty())
            .take(16)
            .collect();
        let sig = normalize_work_signature(&clean_title, &clean_artifacts);
        let norm_title = normalize_work_title(&clean_title);
        let now = now_ms();

        let _guard = lock_unpoison(&self.write_lock);
        let mut snap = self.load_unlocked(&slug);
        snap.project_id = slug.clone();

        let matches_work = |r: &BridgeWorkRecord| -> bool {
            if r.work_signature == sig { return true; }
            if !clean_artifacts.is_empty() && artifacts_overlap(&r.artifacts, &clean_artifacts) { return true; }
            norm_title.len() >= 4 && (clean_artifacts.is_empty() || r.artifacts.is_empty()) && normalize_work_title(&r.title) == norm_title
        };

        // 1. Short-circuit ONLY when prior completed work holds an authoritative finality tier
        // (NEVER block on `UnverifiedProse` or `Stale` deleted deliverables!).
        if let Some(existing) = snap
            .work_records
            .iter()
            .rev()
            .find(|r| r.status == BridgeWorkStatus::Completed && r.finality.blocks_duplicate_work() && matches_work(r))
        {
            let hit = existing.clone();
            snap.dedup_hits_saved = snap.dedup_hits_saved.saturating_add(1);
            append_settlement_receipt(
                &mut snap, SettlementReceiptKind::DedupShortCircuited, &clean_title,
                Some(hit.id.clone()), &clean_owner, hit.fencing_epoch, hit.turn_receipt_id.clone(),
                hit.finality, hit.artifact_hashes.clone(),
                &format!("Short-circuited duplicate '{}' using canonical '{}'", clean_title, hit.id),
            );
            snap.updated_at_ms = now;
            let _ = self.persist_unlocked(&slug, &snap);
            return Ok(WorkClaimDisposition::AlreadyCompleted(hit));
        }

        // 2. Active concurrent claim conflict guard (blocks BOTH sibling bots AND duplicate
        // parallel jobs for the same bot_id; ignores stale >15m orphaned claims).
        if let Some(existing) = snap.work_records.iter().rev().find(|r| {
            r.status == BridgeWorkStatus::InProgress
                && now.saturating_sub(r.updated_at_ms) < STALE_IN_PROGRESS_CLAIM_MS
                && matches_work(r)
        }) {
            let hit = existing.clone();
            snap.dedup_hits_saved = snap.dedup_hits_saved.saturating_add(1);
            append_settlement_receipt(
                &mut snap, SettlementReceiptKind::DedupShortCircuited, &clean_title,
                Some(hit.id.clone()), &clean_owner, hit.fencing_epoch, hit.turn_receipt_id.clone(),
                hit.finality, hit.artifact_hashes.clone(),
                &format!("Short-circuited concurrent duplicate '{}' already owned by '{}'", clean_title, hit.owner_bot_id),
            );
            snap.updated_at_ms = now;
            let _ = self.persist_unlocked(&slug, &snap);
            return Ok(WorkClaimDisposition::AlreadyInProgress(hit));
        }

        // 3. Grant fresh fenced claim with monotonic `fencing_epoch` + hash-chained receipt!
        snap.epoch = snap.epoch.saturating_add(1);
        snap.next_fencing_epoch = snap.next_fencing_epoch.saturating_add(1);
        let fence = snap.next_fencing_epoch;
        let seq = WORK_RECORD_SEQ.fetch_add(1, Ordering::Relaxed);
        let rec = BridgeWorkRecord {
            id: format!("wrk-{now}-{seq}"),
            project_id: slug.clone(),
            work_signature: sig,
            title: clean_title,
            owner_bot_id: clean_owner.clone(),
            status: BridgeWorkStatus::InProgress,
            summary: String::new(),
            artifacts: clean_artifacts,
            artifact_hashes: BTreeMap::new(),
            fencing_epoch: fence,
            finality: WorkFinality::Provisional,
            turn_receipt_id: None,
            epoch: snap.epoch,
            created_at_ms: now,
            updated_at_ms: now,
        };
        snap.work_records.push(rec.clone());
        prune_work_records_safely(&mut snap.work_records, MAX_BRIDGE_WORK_RECORDS);
        append_settlement_receipt(
            &mut snap, SettlementReceiptKind::Claimed, &rec.id, None,
            &clean_owner, fence, None, WorkFinality::Provisional, BTreeMap::new(), &rec.title,
        );
        snap.updated_at_ms = now;
        self.persist_unlocked(&slug, &snap)?;
        Ok(WorkClaimDisposition::Claimed(rec))
    }

    fn complete_work(
        &self,
        project_id: &str,
        record_id: &str,
        owner_bot_id: &str,
        summary: &str,
        artifacts: Vec<String>,
    ) -> Result<BridgeWorkRecord, String> {
        self.complete_work_verified(project_id, record_id, owner_bot_id, None, None, None, summary, artifacts, BTreeMap::new())
    }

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
        verified_artifact_hashes: BTreeMap<String, String>,
    ) -> Result<BridgeWorkRecord, String> {
        let slug = sanitize_project_slug(project_id);
        let now = now_ms();
        let clean_summary = clip(summary, MAX_SUMMARY_CHARS);
        let clean_owner = clip(owner_bot_id, 64);
        let clean_turn = turn_receipt_id.map(|t| clip(t, 80)).filter(|t| !t.is_empty());
        let ws_root = workspace_path.map(str::trim).filter(|s| !s.is_empty()).map(Path::new).filter(|p| p.is_dir());

        let mut merged_artifacts: Vec<String> = declared_artifacts
            .into_iter()
            .map(|a| normalize_artifact_key(&a))
            .filter(|a| !a.is_empty())
            .take(16)
            .collect();
        let mut resolved_hashes: BTreeMap<String, String> = BTreeMap::new();
        for (k, v) in verified_artifact_hashes {
            let nk = normalize_artifact_key(&k);
            let nv = clip(&v, 64);
            if !nk.is_empty() && !nv.is_empty() {
                if !merged_artifacts.contains(&nk) && merged_artifacts.len() < 16 {
                    merged_artifacts.push(nk.clone());
                }
                resolved_hashes.insert(nk, nv);
            }
        }
        if let Some(root) = ws_root {
            for art in &merged_artifacts {
                if !resolved_hashes.contains_key(art) {
                    if let Some(disk_h) = hash_workspace_artifact_on_disk(root, art) {
                        resolved_hashes.insert(art.clone(), disk_h);
                    }
                }
            }
        }

        let _guard = lock_unpoison(&self.write_lock);
        let mut snap = self.load_unlocked(&slug);
        snap.project_id = slug.clone();

        // Fenced settlement guard: reject late/zombie settlers whose claim was superseded or fence mismatched!
        if let Some(existing) = snap.work_records.iter().find(|r| r.id == record_id) {
            if existing.status != BridgeWorkStatus::InProgress {
                return Err(format!("STALE_FENCING_EPOCH: work '{record_id}' is already {:?} and cannot be settled late", existing.status));
            }
            if let Some(exp) = expected_fencing_epoch {
                if existing.fencing_epoch != exp {
                    return Err(format!("STALE_FENCING_EPOCH: work '{record_id}' expected fence {exp} but current fence is {}", existing.fencing_epoch));
                }
            }
        }

        let declared_non_empty = !merged_artifacts.is_empty()
            || snap.work_records.iter().find(|r| r.id == record_id).is_some_and(|r| !r.artifacts.is_empty());
        let verified_file_changes = !resolved_hashes.is_empty();
        let finality = if verified_file_changes {
            WorkFinality::ReceiptVerified
        } else if declared_non_empty && ws_root.is_some() {
            // Prose-over-proof guard: declared artifacts exist neither in CAS diff nor on disk!
            WorkFinality::UnverifiedProse
        } else {
            // Zero-artifact turns without empirical disk hashes stay Provisional (never forged ReceiptVerified).
            WorkFinality::Provisional
        };

        snap.epoch = snap.epoch.saturating_add(1);
        let epoch = snap.epoch;

        let saved = if let Some(rec) = snap.work_records.iter_mut().find(|r| r.id == record_id) {
            rec.status = BridgeWorkStatus::Completed;
            rec.finality = finality;
            rec.turn_receipt_id = clean_turn.clone();
            if !clean_summary.is_empty() { rec.summary = clean_summary.clone(); }
            for a in &merged_artifacts {
                if !rec.artifacts.contains(a) { rec.artifacts.push(a.clone()); }
            }
            for (k, v) in &resolved_hashes {
                rec.artifact_hashes.insert(k.clone(), v.clone());
            }
            rec.epoch = epoch;
            rec.updated_at_ms = now;
            rec.clone()
        } else {
            snap.next_fencing_epoch = snap.next_fencing_epoch.saturating_add(1);
            let fence = snap.next_fencing_epoch;
            let title = if clean_summary.is_empty() { "Completed Deliverable".to_string() } else { clip(&clean_summary, 96) };
            let sig = normalize_work_signature(&title, &merged_artifacts);
            let rec = BridgeWorkRecord {
                id: if record_id.trim().is_empty() { format!("wrk-{now}-{}", WORK_RECORD_SEQ.fetch_add(1, Ordering::Relaxed)) } else { record_id.trim().to_string() },
                project_id: slug.clone(),
                work_signature: sig,
                title,
                owner_bot_id: clean_owner.clone(),
                status: BridgeWorkStatus::Completed,
                summary: clean_summary.clone(),
                artifacts: merged_artifacts,
                artifact_hashes: resolved_hashes.clone(),
                fencing_epoch: fence,
                finality,
                turn_receipt_id: clean_turn.clone(),
                epoch,
                created_at_ms: now,
                updated_at_ms: now,
            };
            snap.work_records.push(rec.clone());
            rec
        };

        for (art, hash) in &resolved_hashes {
            let _ = upsert_knowledge_fact_unlocked(
                &mut snap, &format!("artifact:{art}"),
                &format!("Verified deliverable '{art}' by {} (sha256 {})", saved.owner_bot_id, &hash[..hash.len().min(12)]),
                &saved.owner_bot_id, clean_turn.as_deref(), Some(hash), KnowledgeStatus::Active,
            );
        }
        append_settlement_receipt(
            &mut snap, SettlementReceiptKind::Completed, &saved.id, None,
            &saved.owner_bot_id, saved.fencing_epoch, clean_turn, finality, resolved_hashes,
            if clean_summary.is_empty() { &saved.title } else { &clean_summary },
        );
        prune_work_records_safely(&mut snap.work_records, MAX_BRIDGE_WORK_RECORDS);
        snap.updated_at_ms = now;
        self.persist_unlocked(&slug, &snap)?;
        Ok(saved)
    }

    fn upsert_knowledge_fact(
        &self,
        project_id: &str,
        fact_key: &str,
        value: &str,
        source_bot_id: &str,
        receipt_turn_id: Option<&str>,
        evidence_hash: Option<&str>,
    ) -> Result<u64, String> {
        let slug = sanitize_project_slug(project_id);
        let _guard = lock_unpoison(&self.write_lock);
        let mut snap = self.load_unlocked(&slug);
        snap.project_id = slug.clone();
        let prev_epoch = snap.epoch;
        snap.epoch = prev_epoch.saturating_add(1);
        if let Some(rev) = upsert_knowledge_fact_unlocked(
            &mut snap, fact_key, value, source_bot_id, receipt_turn_id, evidence_hash, KnowledgeStatus::Active,
        ) {
            snap.updated_at_ms = now_ms();
            self.persist_unlocked(&slug, &snap)?;
            return Ok(rev);
        }
        snap.epoch = prev_epoch;
        Ok(0)
    }

    fn record_interactive_receipt(
        &self,
        project_id: &str,
        bot_id: &str,
        turn_receipt_id: &str,
        summary: &str,
        verified_artifact_hashes: BTreeMap<String, String>,
    ) -> Result<u64, String> {
        if verified_artifact_hashes.is_empty() {
            return Ok(0);
        }
        let artifacts: Vec<String> = verified_artifact_hashes.keys().cloned().collect();
        let rec = self.complete_work_verified(
            project_id, "", bot_id, None, Some(turn_receipt_id), None, summary, artifacts, verified_artifact_hashes,
        )?;
        Ok(rec.epoch)
    }

    fn reconcile_with_workspace(
        &self,
        project_id: &str,
        workspace_path: Option<&str>,
    ) -> Result<BridgeReconciliationReport, String> {
        let slug = sanitize_project_slug(project_id);
        let _guard = lock_unpoison(&self.write_lock);
        let mut snap = self.load_unlocked(&slug);
        snap.project_id = slug.clone();
        let report = reconcile_snapshot_with_workspace(&mut snap, workspace_path, false, None);
        self.persist_unlocked(&slug, &snap)?;
        Ok(report)
    }

    fn finalize_sprint(
        &self,
        project_id: &str,
        mission_id: &str,
        workspace_path: Option<&str>,
        summary: &str,
    ) -> Result<BridgeReconciliationReport, String> {
        let slug = sanitize_project_slug(project_id);
        let _guard = lock_unpoison(&self.write_lock);
        let mut snap = self.load_unlocked(&slug);
        snap.project_id = slug.clone();
        let report = reconcile_snapshot_with_workspace(&mut snap, workspace_path, true, Some((mission_id, summary)));
        self.persist_unlocked(&slug, &snap)?;
        Ok(report)
    }

    fn verify_settlement_chain(&self, project_id: &str) -> bool {
        let slug = sanitize_project_slug(project_id);
        {
            let cache = lock_unpoison(&self.cache);
            if let Some(snap) = cache.get(&slug) {
                return verify_settlement_chain_strict(&snap.settlement_receipts, &snap.settlement_chain_head, snap.next_receipt_seq);
            }
        }
        let snap = self.snapshot_for_project(&slug);
        verify_settlement_chain_strict(&snap.settlement_receipts, &snap.settlement_chain_head, snap.next_receipt_seq)
    }

    fn peek_or_record_handoff_dedup(
        &self,
        project_id: &str,
        requester_bot_id: &str,
        title: &str,
        artifacts: &[String],
    ) -> Option<WorkClaimDisposition> {
        let slug = sanitize_project_slug(project_id);
        let clean_title = clip(title, 140);
        if clean_title.is_empty() { return None; }
        let clean_artifacts: Vec<String> = artifacts
            .iter()
            .map(|a| normalize_artifact_key(a))
            .filter(|a| !a.is_empty())
            .take(16)
            .collect();
        let sig = normalize_work_signature(&clean_title, &clean_artifacts);
        let norm_title = normalize_work_title(&clean_title);
        let now = now_ms();

        let _guard = lock_unpoison(&self.write_lock);
        let mut snap = self.load_unlocked(&slug);
        let matches_work = |r: &BridgeWorkRecord| -> bool {
            if r.work_signature == sig { return true; }
            if !clean_artifacts.is_empty() && artifacts_overlap(&r.artifacts, &clean_artifacts) { return true; }
            norm_title.len() >= 4 && (clean_artifacts.is_empty() || r.artifacts.is_empty()) && normalize_work_title(&r.title) == norm_title
        };
        if let Some(existing) = snap.work_records.iter().rev().find(|r| {
            r.status == BridgeWorkStatus::Completed && r.finality.blocks_duplicate_work() && matches_work(r)
        }) {
            let hit = existing.clone();
            snap.dedup_hits_saved = snap.dedup_hits_saved.saturating_add(1);
            append_settlement_receipt(
                &mut snap, SettlementReceiptKind::DedupShortCircuited, &clean_title,
                Some(hit.id.clone()), &clip(requester_bot_id, 64), hit.fencing_epoch,
                hit.turn_receipt_id.clone(), hit.finality, hit.artifact_hashes.clone(),
                &format!("Pre-enqueue handoff dedup blocked duplicate '{}' (canonical '{}')", clean_title, hit.id),
            );
            snap.updated_at_ms = now;
            let _ = self.persist_unlocked(&slug, &snap);
            return Some(WorkClaimDisposition::AlreadyCompleted(hit));
        }
        if let Some(existing) = snap.work_records.iter().rev().find(|r| {
            r.status == BridgeWorkStatus::InProgress
                && now.saturating_sub(r.updated_at_ms) < STALE_IN_PROGRESS_CLAIM_MS
                && matches_work(r)
        }) {
            let hit = existing.clone();
            snap.dedup_hits_saved = snap.dedup_hits_saved.saturating_add(1);
            append_settlement_receipt(
                &mut snap, SettlementReceiptKind::DedupShortCircuited, &clean_title,
                Some(hit.id.clone()), &clip(requester_bot_id, 64), hit.fencing_epoch,
                hit.turn_receipt_id.clone(), hit.finality, hit.artifact_hashes.clone(),
                &format!("Pre-enqueue handoff dedup blocked concurrent '{}' (owned by '{}')", clean_title, hit.owner_bot_id),
            );
            snap.updated_at_ms = now;
            let _ = self.persist_unlocked(&slug, &snap);
            return Some(WorkClaimDisposition::AlreadyInProgress(hit));
        }
        None
    }

    fn release_aborted_claim(&self, project_id: &str, record_id: &str) -> Result<bool, String> {
        let slug = sanitize_project_slug(project_id);
        let _guard = lock_unpoison(&self.write_lock);
        let mut snap = self.load_unlocked(&slug);
        let aborted_meta = if let Some(rec) = snap
            .work_records
            .iter_mut()
            .find(|r| r.id == record_id && r.status == BridgeWorkStatus::InProgress)
        {
            rec.status = BridgeWorkStatus::Superseded;
            rec.updated_at_ms = now_ms();
            Some((rec.owner_bot_id.clone(), rec.fencing_epoch, rec.title.clone()))
        } else {
            None
        };
        if let Some((owner, fence, title)) = aborted_meta {
            append_settlement_receipt(
                &mut snap, SettlementReceiptKind::Aborted, record_id, None,
                &owner, fence, None, WorkFinality::Stale, BTreeMap::new(),
                &format!("Aborted claim '{title}' released for clean retry"),
            );
            snap.epoch = snap.epoch.saturating_add(1);
            snap.updated_at_ms = now_ms();
            self.persist_unlocked(&slug, &snap)?;
            return Ok(true);
        }
        Ok(false)
    }

    fn format_bridge_delta(
        &self,
        project_id: &str,
        consumer_bot_id: &str,
        since_epoch: u64,
        max_chars: usize,
    ) -> Option<(u64, String)> {
        let slug = sanitize_project_slug(project_id);
        // Zero-clone cache fast path: format directly from `&ProjectContextBridgeSnapshot`
        // (and return `None` in 0 heap allocations when `epoch <= since_epoch`).
        {
            let cache = lock_unpoison(&self.cache);
            if let Some(snap) = cache.get(&slug) {
                return format_bridge_delta_from_ref(snap, consumer_bot_id, since_epoch, max_chars);
            }
        }
        let snap = self.snapshot_for_project(&slug);
        format_bridge_delta_from_ref(&snap, consumer_bot_id, since_epoch, max_chars)
    }

    fn format_compaction_anchor(&self, project_id: &str, max_chars: usize) -> Option<String> {
        self.format_bridge_delta(project_id, "", 0, max_chars)
            .map(|(_, text)| text)
    }

    fn sweep_orphaned_bridges(&self, retained_project_ids: &BTreeSet<String>) -> usize {
        let _guard = lock_unpoison(&self.write_lock);
        let _ = prune_excess_quarantine_files(&self.root, 8);
        let retained_slugs: BTreeSet<String> = retained_project_ids
            .iter()
            .map(|id| sanitize_project_slug(id))
            .collect();
        let mut removed = 0usize;
        if let Ok(entries) = fs::read_dir(&self.root) {
            let mut cache = lock_unpoison(&self.cache);
            for entry in entries.take(512).flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let Some(fname) = entry.file_name().to_str().map(str::to_string) else {
                    continue;
                };
                let Some(stem) = fname.strip_suffix(".jsonb") else {
                    continue;
                };
                if !retained_slugs.contains(stem) && fs::remove_file(&path).is_ok() {
                    cache.remove(stem);
                    removed += 1;
                }
            }
        }
        removed
    }
}

impl IProjectContextBridgeAdapter for FileProjectContextBridge {}

fn format_bridge_delta_from_ref(
    snap: &ProjectContextBridgeSnapshot,
    consumer_bot_id: &str,
    since_epoch: u64,
    max_chars: usize,
) -> Option<(u64, String)> {
    if snap.epoch <= since_epoch { return None; }
    let mut lines = vec![format!("[PROJECT CONTEXT BRIDGE: project=\"{}\" epoch={}]", snap.project_id, snap.epoch)];
    if since_epoch == 0 && !snap.brief.trim().is_empty() {
        lines.push(format!("Brief: {}", clip(&snap.brief, 240)));
    }
    if since_epoch == 0 && !snap.deliberation_decisions.is_empty() {
        let decs: Vec<&str> = snap.deliberation_decisions.iter().rev().take(6).map(String::as_str).collect();
        lines.push(format!("Agreed Decisions: {}", decs.join(" | ")));
    }
    let active_facts: Vec<String> = snap.knowledge_entries.iter().rev()
        .filter(|e| e.status == KnowledgeStatus::Active && !e.fact_key.starts_with("artifact:") && e.fact_key != "scope:brief" && (since_epoch == 0 || e.epoch > since_epoch))
        .take(6).map(|e| format!("{}={} (r{})", e.fact_key, clip(&e.value, 96), e.revision)).collect();
    if !active_facts.is_empty() { lines.push(format!("Canonical Knowledge (Active Only): {}", active_facts.join(" | "))); }
    let user_overrides: Vec<String> = snap.knowledge_entries.iter().rev()
        .filter(|e| e.status == KnowledgeStatus::UserOverridden && (since_epoch == 0 || e.epoch > since_epoch))
        .take(6).map(|e| format!("{} ({})", e.fact_key, clip(&e.value, 96))).collect();
    if !user_overrides.is_empty() { lines.push(format!("USER MODIFIED DELIVERABLES (RESPECT/DO NOT OVERWRITE): {}", user_overrides.join("; "))); }
    if let Some(ref seal) = snap.finality_seal_hash {
        let seal_is_new = snap.knowledge_entries.iter().rev().any(|e| e.fact_key == "sprint:latest" && e.status == KnowledgeStatus::Active && e.epoch > since_epoch);
        if since_epoch == 0 || seal_is_new { lines.push(format!("Prior Sprint Finality Seal: {}", &seal[..seal.len().min(16)])); }
    }
    let completed: Vec<String> = snap.work_records.iter().rev()
        .filter(|r| r.status == BridgeWorkStatus::Completed && r.finality.blocks_duplicate_work() && r.epoch > since_epoch)
        .take(8).map(|r| {
            let files = if r.artifacts.is_empty() { String::new() } else { format!(" [files: {}]", r.artifacts.join(", ")) };
            format!("DONE({}) '{}' by {}{}", r.finality.as_str(), r.title, r.owner_bot_id, files)
        }).collect();
    if !completed.is_empty() { lines.push(format!("Already Completed (DO NOT REDO): {}", completed.join("; "))); }
    let provisional_completed: Vec<String> = snap.work_records.iter().rev()
        .filter(|r| r.status == BridgeWorkStatus::Completed && r.finality == WorkFinality::Provisional && r.epoch > since_epoch)
        .take(4).map(|r| {
            let files = if r.artifacts.is_empty() { String::new() } else { format!(" [files: {}]", r.artifacts.join(", ")) };
            format!("PROVISIONAL '{}' by {}{}", r.title, r.owner_bot_id, files)
        }).collect();
    if !provisional_completed.is_empty() { lines.push(format!("Provisional Completed (VERIFY ON DISK): {}", provisional_completed.join("; "))); }
    let now = now_ms();
    let active: Vec<String> = snap.work_records.iter().rev()
        .filter(|r| r.status == BridgeWorkStatus::InProgress && r.owner_bot_id != consumer_bot_id && now.saturating_sub(r.updated_at_ms) < STALE_IN_PROGRESS_CLAIM_MS)
        .take(6).map(|r| {
            let files = if r.artifacts.is_empty() { String::new() } else { format!(" [{}]", r.artifacts.join(", ")) };
            format!("IN_PROGRESS '{}' owned by {}{}", r.title, r.owner_bot_id, files)
        }).collect();
    if !active.is_empty() { lines.push(format!("Active Sibling Claims (DO NOT DUPLICATE): {}", active.join("; "))); }
    if lines.len() <= 1 { return None; }
    let raw_body: String = lines.join("\n").chars().take(max_chars.max(256)).collect();
    let fenced = heav3ns_shield::wrap_with_epistemic_fence(
        &format!("project_bridge:{}", snap.project_id),
        heav3ns_shield::EpistemicProvenanceTier::Inferred,
        &["workspace_disk_truth".to_string()],
        &raw_body,
    );
    Some((snap.epoch, fenced))
}
