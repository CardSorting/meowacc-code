// [LAYER: CORE]
use crate::core::loop_guard::AntiThrashTracker;
pub use crate::core::tool_governor_cache::{
    FlightSlot, SingleFlightCoalescer, SingleFlightGuard, ToolExecutionCache,
    MAX_INFLIGHT_FLIGHTS, MAX_TOOL_CACHE_BYTES, MAX_TOOL_CACHE_ENTRIES,
    MAX_TOOL_CACHE_ENTRY_BYTES, SINGLE_FLIGHT_SHARDS,
};
use crate::domain::types::runtime::ExecutionPosture;
use crate::domain::types::skill_types::GovernedOutput;
use crate::plumbing::hash_and_math::fnv1a_32;
use crate::plumbing::secret_redactor::DeterministicSecretRedactor;
use crate::plumbing::text_tokens::{canonical_tool_name, safe_utf8_prefix};
use crate::plumbing::traversal_guard::{is_mtime_racy_at, semantic_text_fingerprint};
use meow_joy::plumbing::intrusive_lru::IntrusiveLru;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

/// Recorded file fingerprint from `view_file` used to block blind overwrites and detect external disk edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileReadStamp {
    pub byte_len: u64,
    pub fnv1a_hash: u32,
    pub semantic_hash: u32,
    pub full_read: bool,
    pub modified: Option<SystemTime>,
    #[cfg(unix)]
    pub ino: u64,
    pub racy_at_record_time: bool,
    pub recorded_at: Instant,
}

/// Maximum number of file read stamps retained per session (prevents unbounded RAM growth).
pub const MAX_FILE_READ_STAMPS: usize = 4_096;
/// Maximum byte budget for `FileReadTracker` stamp entries (2 MiB).
pub const MAX_FILE_READ_STAMP_BYTES: usize = 2 * 1024 * 1024;

/// Tracks files inspected in the current session (`Codewhale FileReadTracker` staleness & read-before-write invariant),
/// bounded by `MEOW-JOY`'s O(1) `IntrusiveLru` so long-horizon sessions never accumulate unbounded stamps.
pub struct FileReadTracker {
    stamps: IntrusiveLru<FileReadStamp>,
}

impl fmt::Debug for FileReadTracker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileReadTracker")
            .field("entries", &self.stamps.len())
            .field("total_bytes", &self.stamps.total_bytes())
            .field("evictions", &self.stamps.evictions())
            .finish()
    }
}

impl Default for FileReadTracker {
    fn default() -> Self {
        Self {
            stamps: IntrusiveLru::new(MAX_FILE_READ_STAMPS, MAX_FILE_READ_STAMP_BYTES),
        }
    }
}

const MAX_TRACKER_HASH_BYTES: u64 = 8 * 1024 * 1024;

fn read_file_bounded_for_hash(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_TRACKER_HASH_BYTES {
        return None;
    }
    let f = fs::File::open(path).ok()?;
    let mut buf = Vec::with_capacity(meta.len() as usize);
    f.take(MAX_TRACKER_HASH_BYTES + 1)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.len() as u64 > MAX_TRACKER_HASH_BYTES {
        return None;
    }
    Some(buf)
}

impl FileReadTracker {
    pub fn with_capacity(max_entries: usize) -> Self {
        let cap = max_entries.max(1);
        Self {
            stamps: IntrusiveLru::new(cap, cap.saturating_mul(512).max(1024)),
        }
    }

    pub fn len(&self) -> usize {
        self.stamps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.stamps.is_empty()
    }

