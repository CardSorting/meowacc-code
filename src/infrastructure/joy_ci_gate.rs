// [LAYER: INFRASTRUCTURE]
//! Transport-agnostic `MEOW-JOY` CI gate runner (`JoyCiGateRunner`).
//! Executes Joyzoning architectural conformance, Repo Rot forensics, and Documentation Sovereignty
//! 100% through `IJoyEngine` (`meow-joy/v1` protocol) — honoring BOTH `NativeJoyEngine` (default
//! zero-copy in-process) AND `ExternalServeJoyEngine` (`MEOW_JOY_TRANSPORT=external`) with zero
//! split-brain transport divergence and zero direct `meow_joy::` crate imports.

use crate::domain::interfaces::{ICiGateRunner, IJoyCiGateRunner, IWorkspaceProfileLoader};
use crate::domain::profiles::{
    AgentProfile, CiGatePolicy, CiGateReceipt, DEFAULT_JOY_CLI_PATH, DEFAULT_JOY_METHODOLOGY_PATH,
};
use crate::infrastructure::joy_engine_adapter::shared_joy_engine;
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::text_tokens::safe_utf8_prefix;
use serde_json::{json, Value};
use std::path::Path;

/// Concrete infrastructure runner executing embedded native `MEOW-JOY` as the CI gate via `IJoyEngine`.
#[derive(Debug, Default, Clone, Copy)]
pub struct JoyCiGateRunner;

impl JoyCiGateRunner {
    pub fn resolve_joy_methodology_dir() -> Option<String> {
        if let Ok(env_dir) = std::env::var("MEOW_JOY_HOME") {
            let trimmed = env_dir.trim();
            if !trimmed.is_empty() && Path::new(trimmed).exists() {
                return Some(trimmed.to_string());
            }
        }
        Some(DEFAULT_JOY_METHODOLOGY_PATH.to_string())
    }

    /// Enforces an explicit trust boundary on `joy_cli_path` so untrusted workspace profile files
    /// cannot hijack the CI gate with arbitrary external script paths.
    pub fn validate_trusted_engine_selector(requested: &str) -> Result<(), String> {
        let trimmed = requested.trim();
        if trimmed.is_empty()
            || trimmed == DEFAULT_JOY_CLI_PATH
            || trimmed == DEFAULT_JOY_METHODOLOGY_PATH
            || trimmed == "meow-joy"
            || trimmed == "native"
            || trimmed == "builtin"
        {
            return Ok(());
        }
        Err(format!(
            "UNTRUSTED_CI_GATE_PATH: '{trimmed}' is outside trusted native MEOW-JOY engine selectors"
        ))
    }

    fn format_receipt_summary(val: &Value) -> String {
        let s = &val["summary"];
        let passed = val["passed"].as_bool().unwrap_or(false);
        let total_files = s["totalFiles"].as_u64().unwrap_or(0);
        let errors = s["violationCount"].as_u64().unwrap_or(0);
        let warnings = s["advisoryCount"].as_u64().unwrap_or(0);
        let stability = s["stabilityScore"].as_f64().unwrap_or(0.0);
        let rot = s["rotIndex"].as_f64().unwrap_or(0.0);
        let total_ms = val["telemetry"]["totalMs"].as_f64().unwrap_or(0.0);
        let compact = val["text"].as_str().unwrap_or("");
        let header = format!(
            "[meow-joy:{}] files={} errors={} warnings={} stability={:.1}% rot={:.1}% ({:.1}ms)",
            if passed { "pass" } else { "fail" },
            total_files,
            errors,
            warnings,
            stability,
            rot,
            total_ms
        );
        let combined = if compact.trim().is_empty() {
            header
        } else {
            format!("{header}\n{}", compact.trim())
        };
        let clipped = safe_utf8_prefix(&combined, 1_800);
        if clipped.len() < combined.len() {
            format!("{clipped}\n...[truncated]")
        } else {
            clipped.to_string()
        }
    }

