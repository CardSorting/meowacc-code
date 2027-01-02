// [LAYER: DOMAIN]
//! Bounded Generational Ephemeral Trace Nursery (`0%` I/O, `<= 3` structs):
//! - Holds short-lived raw sensory/probe traces strictly inside a `4`-slot / `256 KiB` nursery.
//! - Immediately supersedes prior raw traces on the same `(tool, surface_key)` and tosses
//!   expired traces (`current_round >= expires_at_round`) in O(1), reclaiming RAM & tokens fast.
//! - Preserves an `8`-slot distilled `EphemeralTraceDigest` fast-digest ring so agents stay
//!   fully oriented (URL, `stateHash`, `focusTrap`, `activeFocus`, top controls/files) without
//!   triggering rapid redundant recalls!

use crate::plumbing::ephemeral_trace::{render_tossed_tool_envelope, EphemeralTraceDigest};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

pub const MAX_EPHEMERAL_RAW_ENTRIES: usize = 4;
pub const MAX_EPHEMERAL_RAW_BYTES: usize = 256 * 1024;
pub const MAX_EPHEMERAL_DIGESTS: usize = 8;
const MAX_PATHWAY_HIT_KEYS: usize = 32;

/// Struct 1: One short-lived raw trace slot inside the generational nursery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EphemeralNurseryEntry {
    pub tool_call_id: String,
    pub tool_name: String,
    pub surface_key: String,
    pub raw_bytes: usize,
    pub created_round: u64,
    pub expires_at_round: u64,
    pub compact_envelope: String,
}

/// Struct 2: Live telemetry snapshot for the Ephemeral Trace Pathway.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct EphemeralTraceStats {
    pub active_raw_entries: usize,
    pub active_raw_bytes: usize,
    pub active_digests_count: usize,
    pub total_ingested: u64,
    pub total_tossed: u64,
    pub total_superseded: u64,
    pub total_bytes_reclaimed: u64,
    pub rapid_recalls_avoided: u64,
    #[serde(default)]
    pub zero_compute_short_circuits: u64,
    #[serde(default)]
    pub pathway_hits: BTreeMap<String, u64>,
}

/// Struct 3: Bounded per-session Ephemeral Trace Nursery (zero cross-session leak).
#[derive(Debug, Clone, Default)]
pub struct EphemeralTraceNursery {
    raw_entries: VecDeque<EphemeralNurseryEntry>,
    active_raw_bytes: usize,
    digests: VecDeque<EphemeralTraceDigest>,
    last_mutating_round: u64,
    active_focus_trap_directive: Option<String>,
    pathway_hits: BTreeMap<String, u64>,
    total_ingested: u64,
    total_tossed: u64,
    total_superseded: u64,
    total_bytes_reclaimed: u64,
    rapid_recalls_avoided: u64,
    zero_compute_short_circuits: u64,
}

impl EphemeralTraceNursery {
    pub fn new() -> Self {
        Self::default()
    }

