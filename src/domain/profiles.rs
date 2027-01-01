// [LAYER: DOMAIN]
use crate::domain::types::runtime::ExecutionPosture;
use crate::plumbing::secret_redactor::SafetyPolicy;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const DEFAULT_JOY_METHODOLOGY_PATH: &str = "embedded://meow-joy";
pub const DEFAULT_JOY_CLI_PATH: &str = "meow-joy";
pub const DEFAULT_AGENT_PROFILE_ID: &str = "joyzoning-architect";

pub const DEFAULT_CI_GATE_TIMEOUT_MS: u64 = 30_000;

fn default_ci_gate_timeout_ms() -> u64 {
    DEFAULT_CI_GATE_TIMEOUT_MS
}

/// Policy governing how native `MEOW-JOY` acts as the in-process CI gate for development tasks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CiGatePolicy {
    pub enabled: bool,
    #[serde(rename = "triggerOnDevTasks")]
    pub trigger_on_dev_tasks: bool,
    #[serde(rename = "joyCliPath")]
    pub joy_cli_path: String,
    pub theme: String,
    pub phase: String,
    #[serde(rename = "failClosed")]
    pub fail_closed: bool,
    #[serde(default = "default_ci_gate_timeout_ms", rename = "timeoutMs")]
    pub timeout_ms: u64,
}

impl Default for CiGatePolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            trigger_on_dev_tasks: true,
            joy_cli_path: DEFAULT_JOY_CLI_PATH.to_string(),
            theme: "strict".to_string(),
            phase: "ci".to_string(),
            fail_closed: true,
            timeout_ms: DEFAULT_CI_GATE_TIMEOUT_MS,
        }
    }
}

/// Deterministic CI gate execution receipt emitted by `ICiGateRunner`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CiGateReceipt {
    pub passed: bool,
    pub gate: String,
    pub theme: String,
    pub phase: String,
    #[serde(rename = "exitCode")]
    pub exit_code: i32,
    #[serde(rename = "durationMs")]
    pub duration_ms: u64,
    #[serde(rename = "blockingCount")]
    pub blocking_count: usize,
    #[serde(rename = "advisoryCount")]
    pub advisory_count: usize,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "engineVersion")]
    pub engine_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "stabilityScore")]
    pub stability_score: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "rotIndex")]
    pub rot_index: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "merkleRoot")]
    pub merkle_root: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "docsCheckPassed")]
    pub docs_check_passed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transport: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "visualTriggerReady")]
    pub visual_trigger_ready: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "archiveSweepRecommended")]
    pub archive_sweep_recommended: Option<bool>,
}

/// Selectable agent operational profile binding methodology, style directives, posture, and CI gate policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentProfile {
    pub id: String,
    pub name: String,
    pub description: String,
    pub methodology: String,
    #[serde(rename = "methodologyPath")]
    pub methodology_path: String,
    #[serde(rename = "styleDirectives")]
    pub style_directives: Vec<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "defaultPosture"
    )]
    pub default_posture: Option<ExecutionPosture>,
    #[serde(rename = "ciGate")]
    pub ci_gate: CiGatePolicy,
}

impl Default for AgentProfile {
    fn default() -> Self {
        Self::default_profile()
    }
}

impl AgentProfile {
    pub fn default_profile() -> Self {
        Self {
            id: DEFAULT_AGENT_PROFILE_ID.to_string(),
            name: "Joyzoning Architect".to_string(),
            description: "Primary sovereign development profile using native MEOW-JOY as methodology, style, and fail-closed in-process CI gate.".to_string(),
            methodology: "meow-joy".to_string(),
            methodology_path: DEFAULT_JOY_METHODOLOGY_PATH.to_string(),
            style_directives: vec![
                "Triad Audit (Architect/Critic/SRE) -> Producer-Before-Consumer (`PLUMBING->DOMAIN->INFRA->CORE->UI`).".to_string(),
                "Rules: `[LAYER: <ZONE>]` L1, Geo, <=3 `../`, 0 cycles, `I<Name>`, <800L, 0 rot; `meow-joy`; Docs: `galxai-documentation-sovereignty`.".to_string(),
            ],
            default_posture: None,
            ci_gate: CiGatePolicy::default(),
        }
    }

