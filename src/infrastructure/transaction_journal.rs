// [LAYER: INFRASTRUCTURE]
use crate::domain::types::tool_schedule::{MutationTransaction, RollbackResult};
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::text_tokens::render_unified_diff;
use crate::plumbing::titan_firewall::sha256_hex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

const MAX_REDO_GROUPS: usize = 128;
const MAX_REDO_BYTES: usize = 16 * 1024 * 1024;
const MAX_CHECKPOINTS: usize = 64;
const DEFAULT_CHECKPOINT_TTL_MS: u64 = 24 * 60 * 60 * 1000;

#[derive(Debug, Clone)]
struct RedoEntry {
    tx: MutationTransaction,
    post_content: Option<Vec<u8>>,
    post_existed: bool,
    recorded_at_ms: u64,
}

/// Atomic Mutation Transaction Journal for conflict-safe undo, bidirectional redo, bounded checkpoint GC,
/// and workspace diffing (`G67`, `G68`, `G78`, `G80`).
#[derive(Debug, Default)]
pub struct TransactionJournal {
    transactions: Vec<MutationTransaction>,
    redo_stack: Vec<Vec<RedoEntry>>,
    current_turn_id: String,
    checkpoints: BTreeMap<String, usize>,
    checkpoint_created_ms: BTreeMap<String, u64>,
    seq: u64,
}

impl TransactionJournal {
    pub const fn new() -> Self {
        Self {
            transactions: Vec::new(),
            redo_stack: Vec::new(),
            current_turn_id: String::new(),
            checkpoints: BTreeMap::new(),
            checkpoint_created_ms: BTreeMap::new(),
            seq: 0,
        }
    }

    pub fn set_turn_id(&mut self, turn_id: impl Into<String>) {
        self.current_turn_id = turn_id.into();
    }

    pub fn clear(&mut self) {
        self.transactions.clear();
        self.redo_stack.clear();
        self.checkpoints.clear();
        self.checkpoint_created_ms.clear();
    }

    pub fn discard_turn(&mut self, turn_id: &str) {
        let mut remaining = Vec::with_capacity(self.transactions.len());
        let mut removed_before = Vec::new();
        for (i, tx) in self.transactions.drain(..).enumerate() {
            if tx.turn_id == turn_id {
                removed_before.push(i);
            } else {
                remaining.push(tx);
            }
        }
        self.transactions = remaining;
        if !removed_before.is_empty() {
            for idx in self.checkpoints.values_mut() {
                let shift = removed_before.iter().filter(|&&r| r < *idx).count();
                *idx = idx.saturating_sub(shift);
            }
        }
    }

    pub fn current_turn_id(&self) -> &str {
        if self.current_turn_id.is_empty() {
            "turn_0"
        } else {
            &self.current_turn_id
        }
    }

    pub fn history(&self) -> &[MutationTransaction] {
        &self.transactions
    }