    /// Ingests a newly captured ephemeral trace, immediately superseding any prior raw trace
    /// on the same `(tool_name, surface_key)` and enforcing hard `4`-slot / `256 KiB` RAM bounds.
    /// Returns `(tool_call_id, compact_envelope)` pairs that MUST be tossed immediately from
    /// active `SessionStore.messages`.
    #[allow(clippy::too_many_arguments)]
    pub fn ingest(
        &mut self,
        current_round: u64,
        tool_call_id: String,
        tool_name: String,
        surface_key: String,
        ttl_rounds: u8,
        raw_bytes: usize,
        digest: EphemeralTraceDigest,
    ) -> Vec<(String, String)> {
        self.total_ingested = self.total_ingested.saturating_add(1);
        let mut digest = digest;
        if digest.ingested_round == 0 {
            digest.ingested_round = current_round;
        }
        let compact_envelope = render_tossed_tool_envelope(&digest);

        // Upsert compact digest in the bounded fast-digest ring (zero duplicate surface entries).
        self.digests.retain(|d| !(d.tool == digest.tool && d.surface_key == digest.surface_key));
        self.digests.push_back(digest);
        while self.digests.len() > MAX_EPHEMERAL_DIGESTS {
            self.digests.pop_front();
        }

        let mut to_toss: Vec<(String, String)> = Vec::new();

        // 1. Immediately supersede any older raw entry on the exact same (tool, surface_key).
        let mut kept = VecDeque::with_capacity(self.raw_entries.len());
        while let Some(existing) = self.raw_entries.pop_front() {
            if existing.tool_name == tool_name && existing.surface_key == surface_key {
                self.active_raw_bytes = self.active_raw_bytes.saturating_sub(existing.raw_bytes);
                let saved = existing.raw_bytes.saturating_sub(existing.compact_envelope.len());
                self.total_bytes_reclaimed = self.total_bytes_reclaimed.saturating_add(saved as u64);
                self.total_tossed = self.total_tossed.saturating_add(1);
                self.total_superseded = self.total_superseded.saturating_add(1);
                to_toss.push((existing.tool_call_id, existing.compact_envelope));
            } else {
                kept.push_back(existing);
            }
        }
        self.raw_entries = kept;

        // 2. Enforce hard nursery count & RAM byte ceilings before inserting new raw slot.
        while self.raw_entries.len() >= MAX_EPHEMERAL_RAW_ENTRIES
            || (self.active_raw_bytes.saturating_add(raw_bytes) > MAX_EPHEMERAL_RAW_BYTES
                && !self.raw_entries.is_empty())
        {
            if let Some(evicted) = self.raw_entries.pop_front() {
                self.active_raw_bytes = self.active_raw_bytes.saturating_sub(evicted.raw_bytes);
                let saved = evicted.raw_bytes.saturating_sub(evicted.compact_envelope.len());
                self.total_bytes_reclaimed = self.total_bytes_reclaimed.saturating_add(saved as u64);
                self.total_tossed = self.total_tossed.saturating_add(1);
                to_toss.push((evicted.tool_call_id, evicted.compact_envelope));
            }
        }

        let ttl = (ttl_rounds.max(1)) as u64;
        self.active_raw_bytes = self.active_raw_bytes.saturating_add(raw_bytes);
        self.raw_entries.push_back(EphemeralNurseryEntry {
            tool_call_id,
            tool_name,
            surface_key,
            raw_bytes,
            created_round: current_round,
            expires_at_round: current_round.saturating_add(ttl),
            compact_envelope,
        });

        to_toss
    }

    /// Sweeps all raw ephemeral entries whose short TTL elapsed (`current_round >= expires_at_round`),
    /// returning `(tool_call_id, compact_envelope)` replacements for O(1) prompt & RAM reclamation.
    pub fn sweep_expired(&mut self, current_round: u64) -> Vec<(String, String)> {
        let mut to_toss = Vec::new();
        let mut kept = VecDeque::with_capacity(self.raw_entries.len());
        while let Some(entry) = self.raw_entries.pop_front() {
            if current_round >= entry.expires_at_round {
                self.active_raw_bytes = self.active_raw_bytes.saturating_sub(entry.raw_bytes);
                let saved = entry.raw_bytes.saturating_sub(entry.compact_envelope.len());
                self.total_bytes_reclaimed = self.total_bytes_reclaimed.saturating_add(saved as u64);
                self.total_tossed = self.total_tossed.saturating_add(1);
                to_toss.push((entry.tool_call_id, entry.compact_envelope));
            } else {
                kept.push_back(entry);
            }
        }
        self.raw_entries = kept;
        to_toss
    }