    pub fn record_disk_file(&mut self, path: &Path, full_read: bool) {
        let key_path = normalize_tracker_key(path);
        let key_str = key_path.to_string_lossy().into_owned();
        let now = SystemTime::now();
        if let Some(bytes) = read_file_bounded_for_hash(&key_path) {
            let meta = fs::metadata(&key_path).ok();
            let modified = meta.as_ref().and_then(|m| m.modified().ok());
            #[cfg(unix)]
            let ino = {
                use std::os::unix::fs::MetadataExt;
                meta.as_ref().map(|m| m.ino()).unwrap_or(0)
            };
            let prev_full = self.stamps.peek(&key_str).map(|s| s.full_read).unwrap_or(false);
            let approx_bytes = key_str.len().saturating_add(96);
            self.stamps.insert(
                key_str,
                FileReadStamp {
                    byte_len: bytes.len() as u64,
                    fnv1a_hash: fnv1a_32(&bytes),
                    semantic_hash: semantic_text_fingerprint(&bytes),
                    full_read: full_read || prev_full,
                    modified,
                    #[cfg(unix)]
                    ino,
                    racy_at_record_time: is_mtime_racy_at(modified, now),
                    recorded_at: Instant::now(),
                },
                approx_bytes,
            );
        } else {
            self.stamps.remove(&key_str);
        }
    }

    pub fn recorded_hash(&self, path: &Path) -> Option<u32> {
        let key = normalize_tracker_key(path).to_string_lossy().into_owned();
        self.stamps.peek(&key).map(|s| s.fnv1a_hash)
    }

    pub fn recorded_semantic_hash(&self, path: &Path) -> Option<u32> {
        let key = normalize_tracker_key(path).to_string_lossy().into_owned();
        self.stamps.peek(&key).map(|s| s.semantic_hash)
    }

    /// Promotes an existing fresh stamp to `full_read` without re-reading disk bytes.
    pub fn promote_full_read_if_fresh(&mut self, path: &Path, full_read: bool) -> bool {
        if !self.is_disk_fresh(path) {
            return false;
        }
        if full_read {
            let key = normalize_tracker_key(path).to_string_lossy().into_owned();
            if let Some(mut stamp) = self.stamps.peek(&key).copied() {
                stamp.full_read = true;
                let approx_bytes = key.len().saturating_add(96);
                self.stamps.insert(key, stamp, approx_bytes);
            }
        }
        true
    }

    pub fn remove_path(&mut self, path: &Path) {
        let key = normalize_tracker_key(path).to_string_lossy().into_owned();
        self.stamps.remove(&key);
    }

    /// Validates that an existing file has not drifted on disk since it was last read, and in interactive
    /// postures (`Ask` / `AcceptEdits`) requires inspecting non-empty existing files before overwriting them.
    pub fn verify_before_mutation(
        &self,
        canonical_tool: &str,
        path: &Path,
        posture: ExecutionPosture,
    ) -> Result<(), String> {
        let is_file_edit = matches!(
            canonical_tool,
            "write_file"
                | "replace_file_content"
                | "multi_replace_file_content"
                | "edit_file_anchored"
                | "move_file"
                | "apply_unified_diff"
                | "delete_file"
        );
        if !is_file_edit {
            return Ok(());
        }
        let key_path = normalize_tracker_key(path);
        let key_str = key_path.to_string_lossy();
        let Ok(meta) = fs::metadata(&key_path) else {
            // New file creation is always allowed
            return Ok(());
        };
        if !meta.is_file() {
            return Ok(());
        }
        if let Some(stamp) = self.stamps.peek(&key_str) {
            #[cfg(unix)]
            let ino_match = {
                use std::os::unix::fs::MetadataExt;
                meta.ino() == stamp.ino
            };
            #[cfg(not(unix))]
            let ino_match = true;
            // True racy-git fast path: safe iff `(ino, len, mtime)` all match AND the stamp was NOT
            // captured inside a coarse-1s racy window (never silently trust a racy stamp later!).
            if !stamp.racy_at_record_time
                && ino_match
                && meta.len() == stamp.byte_len
                && meta.modified().ok() == stamp.modified
            {
                return Ok(());
            }
            if let Some(disk_bytes) = read_file_bounded_for_hash(&key_path) {
                let current_hash = fnv1a_32(&disk_bytes);
                let current_len = disk_bytes.len() as u64;
                if current_hash != stamp.fnv1a_hash || current_len != stamp.byte_len {
                    return Err(format!(
                        "Stale file conflict on '{}': file changed externally since last view_file (expected {:08x}/{}B, found {:08x}/{}B). Call view_file first to inspect external edits.",
                        path.display(),
                        stamp.fnv1a_hash,
                        stamp.byte_len,
                        current_hash,
                        current_len
                    ));
                }
            }
            return Ok(());
        }
        if meta.len() > 0
            && matches!(
                posture,
                ExecutionPosture::Ask | ExecutionPosture::AcceptEdits
            )
        {
            return Err(format!(
                "Read-before-write guard: existing file '{}' ({} bytes) has not been read in this session. Call view_file first before modifying it.",
                path.display(),
                meta.len()
            ));
        }
        Ok(())
    }

