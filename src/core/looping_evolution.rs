// [LAYER: CORE]
//! GEN-3 Looping Engineer — Pillar 1: RECURSIVE EVOLUTION COORDINATOR & GEN-3 BASELINE AUDITOR.
//!
//! Coordinates the 8-stage Recursive Engineering Lifecycle while strictly delegating
//! enforcement to `LoopingGovernanceGate` (Pillar 2) and stopping decisions to
//! `LoopingConvergenceGate` (Pillar 3). Maintains append-only operational records and the
//! persistent Self-Evolution Engineering Knowledge Base across interruptions and restarts.

use crate::core::looping_convergence::LoopingConvergenceGate;
use crate::core::looping_governance::{GovernanceVerdict, LoopingGovernanceGate};
use crate::core::titan_firewall_engine::TitanFirewallEngine;
use crate::domain::interfaces::{IJoyEngine, ILoopingEngineerStore, IWorkspaceSnapshotCas};
use crate::domain::types::looping_kb_types::{
    EngineeringKnowledgeBase, KnowledgeEntry, KnowledgeEntryKind,
};
use crate::domain::types::looping_record_types::{
    EngineeringCycleRecord, WorkstreamBudget, WorkstreamRecord,
};
use crate::domain::types::looping_types::{
    ConvergenceAssessment, EngineeringFinding, EvidenceLevel, FindingCategory, FindingDisposition,
    FindingSeverity, LifecycleStage, ReopenTriggerKind, TerminalState, VerificationReceipt,
};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::looping_convergence_math::{
    compute_finding_priority_score, compute_risk_adjusted_net_benefit, is_path_within_scope,
    is_self_modification_path, MarginalBenefitInput,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Input payload for creating a new Looping Engineer workstream.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorkstreamInput {
    pub id: Option<String>,
    pub title: String,
    pub objective: String,
    pub allowed_scopes: Vec<String>,
    pub mandatory_requirements: Vec<String>,
    pub baseline_summary: String,
    pub budget: Option<WorkstreamBudget>,
}

/// Input payload for recording an observed finding during Stage 2–3 discovery.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordFindingInput {
    pub category: FindingCategory,
    pub severity: FindingSeverity,
    pub evidence_level: EvidenceLevel,
    pub title: String,
    pub observed_limitation: String,
    pub reproducibility_evidence: String,
    pub underlying_cause: String,
    pub ceiling_analysis: String,
    pub proposed_correction: String,
    pub verification_method: String,
    pub potential_regressions: Vec<String>,
    pub affected_paths: Vec<String>,
    pub is_mandatory: bool,
    pub is_systemic: bool,
    pub confidence: f64,
    pub expected_improvement: f64,
    pub implementation_cost: f64,
    pub regression_risk: f64,
    pub trade_off_note: Option<String>,
    pub discovered_independently: bool,
}

/// Input payload for proposing and executing Stage 4–5 of an improvement cycle.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposeCycleInput {
    pub implementer_id: String,
    pub identified_finding_ids: Vec<String>,
    pub root_cause_analysis: String,
    pub prioritization_rationale: String,
    pub proposed_intervention: String,
    pub changed_files: Vec<String>,
    pub net_lines_added: i64,
    pub new_modules_added: usize,
    pub complexity_justification: Option<String>,
    pub fallback_recovery_strategy: Option<String>,
    pub proposed_patch_or_command: Option<String>,
    pub independent_reviewer_id: Option<String>,
    pub expected_improvement: f64,
    pub implementation_cost: f64,
    pub regression_probability: f64,
    pub maintenance_burden: f64,
    pub operational_complexity: f64,
    pub remaining_uncertainty: f64,
}

/// Input payload for Stage 6–7 verification submission.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitVerificationInput {
    pub claimed_evidence_level: EvidenceLevel,
    pub receipts: Vec<VerificationReceipt>,
    pub independent_review_notes: Vec<String>,
    pub measured_improvement: f64,
    pub residual_risks: Vec<String>,
    pub updated_quality_assessment: String,
    pub next_cycle_decision: String,
    pub satisfied_requirements_added: Vec<String>,
    pub tool_calls_delta: u32,
}