    /// Evaluates a `PRESSURE-COOKER` Section VI termination gate directly through `IJoyEngine`
    /// and translates it into a first-class [`CiGateReceipt`] for CI/CD merge gating.
    pub fn evaluate_pressure_gate(&self, session_id: &str) -> CiGateReceipt {
        let started_ms = now_ms();
        let joy = shared_joy_engine();
        let transport = Some(joy.transport_name().to_string());
        let eng_ver = Some(joy.engine_version());
        match joy.invoke("pressure.gate", json!({ "sessionId": session_id })) {
            Ok(val) => {
                let gate = &val["gate"];
                let can_terminate = gate["canTerminate"].as_bool().unwrap_or(false);
                let ledger_ok = gate["ledgerIntegrity"]["verified"]
                    .as_bool()
                    .unwrap_or(false);
                let open_crit = gate["openCriticalCount"].as_u64().unwrap_or(0) as usize;
                let unverified = gate["unverifiedRemediationCount"].as_u64().unwrap_or(0) as usize;
                let blocking = gate["blockingReasons"]
                    .as_array()
                    .map(|a| a.len())
                    .unwrap_or(0)
                    .max(open_crit.saturating_add(unverified));
                let passed = can_terminate && ledger_ok && open_crit == 0 && unverified == 0;
                let verdict = gate["executiveVerdict"]
                    .as_str()
                    .unwrap_or("UNKNOWN");
                let text = val["text"].as_str().unwrap_or("").trim();
                let summary = if text.is_empty() {
                    format!(
                        "[pressure-gate:{}] verdict={verdict} openCritical={open_crit} unverified={unverified} ledgerVerified={ledger_ok}",
                        if passed { "pass" } else { "fail" }
                    )
                } else {
                    safe_utf8_prefix(text, 1_800).to_string()
                };
                CiGateReceipt {
                    passed,
                    gate: "pressure-cooker".to_string(),
                    theme: "zenith".to_string(),
                    phase: "pressure-gate".to_string(),
                    exit_code: if passed { 0 } else { 1 },
                    duration_ms: now_ms().saturating_sub(started_ms),
                    blocking_count: if passed { 0 } else { blocking.max(1) },
                    advisory_count: 0,
                    summary,
                    engine_version: eng_ver,
                    transport,
                    ..Default::default()
                }
            }
            Err(err) => CiGateReceipt {
                passed: false,
                gate: "pressure-cooker".to_string(),
                theme: "zenith".to_string(),
                phase: "pressure-gate".to_string(),
                exit_code: 2,
                duration_ms: now_ms().saturating_sub(started_ms),
                blocking_count: 1,
                advisory_count: 0,
                summary: format!("PRESSURE-COOKER gate error: {err}"),
                engine_version: eng_ver,
                transport,
                ..Default::default()
            },
        }
    }
}

impl ICiGateRunner for JoyCiGateRunner {
    fn run_ci_gate(&self, workspace_root: &Path, policy: &CiGatePolicy) -> CiGateReceipt {
        self.run_ci_gate_scoped(workspace_root, policy, &[])
    }