    pub fn reset_stamps(&mut self) {
        self.stamps.clear();
    }

    pub fn is_disk_fresh(&self, path: &Path) -> bool {
        let key_path = normalize_tracker_key(path);
        let key_str = key_path.to_string_lossy();
        let Some(stamp) = self.stamps.peek(&key_str) else {
            return false;
        };
        let Ok(meta) = fs::metadata(&key_path) else {
            return false;
        };
        #[cfg(unix)]
        let ino_match = {
            use std::os::unix::fs::MetadataExt;
            meta.ino() == stamp.ino
        };
        #[cfg(not(unix))]
        let ino_match = true;
        if !ino_match || meta.len() != stamp.byte_len || meta.modified().ok() != stamp.modified {
            return false;
        }
        if !stamp.racy_at_record_time {
            return true;
        }
        let Some(disk_bytes) = read_file_bounded_for_hash(&key_path) else {
            return false;
        };
        fnv1a_32(&disk_bytes) == stamp.fnv1a_hash && disk_bytes.len() as u64 == stamp.byte_len
    }
}

pub(crate) fn normalize_tracker_key(path: &Path) -> PathBuf {
    if let Ok(c) = fs::canonicalize(path) {
        return c;
    }
    let mut cur = path;
    let mut tail = Vec::new();
    while let (Some(parent), Some(name)) = (cur.parent(), cur.file_name()) {
        tail.push(name);
        if let Ok(mut c) = fs::canonicalize(parent) {
            for seg in tail.into_iter().rev() {
                c.push(seg);
            }
            return c;
        }
        cur = parent;
    }
    path.to_path_buf()
}

/// Maximum number of spill vault entries retained by `ToolOutputGovernor`.
pub const MAX_SPILL_ENTRIES: usize = 64;
/// Maximum total memory byte budget retained across all spill vault entries (16 MiB).
pub const MAX_SPILL_BYTES: usize = 16 * 1024 * 1024;

/// Structured JSON-preserving governed output from `ToolOutputGovernor::govern_structured`.
#[derive(Debug, Clone)]
pub struct GovernedStructuredOutput {
    pub output_value: Value,
    pub was_truncated: bool,
    pub spill_id: Option<String>,
}

/// Clamps oversized tool outputs to head+tail previews, redacts secrets, and retains full outputs
/// in an entry- AND byte-bounded O(1) `IntrusiveLru` spill vault (eliminating giant-stdout OOM risk).
pub struct ToolOutputGovernor {
    spills: IntrusiveLru<Vec<String>>,
    pub max_chars: usize,
    pub max_lines: usize,
    seq: u64,
}

impl fmt::Debug for ToolOutputGovernor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ToolOutputGovernor")
            .field("spill_count", &self.spills.len())
            .field("spill_bytes", &self.spills.total_bytes())
            .field("max_chars", &self.max_chars)
            .field("max_lines", &self.max_lines)
            .field("seq", &self.seq)
            .finish()
    }
}

impl Default for ToolOutputGovernor {
    fn default() -> Self {
        Self::new()
    }
}

impl ToolOutputGovernor {
    pub fn new() -> Self {
        Self::with_spill_budget(MAX_SPILL_ENTRIES, MAX_SPILL_BYTES)
    }