/// Foundational GEN-3 Looping Engineer Engine coordinating Evolution, Governance, and Convergence.
pub struct LoopingEngineerEngine {
    pub(crate) workspace_root: PathBuf,
    pub(crate) store: Arc<dyn ILoopingEngineerStore>,
    governance: LoopingGovernanceGate,
    cas: Arc<Mutex<Box<dyn IWorkspaceSnapshotCas>>>,
    pub(crate) joy_engine: Arc<dyn IJoyEngine>,
    pub(crate) state_lock: Mutex<()>,
}

impl LoopingEngineerEngine {
    pub fn new(
        workspace_root: PathBuf,
        store: Arc<dyn ILoopingEngineerStore>,
        firewall: Arc<TitanFirewallEngine>,
        cas: Arc<Mutex<Box<dyn IWorkspaceSnapshotCas>>>,
        joy_engine: Arc<dyn IJoyEngine>,
    ) -> Self {
        Self {
            workspace_root,
            store,
            governance: LoopingGovernanceGate::new(firewall),
            cas,
            joy_engine,
            state_lock: Mutex::new(()),
        }
    }

    pub fn create_workstream(
        &self,
        input: CreateWorkstreamInput,
    ) -> Result<WorkstreamRecord, String> {
        let _guard = lock_unpoison(&self.state_lock);
        let now = now_ms();
        let id = input
            .id
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("ws-{now}"));
        let record = WorkstreamRecord {
            id,
            title: input.title.trim().to_string(),
            objective: input.objective.trim().to_string(),
            allowed_scopes: if input.allowed_scopes.is_empty() {
                vec!["src".to_string()]
            } else {
                input.allowed_scopes
            },
            mandatory_requirements: input.mandatory_requirements,
            satisfied_requirements: Vec::new(),
            current_stage: LifecycleStage::EstablishReality,
            active_cycle_number: 0,
            tool_calls_used: 0,
            budget: input.budget.unwrap_or_default(),
            baseline_summary: input.baseline_summary,
            findings: Vec::new(),
            cycle_history: Vec::new(),
            residual_limitations: Vec::new(),
            terminal_state: None,
            last_convergence: None,
            reopen_history: Vec::new(),
            last_reopen_trigger: None,
            security_constraints_satisfied: true,
            missing_dependency_blocker: None,
            requires_authority_reason: None,
            unsafe_boundary_reason: None,
            created_at_ms: now,
            updated_at_ms: now,
        };
        self.store.save_workstream(&record)?;
        Ok(record)
    }

    pub fn list_workstreams(&self) -> Result<Vec<WorkstreamRecord>, String> {
        self.store.list_workstreams()
    }

    pub fn load_workstream(&self, id: &str) -> Result<WorkstreamRecord, String> {
        self.store
            .load_workstream(id)?
            .ok_or_else(|| format!("LOOPING_WORKSTREAM_NOT_FOUND: '{id}'"))
    }

    pub fn load_knowledge_base(&self) -> Result<EngineeringKnowledgeBase, String> {
        self.store.load_knowledge_base()
    }

    pub fn verify_store_integrity(&self) -> serde_json::Value {
        self.store.verify_integrity()
    }

    /// Records a discovered finding with deterministic risk-adjusted priority ranking (Stages 2–4).
    /// Out-of-scope findings are preserved as `OutOfScopeOpportunity` without expanding authority.
    pub fn record_finding(
        &self,
        workstream_id: &str,
        input: RecordFindingInput,
    ) -> Result<EngineeringFinding, String> {
        let _guard = lock_unpoison(&self.state_lock);
        let mut ws = self.load_workstream(workstream_id)?;
        if ws.terminal_state.is_some() {
            return Err(format!(
                "LOOPING_WORKSTREAM_STOPPED: Workstream '{}' is in terminal state {:?}; reopen with documented evidence first.",
                ws.id, ws.terminal_state
            ));
        }

        // Prevent duplicate speculative noise on repeated audits (Section 12: Repeated audit).
        let norm_title = input.title.trim().to_ascii_lowercase();
        if ws
            .findings
            .iter()
            .any(|f| f.title.trim().to_ascii_lowercase() == norm_title)
        {
            return Err(format!(
                "LOOPING_DUPLICATE_FINDING: Finding '{}' already recorded; repeated audits must not manufacture duplicate work.",
                input.title.trim()
            ));
        }

        let in_scope = input.affected_paths.is_empty()
            || input
                .affected_paths
                .iter()
                .all(|p| is_path_within_scope(p, &ws.allowed_scopes));
        let disposition = if !in_scope {
            FindingDisposition::OutOfScopeOpportunity
        } else if input.evidence_level == EvidenceLevel::E0 {
            FindingDisposition::BlockedPendingInfo
        } else {
            FindingDisposition::Open
        };

        let effective_confidence = match input.evidence_level {
            EvidenceLevel::E0 => 0.0,
            EvidenceLevel::E1 => input.confidence.clamp(0.0, 0.35),
            _ => input.confidence.clamp(0.0, 1.0),
        };
        let priority = compute_finding_priority_score(
            input.severity.weight(),
            input.category == FindingCategory::Security,
            input.category == FindingCategory::CorrectnessReliability,
            effective_confidence,
            input.expected_improvement,
            input.implementation_cost,
            input.regression_risk,
        );
        let now = now_ms();
        let finding = EngineeringFinding {
            id: format!("fnd-{}-{}", ws.findings.len() + 1, now % 100_000),
            cycle_discovered: ws.active_cycle_number.max(1),
            category: input.category,
            severity: input.severity,
            evidence_level: input.evidence_level,
            title: input.title.trim().to_string(),
            observed_limitation: input.observed_limitation,
            reproducibility_evidence: input.reproducibility_evidence,
            underlying_cause: input.underlying_cause,
            ceiling_analysis: input.ceiling_analysis,
            proposed_correction: input.proposed_correction,
            verification_method: input.verification_method,
            potential_regressions: input.potential_regressions,
            affected_paths: input.affected_paths,
            is_mandatory: input.is_mandatory && in_scope,
            is_systemic: input.is_systemic,
            confidence: input.confidence.clamp(0.0, 1.0),
            expected_improvement: input.expected_improvement,
            implementation_cost: input.implementation_cost,
            regression_risk: input.regression_risk,
            priority_score: priority,
            disposition,
            disposition_rationale: if !in_scope {
                Some("Outside assigned workstream scope; logged without expanding authority.".to_string())
            } else if input.evidence_level == EvidenceLevel::E0 {
                Some("Evidence level E0 (unknown/unverified); blocked pending concrete evidence.".to_string())
            } else {
                None
            },
            trade_off_note: input.trade_off_note,
            discovered_independently: input.discovered_independently,
            created_at_ms: now,
            updated_at_ms: now,
        };
        ws.findings.push(finding.clone());
        ws.findings.sort_by(|a, b| {
            b.priority_score
                .partial_cmp(&a.priority_score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        ws.current_stage = LifecycleStage::DiscoverSurface;
        ws.updated_at_ms = now;
        self.store.save_workstream(&ws)?;
        Ok(finding)
    }

    /// Assigns an explicit disposition to an existing finding (Section 3 Stage 7).
    /// Rejected hypotheses are automatically recorded in the Engineering Knowledge Base.
    pub fn dispose_finding(
        &self,
        workstream_id: &str,
        finding_id: &str,
        disposition: FindingDisposition,
        rationale: &str,
        actor_id: &str,
    ) -> Result<EngineeringFinding, String> {
        let _guard = lock_unpoison(&self.state_lock);
        if rationale.trim().len() < 8 {
            return Err(
                "LOOPING_DISPOSITION_RATIONALE_REQUIRED: Explicit disposition requires a non-empty rationale (>= 8 chars)."
                    .to_string(),
            );
        }
        let mut ws = self.load_workstream(workstream_id)?;
        let now = now_ms();
        let finding = ws
            .findings
            .iter_mut()
            .find(|f| f.id == finding_id)
            .ok_or_else(|| format!("LOOPING_FINDING_NOT_FOUND: '{finding_id}'"))?;
        finding.disposition = disposition;
        finding.disposition_rationale = Some(rationale.trim().to_string());
        finding.updated_at_ms = now;
        let updated = finding.clone();

        if disposition == FindingDisposition::AcceptedResidualRisk {
            ws.residual_limitations
                .push(format!("[{}] {}: {}", updated.id, updated.title, rationale.trim()));
        }
        ws.current_stage = LifecycleStage::RemediateFindings;
        ws.updated_at_ms = now;
        self.store.save_workstream(&ws)?;

        if disposition == FindingDisposition::RejectedWithEvidence {
            let _ = self.append_kb_entry_locked(KnowledgeEntry {
                id: format!("kb-rej-{now}"),
                kind: KnowledgeEntryKind::RejectedApproach,
                title: format!("Rejected hypothesis: {}", updated.title),
                summary: rationale.trim().to_string(),
                evidence_level: updated.evidence_level.max(EvidenceLevel::E2),
                evidence_refs: vec![updated.id.clone()],
                workstream_id: Some(ws.id.clone()),
                author_id: actor_id.to_string(),
                reviewer_id: None,
                retired: false,
                created_at_ms: now,
            });
        }
        Ok(updated)
    }

    /// Documents residual limitations explicitly (required by Section 6.1 Condition 8).
    pub fn document_residual_limitation(
        &self,
        workstream_id: &str,
        limitation: &str,
    ) -> Result<WorkstreamRecord, String> {
        let _guard = lock_unpoison(&self.state_lock);
        let mut ws = self.load_workstream(workstream_id)?;
        let trimmed = limitation.trim();
        if trimmed.len() < 8 {
            return Err("Residual limitation description must be at least 8 characters.".to_string());
        }
        ws.residual_limitations.push(trimmed.to_string());
        ws.updated_at_ms = now_ms();
        self.store.save_workstream(&ws)?;
        Ok(ws)
    }

    /// Proposes a cycle (Stages 4–5): captures a recoverable CAS baseline snapshot, runs the
    /// independent Governance Pre-Implementation Gate, and records the cycle traceably.
    pub fn propose_cycle(
        &self,
        workstream_id: &str,
        input: ProposeCycleInput,
    ) -> Result<(EngineeringCycleRecord, GovernanceVerdict), String> {
        let _guard = lock_unpoison(&self.state_lock);
        let mut ws = self.load_workstream(workstream_id)?;
        if ws.terminal_state.is_some() {
            return Err(format!(
                "LOOPING_WORKSTREAM_STOPPED: Cannot start cycle while workstream is {:?}",
                ws.terminal_state
            ));
        }
        // Fail closed if a cycle targets ONLY unverified E0 speculative findings.
        if !input.identified_finding_ids.is_empty() {
            let referenced: Vec<&EngineeringFinding> = ws
                .findings
                .iter()
                .filter(|f| input.identified_finding_ids.contains(&f.id))
                .collect();
            if !referenced.is_empty()
                && referenced.iter().all(|f| f.evidence_level == EvidenceLevel::E0)
            {
                return Err(
                    "LOOPING_SPECULATIVE_CYCLE_BLOCKED: Cannot launch an engineering cycle targeting only unverified E0 speculative findings. Reproduce with concrete runtime evidence or accept residual risk."
                        .to_string(),
                );
            }
        }

        let now = now_ms();
        let next_num = ws.cycle_history.len() as u32 + 1;
        let snapshot_id = if !input.changed_files.is_empty() {
            lock_unpoison(&self.cas)
                .capture_snapshot(&format!("looping-{}-c{}", ws.id, next_num), next_num as u64)
                .ok()
        } else {
            None
        };

        let is_self_mod = input
            .changed_files
            .iter()
            .any(|p| is_self_modification_path(p));

        let cycle = EngineeringCycleRecord {
            cycle_number: next_num,
            workstream_id: ws.id.clone(),
            scope_paths: ws.allowed_scopes.clone(),
            baseline_condition: ws.baseline_summary.clone(),
            baseline_snapshot_id: snapshot_id,
            fallback_recovery_strategy: input.fallback_recovery_strategy,
            identified_finding_ids: input.identified_finding_ids,
            claimed_evidence_level: EvidenceLevel::E2,
            certified_evidence_level: EvidenceLevel::E2,
            root_cause_analysis: input.root_cause_analysis,
            prioritization_rationale: input.prioritization_rationale,
            proposed_intervention: input.proposed_intervention,
            implementer_id: input.implementer_id,
            changed_files: input.changed_files,
            net_lines_added: input.net_lines_added,
            new_modules_added: input.new_modules_added,
            complexity_justification: input.complexity_justification,
            verification_receipts: Vec::new(),
            independent_review_notes: Vec::new(),
            independent_reviewer_id: input.independent_reviewer_id,
            regression_passed: true,
            rolled_back: false,
            rollback_reason: None,
            residual_risks: Vec::new(),
            expected_improvement: input.expected_improvement,
            measured_improvement: 0.0,
            implementation_cost: input.implementation_cost,
            regression_probability: input.regression_probability,
            maintenance_burden: input.maintenance_burden,
            operational_complexity: input.operational_complexity,
            remaining_uncertainty: input.remaining_uncertainty,
            risk_adjusted_net_benefit: 0.0,
            updated_quality_assessment: "Pending independent verification".to_string(),
            next_cycle_decision: "Awaiting Stage 6 verification".to_string(),
            disposition_summary: "In progress".to_string(),
            is_self_modification: is_self_mod,
            governance_approved: false,
            started_at_ms: now,
            completed_at_ms: None,
        };

        let verdict = self.governance.evaluate_pre_implementation(
            &ws,
            &cycle,
            input.proposed_patch_or_command.as_deref(),
        );

        if verdict.unsafe_boundary_triggered {
            ws.security_constraints_satisfied = false;
            ws.unsafe_boundary_reason = Some(verdict.violations.join(" | "));
            ws.terminal_state = Some(TerminalState::Unsafe);
        } else if verdict.requires_human_authority {
            ws.requires_authority_reason = Some(verdict.violations.join(" | "));
            ws.terminal_state = Some(TerminalState::RequiresAuthority);
        }

        if verdict.approved {
            ws.active_cycle_number = next_num;
            ws.current_stage = LifecycleStage::Implement;
            ws.cycle_history.push(cycle.clone());
        }
        ws.updated_at_ms = now;
        self.store.save_workstream(&ws)?;
        Ok((cycle, verdict))
    }

    /// Submits independent verification receipts (Stages 6–8), enforces Governance rollback on
    /// regression, computes risk-adjusted marginal net benefit, and updates the Knowledge Base.
    pub fn verify_active_cycle(
        &self,
        workstream_id: &str,
        input: SubmitVerificationInput,
    ) -> Result<(EngineeringCycleRecord, GovernanceVerdict), String> {
        let _guard = lock_unpoison(&self.state_lock);
        let mut ws = self.load_workstream(workstream_id)?;
        let now = now_ms();
        let last_idx = ws
            .cycle_history
            .len()
            .checked_sub(1)
            .ok_or_else(|| "LOOPING_NO_ACTIVE_CYCLE: No cycle proposed yet.".to_string())?;

        // Prepare proposed cycle update before independent Governance verdict.
        let mut candidate = ws.cycle_history[last_idx].clone();
        candidate.claimed_evidence_level = input.claimed_evidence_level;
        candidate.verification_receipts = input.receipts.clone();
        candidate.independent_review_notes = input.independent_review_notes;
        candidate.measured_improvement = input.measured_improvement;
        candidate.residual_risks = input.residual_risks.clone();
        candidate.updated_quality_assessment = input.updated_quality_assessment;
        candidate.next_cycle_decision = input.next_cycle_decision;

        let verdict =
            self.governance
                .evaluate_post_verification(&ws, &candidate, &input.receipts);

        candidate.certified_evidence_level = verdict.certified_evidence_level;
        candidate.governance_approved = verdict.approved;
        candidate.regression_passed = !verdict.requires_rollback;

        if verdict.requires_rollback {
            // Automatic recoverable rollback via CAS baseline snapshot!
            if let Some(ref snap_id) = candidate.baseline_snapshot_id {
                let _ = lock_unpoison(&self.cas).restore_full_snapshot(snap_id);
            }
            candidate.rolled_back = true;
            candidate.rollback_reason = Some(verdict.violations.join(" | "));
            candidate.disposition_summary = "ROLLED_BACK_ON_REGRESSION".to_string();
            candidate.risk_adjusted_net_benefit = -1.0;

            let _ = self.append_kb_entry_locked(KnowledgeEntry {
                id: format!("kb-reg-{now}"),
                kind: KnowledgeEntryKind::HistoricalRegression,
                title: format!(
                    "Regression rolled back in {} cycle {}",
                    ws.id, candidate.cycle_number
                ),
                summary: verdict.violations.join(" | "),
                evidence_level: EvidenceLevel::E3,
                evidence_refs: candidate
                    .verification_receipts
                    .iter()
                    .map(|r| r.id.clone())
                    .collect(),
                workstream_id: Some(ws.id.clone()),
                author_id: candidate.implementer_id.clone(),
                reviewer_id: candidate
                    .verification_receipts
                    .first()
                    .map(|r| r.verifier_id.clone()),
                retired: false,
                created_at_ms: now,
            });
        } else {
            let net = compute_risk_adjusted_net_benefit(MarginalBenefitInput {
                expected_improvement: candidate.expected_improvement,
                measured_improvement: candidate.measured_improvement,
                implementation_cost: candidate.implementation_cost,
                regression_probability: candidate.regression_probability,
                maintenance_burden: candidate.maintenance_burden,
                operational_complexity: candidate.operational_complexity,
                remaining_uncertainty: candidate.remaining_uncertainty,
            });
            candidate.risk_adjusted_net_benefit = net;
            candidate.disposition_summary = if verdict.approved {
                "VERIFIED_AND_PROMOTED".to_string()
            } else {
                format!("GOVERNANCE_REJECTED: {}", verdict.violations.join(" | "))
            };

            if verdict.approved {
                for fid in &candidate.identified_finding_ids {
                    if let Some(f) = ws.findings.iter_mut().find(|f| &f.id == fid) {
                        f.disposition = FindingDisposition::Corrected;
                        f.evidence_level = verdict.certified_evidence_level;
                        f.disposition_rationale = Some(format!(
                            "Corrected in cycle {} and certified at {}",
                            candidate.cycle_number,
                            verdict.certified_evidence_level.label()
                        ));
                        f.updated_at_ms = now;
                    }
                }
                for req in input.satisfied_requirements_added {
                    if !ws.satisfied_requirements.contains(&req) {
                        ws.satisfied_requirements.push(req);
                    }
                }
                for r in &input.residual_risks {
                    if !ws.residual_limitations.contains(r) {
                        ws.residual_limitations.push(r.clone());
                    }
                }
                let _ = self.append_kb_entry_locked(KnowledgeEntry {
                    id: format!("kb-rem-{now}"),
                    kind: KnowledgeEntryKind::RemediationStrategy,
                    title: format!("Verified remediation ({} c{})", ws.id, candidate.cycle_number),
                    summary: candidate.proposed_intervention.clone(),
                    evidence_level: verdict.certified_evidence_level,
                    evidence_refs: candidate
                        .verification_receipts
                        .iter()
                        .map(|r| r.id.clone())
                        .collect(),
                    workstream_id: Some(ws.id.clone()),
                    author_id: candidate.implementer_id.clone(),
                    reviewer_id: candidate
                        .verification_receipts
                        .iter()
                        .find(|r| !r.verifier_id.eq_ignore_ascii_case(&candidate.implementer_id))
                        .map(|r| r.verifier_id.clone()),
                    retired: false,
                    created_at_ms: now,
                });
            }
        }

        candidate.completed_at_ms = Some(now);
        ws.cycle_history[last_idx] = candidate.clone();
        ws.tool_calls_used = ws.tool_calls_used.saturating_add(input.tool_calls_delta);
        ws.current_stage = LifecycleStage::ReassessCeiling;
        ws.updated_at_ms = now;
        self.store.save_workstream(&ws)?;
        Ok((candidate, verdict))
    }

    /// Runs Pillar 3 (`LoopingConvergenceGate`) independently and persists any terminal state.
    pub fn evaluate_convergence(
        &self,
        workstream_id: &str,
    ) -> Result<(WorkstreamRecord, ConvergenceAssessment), String> {
        let _guard = lock_unpoison(&self.state_lock);
        let mut ws = self.load_workstream(workstream_id)?;
        let assessment = LoopingConvergenceGate::evaluate(&ws);
        ws.terminal_state = assessment.terminal_state;
        ws.last_convergence = Some(assessment.clone());
        ws.updated_at_ms = now_ms();
        self.store.save_workstream(&ws)?;
        Ok((ws, assessment))
    }

    /// Reopens a stopped/converged workstream ONLY when a documented evidence trigger exists (Section 6.5).
    pub fn reopen_workstream(
        &self,
        workstream_id: &str,
        trigger: ReopenTriggerKind,
        evidence_ref: &str,
    ) -> Result<WorkstreamRecord, String> {
        let _guard = lock_unpoison(&self.state_lock);
        let mut ws = self.load_workstream(workstream_id)?;
        let note = LoopingConvergenceGate::validate_reopen(&ws, trigger, evidence_ref)?;
        ws.terminal_state = None;
        ws.unsafe_boundary_reason = None;
        ws.requires_authority_reason = None;
        ws.missing_dependency_blocker = None;
        ws.security_constraints_satisfied = true;
        ws.last_reopen_trigger = Some(trigger);
        ws.reopen_history.push(note);
        ws.current_stage = LifecycleStage::EstablishReality;
        ws.updated_at_ms = now_ms();
        self.store.save_workstream(&ws)?;
        Ok(ws)
    }

    /// Updates a workstream's budget via the independent Governance anti-weakening validator.
    pub fn update_budget(
        &self,
        workstream_id: &str,
        proposed: WorkstreamBudget,
        actor_id: &str,
        independent_approver_id: Option<&str>,
    ) -> Result<WorkstreamRecord, String> {
        let _guard = lock_unpoison(&self.state_lock);
        let mut ws = self.load_workstream(workstream_id)?;
        self.governance
            .validate_budget_update(&ws.budget, &proposed, actor_id, independent_approver_id)?;
        ws.budget = proposed;
        ws.updated_at_ms = now_ms();
        self.store.save_workstream(&ws)?;
        Ok(ws)
    }

    /// Appends a verified entry to the persistent Self-Evolution Engineering Knowledge Base.
    /// Methodology revisions, architectural decisions, and verified patterns require an independent
    /// reviewer distinct from the author (either explicitly supplied or backed by a passed,
    /// non-regressing independent `VerificationReceipt` on the linked workstream — `MEM-002`).
    pub fn record_knowledge_entry(
        &self,
        mut entry: KnowledgeEntry,
    ) -> Result<EngineeringKnowledgeBase, String> {
        let _guard = lock_unpoison(&self.state_lock);
        if matches!(
            entry.kind,
            KnowledgeEntryKind::MethodologyRevision
                | KnowledgeEntryKind::ArchitecturalDecision
                | KnowledgeEntryKind::VerifiedPattern
        ) {
            let mut reviewer = entry.reviewer_id.as_deref().unwrap_or("").trim().to_string();
            if reviewer.is_empty() {
                if let Some(ref ws_id) = entry.workstream_id {
                    if let Ok(Some(ws)) = self.store.load_workstream(ws_id) {
                        if let Some(indep) = ws
                            .cycle_history
                            .iter()
                            .rev()
                            .flat_map(|c| c.verification_receipts.iter())
                            .find(|r| {
                                r.passed
                                    && !r.regression_detected
                                    && !r.verifier_id.trim().is_empty()
                                    && !r
                                        .verifier_id
                                        .trim()
                                        .eq_ignore_ascii_case(entry.author_id.trim())
                            })
                        {
                            reviewer = indep.verifier_id.clone();
                            entry.reviewer_id = Some(reviewer.clone());
                        }
                    }
                }
            }
            if reviewer.is_empty() || reviewer.eq_ignore_ascii_case(entry.author_id.trim()) {
                return Err(
                    "LOOPING_METHODOLOGY_REVIEW_REQUIRED: Self-evolution methodology revisions, architectural decisions, and verified patterns require an independent reviewer distinct from the author."
                        .to_string(),
                );
            }
        }
        self.append_kb_entry_locked(entry)
    }

    fn append_kb_entry_locked(
        &self,
        entry: KnowledgeEntry,
    ) -> Result<EngineeringKnowledgeBase, String> {
        let mut kb = self.store.load_knowledge_base()?;
        kb.version = kb.version.max(1);
        kb.entries.push(entry);
        kb.updated_at_ms = now_ms();
        self.store.save_knowledge_base(&kb)?;
        Ok(kb)
    }
}
