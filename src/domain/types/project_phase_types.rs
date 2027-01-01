// [LAYER: DOMAIN]
//! Pure domain state machine for Auto-Rolling, Auto-Updating Project Phases, Milestones,
//! Context Ledger Budgets, and Exit Gates (`G51`–`G58`, `<= 3` structs, 0% I/O).

use crate::domain::types::phase_types::PhaseStatus;
use serde::{Deserialize, Serialize};

pub const MAX_PROJECT_PHASES: usize = 8;
pub const MAX_MILESTONES_PER_PHASE: usize = 8;
pub const DEFAULT_PHASE_CONTEXT_BUDGET_TOKENS: usize = 64_000;
pub const MIN_PHASE_CONTEXT_BUDGET_TOKENS: usize = 8_000;
pub const MAX_PHASE_CONTEXT_BUDGET_TOKENS: usize = 256_000;
pub const MAX_PHASE_CHECKPOINTS: usize = 32;

/// Lifecycle state of an individual deliverable milestone within a project phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MilestoneStatus {
    #[default]
    Pending,
    InProgress,
    Completed,
    Failed,
    Skipped,
}

impl MilestoneStatus {
    pub fn from_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "pending" | "todo" => Some(Self::Pending),
            "in_progress" | "inprogress" | "active" => Some(Self::InProgress),
            "completed" | "done" | "passed" => Some(Self::Completed),
            "failed" | "blocked" => Some(Self::Failed),
            "skipped" => Some(Self::Skipped),
            _ => None,
        }
    }

    pub fn is_satisfied(self) -> bool {
        matches!(self, Self::Completed | Self::Skipped)
    }
}

/// Deterministic outcome returned when advancing or auto-rolling a project phase gate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectPhaseRollOutcome {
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
    AllPhasesCompleted {
        total_phases: usize,
        total_rolls: u32,
    },
    NoActivePhase,
}

/// Single verifiable milestone inside a project phase (`G51`, `G52`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMilestone {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub status: MilestoneStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_bot_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_id: Option<String>,
    #[serde(default)]
    pub owned_files: Vec<String>,
    #[serde(default)]
    pub evidence: Vec<String>,
    #[serde(default)]
    pub updated_at_ms: u64,
}

/// Single auto-rolling project phase with milestones, context budget, and exit gate (`G51`–`G54`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectPhase {
    pub id: String,
    pub index: usize,
    pub title: String,
    pub objective: String,
    pub exit_gate_criteria: String,
    #[serde(default)]
    pub requires_docs_sync: bool,
    pub status: PhaseStatus,
    pub pass_number: u32,
    pub max_passes: u32,
    #[serde(default = "default_phase_context_budget")]
    pub context_budget_tokens: usize,
    #[serde(default)]
    pub allocated_context_tokens: usize,
    #[serde(default)]
    pub milestones: Vec<ProjectMilestone>,
    #[serde(default)]
    pub gate_evidence: Vec<String>,
    pub updated_at_ms: u64,
}

fn default_phase_context_budget() -> usize {
    DEFAULT_PHASE_CONTEXT_BUDGET_TOKENS
}

impl ProjectPhase {
    pub fn completed_milestones(&self) -> usize {
        self.milestones
            .iter()
            .filter(|m| m.status.is_satisfied())
            .count()
    }

    pub fn all_milestones_satisfied(&self) -> bool {
        !self.milestones.is_empty() && self.milestones.iter().all(|m| m.status.is_satisfied())
    }
}

/// Persistent auto-rolling phase & milestone roadmap bound 1-to-1 to an `AutopilotMission` (`G51`–`G58`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectPhasePlan {
    pub plan_id: String,
    pub mission_id: String,
    #[serde(default = "default_auto_roll")]
    pub auto_roll_enabled: bool,
    #[serde(default)]
    pub total_rolls: u32,
    #[serde(default)]
    pub context_ledger_checkpoints: Vec<String>,
    #[serde(default)]
    pub phases: Vec<ProjectPhase>,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}

fn default_auto_roll() -> bool {
    true
}