    pub fn with_spill_budget(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            spills: IntrusiveLru::new(max_entries.max(1), max_bytes.max(1024)),
            max_chars: 16_000,
            max_lines: 250,
            seq: 0,
        }
    }

    pub fn spill_count(&self) -> usize {
        self.spills.len()
    }

    pub fn spill_bytes(&self) -> usize {
        self.spills.total_bytes()
    }

    /// Archives a verbatim oversized prompt into the bounded spillover LRU (`G113`, `G117`) so
    /// the model can inspect any exact original line range via `retrieve_spill_content`.
    pub fn archive_prompt_spill(&mut self, raw_prompt: &str) -> String {
        let redacted = DeterministicSecretRedactor::redact(raw_prompt);
        self.seq += 1;
        let spill_id = format!("prompt_spill_{}", self.seq);
        let owned_lines: Vec<String> = redacted.lines().map(str::to_string).collect();
        let spill_bytes = redacted
            .len()
            .saturating_add(owned_lines.len().saturating_mul(24))
            .max(64);
        self.spills.insert(spill_id.clone(), owned_lines, spill_bytes);
        spill_id
    }

    pub fn govern(&mut self, output: &Value) -> GovernedOutput {
        let raw_unredacted = match output {
            Value::String(s) => s.clone(),
            other => {
                let compact = serde_json::to_string(other).unwrap_or_default();
                if compact.len() > self.max_chars {
                    serde_json::to_string_pretty(other).unwrap_or(compact)
                } else {
                    compact
                }
            }
        };
        let raw = DeterministicSecretRedactor::redact(&raw_unredacted);
        let lines: Vec<&str> = raw.lines().collect();
        if raw.len() <= self.max_chars && lines.len() <= self.max_lines {
            return GovernedOutput {
                output_text: raw,
                was_truncated: false,
                spill_id: None,
            };
        }
        self.seq += 1;
        let spill_id = format!("spill_{}", self.seq);
        let owned_lines: Vec<String> = lines.iter().map(|s| (*s).to_string()).collect();
        let spill_bytes = raw
            .len()
            .saturating_add(owned_lines.len().saturating_mul(24))
            .max(64);
        self.spills.insert(spill_id.clone(), owned_lines, spill_bytes);

        if lines.len() <= 1 && raw.len() > self.max_chars {
            let notice = format!("\n... [output truncated; call retrieve_spill_content with spillId '{spill_id}'] ...");
            let prefix = safe_utf8_prefix(&raw, self.max_chars.saturating_sub(notice.len()));
            return GovernedOutput {
                output_text: format!("{prefix}{notice}"),
                was_truncated: true,
                spill_id: Some(spill_id),
            };
        }

        let head_count = (self.max_lines / 2).max(20).min(lines.len());
        let tail_count = (self.max_lines / 4)
            .max(10)
            .min(lines.len().saturating_sub(head_count));
        let notice = format!("... [output truncated; call retrieve_spill_content with spillId '{spill_id}' to inspect more] ...");
        let mut preview = Vec::with_capacity(head_count + tail_count + 1);
        preview.extend_from_slice(&lines[..head_count]);
        preview.push(notice.as_str());
        if tail_count > 0 {
            preview.extend_from_slice(&lines[lines.len() - tail_count..]);
        }
        let mut joined = preview.join("\n");
        if joined.len() > self.max_chars {
            let keep = self.max_chars.saturating_sub(notice.len() + 1);
            let prefix = safe_utf8_prefix(&joined, keep);
            joined = if prefix.is_empty() {
                safe_utf8_prefix(&notice, self.max_chars).to_string()
            } else {
                format!("{prefix}\n{notice}")
            };
        }
        GovernedOutput {
            output_text: joined,
            was_truncated: true,
            spill_id: Some(spill_id),
        }
    }

    /// Structured JSON-preserving output governor: enforces real line/char caps on inner
    /// multiline text fields (`content`, `stdout`, `stderr`, `tree`, `diff`, `text`) and large
    /// lists (`matches`, `entries`, `files`, `symbols`), archiving REAL unescaped lines for
    /// `retrieve_spill_content` without double-JSON-escaping truncated wire payloads.
    pub fn govern_structured(&mut self, output: &Value) -> GovernedStructuredOutput {
        const INNER_MAX_LINES: usize = 200;
        const INNER_MAX_CHARS: usize = 10_000;
        const MAX_ARRAY_ITEMS: usize = 100;

        if let Some(obj) = output.as_object() {
            for field in ["content", "stdout", "stderr", "tree", "diff", "text"] {
                if let Some(raw_text) = obj.get(field).and_then(Value::as_str) {
                    let redacted = DeterministicSecretRedactor::redact(raw_text);
                    let next_id = format!("spill_{}", self.seq + 1);
                    if let Some((preview, owned)) =
                        crate::plumbing::wire_projection::build_multiline_text_spill_preview(
                            &redacted,
                            &next_id,
                            INNER_MAX_LINES,
                            INNER_MAX_CHARS,
                        )
                    {
                        self.seq += 1;
                        let spill_bytes = redacted.len().saturating_add(owned.len() * 24).max(64);
                        self.spills.insert(next_id.clone(), owned, spill_bytes);
                        let mut updated = obj.clone();
                        updated.insert(field.to_string(), Value::String(preview));
                        updated.insert("truncated".to_string(), Value::Bool(true));
                        let candidate = Value::Object(updated);
                        let ser = DeterministicSecretRedactor::redact(
                            &serde_json::to_string(&candidate).unwrap_or_default(),
                        );
                        if ser.len() <= self.max_chars {
                            let parsed = serde_json::from_str::<Value>(&ser).unwrap_or(candidate);
                            return GovernedStructuredOutput {
                                output_value: parsed,
                                was_truncated: true,
                                spill_id: Some(next_id),
                            };
                        }
                    }
                }
            }
            for arr_key in ["matches", "entries", "files", "symbols"] {
                if let Some(arr) = obj.get(arr_key).and_then(Value::as_array) {
                    if let Some((kept, omitted, owned)) =
                        crate::plumbing::wire_projection::build_array_spill_preview(
                            arr,
                            MAX_ARRAY_ITEMS,
                            INNER_MAX_CHARS,
                            DeterministicSecretRedactor::redact,
                        )
                    {
                        self.seq += 1;
                        let spill_id = format!("spill_{}", self.seq);
                        let spill_bytes: usize =
                            owned.iter().map(|s| s.len() + 24).sum::<usize>().max(64);
                        self.spills.insert(spill_id.clone(), owned, spill_bytes);
                        let mut updated = obj.clone();
                        updated.insert(arr_key.to_string(), Value::Array(kept));
                        updated.insert("truncated".to_string(), Value::Bool(true));
                        updated.insert("omittedItems".to_string(), json!(omitted));
                        let candidate = Value::Object(updated);
                        let ser = DeterministicSecretRedactor::redact(
                            &serde_json::to_string(&candidate).unwrap_or_default(),
                        );
                        if ser.len() <= self.max_chars {
                            let parsed = serde_json::from_str::<Value>(&ser).unwrap_or(candidate);
                            return GovernedStructuredOutput {
                                output_value: parsed,
                                was_truncated: true,
                                spill_id: Some(spill_id),
                            };
                        }
                    }
                }
            }
        }
        let g = self.govern(output);
        let output_value = if g.spill_id.is_none()
            && (g.output_text.starts_with('{') || g.output_text.starts_with('['))
        {
            serde_json::from_str::<Value>(&g.output_text).unwrap_or(Value::String(g.output_text))
        } else {
            Value::String(g.output_text)
        };
        GovernedStructuredOutput {
            output_value,
            was_truncated: g.was_truncated,
            spill_id: g.spill_id,
        }
    }

    pub fn retrieve_spill(
        &self,
        spill_id: &str,
        start_line: usize,
        end_line: Option<usize>,
    ) -> Option<Value> {
        let lines = self.spills.peek(spill_id)?;
        let total = lines.len();
        let start = start_line.max(1);
        let end = end_line.unwrap_or(start.saturating_add(150)).min(total);
        let slice = if start <= total && start <= end && total > 0 {
            lines[start - 1..end].join("\n")
        } else {
            String::new()
        };
        Some(json!({
            "found": true,
            "spillId": spill_id,
            "startLine": start,
            "endLine": end,
            "totalLines": total,
            "content": slice
        }))
    }

    pub fn clear(&mut self) {
        self.spills.clear();
    }
}

