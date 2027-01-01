// [LAYER: UI]
//! CLI subcommand schema & handler for `meow-joy pressure` (`PRESSURE-COOKER` / `MAJO: DOWNWARD PRESSURE`).
//! Hard Invariant: Zero `infrastructure` imports; delegates strictly through `crate::` facade.

use crate::domain::pressure_models::{
    AdversarialCategory, EvidenceLevel, FindingDispositionAction, PressureCeilingRequest,
    PressureDispositionRequest, PressureFindingRequest, PressureLevel, PressureRecursiveRequest,
    PressureScenarioRequest, PressureTerminateRequest, PressureTribunalRequest,
    PressureVerifyRequest, TerminationReason, TribunalRole,
};
use crate::domain::trust_models::FindingSeverity;
use crate::ui::doctor_cli::emit_cli_error;
use crate::ui::pressure_formatters::{
    format_pressure_dossier_markdown, format_pressure_gate_text, format_pressure_list_text,
    format_pressure_summary_text,
};
use crate::ui::trust_formatters::format_skill_deploy_text;
use clap::Subcommand;
use serde::Serialize;
use serde_json::json;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Debug, Subcommand)]
pub enum PressureCommand {
    /// Invoke `MAJO: DOWNWARD PRESSURE` (default Level 4 — Downward Aura Collapse) against any repository
    #[command(alias = "majo")]
    Invoke {
        #[arg(default_value = ".")]
        target: String,
        #[arg(long, default_value = "4")]
        level: String,
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        invocation: Option<String>,
        #[arg(long, default_value_t = false)]
        markdown: bool,
        #[arg(long, default_value_t = false)]
        json: bool,
    },
    /// Inspect an active or completed PRESSURE-COOKER session & its BLAKE3 ledger integrity
    Status {
        session_id: String,
        #[arg(long, default_value_t = false)]
        json: bool,
    },
    /// List all persisted PRESSURE-COOKER sessions in external state storage
    List {
        #[arg(long, default_value_t = false)]
        json: bool,
    },
    /// Stage 2: Record a concrete hostile adversarial scenario across any of the 6 categories
    Scenario {
        session_id: String,
        #[arg(long)]
        category: String,
        #[arg(long)]
        title: String,
        #[arg(long)]
        component: String,
        #[arg(long)]
        trigger: String,
        #[arg(long)]
        expected: String,
        #[arg(long)]
        impact: String,
        #[arg(long)]
        detection: String,
        #[arg(long)]
        recovery: String,
        #[arg(long, default_value = "E2")]
        evidence_level: String,
        #[arg(long)]
        evidence: String,
        #[arg(long, default_value_t = false)]
        json: bool,
    },
    /// Stage 4: Record a substantive challenge + counterargument from one of the 9 Tribunal perspectives
    Tribunal {
        session_id: String,
        #[arg(long)]
        role: String,
        #[arg(long)]
        component: String,
        #[arg(long)]
        strongest: String,
        #[arg(long)]
        challenge: String,
        #[arg(long)]
        counterargument: String,
        #[arg(long, default_value = "E2")]
        evidence_level: String,
        #[arg(long)]
        evidence: String,
        #[arg(long, default_value_t = false)]
        json: bool,
    },
    /// Stage 5: Register an actionable finding with full 11-field schema
    Finding {
        session_id: String,
        #[arg(long)]
        severity: String,
        #[arg(long, default_value = "E3")]
        evidence_level: String,
        #[arg(long)]
        component: String,
        #[arg(long)]
        mechanism: String,
        #[arg(long)]
        root_cause: String,
        #[arg(long)]
        remediation: String,
        #[arg(long)]
        counterargument: String,
        #[arg(long)]
        side_effects: String,
        #[arg(long)]
        verify_proc: String,
        #[arg(long, default_value = "medium")]
        likelihood: String,
        #[arg(long, default_value = "subsystem")]
        blast_radius: String,
        #[arg(long, default_value = "medium")]
        reversibility: String,
        #[arg(long, default_value = "low")]
        cost: String,
        #[arg(long, default_value_t = false)]
        json: bool,
    },
    /// Stage 5 / Principle 4: Assign mandatory disposition (remediate | accept | defer | reject)
    Dispose {
        session_id: String,
        #[arg(long)]
        finding: String,
        #[arg(long)]
        action: String,
        #[arg(long)]
        justification: Option<String>,
        #[arg(long)]
        owner: Option<String>,
        #[arg(long)]
        condition: Option<String>,
        #[arg(long)]
        counterevidence: Option<String>,
        #[arg(long)]
        implementer: Option<String>,
        #[arg(long, default_value_t = false)]
        json: bool,
    },
    /// Stage 6: Independent Post-Remediation Assault (enforces Principle 5: verifier != implementer)
    Verify {
        session_id: String,
        #[arg(long)]
        finding: String,
        #[arg(long)]
        verifier: String,
        #[arg(long)]
        implementer: Option<String>,
        #[arg(long, default_value_t = false)]
        defect_addressed: bool,
        #[arg(long, default_value_t = false)]
        behavior_intact: bool,
        #[arg(long, default_value_t = false)]
        no_regressions: bool,
        #[arg(long, default_value_t = false)]
        no_worse_mode: bool,
        #[arg(long, default_value_t = false)]
        tests_exercise: bool,
        #[arg(long, default_value_t = false)]
        reproducible: bool,
        #[arg(long)]
        evidence: String,
        #[arg(long, default_value_t = false)]
        json: bool,
    },
    /// Stage 7: Recursive Pressure — scrutinize participating agents, reviewers, tools, or Pressure-Cooker itself
    Recursive {
        session_id: String,
        #[arg(long, default_value = "reviewer")]
        target_role: String,
        #[arg(long)]
        target_agent: String,
        #[arg(long)]
        meta_reviewer: String,
        #[arg(long)]
        challenge: String,
        #[arg(long = "shared-assumption")]
        shared_assumptions: Vec<String>,
        #[arg(long = "tool-failure")]
        tool_failures: Vec<String>,
        #[arg(long = "overstated-evidence")]
        overstated_evidence: Vec<String>,
        #[arg(long = "complexity-added")]
        complexity_added: Vec<String>,
        #[arg(long = "verification-limitation")]
        verification_limitations: Vec<String>,
        #[arg(long, default_value = "E2")]
        evidence_level: String,
        #[arg(long, default_value_t = false)]
        json: bool,
    },
    /// Stage 8: Author explicit 8-point Quality Ceiling Determination
    Ceiling {
        session_id: String,
        #[arg(long = "strong")]
        strong: Vec<String>,
        #[arg(long = "weak")]
        weak: Vec<String>,
        #[arg(long = "unknown")]
        unknowns: Vec<String>,
        #[arg(long = "blocker")]
        blockers: Vec<String>,
        #[arg(long = "fundamental")]
        fundamental: Vec<String>,
        #[arg(long = "choice")]
        choices: Vec<String>,
        #[arg(long = "improvement")]
        improvements: Vec<String>,
        #[arg(long = "evidence-needed")]
        evidence_needed: Vec<String>,
        #[arg(long, default_value_t = false)]
        json: bool,
    },
    /// Section VI: Evaluate all 7 Termination Conditions, BLAKE3 ledger integrity, and Executive Verdict
    Gate {
        session_id: String,
        #[arg(long, default_value_t = false)]
        json: bool,
    },
    /// Section VI: Conclude examination cleanly once Termination Conditions are satisfied
    Terminate {
        session_id: String,
        #[arg(long)]
        reason: String,
        #[arg(long)]
        explanation: String,
        #[arg(long, default_value_t = false)]
        disclose_unresolved: bool,
        #[arg(long, default_value_t = false)]
        json: bool,
    },
    /// Section V: Emit the complete 14-Section Final Dossier Markdown (or write atomically via --out)
    Dossier {
        session_id: String,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long, default_value_t = false)]
        json: bool,
    },
    /// Deploy the transferable `pressure-cooker` skill (+ optional charter/tribunal scaffolds) into any repo
    Deploy {
        #[arg(default_value = ".")]
        target: String,
        #[arg(long, default_value_t = false)]
        scaffold: bool,
        #[arg(long, default_value_t = false)]
        force: bool,
        #[arg(long, default_value_t = false)]
        json: bool,
    },
}