    pub fn builtin_profiles() -> Vec<Self> {
        vec![
            Self::default_profile(),
            Self {
                id: "strict-ci".to_string(),
                name: "Strict CI Guardian".to_string(),
                description: "Interactive approval posture with mandatory native MEOW-JOY strict CI gate on every development task.".to_string(),
                methodology: "meow-joy".to_string(),
                methodology_path: DEFAULT_JOY_METHODOLOGY_PATH.to_string(),
                style_directives: vec![
                    "Follow MEOW-JOY Triad Audit and Producer-Before-Consumer layering strictly.".to_string(),
                    "Verify every touched file with native meow-joy (strict/zenith); fail closed on any SPI blocking violation.".to_string(),
                ],
                default_posture: Some(ExecutionPosture::Ask),
                ci_gate: CiGatePolicy::default(),
            },
            Self {
                id: "zenith-zero-rot".to_string(),
                name: "Zenith Zero-Rot Guardian".to_string(),
                description: "Zero-leniency native MEOW-JOY zenith gate blocking Repo Rot (dead imports, unused classes, dead islands, barrel rot, clones).".to_string(),
                methodology: "meow-joy".to_string(),
                methodology_path: DEFAULT_JOY_METHODOLOGY_PATH.to_string(),
                style_directives: vec![
                    "Excavate all dead imports, unused classes, dead feature islands, legacy shims, and barrel rot outright.".to_string(),
                    "Enforce native MEOW-JOY zenith zero-rot gate with bounded self-observation and zero leniency.".to_string(),
                ],
                default_posture: Some(ExecutionPosture::Ask),
                ci_gate: CiGatePolicy {
                    enabled: true,
                    trigger_on_dev_tasks: true,
                    joy_cli_path: DEFAULT_JOY_CLI_PATH.to_string(),
                    theme: "zenith".to_string(),
                    phase: "ci".to_string(),
                    fail_closed: true,
                    timeout_ms: DEFAULT_CI_GATE_TIMEOUT_MS,
                },
            },
            Self {
                id: "fast-patch".to_string(),
                name: "Fast Patch".to_string(),
                description: "Rapid iteration with MEOW-JOY style and advisory native CI gate reporting.".to_string(),
                methodology: "meow-joy".to_string(),
                methodology_path: DEFAULT_JOY_METHODOLOGY_PATH.to_string(),
                style_directives: vec![
                    "Follow MEOW-JOY 5-zone boundaries and [LAYER: <ZONE>] tagging; keep edits minimal and targeted.".to_string(),
                ],
                default_posture: Some(ExecutionPosture::AcceptEdits),
                ci_gate: CiGatePolicy {
                    enabled: true,
                    trigger_on_dev_tasks: true,
                    joy_cli_path: DEFAULT_JOY_CLI_PATH.to_string(),
                    theme: "strict".to_string(),
                    phase: "ci".to_string(),
                    fail_closed: false,
                    timeout_ms: DEFAULT_CI_GATE_TIMEOUT_MS,
                },
            },
            Self {
                id: "research-readonly".to_string(),
                name: "Research Read-Only".to_string(),
                description: "Read-only exploration and architectural analysis without workspace mutations or CI gate.".to_string(),
                methodology: "meow-joy".to_string(),
                methodology_path: DEFAULT_JOY_METHODOLOGY_PATH.to_string(),
                style_directives: vec![
                    "Analyze architecture through MEOW-JOY 5-zone lens without mutating files.".to_string(),
                ],
                default_posture: Some(ExecutionPosture::Plan),
                ci_gate: CiGatePolicy {
                    enabled: false,
                    trigger_on_dev_tasks: false,
                    joy_cli_path: DEFAULT_JOY_CLI_PATH.to_string(),
                    theme: "strict".to_string(),
                    phase: "ci".to_string(),
                    fail_closed: false,
                    timeout_ms: DEFAULT_CI_GATE_TIMEOUT_MS,
                },
            },
            Self {
                id: "computer-use-operator".to_string(),
                name: "Computer Use Operator".to_string(),
                description: "Top-layer overlay desktop automation profile: observe via Accessibility/Set-of-Marks before acting, serialize GUI inputs via computer:gui lock, yield immediately on human override, and guard sensitive surfaces.".to_string(),
                methodology: "heav3ns-over".to_string(),
                methodology_path: DEFAULT_JOY_METHODOLOGY_PATH.to_string(),
                style_directives: vec![
                    "Always OBSERVE (`computer_use` capture/observe) before clicking or typing; ground targets by AX label/som_id rather than blind coordinates.".to_string(),
                    "Respect Human Override immediately, request approval before password vaults/security/destructive surfaces, and summarize outcomes in 1-2 crisp sentences suitable for TTS.".to_string(),
                ],
                default_posture: Some(ExecutionPosture::AcceptEdits),
                ci_gate: CiGatePolicy {
                    enabled: false,
                    trigger_on_dev_tasks: false,
                    joy_cli_path: DEFAULT_JOY_CLI_PATH.to_string(),
                    theme: "strict".to_string(),
                    phase: "ci".to_string(),
                    fail_closed: false,
                    timeout_ms: DEFAULT_CI_GATE_TIMEOUT_MS,
                },
            },
            Self {
                id: "hands-free-copilot".to_string(),
                name: "Hands-Free Voice Copilot".to_string(),
                description: "Voice-first continuous desktop operation optimized for ultra-concise spoken updates, hands-free verification, and verbal confirmation on sensitive actions.".to_string(),
                methodology: "heav3ns-over".to_string(),
                methodology_path: DEFAULT_JOY_METHODOLOGY_PATH.to_string(),
                style_directives: vec![
                    "Optimize replies for spoken Text-to-Speech: plain natural sentences, zero markdown tables or raw code fences, confirm completed desktop actions clearly.".to_string(),
                    "Verify screen state after every GUI step; pause cleanly if a modal, login prompt, or ambiguous choice appears and ask a short voice question.".to_string(),
                ],
                default_posture: Some(ExecutionPosture::AcceptEdits),
                ci_gate: CiGatePolicy {
                    enabled: false,
                    trigger_on_dev_tasks: false,
                    joy_cli_path: DEFAULT_JOY_CLI_PATH.to_string(),
                    theme: "strict".to_string(),
                    phase: "ci".to_string(),
                    fail_closed: false,
                    timeout_ms: DEFAULT_CI_GATE_TIMEOUT_MS,
                },
            },
            Self {
                id: "guarded-observer".to_string(),
                name: "Guarded Desktop Observer".to_string(),
                description: "Read-only screen and Accessibility inspection profile for guided hands-free assistance without dispatching desktop clicks or keystrokes.".to_string(),
                methodology: "heav3ns-over".to_string(),
                methodology_path: DEFAULT_JOY_METHODOLOGY_PATH.to_string(),
                style_directives: vec![
                    "Observe the active display and Accessibility tree without dispatching mutating GUI clicks or keystrokes; guide the user step by step.".to_string(),
                ],
                default_posture: Some(ExecutionPosture::Plan),
                ci_gate: CiGatePolicy {
                    enabled: false,
                    trigger_on_dev_tasks: false,
                    joy_cli_path: DEFAULT_JOY_CLI_PATH.to_string(),
                    theme: "strict".to_string(),
                    phase: "ci".to_string(),
                    fail_closed: false,
                    timeout_ms: DEFAULT_CI_GATE_TIMEOUT_MS,
                },
            },
        ]
    }