    pub fn next_group_id(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    pub fn record_mutation(&mut self, tool_name: &str, target_path: &Path) -> String {
        self.record_mutation_inner(tool_name, target_path, None)
    }

    pub fn record_grouped_mutation(
        &mut self,
        group_id: u64,
        tool_name: &str,
        target_path: &Path,
    ) -> String {
        self.record_mutation_inner(tool_name, target_path, Some(group_id))
    }

    fn record_mutation_inner(
        &mut self,
        tool_name: &str,
        target_path: &Path,
        group_id: Option<u64>,
    ) -> String {
        self.seq += 1;
        let id = format!("tx_{}_{}", self.seq, now_ms());
        let (previous_content, created_new_file) = match fs::metadata(target_path) {
            Ok(meta) if meta.is_file() && meta.len() <= 8 * 1024 * 1024 => {
                use std::io::Read;
                match fs::File::open(target_path) {
                    Ok(file) => {
                        let mut buf = Vec::new();
                        match file.take(8 * 1024 * 1024 + 1).read_to_end(&mut buf) {
                            Ok(_) if buf.len() <= 8 * 1024 * 1024 => (Some(buf), false),
                            _ => (None, false),
                        }
                    }
                    Err(_) => (None, false),
                }
            }
            Ok(_) => (None, false),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (None, true),
            Err(_) => (None, false),
        };
        let active_turn = self.current_turn_id().to_string();
        let new_bytes = previous_content.as_ref().map(|b| b.len()).unwrap_or(0);
        let mut total_bytes: usize = self
            .transactions
            .iter()
            .map(|t| t.previous_content.as_ref().map(|b| b.len()).unwrap_or(0))
            .sum();
        while self.transactions.len() >= 512
            || (!self.transactions.is_empty()
                && total_bytes.saturating_add(new_bytes) > 64 * 1024 * 1024)
        {
            let evicted = self.transactions.remove(0);
            total_bytes = total_bytes.saturating_sub(
                evicted
                    .previous_content
                    .as_ref()
                    .map(|b| b.len())
                    .unwrap_or(0),
            );
            for idx in self.checkpoints.values_mut() {
                *idx = idx.saturating_sub(1);
            }
        }
        self.redo_stack.clear();
        self.transactions.push(MutationTransaction {
            id: id.clone(),
            turn_id: active_turn,
            tool_name: tool_name.to_string(),
            target_path: target_path.to_path_buf(),
            previous_content,
            created_new_file,
            timestamp: now_ms(),
            group_id,
            post_sha256: None,
            post_existed: None,
        });
        id
    }

    /// Seals the post-mutation SHA-256 digest of all transactions recorded at or after `start_idx` (`G67`).
    /// Enables conflict-safe `WouldBlock` detection if an external writer edits the file before undo.
    pub fn seal_recent_mutations_after(&mut self, start_idx: usize) {
        for tx in self.transactions.iter_mut().skip(start_idx) {
            if tx.post_existed.is_some() {
                continue;
            }
            match Self::read_file_bounded_no_symlink(&tx.target_path) {
                Ok(Some(bytes)) => {
                    tx.post_sha256 = Some(sha256_hex(&bytes));
                    tx.post_existed = Some(true);
                }
                Ok(None) => {
                    tx.post_sha256 = None;
                    tx.post_existed = Some(false);
                }
                Err(_) => {}
            }
        }
    }

    pub fn discard_tx(&mut self, id: &str) {
        if let Some(pos) = self.transactions.iter().rposition(|t| t.id == id) {
            self.transactions.remove(pos);
            for idx in self.checkpoints.values_mut() {
                if pos < *idx {
                    *idx = idx.saturating_sub(1);
                }
            }
        }
    }

    pub fn rollback_last(&mut self) -> RollbackResult {
        self.rollback_last_checked(false)
    }

    /// Conflict-safe and symlink-safe rollback of the most recent mutation (or mutation group) (`G67`, `G68`).
    /// When `force == false`, fails closed with `REWIND_EXTERNAL_EDIT_CONFLICT` if disk state diverged
    /// from the sealed post-mutation SHA-256, leaving the transaction intact on the journal stack.
    pub fn rollback_last_checked(&mut self, force: bool) -> RollbackResult {
        let Some(last) = self.transactions.last() else {
            return RollbackResult {
                rolled_back_count: 0,
                restored_paths: Vec::new(),
                errors: vec!["No transactions in journal to rollback".to_string()],
            };
        };
        let target_group = last.group_id;
        let indices: Vec<usize> = if let Some(gid) = target_group {
            self.transactions
                .iter()
                .enumerate()
                .rev()
                .filter(|(_, t)| t.group_id == Some(gid))
                .map(|(i, _)| i)
                .collect()
        } else {
            vec![self.transactions.len() - 1]
        };

        // Pre-flight symlink + external-edit conflict check BEFORE mutating disk or popping!
        let mut preflight_errors = Vec::new();
        for &i in &indices {
            if let Err(msg) = Self::check_revert_safety(&self.transactions[i], force) {
                preflight_errors.push(msg);
            }
        }
        if !preflight_errors.is_empty() {
            return RollbackResult {
                rolled_back_count: 0,
                restored_paths: Vec::new(),
                errors: preflight_errors,
            };
        }

        let mut to_revert = Vec::with_capacity(indices.len());
        for i in indices {
            let tx = self.transactions.remove(i);
            for idx in self.checkpoints.values_mut() {
                if i < *idx {
                    *idx = idx.saturating_sub(1);
                }
            }
            to_revert.push(tx);
        }

        let (mut restored, mut errors) = (Vec::new(), Vec::new());
        let mut redo_group = Vec::new();
        let now = now_ms();
        for tx in &to_revert {
            let post_snapshot = Self::read_file_bounded_no_symlink(&tx.target_path).ok().flatten();
            let post_existed = post_snapshot.is_some();
            let err_before = errors.len();
            Self::apply_revert(tx, &mut restored, &mut errors);
            if errors.len() == err_before {
                redo_group.push(RedoEntry {
                    tx: tx.clone(),
                    post_content: post_snapshot,
                    post_existed,
                    recorded_at_ms: now,
                });
            }
        }
        self.push_redo_group_bounded(redo_group);
        RollbackResult {
            rolled_back_count: to_revert.len(),
            restored_paths: restored,
            errors,
        }
    }

    /// Re-applies the most recently undone mutation group (bidirectional REWIND) (`G68`).
    pub fn redo_last(&mut self) -> RollbackResult {
        let Some(group) = self.redo_stack.pop() else {
            return RollbackResult {
                rolled_back_count: 0,
                restored_paths: Vec::new(),
                errors: vec!["No undone transactions in redo stack".to_string()],
            };
        };
        let (mut restored, mut errors) = (Vec::new(), Vec::new());
        let mut applied = 0usize;
        for entry in group.into_iter().rev() {
            if let Ok(meta) = fs::symlink_metadata(&entry.tx.target_path) {
                if meta.file_type().is_symlink() {
                    errors.push(format!(
                        "REWIND_SYMLINK_BLOCKED: Refusing redo onto symlink {}",
                        entry.tx.target_path.display()
                    ));
                    continue;
                }
            }
            if entry.post_existed {
                if let Some(ref bytes) = entry.post_content {
                    match crate::infrastructure::search_tools::atomic_write_file(
                        &entry.tx.target_path,
                        bytes,
                    ) {
                        Ok(_) => {
                            restored.push(format!("[Redone] {}", entry.tx.target_path.display()));
                            let mut tx = entry.tx;
                            tx.post_sha256 = Some(sha256_hex(bytes));
                            tx.post_existed = Some(true);
                            self.transactions.push(tx);
                            applied += 1;
                        }
                        Err(e) => errors.push(format!(
                            "Failed to redo {}: {e}",
                            entry.tx.target_path.display()
                        )),
                    }
                }
            } else {
                let _ = fs::remove_file(&entry.tx.target_path);
                restored.push(format!("[Re-deleted] {}", entry.tx.target_path.display()));
                let mut tx = entry.tx;
                tx.post_sha256 = None;
                tx.post_existed = Some(false);
                self.transactions.push(tx);
                applied += 1;
            }
        }
        RollbackResult {
            rolled_back_count: applied,
            restored_paths: restored,
            errors,
        }
    }

    pub fn rewind_status(&self) -> Value {
        let checkpoint_names: Vec<String> = self.checkpoints.keys().cloned().collect();
        let redo_bytes = self.redo_bytes_total();
        json!({
            "transactionCount": self.transactions.len(),
            "redoCount": self.redo_stack.len(),
            "redoBytes": redo_bytes,
            "checkpointCount": checkpoint_names.len(),
            "checkpoints": checkpoint_names,
            "currentTurnId": self.current_turn_id(),
        })
    }

    fn redo_group_bytes(group: &[RedoEntry]) -> usize {
        group
            .iter()
            .map(|e| {
                e.post_content.as_ref().map(|b| b.len()).unwrap_or(0)
                    + e.tx.previous_content.as_ref().map(|b| b.len()).unwrap_or(0)
            })
            .sum()
    }

    fn redo_bytes_total(&self) -> usize {
        self.redo_stack.iter().map(|g| Self::redo_group_bytes(g)).sum()
    }

    fn push_redo_group_bounded(&mut self, group: Vec<RedoEntry>) {
        if group.is_empty() {
            return;
        }
        self.redo_stack.push(group);
        while self.redo_stack.len() > MAX_REDO_GROUPS
            || (self.redo_stack.len() > 1 && self.redo_bytes_total() > MAX_REDO_BYTES)
        {
            self.redo_stack.remove(0);
        }
    }

    fn read_file_bounded_no_symlink(path: &Path) -> Result<Option<Vec<u8>>, String> {
        let meta = match fs::symlink_metadata(path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("stat {}: {e}", path.display())),
        };
        if meta.file_type().is_symlink() {
            return Err(format!("REWIND_SYMLINK_BLOCKED: {}", path.display()));
        }
        if !meta.is_file() || meta.len() > 8 * 1024 * 1024 {
            return Ok(None);
        }
        use std::io::Read;
        let file = fs::File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
        let mut buf = Vec::new();
        file.take(8 * 1024 * 1024 + 1)
            .read_to_end(&mut buf)
            .map_err(|e| format!("read {}: {e}", path.display()))?;
        if buf.len() > 8 * 1024 * 1024 {
            return Ok(None);
        }
        Ok(Some(buf))
    }

