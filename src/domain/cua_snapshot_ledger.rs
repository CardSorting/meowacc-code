// [LAYER: DOMAIN]
//! Pure domain Computer-Use snapshot token ledger, monotonic UI tree revision tracker,
//! bounded screenshot capture registry, and incremental AX diff engine (0% I/O, <= 3 structs).
//! Salvaged & superseded from `distilled-cua/driver/state.rs` with bounded byte-budget eviction.

use crate::domain::types::computer_use_types::UiElement;
use crate::plumbing::cua_focus_trap::FocusTrapState;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

#[derive(Debug, Clone, PartialEq, Eq)]
enum RevisionDigest {
    Sha256([u8; 32]),
    Tag(String),
}

#[inline]
fn normalize_scope_key_cow(scope_key: &str) -> Cow<'_, str> {
    let trimmed = scope_key.trim();
    if trimmed.bytes().all(|b| !b.is_ascii_uppercase()) {
        Cow::Borrowed(trimmed)
    } else {
        Cow::Owned(trimmed.to_ascii_lowercase())
    }
}

pub const SNAPSHOT_LRU_CAP_PER_WINDOW: usize = 8;
pub const MAX_SNAPSHOT_LANES: usize = 64;
pub const RETIRED_SNAPSHOT_MEMORY: usize = 256;
pub const CAPTURE_REGISTRY_MAX_COUNT: usize = 32;
pub const CAPTURE_REGISTRY_MAX_BYTES: usize = 16 * 1024 * 1024;
pub const REVISION_WINDOW_CAP: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum CuaTokenError {
    InvalidFormat,
    UnknownSnapshot,
    ElementNotFound,
    Stale { current_snapshots: Vec<String> },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CuaStoredSnapshot {
    pub snapshot_id: String,
    pub session_id: String,
    pub pid: u32,
    pub window_id: String,
    pub ui_tree_revision: u64,
    pub elements: Vec<UiElement>,
    pub element_tokens: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CuaCaptureRecord {
    pub capture_id: String,
    #[serde(default)]
    pub scope_key: String,
    pub pid: Option<u32>,
    pub window_id: Option<String>,
    pub png_bytes: Vec<u8>,
    pub encoded_width: u32,
    pub encoded_height: u32,
    pub native_width: f64,
    pub native_height: f64,
    pub origin_x: f64,
    pub origin_y: f64,
}

impl CuaCaptureRecord {
    /// Projects screenshot pixel coordinates back to 1x logical native display coordinates.
    pub fn screenshot_to_native(&self, px_x: f64, px_y: f64) -> (f64, f64) {
        let sx = self.native_width / (self.encoded_width.max(1) as f64);
        let sy = self.native_height / (self.encoded_height.max(1) as f64);
        (self.origin_x + px_x * sx, self.origin_y + px_y * sy)
    }
}

/// Authoritative snapshot/token/revision/capture ledger enforcing staleness fencing and bounded RAM.
#[derive(Default)]
pub struct CuaSnapshotLedger {
    next_snapshot_seq: u32,
    next_revision: u64,
    next_capture_seq: u64,
    lanes: HashMap<(String, String), VecDeque<CuaStoredSnapshot>>,
    lane_order: VecDeque<(String, String)>,
    retired_order: VecDeque<String>,
    retired_set: HashSet<String>,
    revisions: BTreeMap<(u32, String), (RevisionDigest, u64)>,
    captures: HashMap<String, CuaCaptureRecord>,
    capture_order: VecDeque<String>,
    capture_total_bytes: usize,
    active_browser_surfaces: HashMap<String, (String, String, u64)>,
    active_focus_traps: HashMap<String, FocusTrapState>,
}

impl CuaSnapshotLedger {
    pub fn new() -> Self {
        Self::default()
    }

    fn compute_elements_digest(elements: &[UiElement]) -> [u8; 32] {
        let mut h = Sha256::new();
        for el in elements {
            h.update(el.id.as_bytes());
            h.update(b"|");
            h.update(el.role.as_bytes());
            h.update(b"|");
            h.update(el.label.as_bytes());
            h.update(b"|");
            h.update(el.value.as_bytes());
            h.update(b"|");
            h.update([u8::from(el.enabled), u8::from(el.focused)]);
            for coord in el.bounds {
                h.update(coord.to_le_bytes());
            }
        }
        h.finalize().into()
    }

    /// Records a fresh window observation, mints `s<8hex>:<idx>` element tokens, updates the
    /// monotonic `ui_tree_revision` ONLY when element topology/values changed, and optionally
    /// returns an O(N) incremental diff `(changed_indices, removed_tokens, is_incremental)`.
    pub fn record_snapshot(
        &mut self,
        session_id: &str,
        pid: u32,
        window_id: &str,
        elements: Vec<UiElement>,
        since_latest: bool,
    ) -> (CuaStoredSnapshot, Vec<usize>, Vec<String>, bool) {
        self.next_snapshot_seq = self.next_snapshot_seq.wrapping_add(1).max(1);
        let snapshot_id = format!("s{:08x}", self.next_snapshot_seq);
        let tokens: Vec<String> = (0..elements.len())
            .map(|idx| format!("{snapshot_id}:{idx}"))
            .collect();

        let digest = RevisionDigest::Sha256(Self::compute_elements_digest(&elements));
        let rev_key = (pid, window_id.to_string());
        let ui_tree_revision = if let Some((prev_digest, prev_rev)) = self.revisions.get(&rev_key) {
            if prev_digest == &digest {
                *prev_rev
            } else {
                self.next_revision += 1;
                let r = self.next_revision;
                self.revisions.insert(rev_key, (digest, r));
                r
            }
        } else {
            if self.revisions.len() >= REVISION_WINDOW_CAP {
                if let Some(oldest) = self.revisions.keys().next().cloned() {
                    self.revisions.remove(&oldest);
                }
            }
            self.next_revision += 1;
            let r = self.next_revision;
            self.revisions.insert(rev_key, (digest, r));
            r
        };

        let lane_key = (session_id.to_string(), window_id.to_string());

        // Compute O(N) incremental diff directly against `lane.back()` BEFORE pushing the new snapshot
        // (eliminates the redundant 3rd full `Vec<UiElement>` copy previously stored in `last_elements`!).
        let (changed_indices, removed_tokens, incremental) = if since_latest {
            if let Some(prev_snap) = self.lanes.get(&lane_key).and_then(VecDeque::back) {
                let cur_ids: HashSet<(&str, &str)> = elements
                    .iter()
                    .map(|e| (e.id.as_str(), e.role.as_str()))
                    .collect();
                let removed: Vec<String> = prev_snap
                    .element_tokens
                    .iter()
                    .zip(prev_snap.elements.iter())
                    .filter(|(_, p)| !cur_ids.contains(&(p.id.as_str(), p.role.as_str())))
                    .map(|(tok, _)| tok.clone())
                    .collect();
                type ElementKey<'a> = (&'a str, &'a str, &'a str, &'a str, bool, bool, [i32; 4]);
                let prev_exact: HashSet<ElementKey<'_>> = prev_snap
                    .elements
                    .iter()
                    .map(|p| {
                        (
                            p.id.as_str(),
                            p.role.as_str(),
                            p.label.as_str(),
                            p.value.as_str(),
                            p.enabled,
                            p.focused,
                            p.bounds,
                        )
                    })
                    .collect();
                let changed: Vec<usize> = elements
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| {
                        !prev_exact.contains(&(
                            c.id.as_str(),
                            c.role.as_str(),
                            c.label.as_str(),
                            c.value.as_str(),
                            c.enabled,
                            c.focused,
                            c.bounds,
                        ))
                    })
                    .map(|(i, _)| i)
                    .collect();
                (changed, removed, true)
            } else {
                ((0..elements.len()).collect(), Vec::new(), false)
            }
        } else {
            ((0..elements.len()).collect(), Vec::new(), false)
        };

        let stored = CuaStoredSnapshot {
            snapshot_id,
            session_id: session_id.to_string(),
            pid,
            window_id: window_id.to_string(),
            ui_tree_revision,
            elements,
            element_tokens: tokens,
        };

        if !self.lanes.contains_key(&lane_key) {
            while self.lanes.len() >= MAX_SNAPSHOT_LANES {
                if let Some(oldest_lane) = self.lane_order.pop_front() {
                    self.lanes.remove(&oldest_lane);
                } else {
                    break;
                }
            }
            self.lane_order.push_back(lane_key.clone());
        }
        let lane = self.lanes.entry(lane_key).or_default();
        if lane.len() >= SNAPSHOT_LRU_CAP_PER_WINDOW {
            if let Some(evicted) = lane.pop_front() {
                if self.retired_order.len() >= RETIRED_SNAPSHOT_MEMORY {
                    if let Some(old_ret) = self.retired_order.pop_front() {
                        self.retired_set.remove(&old_ret);
                    }
                }
                self.retired_set.insert(evicted.snapshot_id.clone());
                self.retired_order.push_back(evicted.snapshot_id);
            }
        }
        lane.push_back(stored.clone());

        (stored, changed_indices, removed_tokens, incremental)
    }

    /// Zero-snapshot-clone token resolution returning only `(pid, window_id, UiElement)`
    /// without deep-cloning all elements & element tokens of the containing `CuaStoredSnapshot`.
    pub fn resolve_token_metadata(
        &self,
        session_id: &str,
        token: &str,
    ) -> Result<(u32, String, UiElement), CuaTokenError> {
        let (snap_id, idx_str) = token.split_once(':').ok_or(CuaTokenError::InvalidFormat)?;
        if !snap_id.starts_with('s')
            || snap_id.len() != 9
            || !snap_id[1..].bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(CuaTokenError::InvalidFormat);
        }
        let idx: usize = idx_str.parse().map_err(|_| CuaTokenError::InvalidFormat)?;
        for ((sess, _), lane) in &self.lanes {
            if sess != session_id {
                continue;
            }
            if let Some(snap) = lane.iter().find(|s| s.snapshot_id == snap_id) {
                let el = snap
                    .elements
                    .get(idx)
                    .cloned()
                    .ok_or(CuaTokenError::ElementNotFound)?;
                return Ok((snap.pid, snap.window_id.clone(), el));
            }
        }
        if self.retired_set.contains(snap_id) {
            let current: Vec<String> = self
                .lanes
                .iter()
                .filter(|((s, _), _)| s == session_id)
                .filter_map(|(_, q)| q.back().map(|s| s.snapshot_id.clone()))
                .collect();
            return Err(CuaTokenError::Stale {
                current_snapshots: current,
            });
        }
        Err(CuaTokenError::UnknownSnapshot)
    }

    /// Resolves an opaque `s<8hex>:<idx>` token strictly within `session_id`, distinguishing
    /// malformed tokens, retired/stale snapshots (returning `current_snapshots`), and unknown IDs.
    pub fn resolve_token(
        &self,
        session_id: &str,
        token: &str,
    ) -> Result<(CuaStoredSnapshot, UiElement), CuaTokenError> {
        let (snap_id, idx_str) = token.split_once(':').ok_or(CuaTokenError::InvalidFormat)?;
        if !snap_id.starts_with('s')
            || snap_id.len() != 9
            || !snap_id[1..].bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(CuaTokenError::InvalidFormat);
        }
        let idx: usize = idx_str.parse().map_err(|_| CuaTokenError::InvalidFormat)?;
        for ((sess, _), lane) in &self.lanes {
            if sess != session_id {
                continue;
            }
            if let Some(snap) = lane.iter().find(|s| s.snapshot_id == snap_id) {
                let el = snap
                    .elements
                    .get(idx)
                    .cloned()
                    .ok_or(CuaTokenError::ElementNotFound)?;
                return Ok((snap.clone(), el));
            }
        }
        if self.retired_set.contains(snap_id) {
            let current: Vec<String> = self
                .lanes
                .iter()
                .filter(|((s, _), _)| s == session_id)
                .filter_map(|(_, q)| q.back().map(|s| s.snapshot_id.clone()))
                .collect();
            return Err(CuaTokenError::Stale {
                current_snapshots: current,
            });
        }
        Err(CuaTokenError::UnknownSnapshot)
    }

    pub fn check_revision(
        &self,
        pid: u32,
        window_id: &str,
        expected_rev: u64,
    ) -> Result<(), &'static str> {
        match self.revisions.get(&(pid, window_id.to_string())) {
            None => Err("unknown_window"),
            Some((_, current)) if *current != expected_rev => Err("changed"),
            Some(_) => Ok(()),
        }
    }

    pub fn current_revision(&self, pid: u32, window_id: &str) -> Option<u64> {
        self.revisions
            .get(&(pid, window_id.to_string()))
            .map(|(_, r)| *r)
    }

    /// Tenant-aware revision lookup: prefers the latest snapshot revision observed within
    /// `session_id` (or its active browser surface) before falling back to shared physical window
    /// revision (`current_revision_any_pid`), preventing cross-scope revision pollution.
    pub fn current_revision_for_scope(&self, session_id: &str, window_id: &str) -> Option<u64> {
        let scope_cow = normalize_scope_key_cow(session_id);
        if let Some((surf_id, _, rev)) = self.active_browser_surfaces.get(scope_cow.as_ref()) {
            if surf_id == window_id && *rev > 0 {
                return Some(*rev);
            }
        }
        let lane_rev = self
            .lanes
            .iter()
            .filter(|((sess, win), _)| sess.eq_ignore_ascii_case(scope_cow.as_ref()) && win == window_id)
            .filter_map(|(_, q)| q.back().map(|s| s.ui_tree_revision))
            .max();
        lane_rev.or_else(|| self.current_revision_any_pid(window_id))
    }

    /// Resolves the highest monotonic revision recorded for `window_id` across any native `pid`,
    /// preventing `pid=0` queries from returning stale `0` for live macOS apps (`pid > 0`).
    pub fn current_revision_any_pid(&self, window_id: &str) -> Option<u64> {
        self.revisions
            .iter()
            .filter(|((_, w), _)| w == window_id)
            .map(|(_, (_, r))| *r)
            .max()
    }

    /// Advances monotonic revision for a browser/web surface whenever its `state_hash` changes.
    pub fn record_surface_digest(&mut self, pid: u32, surface_id: &str, digest: &str) -> u64 {
        if digest.is_empty() {
            return self.current_revision(pid, surface_id).unwrap_or(0);
        }
        let rev_key = (pid, surface_id.to_string());
        if let Some((prev_digest, prev_rev)) = self.revisions.get(&rev_key) {
            if matches!(prev_digest, RevisionDigest::Tag(s) if s == digest) {
                return *prev_rev;
            }
        } else if self.revisions.len() >= REVISION_WINDOW_CAP {
            if let Some(oldest) = self.revisions.keys().next().cloned() {
                self.revisions.remove(&oldest);
            }
        }
        self.next_revision = self.next_revision.saturating_add(1);
        let r = self.next_revision;
        self.revisions.insert(rev_key, (RevisionDigest::Tag(digest.to_string()), r));
        r
    }

    /// Purges snapshot lanes and captures belonging to evicted/swept tenant scopes (zero leak).
    pub fn purge_orphaned_scopes(
        &mut self,
        retained_project_ids: &BTreeSet<String>,
        retained_thread_keys: &BTreeSet<String>,
    ) -> usize {
        let keep = |scope: &str| -> bool {
            if let Some(pid) = scope.strip_prefix("project:") {
                retained_project_ids.iter().any(|r| r.eq_ignore_ascii_case(pid))
            } else if let Some(dk) = scope.strip_prefix("direct:") {
                retained_thread_keys.iter().any(|r| r.eq_ignore_ascii_case(dk))
            } else {
                true
            }
        };
        let before = self.lanes.len();
        self.lanes.retain(|(sess, _), _| keep(sess));
        self.lane_order.retain(|(sess, _)| keep(sess));
        self.active_browser_surfaces.retain(|scope, _| keep(scope));
        self.active_focus_traps.retain(|scope, _| keep(scope));
        let mut removed_caps = Vec::new();
        for (cid, cap) in &self.captures {
            if !cap.scope_key.is_empty() && !keep(&cap.scope_key) {
                removed_caps.push(cid.clone());
            }
        }
        for cid in removed_caps {
            if let Some(ev) = self.captures.remove(&cid) {
                self.capture_total_bytes = self.capture_total_bytes.saturating_sub(ev.png_bytes.len());
            }
            self.capture_order.retain(|id| id != &cid);
        }
        before.saturating_sub(self.lanes.len())
    }

    /// Returns a capture only if it is unscoped or belongs strictly to `scope_key` (zero tenant leak).
    pub fn get_capture_for_scope(&self, capture_id: &str, scope_key: &str) -> Option<&CuaCaptureRecord> {
        let rec = self.captures.get(capture_id)?;
        if rec.scope_key.is_empty() || rec.scope_key.eq_ignore_ascii_case(scope_key) {
            Some(rec)
        } else {
            None
        }
    }

    /// Inserts a capture while enforcing both count (`<= 32`) and byte-budget (`<= 16 MiB`) caps.
    pub fn record_capture(&mut self, mut rec: CuaCaptureRecord) -> CuaCaptureRecord {
        if rec.capture_id.is_empty() {
            self.next_capture_seq += 1;
            rec.capture_id = format!("cap_{:08x}", self.next_capture_seq);
        }
        let incoming_len = rec.png_bytes.len();
        while self.capture_order.len() >= CAPTURE_REGISTRY_MAX_COUNT
            || (self.capture_total_bytes.saturating_add(incoming_len) > CAPTURE_REGISTRY_MAX_BYTES
                && !self.capture_order.is_empty())
        {
            if let Some(ev_id) = self.capture_order.pop_front() {
                if let Some(ev) = self.captures.remove(&ev_id) {
                    self.capture_total_bytes =
                        self.capture_total_bytes.saturating_sub(ev.png_bytes.len());
                }
            }
        }
        self.capture_total_bytes = self.capture_total_bytes.saturating_add(incoming_len);
        self.capture_order.push_back(rec.capture_id.clone());
        self.captures.insert(rec.capture_id.clone(), rec.clone());
        rec
    }

    pub fn get_capture(&self, capture_id: &str) -> Option<&CuaCaptureRecord> {
        self.captures.get(capture_id)
    }

    pub fn latest_capture_for(&self, pid: u32, window_id: &str) -> Option<&CuaCaptureRecord> {
        self.capture_order.iter().rev().find_map(|id| {
            let rec = self.captures.get(id)?;
            (rec.pid == Some(pid) && rec.window_id.as_deref() == Some(window_id)).then_some(rec)
        })
    }

    pub fn capture_count(&self) -> usize {
        self.captures.len()
    }

    /// Records the latest observed active browser `(surface_id, url, ui_rev)` for a tenant scope
    /// so subsequent `click`/`fill` actions without an explicit `url` resolve the exact same surface.
    pub fn record_active_browser_surface(
        &mut self,
        scope_key: &str,
        surface_id: String,
        url: String,
        ui_rev: u64,
    ) {
        let key = scope_key.trim().to_ascii_lowercase();
        if key.is_empty() || surface_id.is_empty() {
            return;
        }
        if !self.active_browser_surfaces.contains_key(&key)
            && self.active_browser_surfaces.len() >= MAX_SNAPSHOT_LANES
        {
            if let Some(evict) = self
                .active_browser_surfaces
                .keys()
                .find(|k| k.as_str() != "workspace:global")
                .cloned()
            {
                self.active_browser_surfaces.remove(&evict);
            }
        }
        self.active_browser_surfaces
            .insert(key, (surface_id, url, ui_rev));
    }

    /// Returns the last observed active browser `(surface_id, url, ui_rev)` for `scope_key`.
    pub fn active_browser_surface(&self, scope_key: &str) -> Option<&(String, String, u64)> {
        let key = normalize_scope_key_cow(scope_key);
        self.active_browser_surfaces.get(key.as_ref())
    }

    /// Updates or clears the latest active `FocusTrapState` for `scope_key`, preserving
    /// `blocked_attempts` when the same modal label/kind remains active across re-observations.
    pub fn record_active_focus_trap(&mut self, scope_key: &str, trap: Option<FocusTrapState>) {
        let key = scope_key.trim().to_ascii_lowercase();
        if key.is_empty() {
            return;
        }
        match trap.filter(|t| t.active) {
            Some(mut active_trap) => {
                if let Some(prev) = self.active_focus_traps.get(&key) {
                    if prev.kind == active_trap.kind && prev.label == active_trap.label {
                        active_trap.blocked_attempts =
                            active_trap.blocked_attempts.max(prev.blocked_attempts);
                    }
                } else if self.active_focus_traps.len() >= MAX_SNAPSHOT_LANES {
                    if let Some(evict) = self
                        .active_focus_traps
                        .keys()
                        .find(|k| k.as_str() != "workspace:global")
                        .cloned()
                    {
                        self.active_focus_traps.remove(&evict);
                    }
                }
                self.active_focus_traps.insert(key, active_trap);
            }
            None => {
                self.active_focus_traps.remove(&key);
            }
        }
    }

    /// Returns the currently active `FocusTrapState` for `scope_key` (if any).
    pub fn active_focus_trap(&self, scope_key: &str) -> Option<&FocusTrapState> {
        let key = normalize_scope_key_cow(scope_key);
        self.active_focus_traps.get(key.as_ref()).filter(|t| t.active)
    }

    /// Increments `blocked_attempts` on the active focus trap for `scope_key` and returns a clone.
    pub fn record_focus_trap_blocked_attempt(&mut self, scope_key: &str) -> Option<FocusTrapState> {
        let key = normalize_scope_key_cow(scope_key);
        let trap = self.active_focus_traps.get_mut(key.as_ref())?;
        if !trap.active {
            return None;
        }
        trap.blocked_attempts = trap.blocked_attempts.saturating_add(1);
        Some(trap.clone())
    }

    pub fn capture_total_bytes(&self) -> usize {
        self.capture_total_bytes
    }
}