    /// Prefix-KV-cache-safe mid-turn sweeper: immediately tosses expired CUA sensory traces
    /// (multi-KB DOM/AX/screenshots) and oversized probes (`>= min_toss_bytes`) or when nursery
    /// pressure exceeds `pressure_bytes`, while deferring tiny coding probes (`list_dir`, `grep_search`)
    /// until turn-end/compaction so historical `Role::Tool` messages remain 100% append-only!
    pub fn sweep_expired_kv_safe(
        &mut self,
        current_round: u64,
        min_toss_bytes: usize,
        pressure_bytes: usize,
    ) -> Vec<(String, String)> {
        let under_pressure = self.active_raw_bytes >= pressure_bytes;
        let mut to_toss = Vec::new();
        let mut kept = VecDeque::with_capacity(self.raw_entries.len());
        while let Some(entry) = self.raw_entries.pop_front() {
            let is_cua = crate::plumbing::cua_context_budget::is_cua_wire_tool(&entry.tool_name);
            let eligible = is_cua || entry.raw_bytes >= min_toss_bytes || under_pressure;
            if current_round >= entry.expires_at_round && eligible {
                self.active_raw_bytes = self.active_raw_bytes.saturating_sub(entry.raw_bytes);
                let saved = entry.raw_bytes.saturating_sub(entry.compact_envelope.len());
                self.total_bytes_reclaimed = self.total_bytes_reclaimed.saturating_add(saved as u64);
                self.total_tossed = self.total_tossed.saturating_add(1);
                to_toss.push((entry.tool_call_id, entry.compact_envelope));
            } else {
                kept.push_back(entry);
            }
        }
        self.raw_entries = kept;
        to_toss
    }

    /// Tosses ALL currently live raw ephemeral entries immediately (e.g. during compaction)
    /// while preserving the tiny fast-digest strip so the next turn starts cleanly without recalls.
    pub fn drain_all_raw(&mut self) -> Vec<(String, String)> {
        let mut to_toss = Vec::with_capacity(self.raw_entries.len());
        while let Some(entry) = self.raw_entries.pop_front() {
            let saved = entry.raw_bytes.saturating_sub(entry.compact_envelope.len());
            self.total_bytes_reclaimed = self.total_bytes_reclaimed.saturating_add(saved as u64);
            self.total_tossed = self.total_tossed.saturating_add(1);
            to_toss.push((entry.tool_call_id, entry.compact_envelope));
        }
        self.active_raw_bytes = 0;
        to_toss
    }

    /// KV-cache-safe turn-boundary drain: reclaims CUA sensory traces, oversized probes
    /// (`>= min_toss_bytes`), and excess entries above `pressure_bytes` while keeping compact
    /// coding probes (`list_dir`, `grep_search`, `find_files`, `search_symbols`) byte-immutable
    /// in `SessionStore.messages` so Turn 2+ reuses Turn 1's entire provider KV prefix!
    pub fn drain_kv_safe_turn_exit(
        &mut self,
        min_toss_bytes: usize,
        pressure_bytes: usize,
    ) -> Vec<(String, String)> {
        let mut to_toss = Vec::new();
        let mut kept = VecDeque::with_capacity(self.raw_entries.len());
        while let Some(entry) = self.raw_entries.pop_front() {
            let is_cua = crate::plumbing::cua_context_budget::is_cua_wire_tool(&entry.tool_name);
            let must_toss =
                is_cua || entry.raw_bytes >= min_toss_bytes || self.active_raw_bytes > pressure_bytes;
            if must_toss {
                self.active_raw_bytes = self.active_raw_bytes.saturating_sub(entry.raw_bytes);
                let saved = entry.raw_bytes.saturating_sub(entry.compact_envelope.len());
                self.total_bytes_reclaimed = self.total_bytes_reclaimed.saturating_add(saved as u64);
                self.total_tossed = self.total_tossed.saturating_add(1);
                to_toss.push((entry.tool_call_id, entry.compact_envelope));
            } else {
                kept.push_back(entry);
            }
        }
        self.raw_entries = kept;
        to_toss
    }

    pub fn record_rapid_recall_avoided(&mut self) {
        self.rapid_recalls_avoided = self.rapid_recalls_avoided.saturating_add(1);
    }

    pub fn record_zero_compute_short_circuit(&mut self) {
        self.zero_compute_short_circuits = self.zero_compute_short_circuits.saturating_add(1);
        self.rapid_recalls_avoided = self.rapid_recalls_avoided.saturating_add(1);
    }