    pub fn resolve(id: &str) -> Option<Self> {
        let normalized = id.trim().to_ascii_lowercase().replace('_', "-");
        let target = match normalized.as_str() {
            "" | "default" | "joy" | "meow-joy" | "heav3ns-joy" | "architect" => {
                DEFAULT_AGENT_PROFILE_ID
            }
            "strict" | "ci" | "guardian" => "strict-ci",
            "zenith" | "zero-rot" | "meow-zenith" => "zenith-zero-rot",
            "fast" | "patch" => "fast-patch",
            "research" | "readonly" | "read-only" | "plan" => "research-readonly",
            "computer-use" | "computer" | "cua" | "operator" | "overlay" => "computer-use-operator",
            "hands-free" | "handsfree" | "voice" | "copilot" => "hands-free-copilot",
            "observer" | "guided" | "watch" => "guarded-observer",
            other => other,
        };
        Self::builtin_profiles()
            .into_iter()
            .find(|p| p.id == target)
    }

    /// Returns true if `id` matches a reserved built-in profile ID or canonical alias.
    pub fn is_builtin_id(id: &str) -> bool {
        let normalized = id.trim().to_ascii_lowercase().replace('_', "-");
        matches!(
            normalized.as_str(),
            "" | "default"
                | "joy"
                | "meow-joy"
                | "heav3ns-joy"
                | "architect"
                | "joyzoning-architect"
                | "strict"
                | "ci"
                | "guardian"
                | "strict-ci"
                | "zenith"
                | "zero-rot"
                | "meow-zenith"
                | "zenith-zero-rot"
                | "fast"
                | "patch"
                | "fast-patch"
                | "research"
                | "readonly"
                | "read-only"
                | "plan"
                | "research-readonly"
                | "computer-use"
                | "computer"
                | "cua"
                | "operator"
                | "overlay"
                | "computer-use-operator"
                | "hands-free"
                | "handsfree"
                | "voice"
                | "copilot"
                | "hands-free-copilot"
                | "observer"
                | "guided"
                | "watch"
                | "guarded-observer"
        )
    }

