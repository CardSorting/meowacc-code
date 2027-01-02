// [LAYER: INFRASTRUCTURE]
//! Persistent JSONB-backed Shared Project Blackboard (`FileWorkspaceBlackboard`) stored in
//! the external workspace runtime directory (`bots/blackboard.jsonb`) with atomic `0o600` temp-rename writes and
//! `IStorageDrManager` containment compliance (`G15`, `G16`, `G17`).

use crate::domain::interfaces::{
    IStorageDrManager, IWorkspaceBlackboard, IWorkspaceBlackboardAdapter,
};
use crate::domain::types::blackboard_types::{
    BlackboardContract, BlackboardMutationRecord, BlackboardSnapshot,
    DEFAULT_BLACKBOARD_CONTRACT_TTL_MS, MAX_BLACKBOARD_CONTRACTS, MAX_BLACKBOARD_ENTRY_CHARS,
    MAX_BLACKBOARD_MUTATIONS,
};
use crate::infrastructure::workspace_state_dir::{migrate_legacy_file_if_missing, resolve_workspace_runtime_dir, write_atomic_private};
use crate::plumbing::bot_coordination::{is_documentation_path, is_source_code_path};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use meow_joy::plumbing::jsonb::{decode_jsonb_or_json, encode_jsonb_document};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const BLACKBOARD_FILENAME: &str = "blackboard.jsonb";
const MAX_DIRTY_CODE_PATHS: usize = 64;
const RAPID_MUTATION_COALESCE_WINDOW_MS: u64 = 2_000;

fn clip_str(raw: &str, max: usize) -> String {
    raw.trim().chars().take(max).collect()
}

/// Concrete persistent Multi-Bot Project Blackboard adapter (`IWorkspaceBlackboard`).
pub struct FileWorkspaceBlackboard {
    path: PathBuf,
    dr: Option<Arc<dyn IStorageDrManager>>,
    state: Mutex<BlackboardSnapshot>,
    mutations_coalesced: AtomicU64,
}

impl FileWorkspaceBlackboard {
    pub fn open_for_workspace(root: &Path, dr: Option<Arc<dyn IStorageDrManager>>) -> Self {
        let path = resolve_workspace_runtime_dir(root)
            .join("bots")
            .join(BLACKBOARD_FILENAME);
        migrate_legacy_file_if_missing(root, &path, "bots/blackboard.jsonb");
        let initial = match fs::read(&path) {
            Ok(bytes) => match decode_jsonb_or_json::<BlackboardSnapshot>(&bytes) {
                Ok(snap) => snap,
                Err(_) => {
                    // G171: Forensic quarantine on corrupt blackboard.jsonb instead of silent loss.
                    let quarantine = path.with_extension(format!("jsonb.corrupt.{}", now_ms()));
                    let _ = fs::rename(&path, &quarantine);
                    BlackboardSnapshot::default()
                }
            },
            Err(_) => BlackboardSnapshot::default(),
        };
        Self {
            path,
            dr,
            state: Mutex::new(initial),
            mutations_coalesced: AtomicU64::new(0),
        }
    }

    fn persist(&self, snap: &BlackboardSnapshot) -> Result<(), String> {
        let raw_fallback = self.dr.as_ref().is_some_and(|d| {
            let p = d.containment_posture();
            p.safe_mode_active || p.compression_disabled
        });
        let bytes = if raw_fallback {
            serde_json::to_vec(snap).map_err(|e| format!("blackboard JSON encode failed: {e}"))?
        } else {
            encode_jsonb_document(snap).map(|(b, _)| b)?
        };
        write_atomic_private(&self.path, &bytes)
            .map_err(|e| e.replace("RUNTIME_FILE_SYMLINK_REFUSED", "BLACKBOARD_SYMLINK_REFUSED"))
    }
}

impl IWorkspaceBlackboard for FileWorkspaceBlackboard {
    fn snapshot(&self) -> BlackboardSnapshot {
        lock_unpoison(&self.state).clone()
    }

    fn current_epoch(&self) -> u64 {
        lock_unpoison(&self.state).epoch
    }