/// Detects repetitive identical tool call loops, consecutive tool error spirals, rewrite thrashing,
/// A->B->A content oscillations, redundant unchanged re-read storms, and workspace traversal storms.
#[derive(Debug)]
pub struct ToolLoopBreaker {
    recent_fingerprints: VecDeque<String>,
    tool_error_streaks: HashMap<String, usize>,
    pub max_identical_calls: usize,
    pub max_consecutive_tool_errors: usize,
    pub anti_thrash: AntiThrashTracker,
}

impl Default for ToolLoopBreaker {
    fn default() -> Self {
        Self {
            recent_fingerprints: VecDeque::with_capacity(16),
            tool_error_streaks: HashMap::new(),
            max_identical_calls: 3,
            max_consecutive_tool_errors: 3,
            anti_thrash: AntiThrashTracker::default(),
        }
    }
}

fn error_spiral_key(canonical: &str, args: &Map<String, Value>) -> String {
    if let Some(act) = args
        .get("action")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return format!("{canonical}:{}", act.to_ascii_lowercase());
    }
    if let Some(path) = args
        .get("path")
        .or_else(|| args.get("target_file"))
        .or_else(|| args.get("targetPath"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return format!("{canonical}:{path}");
    }
    canonical.to_string()
}

impl ToolLoopBreaker {
    pub extern "Rust" fn reset(&mut self) {
        self.recent_fingerprints.clear();
        self.tool_error_streaks.clear();
        self.anti_thrash.reset();
    }

