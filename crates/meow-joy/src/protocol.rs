// [LAYER: CORE]
//! Transport-agnostic `meow-joy/v1` protocol dispatcher & persistent NDJSON stdio daemon.
//! Any host (in-process Rust crate, `heav3ns-micro`, IDE extension, or external script) can
//! invoke every `MEOW-JOY` capability through one stable, panic-isolated JSON contract without
//! coupling to internal crate modules.

pub use crate::domain::protocol_models::{
    PROTOCOL_VERSION, PROTOCOL_WIRE_MAJOR, ProtocolError, ProtocolRequest, ProtocolResponse,
};

use crate::domain::hygiene_models::{HygieneSchedulePolicy, HygieneSweepMode};
use crate::domain::models::{AuditOptions, Theme, ZenithPolicy};
use crate::domain::trust_models::{
    FindingDisposition, ReportAudience, TrustDecisionRequest, TrustMode, TrustVerifyRequest,
    VerificationLevel,
};
use crate::domain::visual_docs::{VisualPlateSpec, VisualTheme};
use crate::plumbing::secret_redactor::DeterministicSecretRedactor;
use crate::ui::arch_formatters::{
    format_arch_baseline_text, format_arch_diff_text, format_arch_explain_text,
    format_arch_proposals_text,
};
use crate::ui::doctor_cli::{format_workspace_doctor_text, format_workspace_init_text};
use crate::ui::formatters::{
    format_archive_verify_text, format_compact_report, format_docs_check_report,
    format_doctor_report, format_heal_report, format_rot_report, format_sweep_compact,
    format_visual_plan_text, format_visual_render_text, format_visual_sweep_text,
};
use crate::ui::pressure_protocol::dispatch_pressure_protocol;
use crate::ui::trust_formatters::{
    format_skill_deploy_text, format_trust_diff_text, format_trust_ledger_text,
    format_trust_report_markdown, format_trust_rules_text, format_trust_scan_compact,
    format_zenith_review_text,
};
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

const MAX_SERVE_LINE_BYTES: usize = 2 * 1024 * 1024;

pub const SUPPORTED_METHODS: &[&str] = &[
    "hello",
    "capabilities",
    "init",
    "doctor",
    "check",
    "spider.check",
    "docs.check",
    "visual.plan",
    "visual.render",
    "visual.sweep",
    "visual.verify-archive",
    "skills.list",
    "skills.get",
    "skills.deploy",
    "trust.scan",
    "trust.diff",
    "trust.zenith-review",
    "trust.rules",
    "trust.report",
    "trust.ledger",
    "trust.verify",
    "trust.decide",
    "trust.deploy",
    "pressure.invoke",
    "pressure.status",
    "pressure.list",
    "pressure.scenario",
    "pressure.tribunal",
    "pressure.finding",
    "pressure.dispose",
    "pressure.verify",
    "pressure.recursive",
    "pressure.ceiling",
    "pressure.gate",
    "pressure.terminate",
    "pressure.dossier",
    "pressure.deploy",
    "heal",
    "explain",
    "arch.baseline",
    "arch.diff",
    "arch.explain",
    "arch.remediate",
    "arch.verify",
    "arch.history",
    "arch.decide",
    "sweep.scan",
    "sweep.history",
    "hygiene.audit",
    "hygiene.sweep",
    "hygiene.status",
    "zenith.start",
    "zenith.observe",
    "zenith.status",
    "zenith.list",
    "zenith.finish",
    "cache.stats",
    "cache.clear",
    "cache.evict",
    "shutdown",
];

fn param_str<'a>(params: &'a Value, keys: &[&str]) -> Option<&'a str> {
    for k in keys {
        if let Some(s) = params.get(*k).and_then(Value::as_str).map(str::trim) {
            if !s.is_empty() {
                return Some(s);
            }
        }
    }
    None
}

fn param_root(params: &Value) -> String {
    param_str(
        params,
        &["rootDir", "root", "target", "workspaceRoot", "cwd"],
    )
    .unwrap_or(".")
    .to_string()
}

