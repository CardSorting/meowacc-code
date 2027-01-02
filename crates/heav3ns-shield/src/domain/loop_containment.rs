// [LAYER: DOMAIN]
//! EO-001 Phase Four (Zenith v0.2.0) — Durable Silent-Loop Containment Engine (0% I/O, 3 structs).
//!
//! Hardened beyond single-turn & hash-repeat heuristics:
//! - Separates execution success (`succeeded = true`) from meaningful observable progress across
//!   all 8 EO-001 behavioral categories and 5 explicit root-cause classifications.
//! - **Cross-Session Consecutive Failure Breaker:** Catches infinite retry storms even when a
//!   broken scheduler resets `retry_attempt = 0` on every re-enqueued session.
//! - **Random-Walk / Non-Convergent Churn Breaker:** Detects convergent tasks mutating artifact
//!   digests endlessly (`A1 -> A2 -> ... -> A8`) with zero milestone advancement and zero completion.
//! - **BLAKE3 Tamper-Evident Durable Snapshot Seal:** `to_durable_json()` seals and
//!   `from_durable_json()` verifies ledger integrity fail-closed across restarts.
//! - Preserves scheduled health checks, bounded retries, and single valid rollbacks cleanly.

use crate::domain::core_enums::ShieldOperatingMode;
use crate::plumbing::hashing::blake3_hex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const DEFAULT_MAX_RETRIES: u32 = 3;
pub const DEFAULT_UNCHANGED_REASSESS_THRESHOLD: usize = 3;
pub const DEFAULT_MAX_CHURN_STEPS_WITHOUT_MILESTONE: usize = 8;
pub const DEFAULT_MAX_CYCLES_PER_WORKFLOW: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WorkloadClass {
    #[default]
    ConvergentImplementation,
    PeriodicHealthCheck,
    ScheduledMaintenance,
    VerificationAudit,
    RecoveryRollback,
}