impl ProjectPhasePlan {
    /// Auto-bootstraps the canonical 4-Phase Sovereign Project Plan for every new mission (`G51`).
    pub fn default_sovereign_for_mission(mission_id: &str, objective: &str, now_ms: u64) -> Self {
        let short_obj: String = objective.trim().chars().take(120).collect();
        let phases = vec![
            ProjectPhase {
                id: "phase-1".to_string(),
                index: 1,
                title: "Phase 1 · Discovery, Architecture & /docs Grounding".to_string(),
                objective: format!("Ground '{short_obj}' in /docs wiki/KB/ADRs, define interfaces, and decompose non-overlapping scoped handoffs."),
                exit_gate_criteria: "Diátaxis docs brief audited, contracts posted to Blackboard, and specialist handoffs scoped.".to_string(),
                requires_docs_sync: false,
                status: PhaseStatus::Active,
                pass_number: 1,
                max_passes: 3,
                context_budget_tokens: 48_000,
                allocated_context_tokens: 0,
                milestones: vec![
                    ProjectMilestone {
                        id: "M1.1".to_string(),
                        title: "Diátaxis Wiki/KB/ADR Grounding & Zone Map".to_string(),
                        status: MilestoneStatus::Pending,
                        owner_bot_id: None,
                        job_id: None,
                        owned_files: Vec::new(),
                        evidence: Vec::new(),
                        updated_at_ms: now_ms,
                    },
                    ProjectMilestone {
                        id: "M1.2".to_string(),
                        title: "Contract & Non-Overlapping Handoff Decomposition".to_string(),
                        status: MilestoneStatus::Pending,
                        owner_bot_id: None,
                        job_id: None,
                        owned_files: Vec::new(),
                        evidence: Vec::new(),
                        updated_at_ms: now_ms,
                    },
                ],
                gate_evidence: Vec::new(),
                updated_at_ms: now_ms,
            },
            ProjectPhase {
                id: "phase-2".to_string(),
                index: 2,
                title: "Phase 2 · Scoped Implementation & Ledger Confinement".to_string(),
                objective: "Execute file-scoped specialist handoffs under hard PM write-scope confinement and zero overlap.".to_string(),
                exit_gate_criteria: "All scoped implementation milestones completed with 0 unresolved PM scope violations.".to_string(),
                requires_docs_sync: false,
                status: PhaseStatus::Pending,
                pass_number: 0,
                max_passes: 3,
                context_budget_tokens: DEFAULT_PHASE_CONTEXT_BUDGET_TOKENS,
                allocated_context_tokens: 0,
                milestones: vec![
                    ProjectMilestone {
                        id: "M2.1".to_string(),
                        title: "Core & Infrastructure Scoped Implementation".to_string(),
                        status: MilestoneStatus::Pending,
                        owner_bot_id: None,
                        job_id: None,
                        owned_files: Vec::new(),
                        evidence: Vec::new(),
                        updated_at_ms: now_ms,
                    },
                    ProjectMilestone {
                        id: "M2.2".to_string(),
                        title: "UI / RPC Integration & Contract Parity".to_string(),
                        status: MilestoneStatus::Pending,
                        owner_bot_id: None,
                        job_id: None,
                        owned_files: Vec::new(),
                        evidence: Vec::new(),
                        updated_at_ms: now_ms,
                    },
                ],
                gate_evidence: Vec::new(),
                updated_at_ms: now_ms,
            },
            ProjectPhase {
                id: "phase-3".to_string(),
                index: 3,
                title: "Phase 3 · Verification, Hardening & Joyzoning Gate".to_string(),
                objective: "Run unit/integration suites, clippy -D warnings, Swift tests, and Joyzoning structural checks.".to_string(),
                exit_gate_criteria: "cargo test, cargo clippy -D warnings, swift test, and meow-joy check exit 0.".to_string(),
                requires_docs_sync: false,
                status: PhaseStatus::Pending,
                pass_number: 0,
                max_passes: 3,
                context_budget_tokens: 48_000,
                allocated_context_tokens: 0,
                milestones: vec![
                    ProjectMilestone {
                        id: "M3.1".to_string(),
                        title: "Deterministic Regression & Clippy Verification".to_string(),
                        status: MilestoneStatus::Pending,
                        owner_bot_id: None,
                        job_id: None,
                        owned_files: Vec::new(),
                        evidence: Vec::new(),
                        updated_at_ms: now_ms,
                    },
                    ProjectMilestone {
                        id: "M3.2".to_string(),
                        title: "Joyzoning Tier-1 & Zero-Cycle Structural Audit".to_string(),
                        status: MilestoneStatus::Pending,
                        owner_bot_id: None,
                        job_id: None,
                        owned_files: Vec::new(),
                        evidence: Vec::new(),
                        updated_at_ms: now_ms,
                    },
                ],
                gate_evidence: Vec::new(),
                updated_at_ms: now_ms,
            },
            ProjectPhase {
                id: "phase-4".to_string(),
                index: 4,
                title: "Phase 4 · Sovereign Documentation Roll & MAJO Closeout".to_string(),
                objective: "Synchronize ROADMAP/CHANGELOG/Wiki docs, verify docs-check, and deliver MAJO executive summary.".to_string(),
                exit_gate_criteria: "Workspace Blackboard doc-drift == 0, docs-check OK, and executive closeout delivered.".to_string(),
                requires_docs_sync: true,
                status: PhaseStatus::Pending,
                pass_number: 0,
                max_passes: 2,
                context_budget_tokens: 32_000,
                allocated_context_tokens: 0,
                milestones: vec![
                    ProjectMilestone {
                        id: "M4.1".to_string(),
                        title: "ROADMAP, CHANGELOG & Diátaxis Wiki Sync".to_string(),
                        status: MilestoneStatus::Pending,
                        owner_bot_id: None,
                        job_id: None,
                        owned_files: Vec::new(),
                        evidence: Vec::new(),
                        updated_at_ms: now_ms,
                    },
                    ProjectMilestone {
                        id: "M4.2".to_string(),
                        title: "MAJO Executive Closeout & Delivery".to_string(),
                        status: MilestoneStatus::Pending,
                        owner_bot_id: None,
                        job_id: None,
                        owned_files: Vec::new(),
                        evidence: Vec::new(),
                        updated_at_ms: now_ms,
                    },
                ],
                gate_evidence: Vec::new(),
                updated_at_ms: now_ms,
            },
        ];
        Self {
            plan_id: format!("pplan-{mission_id}"),
            mission_id: mission_id.to_string(),
            auto_roll_enabled: true,
            total_rolls: 0,
            context_ledger_checkpoints: Vec::new(),
            phases,
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
        }
    }