    fn post_contract(
        &self,
        bot_id: &str,
        category: &str,
        title: &str,
        summary: &str,
        files: Vec<String>,
    ) -> Result<BlackboardContract, String> {
        let clean_title = clip_str(title, 120);
        let clean_summary = clip_str(summary, MAX_BLACKBOARD_ENTRY_CHARS);
        if clean_title.is_empty() || clean_summary.is_empty() {
            return Err("BLACKBOARD_CONTRACT_INVALID: title and summary are required".to_string());
        }
        let clean_cat = {
            let c = clip_str(category, 32).to_ascii_lowercase();
            if c.is_empty() { "decision".to_string() } else { c }
        };
        let clean_files: Vec<String> = files
            .into_iter()
            .take(16)
            .map(|f| clip_str(&f, 180))
            .filter(|f| !f.is_empty())
            .collect();
        let (contract, snap) = {
            let mut st = lock_unpoison(&self.state);
            st.epoch = st.epoch.saturating_add(1);
            let epoch = st.epoch;
            let now = now_ms();
            let clean_bot = clip_str(bot_id, 64);
            let is_human_gov = matches!(clean_bot.as_str(), "studio-main" | "orchestration-governor");
            let c = BlackboardContract {
                id: format!("ctr-{epoch}"),
                epoch,
                bot_id: clean_bot,
                category: clean_cat,
                title: clean_title,
                summary: clean_summary,
                files: clean_files,
                updated_at_ms: now,
                mission_id: None,
                expires_at_ms: if is_human_gov {
                    None
                } else {
                    Some(now.saturating_add(DEFAULT_BLACKBOARD_CONTRACT_TTL_MS))
                },
                quarantined: false,
                resolved: false,
                resolved_by: None,
                resolution_note: None,
            };
            // Replace contract only when BOTH category and title match (never let a blocker clobber an architecture contract).
            if let Some(existing) = st.contracts.iter_mut().find(|x| {
                x.category.eq_ignore_ascii_case(&c.category)
                    && x.title.eq_ignore_ascii_case(&c.title)
            }) {
                *existing = c.clone();
            } else {
                st.contracts.push(c.clone());
                if st.contracts.len() > MAX_BLACKBOARD_CONTRACTS {
                    let overflow = st.contracts.len() - MAX_BLACKBOARD_CONTRACTS;
                    st.contracts.drain(0..overflow);
                }
            }
            (c, st.clone())
        };
        self.persist(&snap)?;
        Ok(contract)
    }

    fn resolve_contract(
        &self,
        id_or_title: &str,
        bot_id: &str,
        resolution: &str,
    ) -> Result<BlackboardContract, String> {
        let needle = id_or_title.trim();
        if needle.is_empty() {
            return Err("BLACKBOARD_RESOLVE_INVALID: contract id or title is required".to_string());
        }
        let note = clip_str(resolution, 240);
        let (updated, snap) = {
            let mut st = lock_unpoison(&self.state);
            let Some(pos) = st.contracts.iter().rposition(|c| {
                c.id.eq_ignore_ascii_case(needle) || c.title.eq_ignore_ascii_case(needle)
            }) else {
                return Err(format!("BLACKBOARD_CONTRACT_NOT_FOUND: '{needle}'"));
            };
            st.epoch = st.epoch.saturating_add(1);
            let epoch = st.epoch;
            let c = &mut st.contracts[pos];
            c.resolved = true;
            c.resolved_by = Some(clip_str(bot_id, 64));
            c.resolution_note = if note.is_empty() {
                Some("Resolved".to_string())
            } else {
                Some(note)
            };
            c.epoch = epoch;
            c.updated_at_ms = now_ms();
            let cloned = c.clone();
            (cloned, st.clone())
        };
        self.persist(&snap)?;
        Ok(updated)
    }