    fn check_revert_safety(tx: &MutationTransaction, force: bool) -> Result<(), String> {
        if let Ok(meta) = fs::symlink_metadata(&tx.target_path) {
            if meta.file_type().is_symlink() {
                return Err(format!(
                    "REWIND_SYMLINK_BLOCKED: Target '{}' is a symlink; refusing unsafe revert.",
                    tx.target_path.display()
                ));
            }
        }
        if force {
            return Ok(());
        }
        if let Some(expected_existed) = tx.post_existed {
            let current = Self::read_file_bounded_no_symlink(&tx.target_path)?;
            match (expected_existed, current, &tx.post_sha256) {
                (true, Some(bytes), Some(expected_sha)) => {
                    let cur_sha = sha256_hex(&bytes);
                    if cur_sha != *expected_sha {
                        return Err(format!(
                            "REWIND_EXTERNAL_EDIT_CONFLICT: '{}' was modified externally after tx '{}' (expected {}.., found {}..). Pass force=true to override.",
                            tx.target_path.display(),
                            tx.id,
                            &expected_sha[..12],
                            &cur_sha[..12]
                        ));
                    }
                }
                (true, None, Some(_)) => {
                    return Err(format!(
                        "REWIND_EXTERNAL_EDIT_CONFLICT: '{}' was deleted externally after tx '{}'. Pass force=true to override.",
                        tx.target_path.display(),
                        tx.id
                    ));
                }
                (false, Some(_), _) => {
                    return Err(format!(
                        "REWIND_EXTERNAL_EDIT_CONFLICT: '{}' was recreated externally after tx '{}'. Pass force=true to override.",
                        tx.target_path.display(),
                        tx.id
                    ));
                }
                _ => {}
            }
        }
        Ok(())
    }