    /// Records the execution outcome of a tool call so repeated schema/validation/permission
    /// failures on the same `(tool, action)` trip an immediate error-spiral circuit breaker even
    /// when the model tweaks arguments or interleaves read-only tools between retries.
    pub fn record_tool_outcome(
        &mut self,
        tool_name: &str,
        args: &Map<String, Value>,
        succeeded: bool,
    ) {
        let key = error_spiral_key(canonical_tool_name(tool_name), args);
        if succeeded {
            self.tool_error_streaks.remove(&key);
        } else {
            let entry = self.tool_error_streaks.entry(key).or_insert(0);
            *entry = entry.saturating_add(1);
        }
    }

    /// Clears accumulated call-fingerprint history after a verified non-no-op workspace mutation
    /// so legitimate `edit -> verify/re-inspect` cycles (e.g., repeated `cargo test` or `grep_search`
    /// after distinct file edits) never trigger false-positive loop-breaker refusals.
    /// Genuine stuck identical loops (no intervening real mutation) and A->B->A->B state cycles
    /// remain caught immediately.
    pub fn on_real_workspace_mutation(&mut self, clear_all_reads: bool) {
        self.recent_fingerprints.clear();
        self.tool_error_streaks.clear();
        if clear_all_reads {
            self.anti_thrash.clear_all_read_tracking();
        }
    }