    fn record_mutation(
        &self,
        bot_id: &str,
        rel_path: &str,
        tool_name: &str,
        summary: &str,
    ) -> Result<BlackboardMutationRecord, String> {
        let clean_path = clip_str(rel_path, 240).replace('\\', "/");
        let clean_bot = clip_str(bot_id, 64);
        let clean_tool = clip_str(tool_name, 48);
        let clean_summary = clip_str(summary, 200);
        let is_doc = is_documentation_path(&clean_path);
        let is_code = is_source_code_path(&clean_path);
        let now = now_ms();
        let (rec, snap) = {
            let mut st = lock_unpoison(&self.state);
            // G157: Coalesce back-to-back rapid edits to the exact same (bot, path, tool) within 2s.
            let coalesced_in_place = st.recent_mutations.last_mut().and_then(|last| {
                if last.bot_id == clean_bot
                    && last.rel_path == clean_path
                    && last.tool_name == clean_tool
                    && now.saturating_sub(last.at_ms) <= RAPID_MUTATION_COALESCE_WINDOW_MS
                {
                    last.summary = clean_summary.clone();
                    last.at_ms = now;
                    Some(last.clone())
                } else {
                    None
                }
            });
            let rec = if let Some(existing) = coalesced_in_place {
                self.mutations_coalesced.fetch_add(1, Ordering::Relaxed);
                existing
            } else {
                st.epoch = st.epoch.saturating_add(1);
                let epoch = st.epoch;
                let rec = BlackboardMutationRecord {
                    epoch,
                    bot_id: clean_bot,
                    rel_path: clean_path.clone(),
                    tool_name: clean_tool,
                    summary: clean_summary,
                    is_doc,
                    at_ms: now,
                };
                st.recent_mutations.push(rec.clone());
                if st.recent_mutations.len() > MAX_BLACKBOARD_MUTATIONS {
                    let overflow = st.recent_mutations.len() - MAX_BLACKBOARD_MUTATIONS;
                    st.recent_mutations.drain(0..overflow);
                }
                if is_code && !is_doc {
                    st.code_mutations_since_doc_sync =
                        st.code_mutations_since_doc_sync.saturating_add(1);
                    if !st.dirty_code_paths.contains(&clean_path) {
                        st.dirty_code_paths.push(clean_path);
                        if st.dirty_code_paths.len() > MAX_DIRTY_CODE_PATHS {
                            let overflow = st.dirty_code_paths.len() - MAX_DIRTY_CODE_PATHS;
                            st.dirty_code_paths.drain(0..overflow);
                        }
                    }
                }
                rec
            };
            (rec, st.clone())
        };
        self.persist(&snap)?;
        Ok(rec)
    }