fn param_paths(params: &Value) -> Vec<String> {
    let mut out: Vec<String> = params
        .get("paths")
        .or_else(|| params.get("scope"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    if out.is_empty() {
        if let Some(single) = param_str(params, &["path", "file", "scope"]) {
            out.extend(
                single
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
            );
        }
    }
    out
}

fn param_theme(params: &Value) -> Result<Option<Theme>, String> {
    match param_str(params, &["theme"]) {
        Some(raw) => Theme::from_str_name(raw).map(Some).ok_or_else(|| {
            format!("Invalid theme '{raw}' (expected strict|relaxed|safety|zenith)")
        }),
        None => Ok(None),
    }
}

fn param_pathbuf(params: &Value, key: &str) -> Option<PathBuf> {
    param_str(params, &[key]).map(PathBuf::from)
}

fn dispatch_zenith_method(
    method: &str,
    p: &Value,
    state_dir: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
    use_cache: bool,
) -> Result<Value, (String, String)> {
    match method {
        "zenith.start" => {
            let root = param_root(p);
            let id = param_str(p, &["id"]).ok_or_else(|| {
                (
                    "INVALID_PARAMS".to_string(),
                    "Missing 'id' for zenith.start".to_string(),
                )
            })?;
            let mut policy = ZenithPolicy::default();
            if let Some(mp) = p.get("maxPasses").and_then(Value::as_u64) {
                policy.max_passes = (mp as usize).clamp(1, 8);
            }
            if let Some(mg) = p.get("minGravity").and_then(Value::as_f64) {
                policy.min_gravity = mg;
            }
            if let Some(deep) = p.get("deep").and_then(Value::as_bool) {
                policy.deep = deep;
            }
            let sess = crate::zenith_start(id, &root, policy, state_dir, cache_dir, use_cache)
                .map_err(|e| ("ZENITH_ERROR".to_string(), e))?;
            Ok(json!({ "session": sess }))
        }
        "zenith.observe" => {
            let id = param_str(p, &["id"]).ok_or_else(|| {
                (
                    "INVALID_PARAMS".to_string(),
                    "Missing 'id' for zenith.observe".to_string(),
                )
            })?;
            let target = param_str(p, &["rootDir", "target"]);
            let tests_passed = p.get("testsPassed").and_then(Value::as_bool);
            let summary = p
                .get("summary")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let (sess, obs) = crate::zenith_observe(
                id,
                target,
                tests_passed,
                summary,
                state_dir,
                cache_dir,
                use_cache,
            )
            .map_err(|e| ("ZENITH_ERROR".to_string(), e))?;
            Ok(json!({ "session": sess, "observation": obs }))
        }
        "zenith.status" => {
            let id = param_str(p, &["id"]).ok_or_else(|| {
                (
                    "INVALID_PARAMS".to_string(),
                    "Missing 'id' for zenith.status".to_string(),
                )
            })?;
            let sess =
                crate::zenith_status(id, state_dir).map_err(|e| ("ZENITH_ERROR".to_string(), e))?;
            Ok(json!({ "session": sess }))
        }
        "zenith.list" => {
            let sessions =
                crate::zenith_list(state_dir).map_err(|e| ("ZENITH_ERROR".to_string(), e))?;
            Ok(json!({ "count": sessions.len(), "sessions": sessions }))
        }
        _ => {
            let id = param_str(p, &["id"]).ok_or_else(|| {
                (
                    "INVALID_PARAMS".to_string(),
                    "Missing 'id' for zenith.finish".to_string(),
                )
            })?;
            let sess =
                crate::zenith_finish(id, state_dir).map_err(|e| ("ZENITH_ERROR".to_string(), e))?;
            Ok(json!({ "session": sess }))
        }
    }
}

fn dispatch_trust_method(
    method: &str,
    p: &Value,
    state_dir: Option<PathBuf>,
) -> Result<Value, (String, String)> {
    let root = param_root(p);
    match method {
        "skills.deploy" | "trust.deploy" => {
            let def = if method == "trust.deploy" {
                "trust-integrity"
            } else {
                "all"
            };
            let skills: Vec<String> = p
                .get("skills")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .filter(|v: &Vec<String>| !v.is_empty())
                .unwrap_or_else(|| {
                    vec![param_str(p, &["name", "skill"]).unwrap_or(def).to_string()]
                });
            let scaffold = p.get("scaffold").and_then(Value::as_bool).unwrap_or(false);
            let force = p.get("force").and_then(Value::as_bool).unwrap_or(false);
            let rep = crate::skills_deploy(&root, &skills, scaffold, force)
                .map_err(|e| ("DEPLOY_ERROR".to_string(), e))?;
            Ok(json!({ "report": rep, "text": format_skill_deploy_text(&rep) }))
        }
        "trust.scan" => {
            let mode = TrustMode::from_str_name(param_str(p, &["mode"]).unwrap_or("full-audit"))
                .ok_or_else(|| {
                    (
                        "INVALID_PARAMS".to_string(),
                        "Invalid trust mode".to_string(),
                    )
                })?;
            let scope = param_paths(p);
            let save = p.get("save").and_then(Value::as_bool).unwrap_or(false);
            let rep = crate::trust_scan(
                &root,
                mode,
                &scope,
                save,
                param_str(p, &["id", "engagementId"]),
                state_dir,
            )
            .map_err(|e| ("TRUST_ERROR".to_string(), e))?;
            Ok(json!({ "report": rep, "text": format_trust_scan_compact(&rep) }))
        }
        "trust.report" => {
            let audience =
                ReportAudience::from_str_name(param_str(p, &["audience"]).unwrap_or("engineering"))
                    .ok_or_else(|| {
                        (
                            "INVALID_PARAMS".to_string(),
                            "Invalid report audience".to_string(),
                        )
                    })?;
            let mode = TrustMode::from_str_name(param_str(p, &["mode"]).unwrap_or("full-audit"))
                .ok_or_else(|| {
                    (
                        "INVALID_PARAMS".to_string(),
                        "Invalid trust mode".to_string(),
                    )
                })?;
            let rep = crate::trust_scan(&root, mode, &[], false, None, state_dir.clone())
                .map_err(|e| ("TRUST_ERROR".to_string(), e))?;
            let ledger = crate::trust_ledger(&root, state_dir).ok().flatten();
            let markdown = format_trust_report_markdown(&rep, ledger.as_ref(), audience);
            Ok(
                json!({ "audience": audience, "assuranceStatus": rep.assurance_status, "markdown": markdown, "text": markdown }),
            )
        }
        "trust.ledger" => {
            let ledger = crate::trust_ledger(&root, state_dir)
                .map_err(|e| ("TRUST_ERROR".to_string(), e))?;
            let text = ledger
                .as_ref()
                .map(format_trust_ledger_text)
                .unwrap_or_default();
            Ok(json!({ "ledger": ledger, "text": text }))
        }
        "trust.diff" => {
            let mode = TrustMode::from_str_name(param_str(p, &["mode"]).unwrap_or("full-audit"))
                .ok_or_else(|| {
                    (
                        "INVALID_PARAMS".to_string(),
                        "Invalid trust mode".to_string(),
                    )
                })?;
            let diff = crate::trust_diff(&root, mode, state_dir)
                .map_err(|e| ("TRUST_ERROR".to_string(), e))?;
            Ok(json!({ "diff": diff, "text": format_trust_diff_text(&diff) }))
        }
        "trust.zenith-review" => {
            let rev = crate::trust_zenith_review(&root, state_dir)
                .map_err(|e| ("TRUST_ERROR".to_string(), e))?;
            Ok(json!({ "review": rev, "text": format_zenith_review_text(&rev) }))
        }
        "trust.rules" => {
            let rules = crate::trust_rules(param_str(p, &["category"]));
            Ok(
                json!({ "count": rules.len(), "rules": rules, "text": format_trust_rules_text(&rules) }),
            )
        }
        "trust.verify" => {
            let req = TrustVerifyRequest {
                finding_id: param_str(p, &["finding", "findingId"])
                    .ok_or_else(|| {
                        (
                            "INVALID_PARAMS".to_string(),
                            "Missing 'finding'".to_string(),
                        )
                    })?
                    .to_string(),
                level: p
                    .get("level")
                    .and_then(Value::as_u64)
                    .and_then(|v| VerificationLevel::from_u8(v as u8))
                    .ok_or_else(|| {
                        (
                            "INVALID_PARAMS".to_string(),
                            "Invalid 'level' (0..=5)".to_string(),
                        )
                    })?,
                verifier: param_str(p, &["verifier"])
                    .ok_or_else(|| {
                        (
                            "INVALID_PARAMS".to_string(),
                            "Missing 'verifier'".to_string(),
                        )
                    })?
                    .to_string(),
                implementer: param_str(p, &["implementer"]).map(String::from),
                reproduced_before_fix: p
                    .get("reproduced")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                evidence_summary: param_str(p, &["evidence"]).unwrap_or("").to_string(),
                regression_test_ref: param_str(p, &["regressionTest"]).map(String::from),
                disposition: FindingDisposition::from_str_name(
                    param_str(p, &["disposition"]).unwrap_or("verified"),
                )
                .ok_or_else(|| {
                    (
                        "INVALID_PARAMS".to_string(),
                        "Invalid 'disposition'".to_string(),
                    )
                })?,
            };
            let rec = crate::trust_verify(&root, &req, state_dir)
                .map_err(|e| ("TRUST_ERROR".to_string(), e))?;
            let text = format!(
                "Verified {} at {:?} by {} (disposition={:?})",
                rec.finding_id, rec.verification_level, rec.verifier, rec.disposition
            );
            Ok(json!({ "verification": rec, "text": text }))
        }
        _ => {
            let req = TrustDecisionRequest {
                decision_id: param_str(p, &["id", "decisionId"])
                    .ok_or_else(|| ("INVALID_PARAMS".to_string(), "Missing 'id'".to_string()))?
                    .to_string(),
                finding_id: param_str(p, &["finding", "findingId"])
                    .ok_or_else(|| {
                        (
                            "INVALID_PARAMS".to_string(),
                            "Missing 'finding'".to_string(),
                        )
                    })?
                    .to_string(),
                chosen_action: param_str(p, &["chosenAction", "decisionAction", "action"])
                    .ok_or_else(|| {
                        (
                            "INVALID_PARAMS".to_string(),
                            "Missing 'chosenAction' (or 'action')".to_string(),
                        )
                    })?
                    .to_string(),
                owner: param_str(p, &["owner"])
                    .ok_or_else(|| ("INVALID_PARAMS".to_string(), "Missing 'owner'".to_string()))?
                    .to_string(),
                rationale: param_str(p, &["rationale"])
                    .ok_or_else(|| {
                        (
                            "INVALID_PARAMS".to_string(),
                            "Missing 'rationale'".to_string(),
                        )
                    })?
                    .to_string(),
                rejected_alternatives: Vec::new(),
                validation_requirements: String::new(),
                review_conditions: String::new(),
            };
            let rec = crate::trust_decide(&root, &req, state_dir)
                .map_err(|e| ("TRUST_ERROR".to_string(), e))?;
            let text = format!(
                "Recorded decision {} for {} (action={}, owner={})",
                rec.decision_id, rec.finding_id, rec.chosen_action, rec.owner
            );
            Ok(json!({ "decision": rec, "text": text }))
        }
    }
}

fn dispatch_inner(req: &ProtocolRequest) -> Result<Value, (String, String)> {
    let p = &req.params;
    let use_cache = p.get("useCache").and_then(Value::as_bool).unwrap_or(true);
    let cache_dir = param_pathbuf(p, "cacheDir");
    let state_dir = param_pathbuf(p, "stateDir");

    match req.method.trim() {
        "hello" | "capabilities" => Ok(json!({
            "protocol": PROTOCOL_VERSION,
            "wireMajor": PROTOCOL_WIRE_MAJOR,
            "engine": "meow-joy",
            "version": crate::engine_version(),
            "methods": SUPPORTED_METHODS,
            "cache": crate::hot_cache_stats(),
        })),
        "cache.stats" => Ok(crate::hot_cache_stats()),
        "cache.clear" => {
            crate::clear_hot_caches();
            Ok(json!({ "cleared": true, "cache": crate::hot_cache_stats() }))
        }
        "cache.evict" => {
            let path = param_str(p, &["path", "file"]).ok_or_else(|| {
                (
                    "INVALID_PARAMS".to_string(),
                    "Missing 'path' parameter for cache.evict".to_string(),
                )
            })?;
            crate::evict_file_cache(Path::new(path));
            Ok(json!({ "evicted": true, "path": path }))
        }
        "skills.list" => {
            let skills = crate::skills_list();
            let text = skills
                .iter()
                .map(|s| format!("- {} ({}): {}", s.name, s.version, s.summary))
                .collect::<Vec<_>>()
                .join("\n");
            Ok(json!({ "count": skills.len(), "skills": skills, "text": text }))
        }
        "skills.get" => {
            let name = param_str(p, &["name", "skill", "id"]).ok_or_else(|| {
                (
                    "INVALID_PARAMS".to_string(),
                    "Missing 'name' parameter for skills.get (e.g. 'visual-docs' or 'dogfood-qa')"
                        .to_string(),
                )
            })?;
            let include_refs = p
                .get("includeReferences")
                .or_else(|| p.get("references"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let doc = crate::skill_get(name, include_refs).ok_or_else(|| {
                (
                    "UNKNOWN_SKILL".to_string(),
                    format!("Unknown MEOW-JOY skill '{name}' (available: trust-integrity, visual-docs, dogfood-qa)"),
                )
            })?;
            let text = doc.content.clone();
            Ok(json!({ "skill": doc, "text": text }))
        }
        "skills.deploy"
        | "trust.deploy"
        | "trust.scan"
        | "trust.diff"
        | "trust.zenith-review"
        | "trust.rules"
        | "trust.report"
        | "trust.ledger"
        | "trust.verify"
        | "trust.decide" => dispatch_trust_method(req.method.trim(), p, state_dir),
        "pressure.invoke"
        | "pressure.status"
        | "pressure.list"
        | "pressure.scenario"
        | "pressure.tribunal"
        | "pressure.finding"
        | "pressure.dispose"
        | "pressure.verify"
        | "pressure.recursive"
        | "pressure.ceiling"
        | "pressure.gate"
        | "pressure.terminate"
        | "pressure.dossier"
        | "pressure.deploy" => {
            dispatch_pressure_protocol(req.method.trim(), p, state_dir, cache_dir, use_cache)
        }
        "doctor" => {
            let root = param_root(p);
            let rep = crate::workspace_doctor(&root, state_dir, cache_dir, use_cache)
                .map_err(|e| ("DOCTOR_ERROR".to_string(), e))?;
            Ok(json!({ "report": rep, "text": format_workspace_doctor_text(&rep) }))
        }
        "init" => {
            let root = param_root(p);
            let scaffold = p.get("scaffold").and_then(Value::as_bool).unwrap_or(true);
            let force = p.get("force").and_then(Value::as_bool).unwrap_or(false);
            let rep =
                crate::workspace_init(&root, scaffold, force, state_dir, cache_dir, use_cache)
                    .map_err(|e| ("INIT_ERROR".to_string(), e))?;
            Ok(json!({ "report": rep, "text": format_workspace_init_text(&rep) }))
        }
        "shutdown" => {
            let flushed = crate::flush_persistence_queue();
            Ok(json!({ "shutdown": true, "persistenceFlushed": flushed }))
        }
        "explain" => {
            let code = param_str(p, &["code", "query"]).ok_or_else(|| {
                (
                    "INVALID_PARAMS".to_string(),
                    "Missing 'code' parameter (e.g. 'SPI-112' or 'ZENITH')".to_string(),
                )
            })?;
            let text = crate::explain(code).ok_or_else(|| {
                (
                    "UNKNOWN_RULE".to_string(),
                    format!("Unknown MEOW-JOY rule code '{code}'"),
                )
            })?;
            let rule = crate::explain_rule(code).map(|r| {
                json!({
                    "code": r.code,
                    "title": r.title,
                    "sop": r.sop,
                    "remediation": r.remediation,
                })
            });
            Ok(json!({
                "code": code.to_ascii_uppercase(),
                "rule": rule,
                "text": text,
            }))
        }
        "check" | "audit" => {
            let root = param_root(p);
            let theme = param_theme(p).map_err(|m| ("INVALID_PARAMS".to_string(), m))?;
            let scope_files = param_paths(p);
            let neighborhood_depth = p
                .get("neighborhood")
                .and_then(Value::as_u64)
                .map(|n| (n as usize).min(3))
                .unwrap_or(1);
            let rot_local_only = p.get("rotLocal").and_then(Value::as_bool).unwrap_or(false);
            let include_rot = p.get("rot").and_then(Value::as_bool).unwrap_or(false);
            let include_doctor = p.get("doctor").and_then(Value::as_bool).unwrap_or(false);

            let opts = AuditOptions {
                theme,
                rot_local_only,
                use_cache,
                scope_files,
                neighborhood_depth,
            };
            let report = crate::audit_project_with_cache(&root, &opts, cache_dir)
                .map_err(|e| ("AUDIT_ERROR".to_string(), e))?;
            let mut text = format_compact_report(&report);
            if include_rot {
                text.push('\n');
                text.push_str(&format_rot_report(&report));
            }
            if include_doctor {
                text.push('\n');
                text.push_str(&format_doctor_report(&report));
            }
            Ok(json!({
                "engine": report.engine,
                "version": report.engine_version,
                "passed": report.summary.passed,
                "summary": report.summary,
                "rot": report.rot,
                "doctor": report.doctor,
                "telemetry": report.telemetry,
                "violations": report.violations,
                "advisories": report.advisories.iter().take(40).collect::<Vec<_>>(),
                "text": text,
            }))
        }
        "spider.check" => {
            let root = param_root(p);
            let paths = param_paths(p);
            let theme = param_theme(p).map_err(|m| ("INVALID_PARAMS".to_string(), m))?;
            let neighborhood_depth = p
                .get("neighborhood")
                .and_then(Value::as_u64)
                .map(|n| (n as usize).min(3))
                .unwrap_or(1);
            let rot_local_only = p.get("rotLocal").and_then(Value::as_bool).unwrap_or(false);
            let opts = AuditOptions {
                theme,
                rot_local_only,
                use_cache,
                scope_files: Vec::new(),
                neighborhood_depth,
            };
            let report = crate::spider_check_with_cache(&root, &paths, &opts, cache_dir)
                .map_err(|e| ("SPIDER_CHECK_ERROR".to_string(), e))?;
            serde_json::to_value(report).map_err(|e| ("SERIALIZE_ERROR".to_string(), e.to_string()))
        }
        "docs.check" => {
            let root = param_root(p);
            let cfg_path = param_str(p, &["config"]).map(|c| {
                let candidate = Path::new(c);
                if candidate.is_absolute() {
                    candidate.to_path_buf()
                } else {
                    Path::new(&root).join(candidate)
                }
            });
            let report = crate::docs_check(&root, cfg_path.as_deref())
                .map_err(|e| ("DOCS_CHECK_ERROR".to_string(), e))?;
            let text = format_docs_check_report(&report);
            Ok(json!({ "report": report, "text": text }))
        }
        "visual.plan" => {
            let root = param_root(p);
            let cfg_path = param_str(p, &["config"]).map(|c| {
                let candidate = Path::new(c);
                if candidate.is_absolute() {
                    candidate.to_path_buf()
                } else {
                    Path::new(&root).join(candidate)
                }
            });
            let plan = crate::visual_plan(&root, cfg_path.as_deref())
                .map_err(|e| ("VISUAL_PLAN_ERROR".to_string(), e))?;
            let text = format_visual_plan_text(&plan);
            Ok(json!({ "plan": plan, "text": text }))
        }
        "visual.render" => {
            let root = param_root(p);
            let out_dir = param_str(p, &["outDir", "out"])
                .map(PathBuf::from)
                .ok_or_else(|| {
                    (
                        "INVALID_PARAMS".to_string(),
                        "Missing 'outDir' parameter for visual.render".to_string(),
                    )
                })?;
            let theme = match param_str(p, &["theme"]) {
                Some(raw) => VisualTheme::from_str_name(raw).ok_or_else(|| {
                    (
                        "INVALID_PARAMS".to_string(),
                        format!("Invalid visual theme '{raw}' (expected dark|light)"),
                    )
                })?,
                None => VisualTheme::Dark,
            };
            let write_guide = p.get("writeGuide").and_then(Value::as_bool).unwrap_or(true);
            let version = param_str(p, &["version"]);
            let specs: Vec<VisualPlateSpec> = if let Some(raw_specs) = p.get("specs") {
                serde_json::from_value(raw_specs.clone()).map_err(|e| {
                    (
                        "INVALID_PARAMS".to_string(),
                        format!("Invalid visual 'specs' payload: {e}"),
                    )
                })?
            } else {
                let plan = crate::visual_plan(&root, None)
                    .map_err(|e| ("VISUAL_PLAN_ERROR".to_string(), e))?;
                plan.plates.into_iter().map(|pl| pl.spec).collect()
            };
            let report =
                crate::visual_render_versioned(&specs, &out_dir, theme, write_guide, version)
                    .map_err(|e| ("VISUAL_RENDER_ERROR".to_string(), e))?;
            let text = format_visual_render_text(&report);
            Ok(json!({ "report": report, "text": text }))
        }
        "visual.sweep" => {
            let root = param_root(p);
            let archive_dir = param_pathbuf(p, "archiveDir");
            let apply = p.get("apply").and_then(Value::as_bool).unwrap_or(false);
            let include_orphans = p
                .get("includeOrphans")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let reason = p.get("reason").and_then(Value::as_str).unwrap_or("");
            let report = crate::visual_sweep(
                &root,
                archive_dir.as_deref(),
                apply,
                include_orphans,
                reason,
            )
            .map_err(|e| ("VISUAL_SWEEP_ERROR".to_string(), e))?;
            let text = format_visual_sweep_text(&report);
            Ok(json!({ "report": report, "text": text }))
        }
        "visual.verify-archive" => {
            let root = param_root(p);
            let archive_dir = param_pathbuf(p, "archiveDir");
            let report = crate::visual_verify_archive(&root, archive_dir.as_deref())
                .map_err(|e| ("VISUAL_ARCHIVE_ERROR".to_string(), e))?;
            let text = format_archive_verify_text(&report);
            Ok(json!({ "report": report, "text": text }))
        }
        "heal" => {
            let root = param_root(p);
            let dry_run = p.get("dryRun").and_then(Value::as_bool).unwrap_or(true);
            let do_rot = p.get("rot").and_then(Value::as_bool).unwrap_or(false);
            let do_headers = p.get("headers").and_then(Value::as_bool).unwrap_or(!do_rot);
            let mut reports = Vec::new();
            let mut text = String::new();
            if do_headers {
                let rep = crate::heal_headers(&root, dry_run)
                    .map_err(|e| ("HEAL_ERROR".to_string(), e))?;
                text.push_str(&format_heal_report(&rep));
                reports.push(rep);
            }
            if do_rot {
                let rep =
                    crate::heal_rot(&root, dry_run).map_err(|e| ("HEAL_ERROR".to_string(), e))?;
                text.push_str(&format_heal_report(&rep));
                reports.push(rep);
            }
            Ok(json!({
                "dryRun": dry_run,
                "reports": reports,
                "text": text,
            }))
        }
        "arch.baseline" => {
            let root = param_root(p);
            let save = p.get("save").and_then(Value::as_bool).unwrap_or(false);
            let custom_id = param_str(p, &["id"]);
            let baseline =
                crate::arch_baseline(&root, use_cache, save, custom_id, state_dir, cache_dir)
                    .map_err(|e| ("ARCH_ERROR".to_string(), e))?;
            let text = format_arch_baseline_text(&baseline);
            Ok(json!({ "baseline": baseline, "text": text }))
        }
        "arch.diff" => {
            let root = param_root(p);
            let before = param_str(p, &["before"]);
            let after = param_str(p, &["after"]);
            let diff = crate::arch_diff(&root, before, after, use_cache, state_dir, cache_dir)
                .map_err(|e| ("ARCH_ERROR".to_string(), e))?;
            let text = format_arch_diff_text(&diff);
            Ok(json!({ "diff": diff, "text": text }))
        }
        "arch.explain" => {
            let root = param_root(p);
            let query = param_str(p, &["query"]).ok_or_else(|| {
                (
                    "INVALID_PARAMS".to_string(),
                    "Missing 'query' for arch.explain".to_string(),
                )
            })?;
            let answer = crate::arch_explain(&root, query, use_cache, state_dir, cache_dir)
                .map_err(|e| ("ARCH_ERROR".to_string(), e))?;
            let text = format_arch_explain_text(&answer);
            Ok(json!({ "answer": answer, "text": text }))
        }
        "arch.remediate" => {
            let root = param_root(p);
            let proposals = crate::arch_remediate(&root, use_cache, state_dir, cache_dir)
                .map_err(|e| ("ARCH_ERROR".to_string(), e))?;
            let text = format_arch_proposals_text(&proposals);
            Ok(json!({ "count": proposals.len(), "proposals": proposals, "text": text }))
        }
        "arch.verify" => {
            let root = param_root(p);
            let before = param_str(p, &["before"]);
            let diff = crate::arch_verify(&root, before, use_cache, state_dir, cache_dir)
                .map_err(|e| ("ARCH_ERROR".to_string(), e))?;
            let text = format_arch_diff_text(&diff);
            Ok(json!({ "diff": diff, "text": text }))
        }
        "arch.history" => {
            let root = param_root(p);
            let ids = crate::arch_list_baselines(&root, state_dir)
                .map_err(|e| ("ARCH_ERROR".to_string(), e))?;
            Ok(json!({ "count": ids.len(), "baselines": ids }))
        }
        "arch.decide" => {
            let root = param_root(p);
            let proposal = param_str(p, &["proposal"]).ok_or_else(|| {
                (
                    "INVALID_PARAMS".to_string(),
                    "Missing 'proposal'".to_string(),
                )
            })?;
            let status = param_str(p, &["status"])
                .ok_or_else(|| ("INVALID_PARAMS".to_string(), "Missing 'status'".to_string()))?;
            let reason = p.get("reason").and_then(Value::as_str).unwrap_or("");
            let decision = crate::arch_decide(
                &root, proposal, status, reason, use_cache, state_dir, cache_dir,
            )
            .map_err(|e| ("ARCH_ERROR".to_string(), e))?;
            Ok(json!({ "decision": decision }))
        }
        "sweep.scan" => {
            let roots: Vec<String> = p
                .get("roots")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .filter(|v: &Vec<String>| !v.is_empty())
                .unwrap_or_else(|| vec![param_root(p)]);
            let report = crate::sweep_workspaces(&roots, state_dir)
                .map_err(|e| ("SWEEP_ERROR".to_string(), e))?;
            let text = format_sweep_compact(&report);
            Ok(json!({ "report": report, "text": text }))
        }
        "sweep.history" => {
            let root = param_root(p);
            let kb = crate::sweep_history(&root, state_dir)
                .map_err(|e| ("SWEEP_ERROR".to_string(), e))?;
            Ok(json!({ "history": kb }))
        }
        "hygiene.audit" => {
            let root = param_root(p);
            let policy = HygieneSchedulePolicy::default();
            let rep = crate::hygiene_audit(&root, &policy, state_dir)
                .map_err(|e| ("HYGIENE_ERROR".to_string(), e))?;
            let text = rep.format_human_report();
            Ok(json!({ "report": rep, "text": text }))
        }
        "hygiene.sweep" => {
            let root = param_root(p);
            let force = p.get("force").and_then(Value::as_bool).unwrap_or(false);
            let policy = HygieneSchedulePolicy::default();
            let rep =
                crate::hygiene_sweep(&root, &policy, force, HygieneSweepMode::Manual, state_dir)
                    .map_err(|e| ("HYGIENE_ERROR".to_string(), e))?;
            let text = rep.format_human_report();
            Ok(json!({ "report": rep, "text": text }))
        }
        "hygiene.status" => {
            let root = param_root(p);
            let policy = HygieneSchedulePolicy::default();
            crate::hygiene_status(&root, &policy, state_dir)
                .map_err(|e| ("HYGIENE_ERROR".to_string(), e))
        }
        "zenith.start" | "zenith.observe" | "zenith.status" | "zenith.list" | "zenith.finish" => {
            dispatch_zenith_method(req.method.trim(), p, state_dir, cache_dir, use_cache)
        }
        other => Err((
            "UNKNOWN_METHOD".to_string(),
            format!("Unsupported meow-joy/v1 method '{other}'"),
        )),
    }
}

/// Panic-isolated dispatcher for `meow-joy/v1` protocol requests.
pub fn dispatch_request(req: &ProtocolRequest) -> ProtocolResponse {
    let id = req.id.clone();
    if req.v != PROTOCOL_WIRE_MAJOR {
        return ProtocolResponse::err(
            id,
            "UNSUPPORTED_PROTOCOL_VERSION",
            format!("Unsupported protocol version v={} (expected 1)", req.v),
        );
    }
    match catch_unwind(AssertUnwindSafe(|| dispatch_inner(req))) {
        Ok(Ok(val)) => ProtocolResponse::ok(id, val),
        Ok(Err((code, msg))) => {
            ProtocolResponse::err(id, code, DeterministicSecretRedactor::redact(&msg))
        }
        Err(_) => ProtocolResponse::err(
            id,
            "INTERNAL_PANIC",
            "MEOW-JOY isolated an internal panic while processing request",
        ),
    }
}

/// Parses and dispatches a single NDJSON request line with size-bound enforcement.
pub fn dispatch_json_line(raw_line: &str) -> ProtocolResponse {
    if raw_line.len() > MAX_SERVE_LINE_BYTES {
        return ProtocolResponse::err(
            "",
            "FRAME_TOO_LARGE",
            format!("Request exceeds {MAX_SERVE_LINE_BYTES}-byte limit"),
        );
    }
    match serde_json::from_str::<ProtocolRequest>(raw_line) {
        Ok(req) => dispatch_request(&req),
        Err(e) => ProtocolResponse::err("", "INVALID_JSON", format!("Malformed JSON request: {e}")),
    }
}

/// Runs a persistent, bounded NDJSON stdio server (`meow-joy serve`) backed by the warm L1 cache.
pub fn serve_stdio_ndjson() -> Result<(), String> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = io::BufReader::new(stdin.lock());
    let mut writer = io::BufWriter::new(stdout.lock());

    let ready = json!({
        "v": PROTOCOL_WIRE_MAJOR,
        "type": "ready",
        "protocol": PROTOCOL_VERSION,
        "engine": "meow-joy",
        "version": crate::engine_version(),
        "methods": SUPPORTED_METHODS,
    });
    writeln!(writer, "{ready}").map_err(|e| format!("stdout write failed: {e}"))?;
    writer
        .flush()
        .map_err(|e| format!("stdout flush failed: {e}"))?;

    let mut buf = Vec::with_capacity(4096);
    loop {
        if buf.capacity() > 64 * 1024 {
            buf = Vec::with_capacity(4096);
        } else {
            buf.clear();
        }
        let mut total = 0usize;
        let mut oversized = false;
        loop {
            let chunk = reader
                .fill_buf()
                .map_err(|e| format!("stdin read failed: {e}"))?;
            if chunk.is_empty() {
                break;
            }
            if let Some(pos) = chunk.iter().position(|&b| b == b'\n') {
                let take = pos + 1;
                if total + take <= MAX_SERVE_LINE_BYTES {
                    buf.extend_from_slice(&chunk[..take]);
                } else {
                    oversized = true;
                }
                total += take;
                reader.consume(take);
                break;
            } else {
                let take = chunk.len();
                if total + take <= MAX_SERVE_LINE_BYTES {
                    buf.extend_from_slice(chunk);
                } else {
                    oversized = true;
                }
                total += take;
                reader.consume(take);
            }
        }
        if total == 0 {
            let _ = crate::flush_persistence_queue();
            break;
        }
        let resp = if oversized {
            ProtocolResponse::err(
                "",
                "FRAME_TOO_LARGE",
                format!("Request line exceeded {MAX_SERVE_LINE_BYTES} bytes"),
            )
        } else {
            let line = String::from_utf8_lossy(&buf);
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            dispatch_json_line(trimmed)
        };
        let is_shutdown = resp
            .result
            .as_ref()
            .and_then(|r| r.get("shutdown"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if serde_json::to_writer(&mut writer, &resp).is_err() {
            let _ = writer.write_all(
                br#"{"v":1,"id":"","ok":false,"error":{"code":"SERIALIZE_ERROR","message":"failed"}}"#,
            );
        }
        writer
            .write_all(b"\n")
            .map_err(|e| format!("stdout write failed: {e}"))?;
        writer
            .flush()
            .map_err(|e| format!("stdout flush failed: {e}"))?;
        if is_shutdown {
            break;
        }
    }
    Ok(())
}
