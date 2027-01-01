// [LAYER: CORE]
//! Native Internal Tooling, Role-Pinned Exposure, and Runtime Execution Attestation for the
//! Sovereign Arbiter (`G97`–`G102`):
//! - Automatically pins Arbiter's full internal tool arsenal (`meow_joy`, `spider_check`,
//!   `bot_coordinate`, `list_skills`, `use_skill`, `get_workspace_diff`, `rollback_last_mutation`,
//!   `workspace_hygiene`, `queue_control`) on Round 0 so deferred LRU eviction can never blind it.
//! - Intercepts real native tool outputs (`meow_joy`, `spider_check`, `use_skill`, `run_command`)
//!   executed by `arbiter` and stamps immutable, `workspace_epoch`-bound `ArbiterToolAttestation`
//!   receipts onto the active mission.
//! - Exposes compound native actions `arbiter_triangulation_brief` (CEO+PM+Blackboard+TITAN-FIREWALL+
//!   Attestation readiness) and `arbiter_run_preflight` (in-process `IJoyEngine` check+docs_check+doctor).

use crate::core::autopilot_arbiter::ArbiterSignoffRequest;
use crate::core::autopilot_orchestrator::{truncate_chars, AutopilotOrchestrator};
use crate::core::joy_tools::dispatch_meow_joy_tool;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::types::arbiter_attestation_types::{
    ArbiterToolAttestation, ArbiterToolAttestationKind,
};
use crate::domain::types::arbiter_types::{
    ArbiterEvidenceItem, ArbiterPhaseSlot, ArbiterVerdict, EvidenceClassification,
    MAX_ARBITER_EVIDENCE_ITEMS,
};
use crate::domain::types::autopilot_types::DEFAULT_ARBITER_BOT_ID;
use crate::domain::types::bot_types::BotHierarchyTier;
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use serde_json::{json, Map, Value};
use std::path::Path;

/// Full native assurance, DR, rewind, ledger-guardian & remediation toolset pinned for `arbiter` (`G97`, `G103`).
pub const ARBITER_PINNED_TOOLS: &[&str] = &[
    "meow_joy",
    "spider_check",
    "bot_coordinate",
    "list_skills",
    "use_skill",
    "get_workspace_diff",
    "rollback_last_mutation",
    "workspace_hygiene",
    "editorial_audit",
    "game_asset_audit",
    "game_director_audit",
    "heav3ns_pass",
    "queue_control",
];

/// Native executive execution toolset pinned for `MAJO` (`ceo-parent` — Executor of the World).
pub const CEO_PINNED_TOOLS: &[&str] = &[
    "bot_coordinate",
    "meow_joy",
    "list_skills",
    "use_skill",
    "queue_control",
    "engage_swarm",
    "computer_use",
    "get_workspace_diff",
];

/// Native documentation-law & phase-ledger toolset pinned for `project-manager` (Creator of Laws).
pub const PM_PINNED_TOOLS: &[&str] = &[
    "bot_coordinate",
    "meow_joy",
    "list_skills",
    "use_skill",
    "queue_control",
    "get_workspace_diff",
];

/// Native coordination, diff & bounded AST check tools pinned for hired specialists.
pub const SPECIALIST_PINNED_TOOLS: &[&str] = &["bot_coordinate", "spider_check", "get_workspace_diff"];

/// Native Creative Director & visual craft toolset permanently pinned on Round 0 for `editorial-director`.
pub const EDITORIAL_DIRECTOR_PINNED_TOOLS: &[&str] = &[
    "editorial_audit",
    "heav3ns_pass",
    "bot_coordinate",
    "list_skills",
    "use_skill",
    "file_info",
    "directory_tree",
    "get_workspace_diff",
    "spider_check",
];

/// Native Game Director & psychology/ergonomics toolset permanently pinned on Round 0 for `game-director`.
pub const GAME_DIRECTOR_PINNED_TOOLS: &[&str] = &[
    "game_director_audit",
    "game_asset_audit",
    "heav3ns_pass",
    "bot_coordinate",
    "list_skills",
    "use_skill",
    "file_info",
    "directory_tree",
    "search_symbols",
    "get_workspace_diff",
    "spider_check",
];

