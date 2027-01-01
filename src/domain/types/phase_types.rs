// [LAYER: DOMAIN]
use serde::{Deserialize, Serialize};

/// Lifecycle state of an individual phase inside an `AutoRollPlan`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhaseStatus {
    Pending,
    Active,
    Verifying,
    Passed,
    Failed,
    Skipped,
}

impl PhaseStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Active => "active",
            Self::Verifying => "verifying",
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Passed | Self::Failed | Self::Skipped)
    }
}

/// Deterministic outcome returned after recording a verification pass on the active phase.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoRollOutcome {
    AdvancedToNextPhase {
        completed_phase_id: String,
        next_phase_id: String,
    },
    RolledRemediationPass {
        phase_id: String,
        next_pass_number: u32,
        max_passes: u32,
    },
    ExhaustedPasses {
        phase_id: String,
        max_passes: u32,
    },
    PlanCompleted {
        total_phases: usize,
        total_passes: u32,
    },
    NoActivePhase,
}

/// Single ordered execution phase with bounded auto-rolling verification passes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoRollPhase {
    pub id: String,
    pub title: String,
    pub objective: String,
    pub verification_criteria: String,
    pub status: PhaseStatus,
    pub pass_number: u32,
    pub max_passes: u32,
    pub evidence: Vec<String>,
    pub updated_at_ms: u64,
}

/// Pure, bounded, deterministic Auto-Rolling Phase & Pass state machine for complex
/// multi-step computer-use and hands-free workflows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoRollPlan {
    pub plan_id: String,
    pub goal: String,
    pub phases: Vec<AutoRollPhase>,
    pub auto_roll_enabled: bool,
    pub total_passes_executed: u32,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}

impl AutoRollPlan {
    /// Creates a new phase plan from `(title, objective, verification_criteria, max_passes)` specs.
    /// Automatically activates Phase 1 on Pass 1 with bounded `max_passes` (1..=5) and <= 12 phases.
    pub fn create(
        goal: impl Into<String>,
        specs: Vec<(String, String, String, u32)>,
        auto_roll_enabled: bool,
        now_ms: u64,
    ) -> Self {
        let mut phases = Vec::new();
        for (idx, (title, objective, criteria, max_p)) in specs.into_iter().take(12).enumerate() {
            let trimmed_title = title.trim();
            if trimmed_title.is_empty() {
                continue;
            }
            let is_first = phases.is_empty();
            phases.push(AutoRollPhase {
                id: format!("phase-{}", idx + 1),
                title: trimmed_title.to_string(),
                objective: if objective.trim().is_empty() {
                    trimmed_title.to_string()
                } else {
                    objective.trim().to_string()
                },
                verification_criteria: if criteria.trim().is_empty() {
                    "Confirm visual and accessibility state matches phase objective.".to_string()
                } else {
                    criteria.trim().to_string()
                },
                status: if is_first {
                    PhaseStatus::Active
                } else {
                    PhaseStatus::Pending
                },
                pass_number: if is_first { 1 } else { 0 },
                max_passes: max_p.clamp(1, 5),
                evidence: Vec::new(),
                updated_at_ms: now_ms,
            });
        }
        Self {
            plan_id: format!("plan-{now_ms}"),
            goal: goal.into(),
            phases,
            auto_roll_enabled,
            total_passes_executed: 0,
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
        }
    }

    pub fn active_index(&self) -> Option<usize> {
        self.phases
            .iter()
            .position(|p| matches!(p.status, PhaseStatus::Active | PhaseStatus::Verifying))
    }

    pub fn active_phase(&self) -> Option<&AutoRollPhase> {
        self.active_index().and_then(|i| self.phases.get(i))
    }

    pub fn is_completed(&self) -> bool {
        !self.phases.is_empty() && self.phases.iter().all(|p| p.status.is_terminal())
    }

    pub fn passed_count(&self) -> usize {
        self.phases
            .iter()
            .filter(|p| p.status == PhaseStatus::Passed)
            .count()
    }

    /// Stable KV-cache-friendly transition key that only changes when phase, pass, or status shifts.
    pub fn transition_key(&self) -> String {
        if let Some(p) = self.active_phase() {
            format!(
                "{}:{}:{}:{}",
                self.plan_id,
                p.id,
                p.pass_number,
                p.status.as_str()
            )
        } else {
            format!("{}:done:{}", self.plan_id, self.total_passes_executed)
        }
    }

    /// Compact 2-line prompt anchor injected when a phase/pass changes so the model stays locked on target.
    pub fn prompt_anchor_summary(&self) -> Option<String> {
        let idx = self.active_index()?;
        let p = &self.phases[idx];
        Some(format!(
            "[AUTO-ROLL PHASE {}/{} · PASS {}/{}] \"{}\" — Objective: {} | Verify before advancing: {}",
            idx + 1,
            self.phases.len(),
            p.pass_number.max(1),
            p.max_passes,
            p.title,
            p.objective,
            p.verification_criteria
        ))
    }

