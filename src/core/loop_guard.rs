// [LAYER: CORE]
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Soft advisory threshold for repeated separate edits to the same file in a single turn.
/// Never refuses legitimate forward progress; attaches a gentle batching hint instead.
pub const SOFT_MUTATION_HINT_THRESHOLD: usize = 6;
/// Soft advisory threshold for repeated overlapping reads of an unchanged file in a single turn.
/// Never refuses reads (which are served from RAM with zero disk I/O); nudges the agent to proceed.
pub const SOFT_REDUNDANT_READ_HINT_THRESHOLD: usize = 3;

#[derive(Debug, Default, Clone)]
struct FileTurnState {
    mutation_count: usize,
    content_hashes: Vec<u32>,
    semantic_hashes: Vec<u32>,
    oscillation_hits: usize,
    redundant_read_count: usize,
    seen_read_spans: Vec<(usize, usize)>,
    consecutive_edit_failures: usize,
}

/// Information-theoretic per-turn progress & anti-oscillation guard.
///
/// Design principle: **NEVER impose arbitrary call-count refusals that break legitimate large
/// refactors or cause LLM refusal spirals.**
/// - Disk efficiency is achieved structurally via the epoch-coherent in-memory `WorkspaceFileIndex`,
///   `FileContentCache` (zero-I/O sub-range slicing), `.gitignore` pruning, binary sniffing,
///   no-op write elision, and closest-anchor patch recovery hints.
/// - Repeated unchanged reads and high per-file edit counts emit non-failing `efficiencyHint`
///   steering rather than throwing tool errors.
/// - Hard intervention triggers **only** on a mathematically proven zero-progress state cycle
///   (`A -> B -> A -> B` content-hash flip-flop, allowing 1 legitimate single rollback).
#[derive(Debug, Clone, Default)]
pub struct AntiThrashTracker {
    files: HashMap<PathBuf, FileTurnState>,
    /// Durable cross-session flip-flop tracker surviving per-turn `reset()` (`SLD-003`).
    cross_session: heav3ns_shield::CrossSessionLoopTracker,
    pub noop_writes_elided: u64,
    pub soft_hints_emitted: u64,
}

impl AntiThrashTracker {
    pub fn reset(&mut self) {
        self.files.clear();
    }

    /// Records a cross-session artifact hash so `A -> B -> A` oscillations across separate turns
    /// or bots are detected even after per-turn `reset()` clears turn-local file state (`SLD-003`).
    pub fn record_cross_session_mutation(
        &mut self,
        path: &Path,
        session_id: &str,
        bot_id: &str,
        state_hash: &str,
        timestamp_ms: u64,
    ) -> heav3ns_shield::LoopBreakVerdict {
        self.cross_session.record_artifact_state(
            &path.to_string_lossy(),
            session_id,
            bot_id,
            state_hash,
            timestamp_ms,
        )
    }

    /// Clears cached read-span tracking for `path` when an external edit or fresh disk read
    /// establishes a new file version, ensuring we never emit a stale "unchanged" hint.
    pub fn clear_read_tracking_for_path(&mut self, path: &Path) {
        if let Some(entry) = self.files.get_mut(path) {
            entry.redundant_read_count = 0;
            entry.seen_read_spans.clear();
        }
    }

    /// Clears read-span tracking across all files after a workspace-mutating shell command.
    pub fn clear_all_read_tracking(&mut self) {
        for entry in self.files.values_mut() {
            entry.redundant_read_count = 0;
            entry.seen_read_spans.clear();
        }
    }

    pub fn record_noop_write_elided(&mut self) {
        self.noop_writes_elided = self.noop_writes_elided.saturating_add(1);
    }

    /// Records a `view_file` span `(start_line, end_line)` on an unchanged file.
    /// Always succeeds (zero refusals); returns an optional soft `efficiencyHint` if the agent
    /// has redundantly re-read overlapping lines of the same unchanged file >=3 times in one turn.
    pub fn record_read_hint(
        &mut self,
        path: &Path,
        start_line: usize,
        end_line: usize,
    ) -> Option<String> {
        let entry = self.files.entry(path.to_path_buf()).or_default();
        // Re-reading a file resyncs the agent's context and clears blind-edit failure streak.
        entry.consecutive_edit_failures = 0;
        let overlaps_prior = entry
            .seen_read_spans
            .iter()
            .any(|&(s, e)| start_line <= e && end_line >= s);
        if overlaps_prior {
            entry.redundant_read_count = entry.redundant_read_count.saturating_add(1);
            if entry.redundant_read_count >= SOFT_REDUNDANT_READ_HINT_THRESHOLD {
                self.soft_hints_emitted = self.soft_hints_emitted.saturating_add(1);
                return Some(format!(
                    "'{}' has not changed on disk since your earlier read in this turn (served from RAM with zero disk I/O). Proceed using the content already in context.",
                    path.file_name().and_then(|n| n.to_str()).unwrap_or("file")
                ));
            }
        } else if entry.seen_read_spans.len() < 32 {
            entry.seen_read_spans.push((start_line, end_line));
        }
        None
    }