    pub fn record_and_check(
        &mut self,
        tool_name: &str,
        args: &Map<String, Value>,
        soft_mode: bool,
    ) -> Result<(), String> {
        let canon = canonical_tool_name(tool_name);
        let spiral_key = error_spiral_key(canon, args);
        let err_streak = self.tool_error_streaks.get(&spiral_key).copied().unwrap_or(0);
        if self.max_consecutive_tool_errors > 0 && err_streak >= self.max_consecutive_tool_errors {
            return Err(format!(
                "Error-spiral circuit breaker: '{spiral_key}' failed {err_streak} consecutive times without succeeding. Do NOT retry the same failing call with tweaked arguments — inspect the exact error schema, switch strategy, or report the blocker."
            ));
        }
        let fp = format!(
            "{canon}:{}",
            serde_json::to_string(args).unwrap_or_default()
        );
        if self.recent_fingerprints.len() >= 16 {
            self.recent_fingerprints.pop_front();
        }
        self.recent_fingerprints.push_back(fp.clone());
        let identical = self
            .recent_fingerprints
            .iter()
            .filter(|&x| x == &fp)
            .count();
        let consecutive_tail = self
            .recent_fingerprints
            .iter()
            .rev()
            .take_while(|&x| x == &fp)
            .count();
        // Guard against spinning on the SAME `bot_coordinate` action with varying filler arguments
        // without doing any edits/verification, while permitting legitimate multi-action sequences
        // (e.g., arbiter_status -> claim_files -> post_contract -> cas_snapshot -> arbiter_signoff)
        // AND legitimate multi-specialist fan-out (`pm_handoff` / `enqueue_job` / `dispatch_job` /
        // `assign_task` / `post_contract` / `claim_files`) targeting distinct bots or workstreams.
        if canon == "bot_coordinate" {
            let cur_action = args
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or("read_blackboard")
                .trim()
                .to_ascii_lowercase();
            let same_action_prefix = format!("bot_coordinate:{cur_action}");
            let is_fanout_action = matches!(
                cur_action.as_str(),
                "pm_handoff"
                    | "enqueue_job"
                    | "dispatch_job"
                    | "assign_task"
                    | "post_contract"
                    | "claim_files"
            );
            let extract_fanout_target = |v: &Value| -> String {
                let target = v
                    .get("targetBotId")
                    .or_else(|| v.get("target_bot_id"))
                    .or_else(|| v.get("botId"))
                    .or_else(|| v.get("bot_id"))
                    .or_else(|| v.get("toBot"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                let title = v
                    .get("title")
                    .or_else(|| v.get("workstreamId"))
                    .or_else(|| v.get("workstream_id"))
                    .or_else(|| v.get("phaseId"))
                    .or_else(|| v.get("phase_id"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                let files = v
                    .get("ownedFiles")
                    .or_else(|| v.get("owned_files"))
                    .or_else(|| v.get("paths"))
                    .map(|f| f.to_string())
                    .unwrap_or_default();
                format!("{target}|{title}|{files}")
            };
            let cur_target = extract_fanout_target(&Value::Object(args.clone()));
            let mut streak = 0usize;
            let mut same_target_streak = 0usize;
            let mut tail_broken = false;
            let mut window_same_action = 0usize;
            for entry in self.recent_fingerprints.iter().rev() {
                if let Some(rest) = entry.strip_prefix("bot_coordinate:") {
                    let parsed = serde_json::from_str::<Value>(rest).ok();
                    let act = parsed
                        .as_ref()
                        .and_then(|v| v.get("action").and_then(Value::as_str).map(|s| s.trim().to_ascii_lowercase()))
                        .unwrap_or_else(|| "read_blackboard".to_string());
                    if act == cur_action {
                        window_same_action += 1;
                        if !tail_broken {
                            streak += 1;
                            if is_fanout_action {
                                let prev_target = parsed.as_ref().map(extract_fanout_target).unwrap_or_default();
                                if prev_target == cur_target {
                                    same_target_streak += 1;
                                }
                            }
                        }
                        continue;
                    }
                }
                tail_broken = true;
            }
            let tripped = if is_fanout_action {
                same_target_streak >= 5 || streak >= 12
            } else {
                streak >= 5 || window_same_action >= 6
            };
            if tripped {
                return Err(format!(
                    "Loop breaker triggered: '{same_action_prefix}' called {window_same_action} times ({streak} consecutive) without edits or verification. Fix the schema/arguments or proceed directly to your implementation / final summary."
                ));
            }
        }
        let hard_ceiling = (self.max_identical_calls + 1).max(4);
        if (!soft_mode && identical >= self.max_identical_calls)
            || consecutive_tail >= hard_ceiling
            || identical > hard_ceiling
        {
            return Err(format!(
                "Loop breaker triggered: tool '{tool_name}' called {identical} times ({consecutive_tail} consecutive) with identical arguments"
            ));
        }
        Ok(())
    }
}