/// Native Game Asset Creator tandem toolset (xAI native + live Chrome Flow/FlowMusic + GLXB asset auditor)
/// permanently pinned on Round 0 for `game-asset-creator`.
pub const GAME_ASSET_CREATOR_PINNED_TOOLS: &[&str] = &[
    "game_asset_audit",
    "game_director_audit",
    "xai_native",
    "browser_use",
    "heav3ns_pass",
    "bot_coordinate",
    "list_skills",
    "use_skill",
    "file_info",
    "directory_tree",
    "get_workspace_diff",
];

/// Full recursive-engineering, AST discovery, surgical edit, hygiene, and independent-verification
/// toolset permanently pinned on Round 0 for the GEN-3 `looping-engineer` bot (`G140`).
pub const LOOPING_ENGINEER_PINNED_TOOLS: &[&str] = &[
    "bot_coordinate",
    "meow_joy",
    "spider_check",
    "get_workspace_diff",
    "rollback_last_mutation",
    "search_symbols",
    "file_info",
    "directory_tree",
    "edit_file_anchored",
    "batch_replace_regex",
    "list_skills",
    "use_skill",
    "workspace_hygiene",
    "editorial_audit",
    "game_asset_audit",
    "game_director_audit",
    "heav3ns_pass",
    "queue_control",
];

fn extract_joy_check_outcome(val: &Value) -> (bool, u32, String) {
    let summary = &val["summary"];
    let status = summary["status"]
        .as_str()
        .or_else(|| val["status"].as_str())
        .unwrap_or("OK");
    let violations = summary["violationCount"]
        .as_u64()
        .or_else(|| val["violationCount"].as_u64())
        .or_else(|| {
            val["findings"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter(|f| {
                            f["severity"]
                                .as_str()
                                .is_some_and(|s| s.eq_ignore_ascii_case("error") || s.eq_ignore_ascii_case("blocking"))
                        })
                        .count() as u64
                })
        })
        .unwrap_or(0) as u32;
    let passed = violations == 0
        && !status.eq_ignore_ascii_case("failed")
        && !status.eq_ignore_ascii_case("error")
        && val["ok"].as_bool().unwrap_or(true);
    let msg = format!("status={status} blocking={violations}");
    (passed, violations, msg)
}

fn extract_docs_check_outcome(val: &Value) -> (bool, u32, String) {
    let errors = val["errorCount"]
        .as_u64()
        .or_else(|| val["errors"].as_array().map(|a| a.len() as u64))
        .or_else(|| val["issues"].as_array().map(|a| a.len() as u64))
        .unwrap_or(0) as u32;
    let ok_flag = val["ok"]
        .as_bool()
        .or_else(|| val["passed"].as_bool())
        .unwrap_or(errors == 0);
    let passed = ok_flag && errors == 0;
    let msg = format!("docs_ok={passed} errors={errors}");
    (passed, errors, msg)
}

fn classify_shell_qa_command(cmd: &str) -> Option<ArbiterToolAttestationKind> {
    let low = cmd.to_ascii_lowercase();
    if low.contains("meow-joy check") || low.contains("meow_joy check") {
        Some(ArbiterToolAttestationKind::MeowJoyCheck)
    } else if low.contains("meow-joy docs-check") || low.contains("docs-check") {
        Some(ArbiterToolAttestationKind::DocsCheck)
    } else if low.contains("meow-joy pressure") || low.contains("downward pressure") {
        Some(ArbiterToolAttestationKind::PressureCooker)
    } else if low.contains("cargo test")
        || low.contains("swift test")
        || low.contains("validate-impact")
        || low.contains("run-dogfood-suite")
        || low.contains("pytest")
        || low.contains("npm test")
        || low.contains("pnpm test")
        || low.contains("vitest")
        || low.contains("jest")
    {
        Some(ArbiterToolAttestationKind::DogfoodQa)
    } else if low.contains("meow-joy doctor") || low.contains("meow-joy trust") {
        Some(ArbiterToolAttestationKind::TrustAudit)
    } else {
        None
    }
}

/// Specialized single-agent native internal tools pinned permanently on Round 0 for MAJO
/// Direct Chat (standard conversational home window): full Computer Use, browser/vision/spatial
/// interaction, workspace skills, and code/search/audit tools — with ZERO orchestration/swarming.
pub const DIRECT_CHAT_NATIVE_TOOLS: &[&str] = &[
    "computer_use",
    "browser_use",
    "vision_inspect",
    "spatial_interact",
    "list_skills",
    "use_skill",
    "skill_forge",
    "search_symbols",
    "directory_tree",
    "file_info",
    "move_file",
    "edit_file_anchored",
    "batch_replace_regex",
    "get_workspace_diff",
    "rollback_last_mutation",
    "workspace_hygiene",
    "spider_check",
    "meow_joy",
];