    /// Tracks consecutive failed edit attempts on the same file without an intervening `view_file`
    /// and returns a constructive resync hint once the streak reaches 3.
    pub fn record_failed_edit(&mut self, path: &Path) -> Option<String> {
        let entry = self.files.entry(path.to_path_buf()).or_default();
        entry.consecutive_edit_failures = entry.consecutive_edit_failures.saturating_add(1);
        if entry.consecutive_edit_failures >= 3 {
            self.soft_hints_emitted = self.soft_hints_emitted.saturating_add(1);
            return Some(format!(
                "Note: {} consecutive edit failures on '{}' without re-reading it. Call view_file around the target lines to resync exact content before retrying.",
                entry.consecutive_edit_failures,
                path.file_name().and_then(|n| n.to_str()).unwrap_or("file")
            ));
        }
        None
    }

    /// Records a completed mutation and its exact + whitespace-normalized semantic hashes.
    /// - Returns `Ok(Some(hint))` for soft batching guidance after many distinct forward edits.
    /// - Returns `Err(msg)` **only** on a proven `A -> B -> A' -> B'` cyclic flip-flop (`oscillation_hits >= 2`).
    pub fn record_post_mutation_hash(
        &mut self,
        path: &Path,
        pre_hash: Option<u32>,
        post_hash: u32,
        pre_semantic: Option<u32>,
        post_semantic: u32,
    ) -> Result<Option<String>, String> {
        let entry = self.files.entry(path.to_path_buf()).or_default();
        if entry.content_hashes.is_empty() {
            if let Some(h0) = pre_hash {
                entry.content_hashes.push(h0);
            }
        }
        if entry.semantic_hashes.is_empty() {
            if let Some(s0) = pre_semantic {
                entry.semantic_hashes.push(s0);
            }
        }
        entry.redundant_read_count = 0;
        entry.seen_read_spans.clear();
        entry.consecutive_edit_failures = 0;
        entry.mutation_count = entry.mutation_count.saturating_add(1);

        let last_exact = entry.content_hashes.last().copied();
        let last_sem = entry.semantic_hashes.last().copied();
        let exact_revisit = last_exact != Some(post_hash) && entry.content_hashes.contains(&post_hash);
        let semantic_revisit =
            last_sem != Some(post_semantic) && entry.semantic_hashes.contains(&post_semantic);

        if exact_revisit || semantic_revisit {
            entry.oscillation_hits = entry.oscillation_hits.saturating_add(1);
            if entry.oscillation_hits >= 2 {
                return Err(format!(
                    "State-cycle guard triggered: '{}' reverted back to a previously written state {} times (A -> B -> A -> B flip-flop). Pause edits and diagnose the underlying failure before rewriting again.",
                    path.display(),
                    entry.oscillation_hits
                ));
            }
        }
        if last_exact != Some(post_hash) {
            if entry.content_hashes.len() >= 16 {
                entry.content_hashes.remove(0);
            }
            entry.content_hashes.push(post_hash);
        }
        if last_sem != Some(post_semantic) {
            if entry.semantic_hashes.len() >= 16 {
                entry.semantic_hashes.remove(0);
            }
            entry.semantic_hashes.push(post_semantic);
        }

        if entry.mutation_count >= SOFT_MUTATION_HINT_THRESHOLD {
            self.soft_hints_emitted = self.soft_hints_emitted.saturating_add(1);
            return Ok(Some(format!(
                "'{}' has been edited {} times in this turn. Prefer batching remaining hunks with multi_replace_file_content or running tests before further edits.",
                path.file_name().and_then(|n| n.to_str()).unwrap_or("file"),
                entry.mutation_count
            )));
        }
        Ok(None)
    }
}