    pub fn rollback_turn(&mut self, turn_id: Option<&str>) -> RollbackResult {
        let target_turn = turn_id
            .unwrap_or_else(|| self.current_turn_id())
            .to_string();
        let mut to_revert = Vec::new();
        let mut remaining = Vec::new();
        let mut removed_before: Vec<usize> = Vec::new();
        for (i, tx) in self.transactions.drain(..).enumerate() {
            if tx.turn_id == target_turn {
                removed_before.push(i);
                to_revert.push(tx);
            } else {
                remaining.push(tx);
            }
        }
        self.transactions = remaining;
        if !removed_before.is_empty() {
            for idx in self.checkpoints.values_mut() {
                let shift = removed_before.iter().filter(|&&r| r < *idx).count();
                *idx = idx.saturating_sub(shift);
            }
        }
        if to_revert.is_empty() {
            return RollbackResult {
                rolled_back_count: 0,
                restored_paths: Vec::new(),
                errors: vec![format!("No transactions found for turn '{target_turn}'")],
            };
        }
        let (mut restored, mut errors) = (Vec::new(), Vec::new());
        for tx in to_revert.iter().rev() {
            Self::apply_revert(tx, &mut restored, &mut errors);
        }
        RollbackResult {
            rolled_back_count: to_revert.len(),
            restored_paths: restored,
            errors,
        }
    }

