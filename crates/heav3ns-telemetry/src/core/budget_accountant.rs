// [LAYER: CORE]
//! Thread-safe, strictly bounded cumulative Differential Privacy epoch budget accountant
//! implementing [`IPrivacyBudgetAccountant`]. Prevents unbounded composition leakage across
//! repeated noisy telemetry releases within a privacy rotation epoch.

use crate::domain::budget_types::EpochBudgetStatus;
use crate::domain::interfaces::IPrivacyBudgetAccountant;
use std::collections::BTreeMap;
use std::sync::Mutex;

const MAX_TRACKED_EPOCHS: usize = 64;

#[derive(Debug, Default, Clone)]
struct EpochLedger {
    consumed_epsilon: f64,
    releases: u64,
}

/// Bounded cumulative per-epoch Differential Privacy epsilon accountant.
#[derive(Debug, Default)]
pub struct PrivacyBudgetAccountant {
    epochs: Mutex<BTreeMap<u64, EpochLedger>>,
}

impl PrivacyBudgetAccountant {
    pub fn new() -> Self {
        Self::default()
    }
}

impl IPrivacyBudgetAccountant for PrivacyBudgetAccountant {
    fn try_consume(
        &self,
        epoch_id: u64,
        cost_epsilon: f64,
        max_epoch_epsilon: f64,
    ) -> EpochBudgetStatus {
        let cap = max_epoch_epsilon.max(0.0);
        let cost = if cost_epsilon.is_finite() && cost_epsilon > 0.0 {
            cost_epsilon
        } else {
            0.0
        };
        let mut guard = self.epochs.lock().unwrap_or_else(|e| e.into_inner());
        while guard.len() >= MAX_TRACKED_EPOCHS && !guard.contains_key(&epoch_id) {
            if let Some(oldest) = guard.keys().next().copied() {
                guard.remove(&oldest);
            } else {
                break;
            }
        }
        let entry = guard.entry(epoch_id).or_default();
        if cost > 0.0 && entry.consumed_epsilon + cost <= cap + 1e-9 {
            entry.consumed_epsilon += cost;
            entry.releases = entry.releases.saturating_add(1);
            EpochBudgetStatus {
                epoch_id,
                consumed_epsilon: round4(entry.consumed_epsilon),
                max_epoch_epsilon: round4(cap),
                releases_counted: entry.releases,
                exhausted: false,
            }
        } else {
            let exhausted = cost > 0.0 && entry.consumed_epsilon + cost > cap + 1e-9;
            EpochBudgetStatus {
                epoch_id,
                consumed_epsilon: round4(entry.consumed_epsilon),
                max_epoch_epsilon: round4(cap),
                releases_counted: entry.releases,
                exhausted,
            }
        }
    }

    fn status(&self, epoch_id: u64, max_epoch_epsilon: f64) -> EpochBudgetStatus {
        let cap = max_epoch_epsilon.max(0.0);
        let guard = self.epochs.lock().unwrap_or_else(|e| e.into_inner());
        let entry = guard.get(&epoch_id).cloned().unwrap_or_default();
        EpochBudgetStatus {
            epoch_id,
            consumed_epsilon: round4(entry.consumed_epsilon),
            max_epoch_epsilon: round4(cap),
            releases_counted: entry.releases,
            exhausted: entry.consumed_epsilon >= cap && cap > 0.0,
        }
    }
}

fn round4(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (v * 10_000.0).round() / 10_000.0
}