    pub fn stamp_latest_digest_time(&mut self, round: u64, at_ms: u64) {
        if let Some(last) = self.digests.back_mut() {
            last.ingested_round = round;
            last.ingested_at_ms = at_ms;
        }
    }

    pub fn set_active_focus_trap_directive(&mut self, directive: Option<String>) {
        self.active_focus_trap_directive = directive.filter(|s| !s.trim().is_empty());
    }

    pub fn active_focus_trap_directive(&self) -> Option<&str> {
        self.active_focus_trap_directive.as_deref()
    }

    /// Pre-execution read-through fast-digest lookup: returns a fresh, unmutated
    /// `EphemeralTraceDigest` ONLY when:
    /// 1. `digest.ingested_round >= self.last_mutating_round` (zero world mutations since capture),
    /// 2. Wall-clock age is within `max_age_ms` (`ingested_at_ms > 0` and `now_ms - at <= max_age_ms`),
    /// 3. Matches exact `(tool, surface_key)` OR (for CUA snapshots without explicit URL arg) the
    ///    most recent fresh `cua:url:*` digest for the same tool.
    pub fn lookup_fresh_unmutated_digest(
        &self,
        tool_lower: &str,
        surface_key: &str,
        now_ms: u64,
        max_age_ms: u64,
    ) -> Option<EphemeralTraceDigest> {
        let is_fresh = |d: &EphemeralTraceDigest| -> bool {
            d.ingested_round >= self.last_mutating_round
                && d.ingested_at_ms > 0
                && now_ms.saturating_sub(d.ingested_at_ms) <= max_age_ms
        };
        if let Some(exact) = self.digests.iter().rev().find(|d| {
            d.tool.eq_ignore_ascii_case(tool_lower)
                && d.surface_key == surface_key
                && is_fresh(d)
        }) {
            return Some(exact.clone());
        }
        // Generic CUA snapshot call without explicit url/app arg inherits latest fresh URL/app surface.
        if surface_key.starts_with("cua:")
            && !surface_key.starts_with("cua:url:")
            && !surface_key.starts_with("cua:app:")
        {
            return self
                .digests
                .iter()
                .rev()
                .find(|d| {
                    d.tool.eq_ignore_ascii_case(tool_lower)
                        && (d.surface_key.starts_with("cua:url:")
                            || d.surface_key.starts_with("cua:app:"))
                        && is_fresh(d)
                })
                .cloned();
        }
        None
    }

    pub fn record_world_mutation(&mut self, round: u64) {
        self.last_mutating_round = self.last_mutating_round.max(round);
    }

    pub fn record_pathway_hit(&mut self, pathway_id: &str) {
        if !self.pathway_hits.contains_key(pathway_id) && self.pathway_hits.len() >= MAX_PATHWAY_HIT_KEYS {
            return;
        }
        let c = self.pathway_hits.entry(pathway_id.to_string()).or_insert(0);
        *c = c.saturating_add(1);
    }

    /// Returns `true` when `(tool_name, surface_key)` already has a live un-mutated raw entry
    /// or identical `state_hash` digest since `last_mutating_round` (rapid redundant recall!).
    pub fn is_zero_mutation_repeat_recall(
        &self,
        tool_name: &str,
        surface_key: &str,
        state_hash: &str,
    ) -> bool {
        let has_live_unmutated = self.raw_entries.iter().any(|e| {
            e.tool_name == tool_name
                && e.surface_key == surface_key
                && e.created_round >= self.last_mutating_round
        });
        if has_live_unmutated {
            return true;
        }
        !state_hash.is_empty()
            && self.digests.iter().any(|d| {
                d.tool == tool_name
                    && d.surface_key == surface_key
                    && d.state_hash == state_hash
            })
    }

    pub fn clear(&mut self) {
        self.raw_entries.clear();
        self.digests.clear();
        self.active_raw_bytes = 0;
        self.last_mutating_round = 0;
        self.active_focus_trap_directive = None;
    }

