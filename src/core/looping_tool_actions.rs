// [LAYER: CORE]
//! Native `bot_coordinate` actions exposing the full 8-stage GEN-3 Looping Engineer lifecycle,
//! in-process workspace diagnostics, independent Arbiter verification dispatch, and persistent
//! Knowledge Base search directly to `looping-engineer`, MAJO CEO, PM, and Arbiter (`G127`–`G144`).

use crate::core::joy_tools::dispatch_meow_joy_tool;
use crate::core::looping_evolution::{
    CreateWorkstreamInput, ProposeCycleInput, RecordFindingInput, SubmitVerificationInput,
};
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::IBotJobDispatcher;
use crate::domain::types::autopilot_types::DEFAULT_ARBITER_BOT_ID;
use crate::domain::types::bot_types::BotJobPayload;
use crate::domain::types::looping_kb_types::{KnowledgeEntry, KnowledgeEntryKind};
use crate::domain::types::looping_types::{
    EvidenceLevel, FindingCategory, FindingDisposition, FindingSeverity, ReopenTriggerKind,
    VerificationReceipt,
};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use serde_json::{json, Map, Value};
use std::path::Path;

impl ToolRegistry {
    /// Dispatches all 14 native Looping Engineer actions inside `bot_coordinate`.
    pub(crate) fn try_dispatch_looping_engineer_action(
        &self,
        action: &str,
        args: &Map<String, Value>,
        cwd: &Path,
    ) -> Option<Result<(Value, bool), String>> {
        match action {
            "looping_status"
            | "looping_audit_gen3"
            | "looping_run_diagnostics"
            | "looping_create_workstream"
            | "looping_record_finding"
            | "looping_dispose_finding"
            | "looping_document_residual"
            | "looping_propose_cycle"
            | "looping_verify_cycle"
            | "looping_request_independent_verification"
            | "looping_evaluate_convergence"
            | "looping_reopen"
            | "looping_kb_record"
            | "looping_kb_search" => Some(self.execute_looping_action(action, args, cwd)),
            _ => None,
        }
    }