    pub fn active_index(&self) -> Option<usize> {
        self.phases
            .iter()
            .position(|p| matches!(p.status, PhaseStatus::Active | PhaseStatus::Verifying))
    }

    pub fn active_phase(&self) -> Option<&ProjectPhase> {
        self.active_index().and_then(|i| self.phases.get(i))
    }

    pub fn active_phase_mut(&mut self) -> Option<&mut ProjectPhase> {
        let idx = self.active_index()?;
        self.phases.get_mut(idx)
    }

    pub fn is_completed(&self) -> bool {
        !self.phases.is_empty() && self.phases.iter().all(|p| p.status.is_terminal())
    }

    /// Compact KV-cache-stable phase/milestone banner + prior-phase context checkpoints (`G53`, `G54`, `G64`).
    pub fn active_phase_anchor(&self, milestone_id: Option<&str>) -> Option<String> {
        let p = self.active_phase()?;
        let ms_tag = milestone_id
            .and_then(|mid| p.milestones.iter().find(|m| m.id == mid))
            .map(|m| format!("Milestone `{}` ({})", m.id, m.title))
            .unwrap_or_else(|| {
                format!(
                    "Milestones {}/{} done",
                    p.completed_milestones(),
                    p.milestones.len()
                )
            });
        let ckpt_block = if self.context_ledger_checkpoints.is_empty() {
            String::new()
        } else {
            let recent: Vec<String> = self
                .context_ledger_checkpoints
                .iter()
                .rev()
                .take(3)
                .rev()
                .map(|c| format!("- {c}"))
                .collect();
            format!("\nPrior Phase Checkpoints:\n{}", recent.join("\n"))
        };
        Some(format!(
            "[AUTO-ROLL PHASE {}/{} `{}` · PASS {}/{} · {} · Context Ledger {}/{} tok]\nExit Gate: {}{ckpt_block}",
            p.index,
            self.phases.len(),
            p.id,
            p.pass_number.max(1),
            p.max_passes,
            ms_tag,
            p.allocated_context_tokens,
            p.context_budget_tokens,
            p.exit_gate_criteria
        ))
    }