    pub fn stats(&self) -> EphemeralTraceStats {
        EphemeralTraceStats {
            active_raw_entries: self.raw_entries.len(),
            active_raw_bytes: self.active_raw_bytes,
            active_digests_count: self.digests.len(),
            total_ingested: self.total_ingested,
            total_tossed: self.total_tossed,
            total_superseded: self.total_superseded,
            total_bytes_reclaimed: self.total_bytes_reclaimed,
            rapid_recalls_avoided: self.rapid_recalls_avoided,
            zero_compute_short_circuits: self.zero_compute_short_circuits,
            pathway_hits: self.pathway_hits.clone(),
        }
    }

    /// Formats a bounded, high-density fast-digest strip (`<= max_chars`) so the agent can
    /// immediately act on recently tossed sensory/probe context and active focus-trap directives
    /// without triggering rapid redundant recalls.
    pub fn format_fast_digest_strip(&self, max_chars: usize) -> Option<String> {
        let has_trap = self.active_focus_trap_directive.is_some();
        if !has_trap && (self.digests.is_empty() || self.total_tossed == 0) {
            return None;
        }
        let mut lines = vec![format!(
            "[EPHEMERAL FAST-DIGEST · tossed={} · reclaimed={}B · recallsSaved={} · shortCircuits={}]",
            self.total_tossed,
            self.total_bytes_reclaimed,
            self.rapid_recalls_avoided,
            self.zero_compute_short_circuits
        )];
        if let Some(ref trap_dir) = self.active_focus_trap_directive {
            lines.push(trap_dir.clone());
        }
        for d in self.digests.iter().rev().take(4) {
            let mut parts = vec![format!("{}({})", d.tool, d.surface_key)];
            if !d.state_hash.is_empty() {
                parts.push(format!("hash={}", d.state_hash));
            }
            if !d.focus_trap.is_empty() {
                parts.push(format!("TRAP={}", d.focus_trap));
            }
            if !d.active_focus.is_empty() {
                parts.push(format!("focus={}", d.active_focus));
            }
            if !d.key_anchors.is_empty() {
                parts.push(format!("anchors=[{}]", d.key_anchors.join(",")));
            }
            lines.push(parts.join(" | "));
        }
        Some(lines.join("\n").chars().take(max_chars.max(200)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_digest(tool: &str, surf: &str, hash: &str, bytes: usize) -> EphemeralTraceDigest {
        EphemeralTraceDigest {
            tool: tool.into(),
            surface_key: surf.into(),
            state_hash: hash.into(),
            key_anchors: vec!["#1:Save".into()],
            raw_bytes_tossed: bytes,
            ..Default::default()
        }
    }

    #[test]
    fn supersedes_same_surface_enforces_ram_cap_and_sweeps_expired_fast() {
        let mut nursery = EphemeralTraceNursery::new();
        let t1 = nursery.ingest(1, "tc1".into(), "browser_use".into(), "cua:url:a".into(), 2, 12_000, mk_digest("browser_use", "cua:url:a", "h1", 12_000));
        assert!(t1.is_empty());

        // Same surface supersedes tc1 IMMEDIATELY (zero duplicate raw DOM in RAM!)
        let t2 = nursery.ingest(2, "tc2".into(), "browser_use".into(), "cua:url:a".into(), 2, 12_000, mk_digest("browser_use", "cua:url:a", "h2", 12_000));
        assert_eq!(t2.len(), 1);
        assert_eq!(t2[0].0, "tc1");
        assert!(t2[0].1.contains("\"ephemeralTossed\":true"));

        // Sweeping at round 4 expires tc2 (created at 2, ttl 2)
        let expired = nursery.sweep_expired(4);
        assert_eq!(expired.len(), 1);
        assert_eq!(expired[0].0, "tc2");
        let st = nursery.stats();
        assert_eq!(st.active_raw_entries, 0);
        assert_eq!(st.active_raw_bytes, 0);
        assert_eq!(st.total_tossed, 2);
        assert!(st.total_bytes_reclaimed > 20_000);
        let strip = nursery.format_fast_digest_strip(600).expect("digest strip");
        assert!(strip.contains("h2"));
        assert!(strip.contains("#1:Save"));
    }
}