    /// Records the verification outcome of the current active phase.
    /// - `passed == true`: marks phase Passed and auto-rolls to the next Pending phase (Pass 1).
    /// - `passed == false`: if `pass_number < max_passes`, auto-rolls a Remediation Pass (`pass_number + 1`);
    ///   otherwise marks phase Failed (bounded termination guarantee).
    pub fn record_verification(
        &mut self,
        passed: bool,
        evidence: &str,
        now_ms: u64,
    ) -> AutoRollOutcome {
        let Some(idx) = self.active_index() else {
            return AutoRollOutcome::NoActivePhase;
        };
        self.total_passes_executed += 1;
        self.updated_at_ms = now_ms;

        let ev = evidence.trim();
        let phase_id = self.phases[idx].id.clone();
        let pass_no = self.phases[idx].pass_number.max(1);
        if !ev.is_empty() {
            let tag = if passed { "PASS" } else { "RETRY" };
            let entry = format!("[Pass {pass_no} {tag}] {ev}");
            self.phases[idx].evidence.push(entry);
            if self.phases[idx].evidence.len() > 8 {
                let overflow = self.phases[idx].evidence.len() - 8;
                self.phases[idx].evidence.drain(0..overflow);
            }
        }
        self.phases[idx].updated_at_ms = now_ms;

        if passed {
            self.phases[idx].status = PhaseStatus::Passed;
            if self.auto_roll_enabled {
                if let Some(next_idx) = self
                    .phases
                    .iter()
                    .position(|p| p.status == PhaseStatus::Pending)
                {
                    self.phases[next_idx].status = PhaseStatus::Active;
                    self.phases[next_idx].pass_number = 1;
                    self.phases[next_idx].updated_at_ms = now_ms;
                    return AutoRollOutcome::AdvancedToNextPhase {
                        completed_phase_id: phase_id,
                        next_phase_id: self.phases[next_idx].id.clone(),
                    };
                }
            }
            if self.is_completed() {
                return AutoRollOutcome::PlanCompleted {
                    total_phases: self.phases.len(),
                    total_passes: self.total_passes_executed,
                };
            }
            return AutoRollOutcome::NoActivePhase;
        }

        // Verification failed: auto-roll remediation pass if budget remains
        let max_p = self.phases[idx].max_passes;
        if pass_no < max_p {
            let next_pass = pass_no + 1;
            self.phases[idx].pass_number = next_pass;
            self.phases[idx].status = PhaseStatus::Active;
            AutoRollOutcome::RolledRemediationPass {
                phase_id,
                next_pass_number: next_pass,
                max_passes: max_p,
            }
        } else {
            self.phases[idx].status = PhaseStatus::Failed;
            AutoRollOutcome::ExhaustedPasses {
                phase_id,
                max_passes: max_p,
            }
        }
    }

    /// Manually retries the active or most-recently-failed phase with a fresh pass budget reset.
    pub fn retry_current_or_failed(&mut self, now_ms: u64) -> bool {
        let target_idx = self.active_index().or_else(|| {
            self.phases
                .iter()
                .rposition(|p| p.status == PhaseStatus::Failed)
        });
        let Some(idx) = target_idx else {
            return false;
        };
        let p = &mut self.phases[idx];
        p.status = PhaseStatus::Active;
        p.pass_number = if p.pass_number >= p.max_passes {
            1
        } else {
            p.pass_number + 1
        };
        p.updated_at_ms = now_ms;
        self.updated_at_ms = now_ms;
        true
    }

    /// Skips the current active (or failed) phase and activates the next pending phase.
    pub fn skip_active(&mut self, now_ms: u64) -> AutoRollOutcome {
        let target_idx = self.active_index().or_else(|| {
            self.phases
                .iter()
                .position(|p| p.status == PhaseStatus::Failed)
        });
        let Some(idx) = target_idx else {
            return AutoRollOutcome::NoActivePhase;
        };
        let skipped_id = self.phases[idx].id.clone();
        self.phases[idx].status = PhaseStatus::Skipped;
        self.phases[idx].updated_at_ms = now_ms;
        self.updated_at_ms = now_ms;

        if let Some(next_idx) = self
            .phases
            .iter()
            .position(|p| p.status == PhaseStatus::Pending)
        {
            self.phases[next_idx].status = PhaseStatus::Active;
            self.phases[next_idx].pass_number = 1;
            self.phases[next_idx].updated_at_ms = now_ms;
            AutoRollOutcome::AdvancedToNextPhase {
                completed_phase_id: skipped_id,
                next_phase_id: self.phases[next_idx].id.clone(),
            }
        } else {
            AutoRollOutcome::PlanCompleted {
                total_phases: self.phases.len(),
                total_passes: self.total_passes_executed,
            }
        }
    }

    /// Rolls the plan back to `target_phase_id` (or the previous phase if omitted),
    /// re-activating that phase on Pass 1 and resetting all downstream phases to Pending.
    pub fn rollback_to_phase(&mut self, target_phase_id: Option<&str>, now_ms: u64) -> Option<String> {
        let idx = if let Some(id) = target_phase_id.filter(|s| !s.trim().is_empty()) {
            self.phases.iter().position(|p| p.id == id.trim())?
        } else if let Some(active) = self.active_index() {
            active.saturating_sub(1)
        } else {
            self.phases.len().checked_sub(1)?
        };
        let target_id = self.phases[idx].id.clone();
        for (i, phase) in self.phases.iter_mut().enumerate() {
            if i == idx {
                phase.status = PhaseStatus::Active;
                phase.pass_number = 1;
                phase.evidence.push("[Rollback] Phase re-activated on Pass 1".to_string());
                phase.updated_at_ms = now_ms;
            } else if i > idx {
                phase.status = PhaseStatus::Pending;
                phase.pass_number = 0;
                phase.evidence.clear();
                phase.updated_at_ms = now_ms;
            }
        }
        self.updated_at_ms = now_ms;
        Some(target_id)
    }
}