    pub fn create_checkpoint(&mut self, label: &str) -> String {
        self.seq += 1;
        let now = now_ms();
        let id = format!("chk_{label}_{}", self.seq);
        self.checkpoints.insert(id.clone(), self.transactions.len());
        self.checkpoint_created_ms.insert(id.clone(), now);
        if self.checkpoints.len() > MAX_CHECKPOINTS {
            let _ = self.prune_stale_checkpoints(DEFAULT_CHECKPOINT_TTL_MS, MAX_CHECKPOINTS);
        }
        id
    }

    /// Prunes expired or excess checkpoints and stale/over-budget redo entries to prevent cache/RAM bloat (`G78`).
    pub fn prune_stale_checkpoints(&mut self, max_age_ms: u64, max_checkpoints: usize) -> Value {
        let now = now_ms();
        let cap = max_checkpoints.max(1);
        let mut pruned_checkpoints = 0usize;
        if max_age_ms > 0 {
            let expired: Vec<String> = self
                .checkpoint_created_ms
                .iter()
                .filter(|(_, &ts)| now.saturating_sub(ts) >= max_age_ms)
                .map(|(k, _)| k.clone())
                .collect();
            for k in expired {
                if self.checkpoints.remove(&k).is_some() {
                    pruned_checkpoints += 1;
                }
                self.checkpoint_created_ms.remove(&k);
            }
        }
        while self.checkpoints.len() > cap {
            let oldest = self
                .checkpoint_created_ms
                .iter()
                .min_by_key(|(_, &ts)| ts)
                .map(|(k, _)| k.clone())
                .or_else(|| self.checkpoints.keys().next().cloned());
            let Some(key) = oldest else { break };
            self.checkpoints.remove(&key);
            self.checkpoint_created_ms.remove(&key);
            pruned_checkpoints += 1;
        }
        let mut pruned_redo_groups = 0usize;
        let mut reclaimed_redo_bytes = 0usize;
        if max_age_ms > 0 {
            let mut kept = Vec::with_capacity(self.redo_stack.len());
            for g in self.redo_stack.drain(..) {
                let stale = g
                    .first()
                    .is_some_and(|e| now.saturating_sub(e.recorded_at_ms) >= max_age_ms);
                if stale {
                    pruned_redo_groups += 1;
                    reclaimed_redo_bytes += Self::redo_group_bytes(&g);
                } else {
                    kept.push(g);
                }
            }
            self.redo_stack = kept;
        }
        while self.redo_stack.len() > 1 && self.redo_bytes_total() > MAX_REDO_BYTES {
            let evicted = self.redo_stack.remove(0);
            pruned_redo_groups += 1;
            reclaimed_redo_bytes += Self::redo_group_bytes(&evicted);
        }
        json!({
            "prunedCheckpoints": pruned_checkpoints,
            "prunedRedoGroups": pruned_redo_groups,
            "reclaimedRedoBytes": reclaimed_redo_bytes,
            "remainingCheckpoints": self.checkpoints.len(),
            "remainingRedoBytes": self.redo_bytes_total(),
        })
    }

    pub fn restore_checkpoint(&mut self, id: &str) -> RollbackResult {
        self.restore_checkpoint_checked(id, false)
    }