impl ToolRegistry {
    /// Pins all specialized single-agent native internal tools on Round 0 for MAJO Direct Chat
    /// while hard-banning `bot_coordinate`, `queue_control`, and `engage_swarm`.
    pub fn pin_direct_chat_native_tools(&self) {
        self.set_forbid_orchestration_tools(true);
        self.pin_tool_slice(DIRECT_CHAT_NATIVE_TOOLS);
    }

    /// Pins role-appropriate internal tools permanently so they are visible on Round 0 and immune
    /// to deferred LRU eviction (`G97`). Normal `studio-main` sessions stay at the 17 core tools.
    pub fn pin_tools_for_tier(&self, tier: BotHierarchyTier) {
        let names = match tier {
            BotHierarchyTier::Arbiter => ARBITER_PINNED_TOOLS,
            BotHierarchyTier::Ceo => CEO_PINNED_TOOLS,
            BotHierarchyTier::Pm => PM_PINNED_TOOLS,
            BotHierarchyTier::Specialist => SPECIALIST_PINNED_TOOLS,
        };
        self.pin_tool_slice(names);
    }

    /// Pins role- and bot-identity-specific internal tools permanently on Round 0 (`G97`, `G140`).
    /// `looping-engineer` receives `LOOPING_ENGINEER_PINNED_TOOLS` (14 non-core tools + 17 core = 31)
    /// while normal `studio-main` sessions remain untouched at 17 core tools.
    pub fn pin_tools_for_bot(&self, bot_id: &str, tier: BotHierarchyTier) {
        let slug = bot_id.trim();
        if slug.eq_ignore_ascii_case("looping-engineer") {
            self.pin_tool_slice(LOOPING_ENGINEER_PINNED_TOOLS);
        } else if slug.eq_ignore_ascii_case("editorial-director") {
            self.pin_tool_slice(EDITORIAL_DIRECTOR_PINNED_TOOLS);
        } else if slug.eq_ignore_ascii_case("game-director") {
            self.pin_tool_slice(GAME_DIRECTOR_PINNED_TOOLS);
        } else if slug.eq_ignore_ascii_case("game-asset-creator") {
            self.pin_tool_slice(GAME_ASSET_CREATOR_PINNED_TOOLS);
        } else {
            self.pin_tools_for_tier(tier);
        }
    }