fn emit_res<T: Serialize>(res: Result<T, String>, json_out: bool, fmt: impl FnOnce(&T) -> String) -> ExitCode {
    match res {
        Ok(val) => {
            if json_out {
                println!("{}", serde_json::to_string_pretty(&val).unwrap_or_else(|_| "{}".into()));
            } else {
                let txt = fmt(&val);
                print!("{txt}");
                if !txt.ends_with('\n') {
                    println!();
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            emit_cli_error(&e);
            ExitCode::from(1)
        }
    }
}

fn run_dossier(session_id: &str, out: Option<PathBuf>, json_out: bool, state_dir: Option<PathBuf>) -> ExitCode {
    let Ok((sess, gate)) = crate::pressure_status(session_id, state_dir).map_err(|e| emit_cli_error(&e)) else {
        return ExitCode::from(1);
    };
    let md = format_pressure_dossier_markdown(&sess, &gate);
    if let Some(out_path) = out {
        if let Err(e) = crate::pressure_write_dossier_file(&out_path, &md) {
            emit_cli_error(&e);
            return ExitCode::from(1);
        }
        if json_out {
            let v = json!({ "written": out_path.to_string_lossy(), "sessionId": sess.session_id, "verdict": gate.executive_verdict });
            println!("{}", serde_json::to_string_pretty(&v).unwrap_or_else(|_| "{}".into()));
        } else {
            println!("Wrote 14-section PRESSURE-COOKER Final Dossier to {} (verdict={})", out_path.display(), gate.executive_verdict);
        }
    } else if json_out {
        let v = json!({ "sessionId": sess.session_id, "verdict": gate.executive_verdict, "markdown": md });
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_else(|_| "{}".into()));
    } else {
        print!("{md}");
    }
    ExitCode::SUCCESS
}

#[allow(clippy::too_many_arguments)]
fn run_invoke(
    target: &str,
    level: &str,
    id: Option<String>,
    invocation: Option<String>,
    markdown: bool,
    json_out: bool,
    state_dir: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
    use_cache: bool,
) -> ExitCode {
    let Some(lvl) = PressureLevel::from_str_name(level) else {
        emit_cli_error(&format!("invalid --level `{level}` (expected 1|2|3|4)"));
        return ExitCode::from(2);
    };
    let Ok((sess, gate)) = crate::pressure_invoke(target, lvl, id.as_deref(), invocation, state_dir, cache_dir, use_cache)
        .map_err(|e| emit_cli_error(&e))
    else {
        return ExitCode::from(1);
    };
    if markdown {
        print!("{}", format_pressure_dossier_markdown(&sess, &gate));
    } else if json_out {
        println!("{}", serde_json::to_string_pretty(&json!({ "session": sess, "gate": gate })).unwrap_or_else(|_| "{}".into()));
    } else {
        print!("{}", format_pressure_summary_text(&sess, &gate));
    }
    ExitCode::SUCCESS
}

fn run_status(session_id: &str, json_out: bool, state_dir: Option<PathBuf>) -> ExitCode {
    let Ok((sess, gate)) = crate::pressure_status(session_id, state_dir).map_err(|e| emit_cli_error(&e)) else {
        return ExitCode::from(1);
    };
    if json_out {
        println!("{}", serde_json::to_string_pretty(&json!({ "session": sess, "gate": gate })).unwrap_or_else(|_| "{}".into()));
    } else {
        print!("{}", format_pressure_summary_text(&sess, &gate));
    }
    if gate.ledger_integrity.verified { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

fn run_gate(session_id: &str, json_out: bool, state_dir: Option<PathBuf>) -> ExitCode {
    let Ok(gate) = crate::pressure_gate(session_id, state_dir).map_err(|e| emit_cli_error(&e)) else {
        return ExitCode::from(1);
    };
    if json_out {
        println!("{}", serde_json::to_string_pretty(&gate).unwrap_or_else(|_| "{}".into()));
    } else {
        print!("{}", format_pressure_gate_text(&gate));
    }
    if gate.can_terminate { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

fn run_verify(
    session_id: &str,
    req: &PressureVerifyRequest,
    json_out: bool,
    state_dir: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
    use_cache: bool,
) -> ExitCode {
    let Ok(chk) = crate::pressure_verify(session_id, req, state_dir, cache_dir, use_cache).map_err(|e| emit_cli_error(&e)) else {
        return ExitCode::from(1);
    };
    if json_out {
        println!("{}", serde_json::to_string_pretty(&chk).unwrap_or_else(|_| "{}".into()));
    } else {
        println!("Stage 6 verification {} for {}: {} ({})", chk.check_id, chk.finding_id, if chk.passed { "PASSED" } else { "FAILED" }, chk.evidence_level.code());
    }
    if chk.passed { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

fn run_terminate(
    session_id: &str,
    reason: &str,
    explanation: String,
    disclose_unresolved: bool,
    json_out: bool,
    state_dir: Option<PathBuf>,
) -> ExitCode {
    let Some(r) = TerminationReason::from_str_name(reason) else {
        emit_cli_error(&format!("invalid --reason `{reason}`"));
        return ExitCode::from(2);
    };
    let req = PressureTerminateRequest { reason: r, explanation, disclose_unresolved };
    let Ok((sess, gate)) = crate::pressure_terminate(session_id, &req, state_dir).map_err(|e| emit_cli_error(&e)) else {
        return ExitCode::from(1);
    };
    if json_out {
        println!("{}", serde_json::to_string_pretty(&json!({ "session": sess, "gate": gate })).unwrap_or_else(|_| "{}".into()));
    } else {
        print!("{}", format_pressure_summary_text(&sess, &gate));
    }
    ExitCode::SUCCESS
}

fn handle_pressure_mutation(
    action: PressureCommand,
    state_dir: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
    use_cache: bool,
) -> ExitCode {
    match action {
        PressureCommand::Scenario {
            session_id, category, title, component, trigger, expected, impact, detection, recovery, evidence_level, evidence, json: j,
        } => {
            let (Some(cat), Some(ev_lvl)) = (AdversarialCategory::from_str_name(&category), EvidenceLevel::from_str_name(&evidence_level)) else {
                emit_cli_error("invalid --category or --evidence-level");
                return ExitCode::from(2);
            };
            let req = PressureScenarioRequest {
                category: cat, title, affected_component: component, triggering_condition: trigger,
                expected_behavior: expected, potential_impact: impact, detection_mechanism: detection,
                recovery_behavior: recovery, evidence_level: ev_lvl, evidence_detail: evidence,
            };
            emit_res(crate::pressure_add_scenario(&session_id, &req, state_dir), j, |sc| {
                format!("Recorded Stage 2 scenario {} [{}] ({}) — {}", sc.scenario_id, sc.category.as_str(), sc.evidence_level.code(), sc.title)
            })
        }
        PressureCommand::Tribunal {
            session_id, role, component, strongest, challenge, counterargument, evidence_level, evidence, json: j,
        } => {
            let (Some(r), Some(ev_lvl)) = (TribunalRole::from_str_name(&role), EvidenceLevel::from_str_name(&evidence_level)) else {
                emit_cli_error("invalid --role or --evidence-level");
                return ExitCode::from(2);
            };
            let req = PressureTribunalRequest {
                role: r, affected_component: component, strongest_target_version: strongest,
                challenge, counterargument, evidence_level: ev_lvl, evidence_basis: evidence,
            };
            emit_res(crate::pressure_add_tribunal(&session_id, &req, state_dir), j, |ch| {
                format!("Recorded Stage 4 Tribunal challenge {} [{}] ({})", ch.challenge_id, ch.role.title(), ch.evidence_level.code())
            })
        }
        PressureCommand::Finding {
            session_id, severity, evidence_level, component, mechanism, root_cause, remediation,
            counterargument, side_effects, verify_proc, likelihood, blast_radius, reversibility, cost, json: j,
        } => {
            let Some(ev_lvl) = EvidenceLevel::from_str_name(&evidence_level) else {
                emit_cli_error(&format!("invalid --evidence-level `{evidence_level}`"));
                return ExitCode::from(2);
            };
            let req = PressureFindingRequest {
                severity: FindingSeverity::from_str_name(&severity), evidence_level: ev_lvl,
                affected_component: component, failure_mechanism: mechanism, root_cause,
                recommended_remediation: remediation, strongest_counterargument: counterargument,
                potential_side_effects: side_effects, verification_procedure: verify_proc,
                likelihood, blast_radius, reversibility, remediation_cost: cost, complexity_justification: None,
            };
            emit_res(crate::pressure_add_finding(&session_id, &req, state_dir), j, |f| {
                format!("Registered Stage 5 finding {} ({} / {}, priority={})", f.finding_id, f.severity.as_str(), f.evidence_level.code(), f.priority_score)
            })
        }
        PressureCommand::Dispose {
            session_id, finding, action, justification, owner, condition, counterevidence, implementer, json: j,
        } => {
            let Some(act) = FindingDispositionAction::from_str_name(&action) else {
                emit_cli_error(&format!("invalid --action `{action}`"));
                return ExitCode::from(2);
            };
            let req = PressureDispositionRequest {
                finding_id: finding, action: act, justification, owner, condition,
                counterevidence, implementer, complexity_justification: None,
            };
            emit_res(crate::pressure_dispose(&session_id, &req, state_dir), j, |f| {
                format!("Updated {} -> disposition={}, status={}", f.finding_id, f.disposition.as_str(), f.completion_status.as_str())
            })
        }
        PressureCommand::Verify {
            session_id, finding, verifier, implementer, defect_addressed, behavior_intact,
            no_regressions, no_worse_mode, tests_exercise, reproducible, evidence, json: j,
        } => {
            let req = PressureVerifyRequest {
                finding_id: finding, verifier, implementer, defect_addressed,
                existing_behavior_intact: behavior_intact, no_new_regressions: no_regressions,
                no_worse_failure_mode: no_worse_mode, tests_exercise_fix: tests_exercise,
                reproducible, evidence_summary: evidence,
            };
            run_verify(&session_id, &req, j, state_dir, cache_dir, use_cache)
        }
        PressureCommand::Recursive {
            session_id, target_role, target_agent, meta_reviewer, challenge, shared_assumptions,
            tool_failures, overstated_evidence, complexity_added, verification_limitations, evidence_level, json: j,
        } => {
            let Some(ev_lvl) = EvidenceLevel::from_str_name(&evidence_level) else {
                emit_cli_error(&format!("invalid --evidence-level `{evidence_level}`"));
                return ExitCode::from(2);
            };
            let req = PressureRecursiveRequest {
                target_role, target_agent, meta_reviewer, challenge, shared_assumptions,
                tool_failures, overstated_evidence, complexity_added, verification_limitations, evidence_level: ev_lvl,
            };
            emit_res(crate::pressure_recursive(&session_id, &req, state_dir), j, |ra| {
                format!("Stage 7 recursive audit {} recorded ({} audited {})", ra.audit_id, ra.meta_reviewer, ra.target_agent)
            })
        }
        PressureCommand::Ceiling {
            session_id, strong, weak, unknowns, blockers, fundamental, choices, improvements, evidence_needed, json: j,
        } => {
            let req = PressureCeilingRequest {
                demonstrably_strong: strong, remains_weak: weak, unknowns,
                prevents_further_improvement: blockers, fundamental_limitations: fundamental,
                implementation_choice_limitations: choices, highest_leverage_improvements: improvements,
                evidence_to_raise_assessment: evidence_needed,
            };
            emit_res(crate::pressure_set_ceiling(&session_id, &req, state_dir), j, |c| {
                format!("Stage 8 Quality Ceiling authored ({} strong, {} weak, {} improvements)", c.demonstrably_strong.len(), c.remains_weak.len(), c.highest_leverage_improvements.len())
            })
        }
        _ => ExitCode::from(2),
    }
}

pub fn handle_pressure_command(
    action: PressureCommand,
    state_dir: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
    use_cache: bool,
) -> ExitCode {
    match action {
        PressureCommand::Invoke { target, level, id, invocation, markdown, json: j } => {
            run_invoke(&target, &level, id, invocation, markdown, j, state_dir, cache_dir, use_cache)
        }
        PressureCommand::Status { session_id, json: j } => run_status(&session_id, j, state_dir),
        PressureCommand::List { json: j } => emit_res(crate::pressure_list(state_dir), j, |l| format_pressure_list_text(l)),
        PressureCommand::Gate { session_id, json: j } => run_gate(&session_id, j, state_dir),
        PressureCommand::Terminate { session_id, reason, explanation, disclose_unresolved, json: j } => {
            run_terminate(&session_id, &reason, explanation, disclose_unresolved, j, state_dir)
        }
        PressureCommand::Dossier { session_id, out, json: j } => run_dossier(&session_id, out, j, state_dir),
        PressureCommand::Deploy { target, scaffold, force, json: j } => {
            emit_res(crate::skills_deploy(&target, &["pressure-cooker".to_string()], scaffold, force), j, format_skill_deploy_text)
        }
        other => handle_pressure_mutation(other, state_dir, cache_dir, use_cache),
    }
}