    /// Conflict-safe, symlink-safe, and reversible checkpoint rewind (`G80`).
    pub fn restore_checkpoint_checked(&mut self, id: &str, force: bool) -> RollbackResult {
        let Some(&idx) = self.checkpoints.get(id) else {
            return RollbackResult {
                rolled_back_count: 0,
                restored_paths: Vec::new(),
                errors: vec![format!("Checkpoint '{id}' does not exist")],
            };
        };
        if self.transactions.len() <= idx {
            return RollbackResult {
                rolled_back_count: 0,
                restored_paths: Vec::new(),
                errors: Vec::new(),
            };
        }
        // Pre-flight check the latest state of every affected file before mutating disk!
        let mut checked_paths = std::collections::HashSet::new();
        let mut preflight_errors = Vec::new();
        for tx in self.transactions[idx..].iter().rev() {
            if checked_paths.insert(tx.target_path.clone()) {
                if let Err(msg) = Self::check_revert_safety(tx, force) {
                    preflight_errors.push(msg);
                }
            }
        }
        if !preflight_errors.is_empty() {
            return RollbackResult {
                rolled_back_count: 0,
                restored_paths: Vec::new(),
                errors: preflight_errors,
            };
        }
        let to_revert: Vec<MutationTransaction> = self.transactions.drain(idx..).collect();
        self.checkpoints.retain(|_, v| *v <= idx);
        self.checkpoint_created_ms
            .retain(|k, _| self.checkpoints.contains_key(k));
        let (mut restored, mut errors) = (Vec::new(), Vec::new());
        let mut redo_group = Vec::new();
        let now = now_ms();
        for tx in to_revert.iter().rev() {
            let post_snapshot = Self::read_file_bounded_no_symlink(&tx.target_path).ok().flatten();
            let post_existed = post_snapshot.is_some();
            let err_before = errors.len();
            Self::apply_revert(tx, &mut restored, &mut errors);
            if errors.len() == err_before {
                redo_group.push(RedoEntry {
                    tx: tx.clone(),
                    post_content: post_snapshot,
                    post_existed,
                    recorded_at_ms: now,
                });
            }
        }
        self.push_redo_group_bounded(redo_group);
        RollbackResult {
            rolled_back_count: to_revert.len(),
            restored_paths: restored,
            errors,
        }
    }

    pub fn generate_session_diff(&self, cwd: &Path, turn_id: Option<&str>) -> Value {
        let mut earliest_before: HashMap<PathBuf, Option<Vec<u8>>> = HashMap::new();
        for tx in &self.transactions {
            if let Some(tid) = turn_id {
                if tx.turn_id != tid {
                    continue;
                }
            }
            earliest_before
                .entry(tx.target_path.clone())
                .or_insert_with(|| tx.previous_content.clone());
        }
        let mut diffs = Vec::new();
        let mut files = Vec::new();
        let mut paths: Vec<PathBuf> = earliest_before.keys().cloned().collect();
        paths.sort();
        for p in paths {
            let before_bytes = earliest_before.get(&p).cloned().flatten();
            let before_str = before_bytes
                .as_deref()
                .map(|b| String::from_utf8_lossy(b).into_owned())
                .unwrap_or_default();
            let after_str =
                crate::infrastructure::search_tools::read_text_file_bounded(&p, 8 * 1024 * 1024)
                    .unwrap_or_default();
            if before_str != after_str || !p.exists() {
                let rel = p
                    .strip_prefix(cwd)
                    .unwrap_or(&p)
                    .to_string_lossy()
                    .into_owned();
                diffs.push(render_unified_diff(&rel, &before_str, &after_str));
                files.push(rel);
            }
        }
        json!({
            "totalFilesChanged": files.len(),
            "files": files,
            "unifiedDiff": diffs.join("\n"),
        })
    }