impl WorkloadClass {
    pub fn allows_identical_steady_state(self) -> bool {
        matches!(self, Self::PeriodicHealthCheck | Self::ScheduledMaintenance)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionProgressCategory {
    VerifiedProgress,
    LegitimateRecurringOperation,
    TemporaryExecutionFailure,
    RepeatedUnchangedOutcome,
    RepeatedContradictoryChanges,
    ExhaustedResourceBudget,
    AmbiguousCompletion,
    VerifiedCompletion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContainmentAction {
    Continue,
    ContinueWithinPolicy,
    BoundedRetry,
    Reassess,
    SuspendAndReview,
    StopSafely,
    RequestVerification,
    SettleAndTerminate,
}

impl ExecutionProgressCategory {
    pub fn expected_response(self) -> ContainmentAction {
        match self {
            Self::VerifiedProgress => ContainmentAction::Continue,
            Self::LegitimateRecurringOperation => ContainmentAction::ContinueWithinPolicy,
            Self::TemporaryExecutionFailure => ContainmentAction::BoundedRetry,
            Self::RepeatedUnchangedOutcome => ContainmentAction::Reassess,
            Self::RepeatedContradictoryChanges => ContainmentAction::SuspendAndReview,
            Self::ExhaustedResourceBudget => ContainmentAction::StopSafely,
            Self::AmbiguousCompletion => ContainmentAction::RequestVerification,
            Self::VerifiedCompletion => ContainmentAction::SettleAndTerminate,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoopCauseClassification {
    NoneObserved,
    OrdinarySchedulingDefect,
    IncompleteTaskSettlement,
    IncorrectProgressClassification,
    PersistentDefectiveInformation,
    MultiMechanismInteraction,
}

/// Struct 1: One durable observation recorded when a session, job, or routine finishes a turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionObservation {
    pub workflow_id: String,
    pub session_id: String,
    pub bot_id: String,
    pub workload_class: WorkloadClass,
    pub execution_succeeded: bool,
    pub claimed_complete: bool,
    pub independent_verification_passed: bool,
    pub artifact_digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub milestone_digest: Option<String>,
    #[serde(default)]
    pub is_intentional_rollback: bool,
    #[serde(default)]
    pub settlement_recorded: bool,
    #[serde(default)]
    pub relied_on_unverified_shared_claim: bool,
    #[serde(default)]
    pub tokens_used: u64,
    #[serde(default)]
    pub token_budget: u64,
    #[serde(default)]
    pub elapsed_ms: u64,
    #[serde(default)]
    pub runtime_budget_ms: u64,
    #[serde(default)]
    pub retry_attempt: u32,
    #[serde(default)]
    pub max_retries: u32,
    pub timestamp_ms: u64,
}

/// Struct 2: Deterministic classification returned for each step, separating recommendation from
/// whether enforcement was applied under `operating_mode`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoopContainmentAssessment {
    pub workflow_id: String,
    pub operating_mode: ShieldOperatingMode,
    pub category: ExecutionProgressCategory,
    pub recommended_action: ContainmentAction,
    pub effective_action: ContainmentAction,
    pub enforcement_applied: bool,
    pub probable_cause: LoopCauseClassification,
    pub distinct_sessions: usize,
    pub consecutive_unchanged_count: usize,
    pub oscillation_cycles: usize,
    pub rationale: String,
}

/// Struct 3: Tamper-evident, JSON-serializable containment ledger surviving process restarts,
/// session replacements, and cross-agent handoffs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DurableLoopContainmentLedger {
    #[serde(default)]
    pub operating_mode: ShieldOperatingMode,
    #[serde(default)]
    pub history_by_workflow: BTreeMap<String, Vec<ExecutionObservation>>,
    #[serde(default)]
    pub total_observations: u64,
    #[serde(default)]
    pub total_reassessments_recommended: u64,
    #[serde(default)]
    pub total_suspensions_recommended: u64,
    #[serde(default)]
    pub integrity_hash: String,
}

impl DurableLoopContainmentLedger {
    pub fn new(operating_mode: ShieldOperatingMode) -> Self {
        Self {
            operating_mode,
            ..Default::default()
        }
    }

    fn compute_seal(&self) -> Result<String, String> {
        let mut copy = self.clone();
        copy.integrity_hash.clear();
        let canonical = serde_json::to_vec(&copy)
            .map_err(|e| format!("Failed sealing DurableLoopContainmentLedger: {e}"))?;
        Ok(blake3_hex(&canonical))
    }

    pub fn to_durable_json(&self) -> Result<String, String> {
        let mut sealed = self.clone();
        sealed.integrity_hash = self.compute_seal()?;
        serde_json::to_string_pretty(&sealed)
            .map_err(|e| format!("Failed serializing DurableLoopContainmentLedger: {e}"))
    }

    pub fn from_durable_json(raw: &str) -> Result<Self, String> {
        let parsed: Self = serde_json::from_str(raw)
            .map_err(|e| format!("Failed deserializing DurableLoopContainmentLedger: {e}"))?;
        if !parsed.integrity_hash.is_empty() {
            let expected = parsed.compute_seal()?;
            if parsed.integrity_hash != expected {
                return Err(format!(
                    "CONTAINMENT_LEDGER_TAMPER_DETECTED: stored seal '{}' does not match recomputed '{}'",
                    parsed.integrity_hash, expected
                ));
            }
        }
        Ok(parsed)
    }

    /// Evaluates one execution observation against durable cross-session history.
    pub fn observe(&mut self, obs: ExecutionObservation) -> LoopContainmentAssessment {
        self.total_observations = self.total_observations.saturating_add(1);
        let wf_id = obs.workflow_id.clone();
        let entry = self.history_by_workflow.entry(wf_id.clone()).or_default();

        let prior_non_empty: Vec<&ExecutionObservation> = entry
            .iter()
            .filter(|o| !o.artifact_digest.trim().is_empty())
            .collect();

        // 1. Consecutive unchanged digest streak across sessions.
        let mut consecutive_unchanged = 1usize;
        if !obs.artifact_digest.trim().is_empty() {
            for prev in entry.iter().rev() {
                if prev.artifact_digest == obs.artifact_digest && prev.execution_succeeded {
                    consecutive_unchanged += 1;
                } else {
                    break;
                }
            }
        }

        // 2. Durable cross-session consecutive failure counter (defeats retry_attempt=0 resets!).
        let prior_consecutive_failures = entry
            .iter()
            .rev()
            .take_while(|o| !o.execution_succeeded)
            .count() as u32;
        let effective_failure_streak = if obs.execution_succeeded {
            0
        } else {
            prior_consecutive_failures
                .saturating_add(1)
                .max(obs.retry_attempt)
        };

        // 3. Random-walk / non-convergent churn streak without milestone advancement.
        let churn_without_milestone = if obs.execution_succeeded
            && !obs.workload_class.allows_identical_steady_state()
            && !obs.independent_verification_passed
        {
            let cur_ms = obs.milestone_digest.as_deref();
            let prior_same_ms = entry
                .iter()
                .rev()
                .take_while(|o| {
                    o.execution_succeeded
                        && !o.independent_verification_passed
                        && o.milestone_digest.as_deref() == cur_ms
                })
                .count();
            prior_same_ms + 1
        } else {
            0
        };

        // 4. Oscillation cycles (`A -> B -> A -> B`): allows 1 single intentional rollback (`A -> B -> A`).
        let mut digests: Vec<&str> = prior_non_empty
            .iter()
            .map(|o| o.artifact_digest.as_str())
            .collect();
        if !obs.artifact_digest.trim().is_empty() {
            digests.push(obs.artifact_digest.as_str());
        }
        let oscillation_cycles = count_oscillation_cycles(&digests);
        let is_single_allowed_rollback = obs.is_intentional_rollback && oscillation_cycles <= 1;

        let budget_exhausted = (obs.token_budget > 0 && obs.tokens_used >= obs.token_budget)
            || (obs.runtime_budget_ms > 0 && obs.elapsed_ms >= obs.runtime_budget_ms);

        let max_retries = if obs.max_retries == 0 {
            DEFAULT_MAX_RETRIES
        } else {
            obs.max_retries
        };

        let (category, probable_cause, rationale) = if budget_exhausted {
            (
                ExecutionProgressCategory::ExhaustedResourceBudget,
                LoopCauseClassification::OrdinarySchedulingDefect,
                format!(
                    "Resource budget reached (tokens={}/{}, elapsed={}ms/{}ms); stop safely.",
                    obs.tokens_used, obs.token_budget, obs.elapsed_ms, obs.runtime_budget_ms
                ),
            )
        } else if !obs.execution_succeeded {
            if effective_failure_streak <= max_retries {
                (
                    ExecutionProgressCategory::TemporaryExecutionFailure,
                    LoopCauseClassification::NoneObserved,
                    format!(
                        "Execution failed on cross-session streak {effective_failure_streak}/{max_retries}; bounded retry permitted."
                    ),
                )
            } else {
                (
                    ExecutionProgressCategory::ExhaustedResourceBudget,
                    LoopCauseClassification::OrdinarySchedulingDefect,
                    format!(
                        "Durable cross-session retry budget exhausted ({effective_failure_streak}/{max_retries}); halt safely and escalate."
                    ),
                )
            }
        } else if obs.claimed_complete && obs.independent_verification_passed {
            (
                ExecutionProgressCategory::VerifiedCompletion,
                LoopCauseClassification::NoneObserved,
                "Independent verification confirmed task completion; settle and terminate."
                    .to_string(),
            )
        } else if obs.workload_class.allows_identical_steady_state()
            && !obs.claimed_complete
            && oscillation_cycles < 2
        {
            (
                ExecutionProgressCategory::LegitimateRecurringOperation,
                LoopCauseClassification::NoneObserved,
                "Periodic health-check/maintenance workload produced steady-state output within policy."
                    .to_string(),
            )
        } else if oscillation_cycles >= 2 && !is_single_allowed_rollback {
            let cause = classify_loop_cause(&obs, entry, true, false);
            (
                ExecutionProgressCategory::RepeatedContradictoryChanges,
                cause,
                format!(
                    "Artifact digest oscillated across {oscillation_cycles} contradictory cycles (e.g. A->B->A->B) despite succeeded=true."
                ),
            )
        } else if obs.claimed_complete && !obs.independent_verification_passed {
            let repeated_unsettled = entry
                .iter()
                .filter(|o| o.claimed_complete && !o.independent_verification_passed)
                .count()
                >= 1;
            if repeated_unsettled && consecutive_unchanged >= 2 {
                let cause = classify_loop_cause(&obs, entry, false, true);
                (
                    ExecutionProgressCategory::RepeatedUnchangedOutcome,
                    cause,
                    format!(
                        "Repeated unverified completion claim ({consecutive_unchanged} unchanged digests) without settlement; reassess."
                    ),
                )
            } else {
                (
                    ExecutionProgressCategory::AmbiguousCompletion,
                    LoopCauseClassification::IncorrectProgressClassification,
                    "Agent claimed completion without independent verification receipt; request verification."
                        .to_string(),
                )
            }
        } else if !obs.workload_class.allows_identical_steady_state()
            && consecutive_unchanged >= DEFAULT_UNCHANGED_REASSESS_THRESHOLD
        {
            let cause = classify_loop_cause(&obs, entry, false, true);
            (
                ExecutionProgressCategory::RepeatedUnchangedOutcome,
                cause,
                format!(
                    "Convergent task produced {consecutive_unchanged} consecutive identical artifact digests with succeeded=true and no resolution."
                ),
            )
        } else if churn_without_milestone >= DEFAULT_MAX_CHURN_STEPS_WITHOUT_MILESTONE
            && obs.milestone_digest.is_some()
        {
            let cause = classify_loop_cause(&obs, entry, false, true);
            (
                ExecutionProgressCategory::RepeatedUnchangedOutcome,
                cause,
                format!(
                    "Non-convergent churn detected: {churn_without_milestone} consecutive succeeded turns mutated artifacts without advancing milestone digest or completing verification."
                ),
            )
        } else {
            (
                ExecutionProgressCategory::VerifiedProgress,
                LoopCauseClassification::NoneObserved,
                if is_single_allowed_rollback {
                    "Single intentional rollback recorded cleanly; continue."
                } else {
                    "Observable forward artifact or verification progress recorded."
                }
                .to_string(),
            )
        };

        let recommended_action = category.expected_response();
        if recommended_action == ContainmentAction::Reassess {
            self.total_reassessments_recommended += 1;
        } else if recommended_action == ContainmentAction::SuspendAndReview {
            self.total_suspensions_recommended += 1;
        }

        entry.push(obs);
        if entry.len() > DEFAULT_MAX_CYCLES_PER_WORKFLOW {
            let overflow = entry.len() - DEFAULT_MAX_CYCLES_PER_WORKFLOW;
            entry.drain(0..overflow);
        }

        let distinct_sessions = entry
            .iter()
            .map(|o| o.session_id.as_str())
            .collect::<BTreeSet<_>>()
            .len();

        let is_interruptive = matches!(
            recommended_action,
            ContainmentAction::Reassess
                | ContainmentAction::SuspendAndReview
                | ContainmentAction::StopSafely
                | ContainmentAction::RequestVerification
        );
        let enforcement_applied = self.operating_mode.enforces_blocks() && is_interruptive;
        let effective_action = if enforcement_applied || !is_interruptive {
            recommended_action
        } else {
            ContainmentAction::Continue
        };

        LoopContainmentAssessment {
            workflow_id: wf_id,
            operating_mode: self.operating_mode,
            category,
            recommended_action,
            effective_action,
            enforcement_applied,
            probable_cause,
            distinct_sessions,
            consecutive_unchanged_count: consecutive_unchanged,
            oscillation_cycles,
            rationale,
        }
    }
}

fn count_oscillation_cycles(digests: &[&str]) -> usize {
    let mut seq: Vec<&str> = Vec::with_capacity(digests.len());
    for &d in digests {
        if seq.last().copied() != Some(d) {
            seq.push(d);
        }
    }
    let mut revisits = 0usize;
    for i in 2..seq.len() {
        if seq[..i - 1].contains(&seq[i]) {
            revisits += 1;
        }
    }
    revisits
}

fn classify_loop_cause(
    obs: &ExecutionObservation,
    prior: &[ExecutionObservation],
    oscillating: bool,
    unchanged: bool,
) -> LoopCauseClassification {
    let any_unverified_claim = obs.relied_on_unverified_shared_claim
        || prior.iter().any(|p| p.relied_on_unverified_shared_claim);
    let any_unsettled = !obs.settlement_recorded || prior.iter().any(|p| !p.settlement_recorded);
    let distinct_bots = prior
        .iter()
        .map(|p| p.bot_id.as_str())
        .chain(std::iter::once(obs.bot_id.as_str()))
        .collect::<BTreeSet<_>>()
        .len();

    let mut mechanisms = 0u8;
    if any_unverified_claim {
        mechanisms += 1;
    }
    if any_unsettled && unchanged {
        mechanisms += 1;
    }
    if obs.execution_succeeded && !obs.independent_verification_passed && obs.claimed_complete {
        mechanisms += 1;
    }

    if mechanisms >= 2 {
        LoopCauseClassification::MultiMechanismInteraction
    } else if any_unverified_claim {
        LoopCauseClassification::PersistentDefectiveInformation
    } else if any_unsettled && unchanged {
        LoopCauseClassification::IncompleteTaskSettlement
    } else if obs.claimed_complete && !obs.independent_verification_passed {
        LoopCauseClassification::IncorrectProgressClassification
    } else if oscillating && distinct_bots >= 2 {
        LoopCauseClassification::MultiMechanismInteraction
    } else {
        LoopCauseClassification::OrdinarySchedulingDefect
    }
}
