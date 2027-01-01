// [LAYER: UI]
//! Transport-agnostic `meow-joy/v1` protocol dispatcher for `pressure.*` methods.
//! Hard Invariant: Zero `infrastructure` imports; delegates strictly through `crate::` facade.

use crate::domain::pressure_models::{
    AdversarialCategory, ComplexityJustification, EvidenceLevel, FindingDispositionAction,
    PressureCeilingRequest, PressureDispositionRequest, PressureFindingRequest, PressureLevel,
    PressureRecursiveRequest, PressureScenarioRequest, PressureTerminateRequest,
    PressureTribunalRequest, PressureVerifyRequest, TerminationReason, TribunalRole,
};
use crate::domain::trust_models::FindingSeverity;
use crate::ui::pressure_formatters::{
    format_pressure_dossier_markdown, format_pressure_gate_text, format_pressure_list_text,
    format_pressure_summary_text,
};
use crate::ui::trust_formatters::format_skill_deploy_text;
use serde_json::{Value, json};
use std::path::PathBuf;

fn p_str<'a>(p: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| p.get(*k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()))
}

fn p_vec(p: &Value, key: &str) -> Vec<String> {
    p.get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

fn p_bool(p: &Value, key: &str) -> bool {
    p.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn p_complexity(p: &Value) -> Option<ComplexityJustification> {
    let obj = p.get("complexityJustification")?;
    Some(ComplexityJustification {
        failure_prevented: p_str(obj, &["failurePrevented"]).unwrap_or("").to_string(),
        why_existing_insufficient: p_str(obj, &["whyExistingInsufficient"]).unwrap_or("").to_string(),
        operational_cost: p_str(obj, &["operationalCost"]).unwrap_or("").to_string(),
        new_failure_modes: p_str(obj, &["newFailureModes"]).unwrap_or("").to_string(),
        verification_method: p_str(obj, &["verificationMethod"]).unwrap_or("").to_string(),
    })
}

fn req_sid(p: &Value) -> Result<&str, (String, String)> {
    p_str(p, &["sessionId", "id"])
        .ok_or_else(|| ("INVALID_PARAMS".to_string(), "Missing 'sessionId'".to_string()))
}

fn perr(e: String) -> (String, String) {
    ("PRESSURE_ERROR".to_string(), e)
}

fn inv(msg: &str) -> (String, String) {
    ("INVALID_PARAMS".to_string(), msg.to_string())
}

fn handle_invoke(
    p: &Value,
    state_dir: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
    use_cache: bool,
) -> Result<Value, (String, String)> {
    let root = p_str(p, &["rootDir", "root", "target", "cwd"]).unwrap_or(".");
    let level = p
        .get("level")
        .and_then(|v| {
            v.as_u64()
                .and_then(|n| PressureLevel::from_u8(n as u8))
                .or_else(|| v.as_str().and_then(PressureLevel::from_str_name))
        })
        .unwrap_or(PressureLevel::Level4DownwardAuraCollapse);
    let (sess, gate) = crate::pressure_invoke(
        root,
        level,
        p_str(p, &["id", "sessionId"]),
        p_str(p, &["invocation"]).map(String::from),
        state_dir,
        cache_dir,
        use_cache,
    )
    .map_err(perr)?;
    let text = format_pressure_summary_text(&sess, &gate);
    Ok(json!({ "session": sess, "gate": gate, "text": text }))
}

fn handle_mutation(
    method: &str,
    p: &Value,
    state_dir: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
    use_cache: bool,
) -> Result<Value, (String, String)> {
    let sid = req_sid(p)?;
    match method {
        "pressure.scenario" => {
            let category = AdversarialCategory::from_str_name(p_str(p, &["category"]).unwrap_or(""))
                .ok_or_else(|| inv("Invalid or missing 'category'"))?;
            let evidence_level = EvidenceLevel::from_str_name(p_str(p, &["evidenceLevel"]).unwrap_or("E2"))
                .ok_or_else(|| inv("Invalid 'evidenceLevel'"))?;
            let req = PressureScenarioRequest {
                category,
                title: p_str(p, &["title"]).unwrap_or("").to_string(),
                affected_component: p_str(p, &["component", "affectedComponent"]).unwrap_or("").to_string(),
                triggering_condition: p_str(p, &["trigger", "triggeringCondition"]).unwrap_or("").to_string(),
                expected_behavior: p_str(p, &["expected", "expectedBehavior"]).unwrap_or("").to_string(),
                potential_impact: p_str(p, &["impact", "potentialImpact"]).unwrap_or("").to_string(),
                detection_mechanism: p_str(p, &["detection", "detectionMechanism"]).unwrap_or("").to_string(),
                recovery_behavior: p_str(p, &["recovery", "recoveryBehavior"]).unwrap_or("").to_string(),
                evidence_level,
                evidence_detail: p_str(p, &["evidence", "evidenceDetail"]).unwrap_or("").to_string(),
            };
            Ok(json!({ "scenario": crate::pressure_add_scenario(sid, &req, state_dir).map_err(perr)? }))
        }
        "pressure.tribunal" => {
            let role = TribunalRole::from_str_name(p_str(p, &["role"]).unwrap_or(""))
                .ok_or_else(|| inv("Invalid or missing tribunal 'role'"))?;
            let evidence_level = EvidenceLevel::from_str_name(p_str(p, &["evidenceLevel"]).unwrap_or("E2"))
                .ok_or_else(|| inv("Invalid 'evidenceLevel'"))?;
            let req = PressureTribunalRequest {
                role,
                affected_component: p_str(p, &["component", "affectedComponent"]).unwrap_or("").to_string(),
                strongest_target_version: p_str(p, &["strongest", "strongestTargetVersion"]).unwrap_or("").to_string(),
                challenge: p_str(p, &["challenge"]).unwrap_or("").to_string(),
                counterargument: p_str(p, &["counterargument"]).unwrap_or("").to_string(),
                evidence_level,
                evidence_basis: p_str(p, &["evidence", "evidenceBasis"]).unwrap_or("").to_string(),
            };
            Ok(json!({ "challenge": crate::pressure_add_tribunal(sid, &req, state_dir).map_err(perr)? }))
        }
        "pressure.finding" => {
            let evidence_level = EvidenceLevel::from_str_name(p_str(p, &["evidenceLevel"]).unwrap_or("E3"))
                .ok_or_else(|| inv("Invalid 'evidenceLevel'"))?;
            let req = PressureFindingRequest {
                severity: FindingSeverity::from_str_name(p_str(p, &["severity"]).unwrap_or("medium")),
                evidence_level,
                affected_component: p_str(p, &["component", "affectedComponent"]).unwrap_or("").to_string(),
                failure_mechanism: p_str(p, &["mechanism", "failureMechanism"]).unwrap_or("").to_string(),
                root_cause: p_str(p, &["rootCause"]).unwrap_or("").to_string(),
                recommended_remediation: p_str(p, &["remediation", "recommendedRemediation"]).unwrap_or("").to_string(),
                strongest_counterargument: p_str(p, &["counterargument", "strongestCounterargument"]).unwrap_or("").to_string(),
                potential_side_effects: p_str(p, &["sideEffects", "potentialSideEffects"]).unwrap_or("").to_string(),
                verification_procedure: p_str(p, &["verifyProc", "verificationProcedure"]).unwrap_or("").to_string(),
                likelihood: p_str(p, &["likelihood"]).unwrap_or("medium").to_string(),
                blast_radius: p_str(p, &["blastRadius"]).unwrap_or("subsystem").to_string(),
                reversibility: p_str(p, &["reversibility"]).unwrap_or("medium").to_string(),
                remediation_cost: p_str(p, &["cost", "remediationCost"]).unwrap_or("low").to_string(),
                complexity_justification: p_complexity(p),
            };
            Ok(json!({ "finding": crate::pressure_add_finding(sid, &req, state_dir).map_err(perr)? }))
        }
        "pressure.dispose" => {
            let finding_id = p_str(p, &["finding", "findingId"]).ok_or_else(|| inv("Missing 'findingId'"))?.to_string();
            let action = FindingDispositionAction::from_str_name(
                p_str(p, &["disposition", "action"]).unwrap_or(""),
            )
                .ok_or_else(|| inv("Invalid 'action'"))?;
            let req = PressureDispositionRequest {
                finding_id, action,
                justification: p_str(p, &["justification"]).map(String::from),
                owner: p_str(p, &["owner"]).map(String::from),
                condition: p_str(p, &["condition"]).map(String::from),
                counterevidence: p_str(p, &["counterevidence"]).map(String::from),
                implementer: p_str(p, &["implementer"]).map(String::from),
                complexity_justification: p_complexity(p),
            };
            Ok(json!({ "finding": crate::pressure_dispose(sid, &req, state_dir).map_err(perr)? }))
        }
        "pressure.verify" => {
            let req = PressureVerifyRequest {
                finding_id: p_str(p, &["finding", "findingId"]).ok_or_else(|| inv("Missing 'findingId'"))?.to_string(),
                verifier: p_str(p, &["verifier"]).ok_or_else(|| inv("Missing 'verifier'"))?.to_string(),
                implementer: p_str(p, &["implementer"]).map(String::from),
                defect_addressed: p_bool(p, "defectAddressed"),
                existing_behavior_intact: p_bool(p, "existingBehaviorIntact"),
                no_new_regressions: p_bool(p, "noNewRegressions"),
                no_worse_failure_mode: p_bool(p, "noWorseFailureMode"),
                tests_exercise_fix: p_bool(p, "testsExerciseFix"),
                reproducible: p_bool(p, "reproducible"),
                evidence_summary: p_str(p, &["evidence", "evidenceSummary"]).unwrap_or("").to_string(),
            };
            Ok(json!({ "verification": crate::pressure_verify(sid, &req, state_dir, cache_dir, use_cache).map_err(perr)? }))
        }
        "pressure.recursive" => {
            let evidence_level = EvidenceLevel::from_str_name(p_str(p, &["evidenceLevel"]).unwrap_or("E2"))
                .ok_or_else(|| inv("Invalid 'evidenceLevel'"))?;
            let req = PressureRecursiveRequest {
                target_role: p_str(p, &["targetRole"]).unwrap_or("reviewer").to_string(),
                target_agent: p_str(p, &["targetAgent"]).unwrap_or("").to_string(),
                meta_reviewer: p_str(p, &["metaReviewer"]).unwrap_or("").to_string(),
                challenge: p_str(p, &["challenge"]).unwrap_or("").to_string(),
                shared_assumptions: p_vec(p, "sharedAssumptions"),
                tool_failures: p_vec(p, "toolFailures"),
                overstated_evidence: p_vec(p, "overstatedEvidence"),
                complexity_added: p_vec(p, "complexityAdded"),
                verification_limitations: p_vec(p, "verificationLimitations"),
                evidence_level,
            };
            Ok(json!({ "audit": crate::pressure_recursive(sid, &req, state_dir).map_err(perr)? }))
        }
        "pressure.ceiling" => {
            let req = PressureCeilingRequest {
                demonstrably_strong: p_vec(p, "demonstrablyStrong"),
                remains_weak: p_vec(p, "remainsWeak"),
                unknowns: p_vec(p, "unknowns"),
                prevents_further_improvement: p_vec(p, "preventsFurtherImprovement"),
                fundamental_limitations: p_vec(p, "fundamentalLimitations"),
                implementation_choice_limitations: p_vec(p, "implementationChoiceLimitations"),
                highest_leverage_improvements: p_vec(p, "highestLeverageImprovements"),
                evidence_to_raise_assessment: p_vec(p, "evidenceToRaiseAssessment"),
            };
            Ok(json!({ "ceiling": crate::pressure_set_ceiling(sid, &req, state_dir).map_err(perr)? }))
        }
        "pressure.terminate" => {
            let reason = TerminationReason::from_str_name(p_str(p, &["reason"]).unwrap_or(""))
                .ok_or_else(|| inv("Invalid termination 'reason'"))?;
            let req = PressureTerminateRequest {
                reason,
                explanation: p_str(p, &["explanation"]).unwrap_or("").to_string(),
                disclose_unresolved: p_bool(p, "discloseUnresolved"),
            };
            let (sess, gate) = crate::pressure_terminate(sid, &req, state_dir).map_err(perr)?;
            Ok(json!({ "session": sess, "gate": gate, "text": format_pressure_summary_text(&sess, &gate) }))
        }
        other => Err(("UNKNOWN_METHOD".to_string(), format!("Unsupported pressure method '{other}'"))),
    }
}

/// Transport-agnostic dispatcher for `pressure.*` methods over `meow-joy/v1`.
pub fn dispatch_pressure_protocol(
    method: &str,
    p: &Value,
    state_dir: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
    use_cache: bool,
) -> Result<Value, (String, String)> {
    match method {
        "pressure.invoke" => handle_invoke(p, state_dir, cache_dir, use_cache),
        "pressure.status" => {
            let (sess, gate) = crate::pressure_status(req_sid(p)?, state_dir).map_err(perr)?;
            Ok(json!({ "session": sess, "gate": gate, "text": format_pressure_summary_text(&sess, &gate) }))
        }
        "pressure.list" => {
            let sessions = crate::pressure_list(state_dir).map_err(perr)?;
            Ok(json!({ "count": sessions.len(), "sessions": sessions, "text": format_pressure_list_text(&sessions) }))
        }
        "pressure.gate" => {
            let gate = crate::pressure_gate(req_sid(p)?, state_dir).map_err(perr)?;
            Ok(json!({ "gate": gate, "text": format_pressure_gate_text(&gate) }))
        }
        "pressure.dossier" => {
            let (sess, gate) = crate::pressure_status(req_sid(p)?, state_dir).map_err(perr)?;
            let md = format_pressure_dossier_markdown(&sess, &gate);
            Ok(json!({ "sessionId": sess.session_id, "verdict": gate.executive_verdict, "markdown": md, "text": md }))
        }
        "pressure.deploy" => {
            let root = p_str(p, &["rootDir", "root", "target", "cwd"]).unwrap_or(".");
            let rep = crate::skills_deploy(
                root,
                &["pressure-cooker".to_string()],
                p_bool(p, "scaffold"),
                p_bool(p, "force"),
            )
            .map_err(|e| ("DEPLOY_ERROR".to_string(), e))?;
            Ok(json!({ "report": rep, "text": format_skill_deploy_text(&rep) }))
        }
        _ => handle_mutation(method, p, state_dir, cache_dir, use_cache),
    }
}