    /// Evaluates a verification result on the active phase, recording a context checkpoint and
    /// auto-rolling forward (or into a bounded remediation pass) (`G51`, `G52`).
    pub fn verify_active_phase(
        &mut self,
        passed: bool,
        evidence: &str,
        now_ms: u64,
    ) -> ProjectPhaseRollOutcome {
        let Some(idx) = self.active_index() else {
            return ProjectPhaseRollOutcome::NoActivePhase;
        };
        self.total_rolls = self.total_rolls.saturating_add(1);
        self.updated_at_ms = now_ms;
        let phase_id = self.phases[idx].id.clone();
        let phase_title = self.phases[idx].title.clone();
        let pass_no = self.phases[idx].pass_number.max(1);
        let ev = evidence.trim();
        if !ev.is_empty() {
            let tag = if passed { "PASS" } else { "RETRY" };
            let entry = format!("[Pass {pass_no} {tag}] {ev}");
            self.phases[idx].gate_evidence.push(entry);
            if self.phases[idx].gate_evidence.len() > 8 {
                let excess = self.phases[idx].gate_evidence.len() - 8;
                self.phases[idx].gate_evidence.drain(0..excess);
            }
        }
        self.phases[idx].updated_at_ms = now_ms;

        if passed {
            self.phases[idx].status = PhaseStatus::Passed;
            self.phases[idx].allocated_context_tokens = 0;
            for ms in &mut self.phases[idx].milestones {
                if !ms.status.is_satisfied() {
                    ms.status = MilestoneStatus::Completed;
                    ms.updated_at_ms = now_ms;
                }
            }
            let ckpt = format!(
                "{phase_id} ({phase_title}) PASSED on pass {pass_no}: {}",
                if ev.is_empty() { "Gate verified" } else { ev }
            );
            self.context_ledger_checkpoints.push(ckpt);
            if self.context_ledger_checkpoints.len() > MAX_PHASE_CHECKPOINTS {
                let excess = self.context_ledger_checkpoints.len() - MAX_PHASE_CHECKPOINTS;
                self.context_ledger_checkpoints.drain(0..excess);
            }
            if self.auto_roll_enabled {
                if let Some(next_idx) = self
                    .phases
                    .iter()
                    .position(|p| p.status == PhaseStatus::Pending)
                {
                    self.phases[next_idx].status = PhaseStatus::Active;
                    self.phases[next_idx].pass_number = 1;
                    self.phases[next_idx].updated_at_ms = now_ms;
                    return ProjectPhaseRollOutcome::AdvancedToNextPhase {
                        completed_phase_id: phase_id,
                        next_phase_id: self.phases[next_idx].id.clone(),
                    };
                }
            }
            if self.is_completed() {
                return ProjectPhaseRollOutcome::AllPhasesCompleted {
                    total_phases: self.phases.len(),
                    total_rolls: self.total_rolls,
                };
            }
            return ProjectPhaseRollOutcome::NoActivePhase;
        }

        let max_p = self.phases[idx].max_passes;
        if pass_no < max_p {
            let next_pass = pass_no + 1;
            self.phases[idx].pass_number = next_pass;
            self.phases[idx].status = PhaseStatus::Active;
            ProjectPhaseRollOutcome::RolledRemediationPass {
                phase_id,
                next_pass_number: next_pass,
                max_passes: max_p,
            }
        } else {
            self.phases[idx].status = PhaseStatus::Failed;
            ProjectPhaseRollOutcome::ExhaustedPasses {
                phase_id,
                max_passes: max_p,
            }
        }
    }

    /// Renders a deterministic `/docs`-style auto-updating Markdown roadmap of all phases & milestones (`G55`, `G62`).
    pub fn render_roadmap_markdown(&self) -> String {
        let mut out = format!(
            "<!-- [LAYER: UI] -->\n# Auto-Rolling Project Phase Ledger (`{}`)\n> Auto-Roll: `{}` · Total Rolls: `{}` · Checkpoints: `{}`\n\n",
            self.mission_id,
            if self.auto_roll_enabled { "ENABLED" } else { "MANUAL" },
            self.total_rolls,
            self.context_ledger_checkpoints.len()
        );
        for p in &self.phases {
            let icon = match p.status {
                PhaseStatus::Passed => "[x]",
                PhaseStatus::Active | PhaseStatus::Verifying => "[~]",
                PhaseStatus::Failed => "[!]",
                PhaseStatus::Skipped => "[-]",
                PhaseStatus::Pending => "[ ]",
            };
            out.push_str(&format!(
                "## {icon} {} (`{}` · Pass {}/{} · Context {}/{} tok)\n- **Objective**: {}\n- **Exit Gate**: {}\n",
                p.title,
                p.id,
                p.pass_number,
                p.max_passes,
                p.allocated_context_tokens,
                p.context_budget_tokens,
                p.objective,
                p.exit_gate_criteria
            ));
            for m in &p.milestones {
                let m_icon = match m.status {
                    MilestoneStatus::Completed => "[x]",
                    MilestoneStatus::InProgress => "[~]",
                    MilestoneStatus::Failed => "[!]",
                    MilestoneStatus::Skipped => "[-]",
                    MilestoneStatus::Pending => "[ ]",
                };
                let owner = m
                    .owner_bot_id
                    .as_deref()
                    .map(|b| format!(" (`{b}`)"))
                    .unwrap_or_default();
                out.push_str(&format!("  - {m_icon} **{}**: {}{owner}\n", m.id, m.title));
            }
            out.push('\n');
        }
        if !self.context_ledger_checkpoints.is_empty() {
            out.push_str("## Frozen Context Ledger Checkpoints\n");
            for c in &self.context_ledger_checkpoints {
                out.push_str(&format!("- {c}\n"));
            }
            out.push('\n');
        }
        out
    }
}
