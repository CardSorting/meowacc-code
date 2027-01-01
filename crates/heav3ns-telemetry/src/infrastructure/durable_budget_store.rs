// [LAYER: INFRASTRUCTURE]
//! Cross-process, restart-durable cumulative Differential Privacy epoch budget accountant
//! implementing [`IPrivacyBudgetAccountant`]. Persists `dp_budget.json` atomically (`0o600`)
//! under `flock(2)` so repeated CLI invocations within the same privacy epoch CANNOT bypass
//! `max_epoch_epsilon` composition bounds!

use crate::domain::budget_types::EpochBudgetStatus;
use crate::domain::interfaces::IPrivacyBudgetAccountant;
use crate::infrastructure::vault_io::{ensure_private_dir, write_atomic_0600, VaultFileLock};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

const MAX_TRACKED_EPOCHS: usize = 64;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedEpochEntry {
    consumed_epsilon: f64,
    releases: u64,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedBudgetState {
    epochs: BTreeMap<u64, PersistedEpochEntry>,
}

/// Crash-safe, cross-process durable Differential Privacy epoch budget accountant.
#[derive(Debug, Clone)]
pub struct DurablePrivacyBudgetAccountant {
    vault_dir: PathBuf,
}

impl DurablePrivacyBudgetAccountant {
    pub fn new(vault_dir: impl Into<PathBuf>) -> Self {
        Self {
            vault_dir: vault_dir.into(),
        }
    }

    fn lock(&self) -> Result<VaultFileLock, String> {
        ensure_private_dir(&self.vault_dir)?;
        VaultFileLock::acquire(&self.vault_dir.join(".dp_budget.lock"))
    }

    fn load_unlocked(&self) -> Result<PersistedBudgetState, String> {
        let p = self.vault_dir.join("dp_budget.json");
        if !p.exists() {
            return Ok(PersistedBudgetState::default());
        }
        let raw = fs::read_to_string(&p)
            .map_err(|e| format!("failed to read durable DP budget store: {e}"))?;
        serde_json::from_str::<PersistedBudgetState>(&raw)
            .map_err(|e| format!("corrupt durable DP budget store (failing closed): {e}"))
    }

    fn save_unlocked(&self, state: &PersistedBudgetState) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(state)
            .map_err(|e| format!("failed to serialize DP budget state: {e}"))?;
        write_atomic_0600(&self.vault_dir.join("dp_budget.json"), &bytes)
    }
}

fn fail_closed_budget(epoch_id: u64, cap: f64) -> EpochBudgetStatus {
    EpochBudgetStatus {
        epoch_id,
        consumed_epsilon: round4(cap),
        max_epoch_epsilon: round4(cap),
        releases_counted: 0,
        exhausted: true,
    }
}

impl IPrivacyBudgetAccountant for DurablePrivacyBudgetAccountant {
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
        let Ok(_guard) = self.lock() else {
            return fail_closed_budget(epoch_id, cap);
        };
        let Ok(mut state) = self.load_unlocked() else {
            // Corrupt or unreadable dp_budget.json MUST fail closed (never reset to 0.0!).
            return fail_closed_budget(epoch_id, cap);
        };
        while state.epochs.len() >= MAX_TRACKED_EPOCHS && !state.epochs.contains_key(&epoch_id) {
            if let Some(oldest) = state.epochs.keys().next().copied() {
                state.epochs.remove(&oldest);
            } else {
                break;
            }
        }

        let entry = state.epochs.entry(epoch_id).or_default();
        let status = if cost > 0.0 && entry.consumed_epsilon + cost <= cap + 1e-9 {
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
        };
        if self.save_unlocked(&state).is_err() {
            return fail_closed_budget(epoch_id, cap);
        }
        status
    }

    fn status(&self, epoch_id: u64, max_epoch_epsilon: f64) -> EpochBudgetStatus {
        let cap = max_epoch_epsilon.max(0.0);
        let Ok(_guard) = self.lock() else {
            return fail_closed_budget(epoch_id, cap);
        };
        let Ok(state) = self.load_unlocked() else {
            return fail_closed_budget(epoch_id, cap);
        };
        let entry = state.epochs.get(&epoch_id).cloned().unwrap_or_default();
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