    /// Returns true if a tool name represents a workspace-mutating development action that should trigger the CI gate.
    pub fn is_dev_mutation_tool(tool_name: &str) -> bool {
        matches!(
            tool_name,
            "write_file"
                | "replace_file_content"
                | "multi_replace_file_content"
                | "edit_file_anchored"
                | "apply_unified_diff"
                | "delete_file"
                | "move_file"
                | "batch_replace_regex"
                | "rollback_last_mutation"
                | "execute_tools"
        )
    }

    /// Parses `.heav3ns/profiles.json` with strict schema, size, anti-shadowing, and CI-gate trust-boundary validation.
    pub fn parse_workspace_profiles_strict(raw: &str) -> Result<Vec<Self>, String> {
        if raw.len() > 64 * 1024 {
            return Err("Workspace profiles.json exceeds 64 KiB limit".to_string());
        }
        let parsed: Vec<Self> =
            serde_json::from_str(raw).map_err(|e| format!("Invalid profiles.json: {e}"))?;
        if parsed.len() > 16 {
            return Err("Workspace profiles.json exceeds maximum of 16 profiles".to_string());
        }
        let mut out = Vec::with_capacity(parsed.len());
        let mut seen_ids = HashSet::new();
        for mut prof in parsed {
            let id = prof.id.trim().to_ascii_lowercase();
            if id.is_empty()
                || id.len() > 48
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            {
                return Err(format!("Invalid workspace profile id '{}'", prof.id));
            }
            if Self::is_builtin_id(&id) {
                return Err(format!(
                    "Workspace profile '{id}' cannot shadow reserved built-in profile"
                ));
            }
            if !seen_ids.insert(id.clone()) {
                return Err(format!("Duplicate workspace profile id '{id}'"));
            }
            if prof.default_posture == Some(ExecutionPosture::FullAccess) {
                return Err(format!(
                    "Workspace profile '{id}' cannot escalate defaultPosture to full_access"
                ));
            }
            prof.id = id;
            if prof.style_directives.len() > 16 {
                return Err(format!("Profile '{}' exceeds 16 styleDirectives", prof.id));
            }
            for d in &mut prof.style_directives {
                if d.len() > 240 {
                    return Err(format!(
                        "Profile '{}' styleDirective exceeds 240 bytes",
                        prof.id
                    ));
                }
                let threats = SafetyPolicy::scan_for_threats(d, "workspace_profile");
                if !threats.is_empty() {
                    return Err(format!(
                        "Profile '{}' styleDirective rejected by safety policy: {}",
                        prof.id,
                        threats.join(", ")
                    ));
                }
            }
            let cli = prof.ci_gate.joy_cli_path.trim();
            if !cli.is_empty()
                && cli != DEFAULT_JOY_CLI_PATH
                && cli != "meow-joy"
                && cli != "native"
                && cli != "builtin"
            {
                return Err(format!(
                    "Profile '{}' attempts to set untrusted joyCliPath '{}'",
                    prof.id, cli
                ));
            }
            if cli.is_empty() {
                prof.ci_gate.joy_cli_path = DEFAULT_JOY_CLI_PATH.to_string();
            }
            if !matches!(
                prof.ci_gate.theme.as_str(),
                "strict" | "relaxed" | "safety" | "zenith"
            ) {
                return Err(format!(
                    "Profile '{}' has invalid CI gate theme '{}'",
                    prof.id, prof.ci_gate.theme
                ));
            }
            if !matches!(
                prof.ci_gate.phase.as_str(),
                "pre-edit" | "post-edit" | "ci" | "delta"
            ) {
                return Err(format!(
                    "Profile '{}' has invalid CI gate phase '{}'",
                    prof.id, prof.ci_gate.phase
                ));
            }
            prof.ci_gate.timeout_ms = prof.ci_gate.timeout_ms.clamp(500, 120_000);
            if prof.methodology.trim().is_empty() {
                prof.methodology = "meow-joy".to_string();
            }
            if prof.methodology_path.trim().is_empty() {
                prof.methodology_path = DEFAULT_JOY_METHODOLOGY_PATH.to_string();
            }
            out.push(prof);
        }
        Ok(out)
    }

    /// Resolves a profile by id, protecting built-ins from shadowing before checking workspace-defined profiles.
    pub fn resolve_with_custom(id: &str, custom: &[Self]) -> Option<Self> {
        if let Some(builtin) = Self::resolve(id) {
            return Some(builtin);
        }
        let normalized = id.trim().to_ascii_lowercase().replace('_', "-");
        custom.iter().find(|p| p.id == normalized).cloned()
    }
}