    fn run_ci_gate_scoped(
        &self,
        workspace_root: &Path,
        policy: &CiGatePolicy,
        scope_files: &[String],
    ) -> CiGateReceipt {
        let started_ms = now_ms();
        let theme_str = if policy.theme.trim().is_empty() {
            "strict"
        } else {
            policy.theme.trim()
        };
        let phase = if policy.phase.trim().is_empty() {
            "ci"
        } else {
            policy.phase.trim()
        };
        let joy = shared_joy_engine();
        let transport = Some(joy.transport_name().to_string());
        let eng_ver = Some(joy.engine_version());

        if let Err(msg) = Self::validate_trusted_engine_selector(&policy.joy_cli_path) {
            return CiGateReceipt {
                passed: false,
                gate: "meow-joy".to_string(),
                theme: theme_str.to_string(),
                phase: phase.to_string(),
                exit_code: 2,
                duration_ms: now_ms().saturating_sub(started_ms),
                blocking_count: 1,
                advisory_count: 0,
                summary: msg,
                engine_version: eng_ver,
                transport,
                ..Default::default()
            };
        }

        let clean_scope: Vec<String> = scope_files
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        let root_str = workspace_root.to_string_lossy().into_owned();
        let mut params = json!({
            "rootDir": root_str,
            "theme": theme_str,
            "rotLocal": phase == "post-edit",
            "useCache": true,
            "neighborhood": 1,
            "paths": clean_scope,
        });

        let audit_res = match joy.invoke("check", params.clone()) {
            Err(err)
                if !clean_scope.is_empty()
                    && err.contains("None of the --scope paths matched workspace files") =>
            {
                params["paths"] = json!([]);
                joy.invoke("check", params)
            }
            other => other,
        };

        match audit_res {
            Ok(val) => {
                let s = &val["summary"];
                let mut passed = val["passed"].as_bool().unwrap_or(false);
                let mut blocking_count = s["violationCount"].as_u64().unwrap_or(0) as usize;
                let advisory_count = s["advisoryCount"].as_u64().unwrap_or(0) as usize;
                let mut summary = Self::format_receipt_summary(&val);
                let mut docs_check_passed = None;
                let mut visual_trigger_ready = None;
                let mut archive_sweep_recommended = None;

                let has_docs_manifest = workspace_root.join("docs.config.json").is_file()
                    || workspace_root
                        .join(".meow-joy")
                        .join("docs.config.json")
                        .is_file();
                if has_docs_manifest && clean_scope.is_empty() && phase != "post-edit" {
                    if let Ok(docs_val) = joy.invoke("docs.check", json!({ "rootDir": root_str })) {
                        let drep = &docs_val["report"];
                        let d_ok = drep["passed"].as_bool().unwrap_or(false);
                        docs_check_passed = Some(d_ok);
                        visual_trigger_ready = drep["visualReadiness"]["visualTriggerReady"].as_bool();
                        archive_sweep_recommended =
                            drep["visualReadiness"]["archiveSweepRecommended"].as_bool();
                        if !d_ok {
                            let doc_errs = drep["missingDocs"].as_array().map_or(0, Vec::len)
                                + drep["missingHeaders"].as_array().map_or(0, Vec::len)
                                + drep["missingSections"].as_array().map_or(0, Vec::len)
                                + drep["brokenLinks"].as_array().map_or(0, Vec::len);
                            passed = false;
                            blocking_count = blocking_count.saturating_add(doc_errs.max(1));
                            let doc_line = docs_val["text"].as_str().unwrap_or("");
                            summary.push('\n');
                            summary.push_str(safe_utf8_prefix(doc_line.trim(), 480));
                        }
                    }
                }

                CiGateReceipt {
                    passed,
                    gate: "meow-joy".to_string(),
                    theme: s["theme"].as_str().unwrap_or(theme_str).to_string(),
                    phase: phase.to_string(),
                    exit_code: if passed { 0 } else { 1 },
                    duration_ms: now_ms().saturating_sub(started_ms),
                    blocking_count,
                    advisory_count,
                    summary,
                    engine_version: val["version"]
                        .as_str()
                        .map(String::from)
                        .or(eng_ver),
                    stability_score: s["stabilityScore"].as_f64(),
                    rot_index: s["rotIndex"].as_f64(),
                    merkle_root: s["merkleRoot"].as_str().map(String::from),
                    docs_check_passed,
                    transport,
                    visual_trigger_ready,
                    archive_sweep_recommended,
                }
            }
            Err(err) => CiGateReceipt {
                passed: false,
                gate: "meow-joy".to_string(),
                theme: theme_str.to_string(),
                phase: phase.to_string(),
                exit_code: 2,
                duration_ms: now_ms().saturating_sub(started_ms),
                blocking_count: 1,
                advisory_count: 0,
                summary: format!("MEOW-JOY audit error: {err}"),
                engine_version: eng_ver,
                transport,
                ..Default::default()
            },
        }
    }
}

impl IJoyCiGateRunner for JoyCiGateRunner {}

impl IWorkspaceProfileLoader for JoyCiGateRunner {
    fn load_workspace_profiles(&self, workspace_root: &Path) -> Vec<AgentProfile> {
        let external = crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir(
            workspace_root,
        )
        .join("profiles.json");
        let legacy = workspace_root.join(".heav3ns").join("profiles.json");
        let path = if external.is_file() { external } else { legacy };
        let is_symlink = std::fs::symlink_metadata(&path)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(true);
        if is_symlink || !path.is_file() {
            return Vec::new();
        }
        let Ok(raw) = crate::infrastructure::search_tools::read_text_file_bounded(&path, 64 * 1024)
        else {
            return Vec::new();
        };
        AgentProfile::parse_workspace_profiles_strict(&raw).unwrap_or_default()
    }
}