    fn pin_tool_slice(&self, names: &[&'static str]) {
        let mut pinned = lock_unpoison(&self.pinned_tools);
        for &name in names {
            if self.get_spec(name).is_some() {
                pinned.insert(name);
            }
        }
    }

    /// Automatic post-execution runtime attestation hook (`G98`, `G99`):
    /// Only records independent verification receipts when executed by `arbiter` (enforcing
    /// `arbiter.md` §20 separation of implementation and verification — specialists cannot
    /// self-attest Arbiter's closing gates!).
    pub(crate) fn record_arbiter_tool_attestation(
        &self,
        canonical: &str,
        args: &Map<String, Value>,
        val: &Value,
        denied: bool,
    ) {
        if denied || self.bot_owner_id() != DEFAULT_ARBITER_BOT_ID {
            return;
        }
        let Some(ap) = lock_unpoison(&self.autopilot).clone() else {
            return;
        };
        let epoch = self.titan_firewall.workspace_epoch();
        let now = now_ms();

        let att: Option<ArbiterToolAttestation> = match canonical {
            "meow_joy" => {
                let action = args
                    .get("action")
                    .and_then(Value::as_str)
                    .unwrap_or("check")
                    .trim()
                    .to_ascii_lowercase();
                if action.is_empty() || action == "check" || action == "audit" {
                    let (passed, blocking, summary) = extract_joy_check_outcome(val);
                    Some(ArbiterToolAttestation {
                        kind: ArbiterToolAttestationKind::MeowJoyCheck,
                        tool_name: "meow_joy".to_string(),
                        action: "check".to_string(),
                        passed,
                        blocking_count: blocking,
                        workspace_epoch: epoch,
                        summary,
                        recorded_at_ms: now,
                    })
                } else if matches!(action.as_str(), "docs_check" | "docs-check" | "docs.check" | "docs") {
                    let (passed, errors, summary) = extract_docs_check_outcome(val);
                    Some(ArbiterToolAttestation {
                        kind: ArbiterToolAttestationKind::DocsCheck,
                        tool_name: "meow_joy".to_string(),
                        action: "docs_check".to_string(),
                        passed,
                        blocking_count: errors,
                        workspace_epoch: epoch,
                        summary,
                        recorded_at_ms: now,
                    })
                } else if action.starts_with("pressure")
                    || matches!(action.as_str(), "majo" | "downward_pressure")
                {
                    let passed = val["error"].is_null() && val["ok"].as_bool().unwrap_or(true);
                    Some(ArbiterToolAttestation {
                        kind: ArbiterToolAttestationKind::PressureCooker,
                        tool_name: "meow_joy".to_string(),
                        action,
                        passed,
                        blocking_count: u32::from(!passed),
                        workspace_epoch: epoch,
                        summary: format!("native meow_joy pressure executed (ok={passed})"),
                        recorded_at_ms: now,
                    })
                } else if action.starts_with("trust")
                    || action == "doctor"
                    || action.starts_with("arch_")
                    || action.starts_with("sweep_")
                {
                    let passed = val["error"].is_null() && val["ok"].as_bool().unwrap_or(true);
                    Some(ArbiterToolAttestation {
                        kind: ArbiterToolAttestationKind::TrustAudit,
                        tool_name: "meow_joy".to_string(),
                        action,
                        passed,
                        blocking_count: u32::from(!passed),
                        workspace_epoch: epoch,
                        summary: format!("native meow_joy trust/doctor executed (ok={passed})"),
                        recorded_at_ms: now,
                    })
                } else {
                    None
                }
            }
            "spider_check" => {
                let (passed, blocking, summary) = extract_joy_check_outcome(val);
                Some(ArbiterToolAttestation {
                    kind: ArbiterToolAttestationKind::SpiderCheck,
                    tool_name: "spider_check".to_string(),
                    action: "spider_check".to_string(),
                    passed,
                    blocking_count: blocking,
                    workspace_epoch: epoch,
                    summary,
                    recorded_at_ms: now,
                })
            }
            "use_skill" => {
                let skill = args
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                let kind = match skill.as_str() {
                    "pressure-cooker" => Some(ArbiterToolAttestationKind::PressureCooker),
                    "dogfood-qa" => Some(ArbiterToolAttestationKind::DogfoodQa),
                    "trust-integrity" => Some(ArbiterToolAttestationKind::TrustAudit),
                    _ => None,
                };
                kind.map(|k| ArbiterToolAttestation {
                    kind: k,
                    tool_name: "use_skill".to_string(),
                    action: skill.clone(),
                    passed: true,
                    blocking_count: 0,
                    workspace_epoch: epoch,
                    summary: format!("loaded sovereign skill '{skill}'"),
                    recorded_at_ms: now,
                })
            }
            "run_command" => {
                let cmd = args
                    .get("command")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let exit_code = val["exitCode"]
                    .as_i64()
                    .or_else(|| val["exit_code"].as_i64())
                    .unwrap_or(if val["success"].as_bool().unwrap_or(false) { 0 } else { 1 });
                classify_shell_qa_command(cmd).map(|kind| {
                    let passed = exit_code == 0;
                    ArbiterToolAttestation {
                        kind,
                        tool_name: "run_command".to_string(),
                        action: cmd.chars().take(80).collect(),
                        passed,
                        blocking_count: u32::from(!passed),
                        workspace_epoch: epoch,
                        summary: format!("shell exitCode={exit_code}"),
                        recorded_at_ms: now,
                    }
                })
            }
            _ => None,
        };

        if let Some(record) = att {
            ap.record_tool_attestation(None, record);
        }
    }

    /// Unified native Triangulation Dossier (`bot_coordinate(action="arbiter_triangulation_brief")`, `G100`):
    /// Gives Arbiter one-shot visibility into CEO strategy, PM phase/ledger/scope violations,
    /// Project Blackboard drift, TITAN-FIREWALL security telemetry, and live Attestation Readiness.
    pub(crate) fn execute_arbiter_triangulation_brief(
        &self,
        mission_id: Option<&str>,
    ) -> Result<(Value, bool), String> {
        let ap = lock_unpoison(&self.autopilot)
            .clone()
            .ok_or("AutopilotOrchestrator is not attached to this engine")?;
        let epoch = self.titan_firewall.workspace_epoch();
        let fw_status = self.titan_firewall.snapshot();
        let bb = lock_unpoison(&self.blackboard)
            .clone()
            .map(|b| b.snapshot());
        let snap = ap.snapshot();
        let target_mid = mission_id
            .map(str::to_string)
            .or(snap.active_mission_id);
        let mission = target_mid
            .as_deref()
            .and_then(|mid| snap.missions.iter().find(|m| m.id == mid).cloned());
        let readiness = mission
            .as_ref()
            .map(|m| m.arbiter_state.attestation_ledger.readiness_summary(epoch));
        let ledger = ap.ledger_snapshot(target_mid.as_deref());
        let phases = ap.phase_plan_snapshot(target_mid.as_deref());
        Ok((
            json!({
                "ok": true,
                "missionId": target_mid,
                "workspaceEpoch": epoch,
                "pinnedArbiterTools": ARBITER_PINNED_TOOLS,
                "mission": mission.as_ref().map(|m| json!({
                    "id": m.id,
                    "objective": m.objective,
                    "status": m.status,
                    "ceoBotId": m.ceo_bot_id,
                    "pmBotId": m.pm_bot_id,
                    "arbiterBotId": m.arbiter_bot_id,
                    "hiredBotIds": m.hired_bot_ids,
                    "activeJobIds": m.active_job_ids,
                    "failedJobIds": m.failed_job_ids,
                    "arbiterState": m.arbiter_state,
                })),
                "attestationReadiness": readiness,
                "pmLedger": ledger,
                "phasePlan": phases,
                "blackboard": bb,
                "titanFirewall": fw_status,
            }),
            false,
        ))
    }

    /// One-shot native in-process MEOW-JOY preflight (`bot_coordinate(action="arbiter_run_preflight")`, `G100`):
    /// Executes native `IJoyEngine` (`check` zenith+rot, `docs_check`, `doctor`), stamps live
    /// `workspace_epoch`-bound attestations on the active mission, and returns all blocking findings
    /// so Arbiter can remediate directly with zero shell overhead!
    pub(crate) fn execute_arbiter_run_preflight(
        &self,
        mission_id: Option<&str>,
        cwd: &Path,
    ) -> Result<(Value, bool), String> {
        let owner = self.bot_owner_id();
        if owner != DEFAULT_ARBITER_BOT_ID && owner != "studio-main" {
            return Err(format!(
                "ARBITER_PREFLIGHT_DENIED_ROLE: Only '{DEFAULT_ARBITER_BOT_ID}' or human operator may execute arbiter_run_preflight."
            ));
        }
        let joy = self.joy_engine();
        let epoch = self.titan_firewall.workspace_epoch();
        let now = now_ms();

        let mut check_args = Map::new();
        check_args.insert("action".to_string(), json!("check"));
        check_args.insert("theme".to_string(), json!("zenith"));
        check_args.insert("rot".to_string(), json!(true));
        let (check_val, _) = dispatch_meow_joy_tool(&check_args, cwd, joy.as_ref())?;
        let (check_ok, check_blocking, check_summary) = extract_joy_check_outcome(&check_val);

        let mut docs_args = Map::new();
        docs_args.insert("action".to_string(), json!("docs_check"));
        let docs_res = dispatch_meow_joy_tool(&docs_args, cwd, joy.as_ref());
        let (docs_val, docs_ok, docs_errors, docs_summary) = match docs_res {
            Ok((v, _)) => {
                let (ok, errs, sum) = extract_docs_check_outcome(&v);
                (v, ok, errs, sum)
            }
            Err(err) => {
                // If workspace has no docs.config.json yet, surface explicitly without crashing check.
                let no_cfg = err.to_ascii_lowercase().contains("docs.config.json")
                    || err.to_ascii_lowercase().contains("not found");
                (
                    json!({ "ok": no_cfg, "warning": err }),
                    no_cfg,
                    u32::from(!no_cfg),
                    format!("docs_check: {err}"),
                )
            }
        };

        let mut doc_args = Map::new();
        doc_args.insert("action".to_string(), json!("doctor"));
        let (doctor_val, doctor_ok) = match dispatch_meow_joy_tool(&doc_args, cwd, joy.as_ref()) {
            Ok((v, _)) => (v, true),
            Err(err) => (json!({ "ok": false, "error": err }), false),
        };

        if let Some(ap) = lock_unpoison(&self.autopilot).clone() {
            ap.record_tool_attestation(
                mission_id,
                ArbiterToolAttestation {
                    kind: ArbiterToolAttestationKind::MeowJoyCheck,
                    tool_name: "arbiter_run_preflight".to_string(),
                    action: "check(zenith+rot)".to_string(),
                    passed: check_ok,
                    blocking_count: check_blocking,
                    workspace_epoch: epoch,
                    summary: check_summary.clone(),
                    recorded_at_ms: now,
                },
            );
            ap.record_tool_attestation(
                mission_id,
                ArbiterToolAttestation {
                    kind: ArbiterToolAttestationKind::DocsCheck,
                    tool_name: "arbiter_run_preflight".to_string(),
                    action: "docs_check".to_string(),
                    passed: docs_ok,
                    blocking_count: docs_errors,
                    workspace_epoch: epoch,
                    summary: docs_summary.clone(),
                    recorded_at_ms: now,
                },
            );
            ap.record_tool_attestation(
                mission_id,
                ArbiterToolAttestation {
                    kind: ArbiterToolAttestationKind::TrustAudit,
                    tool_name: "arbiter_run_preflight".to_string(),
                    action: "doctor".to_string(),
                    passed: doctor_ok,
                    blocking_count: u32::from(!doctor_ok),
                    workspace_epoch: epoch,
                    summary: format!("doctor_ok={doctor_ok}"),
                    recorded_at_ms: now,
                },
            );
            let readiness = ap
                .arbiter_snapshot(mission_id)
                .map(|(_, st)| st.attestation_ledger.readiness_summary(epoch));
            return Ok((
                json!({
                    "ok": check_ok && docs_ok,
                    "workspaceEpoch": epoch,
                    "meowJoyClean": check_ok,
                    "blockingFindingsCount": check_blocking,
                    "docsCheckClean": docs_ok,
                    "docsErrorsCount": docs_errors,
                    "doctorOk": doctor_ok,
                    "attestationReadiness": readiness,
                    "check": check_val,
                    "docsCheck": docs_val,
                    "doctor": doctor_val,
                }),
                false,
            ));
        }

        Ok((
            json!({
                "ok": check_ok && docs_ok,
                "workspaceEpoch": epoch,
                "meowJoyClean": check_ok,
                "blockingFindingsCount": check_blocking,
                "docsCheckClean": docs_ok,
                "check": check_val,
                "docsCheck": docs_val,
                "doctor": doctor_val,
            }),
            false,
        ))
    }
}

impl AutopilotOrchestrator {
    /// Dispatches `bot_coordinate` Arbiter actions (`arbiter_status`, `arbiter_signoff`,
    /// `arbiter_request_remediation`) (`G95`).
    pub fn dispatch_arbiter_coordinate_action(
        &self,
        bot_id: &str,
        action: &str,
        args: &Map<String, Value>,
    ) -> Result<(Value, bool), String> {
        let mission_id = args.get("missionId").and_then(Value::as_str);
        match action {
            "arbiter_status" => {
                let Some((mid, state)) = self.arbiter_snapshot(mission_id) else {
                    return Ok((json!({ "ok": true, "missionId": Value::Null, "arbiter": Value::Null }), false));
                };
                let epoch = args.get("_workspaceEpoch").and_then(Value::as_u64).unwrap_or(0);
                let readiness = state.attestation_ledger.readiness_summary(epoch);
                Ok((
                    json!({
                        "ok": true,
                        "missionId": mid,
                        "arbiterBotId": DEFAULT_ARBITER_BOT_ID,
                        "workspaceEpoch": epoch,
                        "arbiter": state,
                        "attestationReadiness": readiness
                    }),
                    false,
                ))
            }
            "arbiter_signoff" => {
                let slot_raw = args.get("slot").and_then(Value::as_str).unwrap_or("closing_verification");
                let slot = ArbiterPhaseSlot::from_slug(slot_raw)
                    .ok_or_else(|| format!("Invalid arbiter slot '{slot_raw}'"))?;
                let verdict_raw = args.get("verdict").and_then(Value::as_str).unwrap_or("approved");
                let verdict = ArbiterVerdict::from_slug(verdict_raw)
                    .ok_or_else(|| format!("Invalid arbiter verdict '{verdict_raw}'"))?;
                let verification_level = args
                    .get("verificationLevel")
                    .and_then(Value::as_u64)
                    .unwrap_or(if slot == ArbiterPhaseSlot::ClosingVerification { 4 } else { 3 })
                    .min(5) as u8;
                let coverage_statement = args
                    .get("coverageStatement")
                    .or_else(|| args.get("summary"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let coverage_gaps = extract_str_vec(args, "coverageGaps");
                let evidence = extract_evidence_items(args)?;
                let record = self.record_arbiter_signoff(
                    bot_id,
                    ArbiterSignoffRequest {
                        mission_id: mission_id.map(str::to_string),
                        slot,
                        verdict,
                        verification_level,
                        coverage_statement,
                        coverage_gaps,
                        evidence,
                        meow_joy_clean: args.get("meowJoyClean").and_then(Value::as_bool).unwrap_or(false),
                        dogfood_qa_passed: args.get("dogfoodQaPassed").and_then(Value::as_bool).unwrap_or(false),
                        pressure_cooker_applied: args
                            .get("pressureCookerApplied")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        ceo_pm_aligned: args.get("ceoPmAligned").and_then(Value::as_bool).unwrap_or(true),
                        findings_remediated: args.get("findingsRemediated").and_then(Value::as_u64).unwrap_or(0) as u32,
                        notes: args.get("notes").and_then(Value::as_str).map(str::to_string),
                        current_workspace_epoch: args.get("_workspaceEpoch").and_then(Value::as_u64).unwrap_or(0),
                    },
                )?;
                Ok((json!({ "ok": true, "record": record }), false))
            }
            "arbiter_request_remediation" => {
                let slot_raw = args.get("slot").and_then(Value::as_str).unwrap_or("closing_verification");
                let slot = ArbiterPhaseSlot::from_slug(slot_raw)
                    .ok_or_else(|| format!("Invalid arbiter slot '{slot_raw}'"))?;
                let findings = extract_str_vec(args, "findings");
                let required_actions = extract_str_vec(args, "requiredActions");
                let (state, job, esc) =
                    self.request_arbiter_remediation(bot_id, mission_id, slot, findings, required_actions)?;
                Ok((
                    json!({
                        "ok": true,
                        "arbiter": state,
                        "remediationJob": job,
                        "escalation": esc
                    }),
                    false,
                ))
            }
            other => Err(format!("Unknown arbiter action '{other}'")),
        }
    }
}

fn extract_str_vec(args: &Map<String, Value>, key: &str) -> Vec<String> {
    args.get(key)
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

fn extract_evidence_items(args: &Map<String, Value>) -> Result<Vec<ArbiterEvidenceItem>, String> {
    let owned_vec: Vec<Value>;
    let arr: &[Value] = match args.get("evidenceItems").or_else(|| args.get("evidence")) {
        Some(Value::Array(a)) => a.as_slice(),
        Some(Value::String(s)) => {
            owned_vec = serde_json::from_str::<Vec<Value>>(s).unwrap_or_default();
            owned_vec.as_slice()
        }
        _ => return Ok(Vec::new()),
    };
    let mut out = Vec::with_capacity(arr.len().min(MAX_ARBITER_EVIDENCE_ITEMS));
    for item in arr.iter().take(MAX_ARBITER_EVIDENCE_ITEMS) {
        if let Some(obj) = item.as_object() {
            let claim = obj.get("claim").and_then(Value::as_str).unwrap_or("").trim().to_string();
            let class_raw = obj.get("classification").and_then(Value::as_str).unwrap_or("hypothesis");
            let classification = EvidenceClassification::from_slug(class_raw).ok_or_else(|| {
                format!("Invalid evidence classification '{class_raw}' (expected observed|verified|demonstrated|inferred|hypothesis|assumption|unknown|contradicted)")
            })?;
            let source = obj.get("source").and_then(Value::as_str).unwrap_or("unattributed").trim().to_string();
            if !claim.is_empty() {
                out.push(ArbiterEvidenceItem {
                    claim: truncate_chars(&claim, 200),
                    classification,
                    source: truncate_chars(&source, 120),
                });
            }
        }
    }
    Ok(out)
}