    fn apply_revert(
        tx: &MutationTransaction,
        restored: &mut Vec<String>,
        errors: &mut Vec<String>,
    ) {
        if tx.created_new_file {
            if let Err(e) = fs::remove_file(&tx.target_path) {
                if tx.target_path.exists() {
                    errors.push(format!(
                        "Failed to remove {}: {e}",
                        tx.target_path.display()
                    ));
                    return;
                }
            }
            restored.push(format!("[Deleted] {}", tx.target_path.display()));
        } else if let Some(ref prev) = tx.previous_content {
            match crate::infrastructure::search_tools::atomic_write_file(&tx.target_path, prev) {
                Ok(_) => restored.push(format!("[Restored] {}", tx.target_path.display())),
                Err(e) => errors.push(format!(
                    "Failed to restore {}: {e}",
                    tx.target_path.display()
                )),
            }
        } else {
            errors.push(format!(
                "Cannot restore {}: prior content was not recorded",
                tx.target_path.display()
            ));
        }
    }
}

impl crate::domain::interfaces::ITransactionJournal for TransactionJournal {
    fn record_file_mutation(&mut self, tool_name: &str, target_path: &Path) -> String {
        TransactionJournal::record_mutation(self, tool_name, target_path)
    }
    fn rollback_last_mutation(&mut self) -> RollbackResult {
        TransactionJournal::rollback_last(self)
    }
    fn set_turn_id(&mut self, turn_id: &str) {
        TransactionJournal::set_turn_id(self, turn_id);
    }
    fn clear(&mut self) {
        TransactionJournal::clear(self);
    }
    fn discard_turn(&mut self, turn_id: &str) {
        TransactionJournal::discard_turn(self, turn_id);
    }
    fn history(&self) -> &[MutationTransaction] {
        TransactionJournal::history(self)
    }
    fn next_group_id(&mut self) -> u64 {
        TransactionJournal::next_group_id(self)
    }
    fn record_mutation(&mut self, tool_name: &str, target_path: &Path) -> String {
        TransactionJournal::record_mutation(self, tool_name, target_path)
    }
    fn record_grouped_mutation(
        &mut self,
        group_id: u64,
        tool_name: &str,
        target_path: &Path,
    ) -> String {
        TransactionJournal::record_grouped_mutation(self, group_id, tool_name, target_path)
    }
    fn discard_tx(&mut self, id: &str) {
        TransactionJournal::discard_tx(self, id);
    }
    fn rollback_last(&mut self) -> RollbackResult {
        TransactionJournal::rollback_last(self)
    }
    fn rollback_turn(&mut self, turn_id: Option<&str>) -> RollbackResult {
        TransactionJournal::rollback_turn(self, turn_id)
    }
    fn create_checkpoint(&mut self, label: &str) -> String {
        TransactionJournal::create_checkpoint(self, label)
    }
    fn restore_checkpoint(&mut self, id: &str) -> RollbackResult {
        TransactionJournal::restore_checkpoint(self, id)
    }
    fn generate_session_diff(&self, cwd: &Path, turn_id: Option<&str>) -> Value {
        TransactionJournal::generate_session_diff(self, cwd, turn_id)
    }
    fn seal_recent_mutations_after(&mut self, start_idx: usize) {
        TransactionJournal::seal_recent_mutations_after(self, start_idx);
    }
    fn rollback_last_checked(&mut self, force: bool) -> RollbackResult {
        TransactionJournal::rollback_last_checked(self, force)
    }
    fn restore_checkpoint_checked(&mut self, id: &str, force: bool) -> RollbackResult {
        TransactionJournal::restore_checkpoint_checked(self, id, force)
    }
    fn prune_stale_checkpoints(&mut self, max_age_ms: u64, max_checkpoints: usize) -> Value {
        TransactionJournal::prune_stale_checkpoints(self, max_age_ms, max_checkpoints)
    }
    fn redo_last(&mut self) -> RollbackResult {
        TransactionJournal::redo_last(self)
    }
    fn rewind_status(&self) -> Value {
        TransactionJournal::rewind_status(self)
    }
}