    fn record_mutations_batch(
        &self,
        bot_id: &str,
        mutations: &[(String, String, String)],
    ) -> Result<usize, String> {
        if mutations.is_empty() {
            return Ok(0);
        }
        let clean_bot = clip_str(bot_id, 64);
        let now = now_ms();
        let (recorded, snap) = {
            let mut st = lock_unpoison(&self.state);
            st.epoch = st.epoch.saturating_add(1);
            let epoch = st.epoch;
            let mut seen_batch: BTreeSet<String> = BTreeSet::new();
            let mut count = 0usize;
            for (rel_path, tool_name, summary) in mutations {
                let clean_path = clip_str(rel_path, 240).replace('\\', "/");
                if clean_path.is_empty() {
                    continue;
                }
                if !seen_batch.insert(clean_path.clone()) {
                    self.mutations_coalesced.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
                let is_doc = is_documentation_path(&clean_path);
                let is_code = is_source_code_path(&clean_path);
                st.recent_mutations.push(BlackboardMutationRecord {
                    epoch,
                    bot_id: clean_bot.clone(),
                    rel_path: clean_path.clone(),
                    tool_name: clip_str(tool_name, 48),
                    summary: clip_str(summary, 200),
                    is_doc,
                    at_ms: now,
                });
                if is_code && !is_doc {
                    st.code_mutations_since_doc_sync =
                        st.code_mutations_since_doc_sync.saturating_add(1);
                    if !st.dirty_code_paths.contains(&clean_path) {
                        st.dirty_code_paths.push(clean_path);
                    }
                }
                count += 1;
            }
            if count > 1 {
                self.mutations_coalesced
                    .fetch_add((count - 1) as u64, Ordering::Relaxed);
            }
            if st.recent_mutations.len() > MAX_BLACKBOARD_MUTATIONS {
                let overflow = st.recent_mutations.len() - MAX_BLACKBOARD_MUTATIONS;
                st.recent_mutations.drain(0..overflow);
            }
            if st.dirty_code_paths.len() > MAX_DIRTY_CODE_PATHS {
                let overflow = st.dirty_code_paths.len() - MAX_DIRTY_CODE_PATHS;
                st.dirty_code_paths.drain(0..overflow);
            }
            (count, st.clone())
        };
        self.persist(&snap)?;
        Ok(recorded)
    }

    fn coalesced_mutations_count(&self) -> u64 {
        self.mutations_coalesced.load(Ordering::Relaxed)
    }

    fn verify_integrity(&self) -> serde_json::Value {
        if !self.path.exists() {
            return serde_json::json!({
                "healthy": true,
                "persisted": false,
                "epoch": self.current_epoch(),
            });
        }
        match fs::read(&self.path) {
            Ok(bytes) => match decode_jsonb_or_json::<BlackboardSnapshot>(&bytes) {
                Ok(disk) => serde_json::json!({
                    "healthy": true,
                    "persisted": true,
                    "bytes": bytes.len(),
                    "diskEpoch": disk.epoch,
                    "memoryEpoch": self.current_epoch(),
                }),
                Err(err) => serde_json::json!({
                    "healthy": false,
                    "persisted": true,
                    "error": err,
                }),
            },
            Err(err) => serde_json::json!({
                "healthy": false,
                "error": format!("read failed: {err}"),
            }),
        }
    }

    fn mark_docs_synced(&self, bot_id: &str, summary: &str) -> Result<BlackboardSnapshot, String> {
        let snap = {
            let mut st = lock_unpoison(&self.state);
            st.epoch = st.epoch.saturating_add(1);
            let epoch = st.epoch;
            st.code_mutations_since_doc_sync = 0;
            st.dirty_code_paths.clear();
            st.last_doc_sync_epoch = epoch;
            st.last_doc_sync_bot = Some(clip_str(bot_id, 64));
            st.recent_mutations.push(BlackboardMutationRecord {
                epoch,
                bot_id: clip_str(bot_id, 64),
                rel_path: "docs/".to_string(),
                tool_name: "docs_sync".to_string(),
                summary: clip_str(summary, 200),
                is_doc: true,
                at_ms: now_ms(),
            });
            if st.recent_mutations.len() > MAX_BLACKBOARD_MUTATIONS {
                let overflow = st.recent_mutations.len() - MAX_BLACKBOARD_MUTATIONS;
                st.recent_mutations.drain(0..overflow);
            }
            st.clone()
        };
        self.persist(&snap)?;
        Ok(snap)
    }

    fn format_delta_for_bot(&self, bot_id: &str, since_epoch: u64) -> Option<(u64, String)> {
        let st = lock_unpoison(&self.state);
        if st.epoch <= since_epoch {
            return None;
        }
        let now = now_ms();
        let mut lines = Vec::new();
        let new_contracts: Vec<&BlackboardContract> = st
            .contracts
            .iter()
            .filter(|c| {
                c.epoch > since_epoch
                    && c.bot_id != bot_id
                    && !c.quarantined
                    && c.expires_at_ms.is_none_or(|exp| now < exp)
            })
            .rev()
            .take(6)
            .collect();
        for c in new_contracts {
            if c.resolved {
                let res_note = clip_str(c.resolution_note.as_deref().unwrap_or("resolved"), 120);
                let by = c.resolved_by.as_deref().unwrap_or(&c.bot_id);
                lines.push(format!(
                    "- [RESOLVED/{}] {}: {} (by {})",
                    c.category, c.title, res_note, by
                ));
            } else {
                let short_sum = clip_str(
                    &c.summary,
                    crate::plumbing::pragmatism_lexicon::MAX_BLACKBOARD_ENTRY_SUMMARY_CHARS,
                );
                lines.push(format!(
                    "- [CONTRACT/{}] {}: {} (by {})",
                    c.category, c.title, short_sum, c.bot_id
                ));
            }
        }
        let mut seen_paths = BTreeSet::new();
        let sibling_muts: Vec<&BlackboardMutationRecord> = st
            .recent_mutations
            .iter()
            .rev()
            .filter(|m| m.epoch > since_epoch && m.bot_id != bot_id)
            .filter(|m| seen_paths.insert(m.rel_path.clone()))
            .take(8)
            .collect();
        for m in sibling_muts {
            lines.push(format!(
                "- [MODIFIED] {} by {} via {} ({})",
                m.rel_path, m.bot_id, m.tool_name, clip_str(&m.summary, 120)
            ));
        }
        if st.code_mutations_since_doc_sync > 0 {
            lines.push(format!(
                "- [DOC-DRIFT] {} code edit(s) since last docs sync (dirty: {})",
                st.code_mutations_since_doc_sync,
                st.dirty_code_paths
                    .iter()
                    .take(5)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if lines.is_empty() {
            return None;
        }
        let raw_delta = format!(
            "[SHARED PROJECT BLACKBOARD DELTA — epoch {}]\n{}\n(Re-read modified sibling files before editing; stay anchored on the primary mission goal.)",
            st.epoch,
            lines.join("\n")
        );
        let fence_budget = crate::plumbing::pragmatism_lexicon::MAX_BLACKBOARD_DELTA_CHARS
            .saturating_sub(240)
            .max(256);
        let clipped_inner = clip_str(&raw_delta, fence_budget);
        let fenced = heav3ns_shield::wrap_with_epistemic_fence(
            "workspace_blackboard_delta",
            heav3ns_shield::EpistemicProvenanceTier::ReportedInPriorWork,
            &["workspace_disk_truth".to_string()],
            &clipped_inner,
        );
        let bounded_delta = clip_str(
            &fenced,
            crate::plumbing::pragmatism_lexicon::MAX_BLACKBOARD_DELTA_CHARS,
        );
        Some((st.epoch, bounded_delta))
    }

    fn format_compaction_anchor(&self, max_chars: usize) -> Option<String> {
        let st = lock_unpoison(&self.state);
        if st.contracts.is_empty() && st.code_mutations_since_doc_sync == 0 {
            return None;
        }
        let now = now_ms();
        let mut out = format!("[PINNED BLACKBOARD CONTRACTS — epoch {}]\n", st.epoch);
        // Doc-drift obligation is emitted FIRST so `max_chars` clipping can never drop it (`G17`).
        if st.code_mutations_since_doc_sync > 0 {
            out.push_str(&format!(
                "- Pending Doc Sync: {} code edits ({})\n",
                st.code_mutations_since_doc_sync,
                st.dirty_code_paths
                    .iter()
                    .take(6)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        // Unresolved non-expired, non-quarantined blockers emitted right after doc-drift.
        for c in st
            .contracts
            .iter()
            .rev()
            .filter(|c| {
                !c.resolved
                    && !c.quarantined
                    && c.expires_at_ms.is_none_or(|exp| now < exp)
                    && c.category.eq_ignore_ascii_case("blocker")
            })
            .take(4)
        {
            let short_sum = clip_str(
                &c.summary,
                crate::plumbing::pragmatism_lexicon::MAX_BLACKBOARD_ENTRY_SUMMARY_CHARS,
            );
            out.push_str(&format!("- [OPEN BLOCKER] {}: {}\n", c.title, short_sum));
        }
        for c in st
            .contracts
            .iter()
            .rev()
            .filter(|c| {
                !c.resolved
                    && !c.quarantined
                    && c.expires_at_ms.is_none_or(|exp| now < exp)
                    && !c.category.eq_ignore_ascii_case("blocker")
            })
            .take(8)
        {
            let short_sum = clip_str(
                &c.summary,
                crate::plumbing::pragmatism_lexicon::MAX_BLACKBOARD_ENTRY_SUMMARY_CHARS,
            );
            out.push_str(&format!("- {}: {}\n", c.title, short_sum));
        }
        let clipped: String = out.chars().take(max_chars.max(256)).collect();
        let fenced = heav3ns_shield::wrap_with_epistemic_fence(
            "workspace_blackboard_anchor",
            heav3ns_shield::EpistemicProvenanceTier::ReportedInPriorWork,
            &["workspace_disk_truth".to_string()],
            &clipped,
        );
        Some(fenced)
    }
}

impl FileWorkspaceBlackboard {
    /// Non-destructive stale contract quarantine sweep (`MEM-005` / EO-001 Article 5):
    /// marks expired unresolved agent contracts as `quarantined = true` without deleting bytes.
    pub fn quarantine_stale_unverified_memory(&self, now_ts_ms: u64) -> usize {
        let (count, snap) = {
            let mut st = lock_unpoison(&self.state);
            let mut q = 0usize;
            for c in &mut st.contracts {
                if !c.resolved
                    && !c.quarantined
                    && c.expires_at_ms.is_some_and(|exp| now_ts_ms >= exp)
                {
                    c.quarantined = true;
                    q += 1;
                }
            }
            if q > 0 {
                st.epoch = st.epoch.saturating_add(1);
            }
            (q, st.clone())
        };
        if count > 0 {
            let _ = self.persist(&snap);
        }
        count
    }
}

impl IWorkspaceBlackboardAdapter for FileWorkspaceBlackboard {}