    fn execute_looping_action(
        &self,
        action: &str,
        args: &Map<String, Value>,
        cwd: &Path,
    ) -> Result<(Value, bool), String> {
        let engine = lock_unpoison(&self.looping_engineer)
            .clone()
            .ok_or_else(|| "LoopingEngineerEngine is not attached to this registry".to_string())?;
        let actor = self.bot_owner_id();

        match action {
            "looping_status" => {
                let workstreams = engine.list_workstreams()?;
                let kb = engine.load_knowledge_base()?;
                let integrity = engine.verify_store_integrity();
                Ok((
                    json!({
                        "workstreams": workstreams,
                        "knowledgeBaseEntries": kb.entries.len(),
                        "latestFounderAudit": kb.latest_founder_audit,
                        "integrity": integrity,
                    }),
                    false,
                ))
            }
            "looping_audit_gen3" => {
                let audit = engine.audit_gen3_workspace_baseline()?;
                Ok((serde_json::to_value(audit).unwrap_or(json!({})), false))
            }
            "looping_run_diagnostics" => {
                // Stage 1–2 compound zero-shell diagnostic dossier via in-process IJoyEngine +
                // TITAN-FIREWALL + ContextPool + LoopingStore integrity.
                let joy = self.joy_engine();
                let mut check_args = Map::new();
                check_args.insert("action".to_string(), json!("check"));
                check_args.insert("theme".to_string(), json!("zenith"));
                check_args.insert("rot".to_string(), json!(true));
                let joy_check = dispatch_meow_joy_tool(&check_args, cwd, joy.as_ref())
                    .map(|(v, _)| v)
                    .unwrap_or_else(|e| json!({ "error": e }));

                let mut docs_args = Map::new();
                docs_args.insert("action".to_string(), json!("docs_check"));
                let docs_check = dispatch_meow_joy_tool(&docs_args, cwd, joy.as_ref())
                    .map(|(v, _)| v)
                    .unwrap_or_else(|e| json!({ "error": e }));

                let mut doc_args = Map::new();
                doc_args.insert("action".to_string(), json!("doctor"));
                let doctor = dispatch_meow_joy_tool(&doc_args, cwd, joy.as_ref())
                    .map(|(v, _)| v)
                    .unwrap_or_else(|e| json!({ "error": e }));

                let firewall = self.titan_firewall.snapshot();
                let pool_integrity = lock_unpoison(&self.context_pool)
                    .clone()
                    .map(|p| p.verify_all_shards_integrity());
                let looping_integrity = engine.verify_store_integrity();
                let epoch = self.titan_firewall.workspace_epoch();

                Ok((
                    json!({
                        "evidenceLevel": "E3",
                        "workspaceEpoch": epoch,
                        "auditedBy": actor,
                        "meowJoyCheck": joy_check,
                        "docsCheck": docs_check,
                        "doctor": doctor,
                        "firewall": {
                            "totalInspected": firewall.total_inspected,
                            "blockedCount": firewall.blocked_count,
                            "frozenBots": firewall.frozen_bots,
                            "pendingBypasses": firewall.pending_bypasses.len(),
                        },
                        "contextPoolIntegrity": pool_integrity,
                        "loopingStoreIntegrity": looping_integrity,
                    }),
                    false,
                ))
            }
            "looping_create_workstream" => {
                let title = args
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("GEN-3 Refinement Workstream")
                    .to_string();
                let objective = args
                    .get("objective")
                    .or_else(|| args.get("summary"))
                    .and_then(Value::as_str)
                    .ok_or("looping_create_workstream requires 'objective' or 'summary'")?
                    .to_string();
                let allowed_scopes = str_vec(args, "files");
                let mandatory_requirements = str_vec(args, "acceptanceCriteria");
                let baseline_summary = args
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or("Baseline established via workspace inspection")
                    .to_string();
                let ws = engine.create_workstream(CreateWorkstreamInput {
                    id: args
                        .get("workstreamId")
                        .and_then(Value::as_str)
                        .map(String::from),
                    title,
                    objective,
                    allowed_scopes,
                    mandatory_requirements,
                    baseline_summary,
                    budget: None,
                })?;
                Ok((serde_json::to_value(ws).unwrap_or(json!({})), false))
            }
            "looping_record_finding" => {
                let ws_id = args
                    .get("workstreamId")
                    .or_else(|| args.get("missionId"))
                    .and_then(Value::as_str)
                    .ok_or("looping_record_finding requires 'workstreamId'")?;
                let title = args
                    .get("title")
                    .and_then(Value::as_str)
                    .ok_or("looping_record_finding requires 'title'")?
                    .to_string();
                let limitation = args
                    .get("limitation")
                    .or_else(|| args.get("summary"))
                    .or_else(|| args.get("reason"))
                    .and_then(Value::as_str)
                    .unwrap_or("Observed limitation")
                    .to_string();
                let category = parse_category(args.get("category").and_then(Value::as_str));
                let severity = parse_severity(args.get("severity").and_then(Value::as_str));
                let evidence = args
                    .get("evidenceLevel")
                    .and_then(Value::as_str)
                    .and_then(EvidenceLevel::from_str_strict)
                    .unwrap_or(EvidenceLevel::E2);
                let finding = engine.record_finding(
                    ws_id,
                    RecordFindingInput {
                        category,
                        severity,
                        evidence_level: evidence,
                        title,
                        observed_limitation: limitation.clone(),
                        reproducibility_evidence: args
                            .get("evidence")
                            .and_then(Value::as_str)
                            .unwrap_or(&limitation)
                            .to_string(),
                        underlying_cause: args
                            .get("reason")
                            .and_then(Value::as_str)
                            .unwrap_or("Root cause under investigation")
                            .to_string(),
                        ceiling_analysis: args
                            .get("detail")
                            .and_then(Value::as_str)
                            .unwrap_or("Investigated architectural ceiling vs local defect")
                            .to_string(),
                        proposed_correction: args
                            .get("prompt")
                            .and_then(Value::as_str)
                            .unwrap_or("Scoped root-cause remediation")
                            .to_string(),
                        verification_method: "Independent test suite + MEOW-JOY check".to_string(),
                        potential_regressions: str_vec(args, "nonGoals"),
                        affected_paths: str_vec(args, "files"),
                        is_mandatory: severity.blocks_convergence(),
                        is_systemic: true,
                        confidence: 0.85,
                        expected_improvement: 0.7,
                        implementation_cost: 0.25,
                        regression_risk: 0.15,
                        trade_off_note: args
                            .get("suggestedAction")
                            .and_then(Value::as_str)
                            .map(String::from),
                        discovered_independently: true,
                    },
                )?;
                Ok((serde_json::to_value(finding).unwrap_or(json!({})), false))
            }
            "looping_dispose_finding" => {
                let ws_id = args
                    .get("workstreamId")
                    .and_then(Value::as_str)
                    .ok_or("looping_dispose_finding requires 'workstreamId'")?;
                let finding_id = args
                    .get("findingId")
                    .and_then(Value::as_str)
                    .ok_or("looping_dispose_finding requires 'findingId'")?;
                let disp = parse_disposition(args.get("disposition").and_then(Value::as_str));
                let rationale = args
                    .get("reason")
                    .or_else(|| args.get("summary"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let updated =
                    engine.dispose_finding(ws_id, finding_id, disp, rationale, &actor)?;
                Ok((serde_json::to_value(updated).unwrap_or(json!({})), false))
            }
            "looping_document_residual" => {
                let ws_id = args
                    .get("workstreamId")
                    .and_then(Value::as_str)
                    .ok_or("looping_document_residual requires 'workstreamId'")?;
                let limitation = args
                    .get("limitation")
                    .or_else(|| args.get("summary"))
                    .or_else(|| args.get("reason"))
                    .and_then(Value::as_str)
                    .ok_or("looping_document_residual requires 'limitation' or 'summary'")?;
                let ws = engine.document_residual_limitation(ws_id, limitation)?;
                Ok((
                    json!({
                        "ok": true,
                        "workstreamId": ws.id,
                        "residualLimitations": ws.residual_limitations,
                    }),
                    false,
                ))
            }
            "looping_propose_cycle" => {
                let ws_id = args
                    .get("workstreamId")
                    .and_then(Value::as_str)
                    .ok_or("looping_propose_cycle requires 'workstreamId'")?;
                let finding_ids = match args.get("findingId").and_then(Value::as_str) {
                    Some(fid) if !fid.trim().is_empty() => vec![fid.trim().to_string()],
                    _ => str_vec(args, "findings"),
                };
                let (cycle, verdict) = engine.propose_cycle(
                    ws_id,
                    ProposeCycleInput {
                        implementer_id: actor,
                        identified_finding_ids: finding_ids,
                        root_cause_analysis: args
                            .get("reason")
                            .and_then(Value::as_str)
                            .unwrap_or("Root-cause diagnosis from Stage 2-3")
                            .to_string(),
                        prioritization_rationale: args
                            .get("detail")
                            .and_then(Value::as_str)
                            .unwrap_or("Highest risk-adjusted priority finding")
                            .to_string(),
                        proposed_intervention: args
                            .get("summary")
                            .or_else(|| args.get("prompt"))
                            .and_then(Value::as_str)
                            .ok_or("looping_propose_cycle requires 'summary' or 'prompt'")?
                            .to_string(),
                        changed_files: str_vec(args, "files"),
                        net_lines_added: args
                            .get("netLinesAdded")
                            .and_then(Value::as_i64)
                            .unwrap_or(0),
                        new_modules_added: args
                            .get("newModulesAdded")
                            .and_then(Value::as_u64)
                            .unwrap_or(0) as usize,
                        complexity_justification: args
                            .get("complexityJustification")
                            .and_then(Value::as_str)
                            .map(String::from),
                        fallback_recovery_strategy: args
                            .get("suggestedAction")
                            .and_then(Value::as_str)
                            .map(String::from),
                        proposed_patch_or_command: args
                            .get("proposedPatch")
                            .and_then(Value::as_str)
                            .map(String::from),
                        independent_reviewer_id: args
                            .get("reviewerId")
                            .and_then(Value::as_str)
                            .map(String::from),
                        expected_improvement: args
                            .get("measuredImprovement")
                            .and_then(Value::as_f64)
                            .unwrap_or(0.6),
                        implementation_cost: 0.2,
                        regression_probability: 0.1,
                        maintenance_burden: 0.05,
                        operational_complexity: 0.05,
                        remaining_uncertainty: 0.1,
                    },
                )?;
                Ok((json!({ "cycle": cycle, "governance": verdict }), false))
            }
            "looping_verify_cycle" => {
                let ws_id = args
                    .get("workstreamId")
                    .and_then(Value::as_str)
                    .ok_or("looping_verify_cycle requires 'workstreamId'")?;
                let claimed = args
                    .get("evidenceLevel")
                    .and_then(Value::as_str)
                    .and_then(EvidenceLevel::from_str_strict)
                    .unwrap_or(EvidenceLevel::E3);
                let receipts: Vec<VerificationReceipt> = args
                    .get("receipts")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| serde_json::from_value(v.clone()).ok())
                            .collect()
                    })
                    .unwrap_or_default();
                let (cycle, verdict) = engine.verify_active_cycle(
                    ws_id,
                    SubmitVerificationInput {
                        claimed_evidence_level: claimed,
                        receipts,
                        independent_review_notes: str_vec(args, "requiredActions"),
                        measured_improvement: args
                            .get("measuredImprovement")
                            .and_then(Value::as_f64)
                            .unwrap_or(0.5),
                        residual_risks: str_vec(args, "residualRisks"),
                        updated_quality_assessment: args
                            .get("summary")
                            .and_then(Value::as_str)
                            .unwrap_or("Post-verification empirical quality assessment")
                            .to_string(),
                        next_cycle_decision: args
                            .get("reason")
                            .and_then(Value::as_str)
                            .unwrap_or("Evaluate convergence gate")
                            .to_string(),
                        satisfied_requirements_added: str_vec(args, "acceptanceCriteria"),
                        tool_calls_delta: 3,
                    },
                )?;
                Ok((json!({ "cycle": cycle, "governance": verdict }), false))
            }
            "looping_request_independent_verification" => {
                // Stage 6 non-circular verification handoff: dispatches an independent verification
                // job directly to `arbiter` via BroccoliJobQueue + posts a Blackboard contract.
                let ws_id = args
                    .get("workstreamId")
                    .and_then(Value::as_str)
                    .ok_or("looping_request_independent_verification requires 'workstreamId'")?;
                let ws = engine.load_workstream(ws_id)?;
                let target_verifier = args
                    .get("targetBotId")
                    .and_then(Value::as_str)
                    .unwrap_or(DEFAULT_ARBITER_BOT_ID);
                if target_verifier.eq_ignore_ascii_case(&actor) {
                    return Err(
                        "LOOPING_CIRCULAR_VERIFICATION_BLOCKED: Cannot dispatch independent verification to yourself."
                            .to_string(),
                    );
                }
                let summary = args
                    .get("summary")
                    .and_then(Value::as_str)
                    .unwrap_or("Independent Stage 6 verification requested");
                let changed = str_vec(args, "files");
                let disp = lock_unpoison(&self.bot_dispatcher)
                    .clone()
                    .ok_or("BotJobDispatcher is not attached to this engine")?;
                let prompt = format!(
                    "[INDEPENDENT VERIFICATION REQUEST · LOOPING ENGINEER]\nWorkstream: {} ({})\nActive Cycle: #{}\nRequester: {}\nChanged Files: {:?}\nScope: {:?}\nSummary: {}\n\nVerify independently (never trust implementer self-claims): reproduce original failure, test boundary/regression behavior, run meow-joy/tests, and return an E4 VerificationReceipt.",
                    ws.title, ws.id, ws.active_cycle_number, actor, changed, ws.allowed_scopes, summary
                );
                let strict_scope = !changed.is_empty();
                disp.governor().admit_delegated_job(
                    heav3ns_shield::DelegationInterface::LoopingVerification,
                    &actor,
                    target_verifier,
                    &prompt,
                    &changed,
                    strict_scope,
                    1,
                    None,
                    false,
                    true,
                )?;
                let job = disp.enqueue_bot_job(
                    BotJobPayload {
                        bot_id: target_verifier.to_string(),
                        title: format!("Verify Looping Cycle #{} ({})", ws.active_cycle_number, ws.id),
                        prompt,
                        thread_id: format!("bot:{target_verifier}"),
                        requires_gui: false,
                        workspace_path: None,
                        tags: vec![
                            "looping-verification".to_string(),
                            ws.id.clone(),
                        ],
                        handed_off_from_bot_id: Some(actor.clone()),
                        owned_files: changed.clone(),
                        enforce_strict_scope: strict_scope,
                        ..BotJobPayload::default()
                    },
                    25,
                    0,
                    2,
                    None,
                )?;
                if let Some(bb) = lock_unpoison(&self.blackboard).clone() {
                    let _ = bb.post_contract(
                        &actor,
                        "architecture",
                        &format!("Independent Verification Requested ({})", ws.id),
                        &format!(
                            "Dispatched job {} to `{}` for Cycle #{}: {}",
                            job.id, target_verifier, ws.active_cycle_number, summary
                        ),
                        changed,
                    );
                }
                Ok((
                    json!({
                        "ok": true,
                        "workstreamId": ws.id,
                        "verifierBotId": target_verifier,
                        "jobId": job.id,
                        "queueName": job.queue_name,
                    }),
                    false,
                ))
            }
            "looping_evaluate_convergence" => {
                let ws_id = args
                    .get("workstreamId")
                    .or_else(|| args.get("missionId"))
                    .and_then(Value::as_str)
                    .ok_or("looping_evaluate_convergence requires 'workstreamId'")?;
                let (ws, assessment) = engine.evaluate_convergence(ws_id)?;
                Ok((
                    json!({
                        "workstreamId": ws.id,
                        "terminalState": ws.terminal_state,
                        "assessment": assessment,
                    }),
                    false,
                ))
            }
            "looping_reopen" => {
                let ws_id = args
                    .get("workstreamId")
                    .and_then(Value::as_str)
                    .ok_or("looping_reopen requires 'workstreamId'")?;
                let trigger = parse_reopen_trigger(args.get("trigger").and_then(Value::as_str));
                let evidence_ref = args
                    .get("evidence")
                    .or_else(|| args.get("reason"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let ws = engine.reopen_workstream(ws_id, trigger, evidence_ref)?;
                Ok((serde_json::to_value(ws).unwrap_or(json!({})), false))
            }
            "looping_kb_record" => {
                let kind = parse_kb_kind(args.get("kind").and_then(Value::as_str));
                let title = args
                    .get("title")
                    .and_then(Value::as_str)
                    .ok_or("looping_kb_record requires 'title'")?
                    .to_string();
                let summary = args
                    .get("summary")
                    .and_then(Value::as_str)
                    .ok_or("looping_kb_record requires 'summary'")?
                    .to_string();
                let evidence_level = args
                    .get("evidenceLevel")
                    .and_then(Value::as_str)
                    .and_then(EvidenceLevel::from_str_strict)
                    .unwrap_or(EvidenceLevel::E2);
                let kb = engine.record_knowledge_entry(KnowledgeEntry {
                    id: format!("kb-{}", now_ms()),
                    kind,
                    title,
                    summary,
                    evidence_level,
                    evidence_refs: str_vec(args, "files"),
                    workstream_id: args
                        .get("workstreamId")
                        .and_then(Value::as_str)
                        .map(String::from),
                    author_id: actor,
                    reviewer_id: args
                        .get("reviewerId")
                        .and_then(Value::as_str)
                        .map(String::from),
                    retired: false,
                    created_at_ms: now_ms(),
                })?;
                Ok((
                    json!({ "ok": true, "totalEntries": kb.entries.len() }),
                    false,
                ))
            }
            "looping_kb_search" => {
                let kb = engine.load_knowledge_base()?;
                let q = args
                    .get("query")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                let filter_kind = args
                    .get("kind")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| parse_kb_kind(Some(s)));
                let matches: Vec<&KnowledgeEntry> = kb
                    .entries
                    .iter()
                    .filter(|e| !e.retired)
                    .filter(|e| filter_kind.map(|k| e.kind == k).unwrap_or(true))
                    .filter(|e| {
                        q.is_empty()
                            || e.title.to_ascii_lowercase().contains(&q)
                            || e.summary.to_ascii_lowercase().contains(&q)
                    })
                    .take(25)
                    .collect();
                Ok((
                    json!({
                        "totalEntries": kb.entries.len(),
                        "matchCount": matches.len(),
                        "entries": matches,
                        "latestFounderAudit": kb.latest_founder_audit,
                    }),
                    false,
                ))
            }
            _ => Err(format!("Unsupported looping action '{action}'")),
        }
    }
}

