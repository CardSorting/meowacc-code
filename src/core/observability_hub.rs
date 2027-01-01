// [LAYER: CORE]
//! Zero-stall bounded ring-buffer `ObservabilityHub` (ported from `HEAV3NS-OVER` ADR-0023).
//! Retains the most recent `MAX_OBS_RING_EVENTS = 512` structured events with atomic severity tallies.

use crate::domain::interfaces::IObservabilityHub;
use crate::domain::types::observability_types::{ObsEvent, ObsSeverity, ObsSummary};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

pub const MAX_OBS_RING_EVENTS: usize = 512;

/// Thread-safe bounded ring-buffer observability hub implementing [`IObservabilityHub`].
pub struct ObservabilityHub {
    capacity: usize,
    ring: Mutex<VecDeque<ObsEvent>>,
    seq: AtomicU64,
    total_emitted: AtomicU64,
    dropped_oldest: AtomicU64,
    info_count: AtomicU64,
    warn_count: AtomicU64,
    error_count: AtomicU64,
    critical_count: AtomicU64,
}

impl Default for ObservabilityHub {
    fn default() -> Self {
        Self::new(MAX_OBS_RING_EVENTS)
    }
}

impl ObservabilityHub {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(16);
        Self {
            capacity: cap,
            ring: Mutex::new(VecDeque::with_capacity(cap.min(512))),
            seq: AtomicU64::new(1),
            total_emitted: AtomicU64::new(0),
            dropped_oldest: AtomicU64::new(0),
            info_count: AtomicU64::new(0),
            warn_count: AtomicU64::new(0),
            error_count: AtomicU64::new(0),
            critical_count: AtomicU64::new(0),
        }
    }
}

impl IObservabilityHub for ObservabilityHub {
    fn emit(
        &self,
        severity: ObsSeverity,
        subsystem: &str,
        category: &str,
        event: &str,
        outcome: &str,
        attrs: BTreeMap<String, String>,
    ) -> ObsEvent {
        let seq = self.seq.fetch_add(1, Ordering::Relaxed);
        self.total_emitted.fetch_add(1, Ordering::Relaxed);
        match severity {
            ObsSeverity::Info => self.info_count.fetch_add(1, Ordering::Relaxed),
            ObsSeverity::Warn => self.warn_count.fetch_add(1, Ordering::Relaxed),
            ObsSeverity::Error => self.error_count.fetch_add(1, Ordering::Relaxed),
            ObsSeverity::Critical => self.critical_count.fetch_add(1, Ordering::Relaxed),
        };
        let at_ms = now_ms();
        let entry = ObsEvent {
            seq,
            at_ms,
            severity,
            subsystem: subsystem.to_string(),
            category: category.to_string(),
            event: event.to_string(),
            outcome: outcome.to_string(),
            attrs,
        };
        let mut ring = lock_unpoison(&self.ring);
        if ring.len() >= self.capacity {
            if let Some(mut recycled) = ring.pop_front() {
                self.dropped_oldest.fetch_add(1, Ordering::Relaxed);
                // Recycle evicted slot's heap String capacities in-place (0 ring allocs/deallocs)
                recycled.seq = seq;
                recycled.at_ms = at_ms;
                recycled.severity = severity;
                recycled.subsystem.clear();
                recycled.subsystem.push_str(subsystem);
                recycled.category.clear();
                recycled.category.push_str(category);
                recycled.event.clear();
                recycled.event.push_str(event);
                recycled.outcome.clear();
                recycled.outcome.push_str(outcome);
                recycled.attrs.clear();
                if !entry.attrs.is_empty() {
                    recycled.attrs.clone_from(&entry.attrs);
                }
                ring.push_back(recycled);
                return entry;
            }
        }
        ring.push_back(entry.clone());
        entry
    }

    fn recent(
        &self,
        severity: Option<ObsSeverity>,
        subsystem: Option<&str>,
        limit: usize,
    ) -> Vec<ObsEvent> {
        let max_n = limit.clamp(1, self.capacity);
        let ring = lock_unpoison(&self.ring);
        ring.iter()
            .rev()
            .filter(|e| severity.is_none_or(|s| e.severity == s))
            .filter(|e| subsystem.is_none_or(|sub| e.subsystem.eq_ignore_ascii_case(sub)))
            .take(max_n)
            .cloned()
            .collect()
    }

    fn summary(&self) -> ObsSummary {
        let buffered = lock_unpoison(&self.ring).len();
        ObsSummary {
            capacity: self.capacity,
            buffered,
            total_emitted: self.total_emitted.load(Ordering::Relaxed),
            dropped_oldest: self.dropped_oldest.load(Ordering::Relaxed),
            info_count: self.info_count.load(Ordering::Relaxed),
            warn_count: self.warn_count.load(Ordering::Relaxed),
            error_count: self.error_count.load(Ordering::Relaxed),
            critical_count: self.critical_count.load(Ordering::Relaxed),
        }
    }

    fn clear(&self) {
        lock_unpoison(&self.ring).clear();
    }
}