fn str_vec(args: &Map<String, Value>, key: &str) -> Vec<String> {
    args.get(key)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

fn parse_category(raw: Option<&str>) -> FindingCategory {
    match raw.unwrap_or("").trim().to_ascii_lowercase().as_str() {
        "security" => FindingCategory::Security,
        "correctness" | "correctness_reliability" | "reliability" => {
            FindingCategory::CorrectnessReliability
        }
        "performance" | "performance_efficiency" => FindingCategory::PerformanceEfficiency,
        "ergonomics" | "ergonomics_usability" | "usability" => {
            FindingCategory::ErgonomicsUsability
        }
        "maintainability" => FindingCategory::Maintainability,
        _ => FindingCategory::Architecture,
    }
}

fn parse_severity(raw: Option<&str>) -> FindingSeverity {
    match raw.unwrap_or("").trim().to_ascii_lowercase().as_str() {
        "critical" => FindingSeverity::Critical,
        "high" => FindingSeverity::High,
        "low" => FindingSeverity::Low,
        _ => FindingSeverity::Medium,
    }
}

fn parse_disposition(raw: Option<&str>) -> FindingDisposition {
    match raw.unwrap_or("").trim().to_ascii_lowercase().as_str() {
        "corrected" => FindingDisposition::Corrected,
        "rejected" | "rejected_with_evidence" => FindingDisposition::RejectedWithEvidence,
        "accepted_residual_risk" | "residual_risk" => FindingDisposition::AcceptedResidualRisk,
        "deferred" | "deferred_with_justification" => {
            FindingDisposition::DeferredWithJustification
        }
        "blocked" | "blocked_pending_info" => FindingDisposition::BlockedPendingInfo,
        "out_of_scope" | "out_of_scope_opportunity" => {
            FindingDisposition::OutOfScopeOpportunity
        }
        _ => FindingDisposition::Open,
    }
}

fn parse_reopen_trigger(raw: Option<&str>) -> ReopenTriggerKind {
    match raw.unwrap_or("").trim().to_ascii_lowercase().as_str() {
        "requirements_changed" => ReopenTriggerKind::RequirementsChanged,
        "dependency_changed" => ReopenTriggerKind::DependencyChanged,
        "security_vulnerability" => ReopenTriggerKind::SecurityVulnerability,
        "constraint_invalidated" => ReopenTriggerKind::ConstraintInvalidated,
        "superior_approach" => ReopenTriggerKind::SuperiorApproach,
        _ => ReopenTriggerKind::NewDefectEvidence,
    }
}

fn parse_kb_kind(raw: Option<&str>) -> KnowledgeEntryKind {
    match raw.unwrap_or("").trim().to_ascii_lowercase().as_str() {
        "verified_pattern" => KnowledgeEntryKind::VerifiedPattern,
        "known_limitation" => KnowledgeEntryKind::KnownLimitation,
        "rejected_approach" => KnowledgeEntryKind::RejectedApproach,
        "historical_regression" => KnowledgeEntryKind::HistoricalRegression,
        "remediation_strategy" => KnowledgeEntryKind::RemediationStrategy,
        "unresolved_question" => KnowledgeEntryKind::UnresolvedQuestion,
        "methodology_revision" => KnowledgeEntryKind::MethodologyRevision,
        _ => KnowledgeEntryKind::ArchitecturalDecision,
    }
}
