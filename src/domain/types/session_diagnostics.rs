// [LAYER: DOMAIN]
//! Pure 0%-I/O Pillar 8 zero-PII session duration, crash forensics, and structured
//! error-code telemetry types aligned 1:1 with MEOW/ACC (`heav3ns.telemetry/v2`).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Maximum plausible single-turn duration accepted by MEOW/ACC privacy firewall (24 hours).
pub const MAX_SINGLE_EVENT_DURATION_MS: u64 = 24 * 60 * 60 * 1000;
/// Maximum plausible cumulative session duration accepted by MEOW/ACC (7 days).
pub const MAX_SESSION_REPORTED_DURATION_MS: u64 = 7 * 24 * 60 * 60 * 1000;
/// Cap on inter-turn idle gaps so overnight pauses do not distort session idle totals (30 minutes).
pub const MAX_INTER_TURN_IDLE_GAP_MS: u64 = 30 * 60 * 1000;
/// Maximum structured error-code entries emitted per telemetry frame.
pub const MAX_ERROR_CODES_PER_EVENT: usize = 16;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionLifecycleStatus {
    #[default]
    Active,
    Completed,
    Crashed,
    Aborted,
    TimedOut,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrashStage {
    SessionInit,
    PromptAssembly,
    ProviderTransport,
    StreamDecode,
    ToolExecution,
    SandboxRuntime,
    CasCheckpoint,
    CiGate,
    Compaction,
    McpBridge,
    AuthHandshake,
    UiIpc,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCodeSource {
    Provider,
    Transport,
    Tool,
    Sandbox,
    CiGate,
    Cas,
    Mcp,
    Runtime,
    Auth,
    #[default]
    Unknown,
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ErrorSeverity {
    Critical,
    High,
    #[default]
    Medium,
    Low,
}

/// Zero-PII structural crash location & signal metadata (`diagnostics.crash`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionCrashReport {
    #[serde(default)]
    pub stage: CrashStage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(default)]
    pub fatal: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovered_via: Option<String>,
}

/// Zero-PII structured error code signal emitted during a turn (`diagnostics.errorCodes[]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryErrorCode {
    pub code: String,
    #[serde(default)]
    pub source: ErrorCodeSource,
    #[serde(default)]
    pub severity: ErrorSeverity,
    #[serde(default)]
    pub stage: CrashStage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_status: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub retryable: bool,
    #[serde(default = "default_error_count")]
    pub count: u32,
}

fn default_error_count() -> u32 {
    1
}

/// Pillar 8 zero-PII session duration, crash location, and structured error-code telemetry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionDiagnostics {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_started_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_ended_at_ms: Option<u64>,
    #[serde(default)]
    pub session_active_ms: u64,
    #[serde(default)]
    pub session_idle_ms: u64,
    #[serde(default)]
    pub session_status: SessionLifecycleStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crash: Option<SessionCrashReport>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub error_codes: Vec<TelemetryErrorCode>,
}

impl SessionDiagnostics {
    pub fn to_wire_json(&self) -> Value {
        serde_json::to_value(self).unwrap_or_else(|_| json!({}))
    }
}

pub fn sanitize_canonical_error_code(raw: &str) -> Option<String> {
    if contains_forbidden_pii_pattern(raw) {
        return None;
    }
    let cleaned: String = raw
        .trim()
        .to_ascii_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
        .take(48)
        .collect();
    if cleaned.is_empty() || contains_forbidden_pii_pattern(&cleaned) {
        None
    } else {
        Some(cleaned)
    }
}

pub fn sanitize_subsystem_token(raw: &str) -> Option<String> {
    if contains_forbidden_pii_pattern(raw) {
        return None;
    }
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
        .take(64)
        .collect();
    if cleaned.is_empty() || contains_forbidden_pii_pattern(&cleaned) {
        None
    } else {
        Some(cleaned)
    }
}

pub fn sanitize_signal_token(raw: &str) -> Option<String> {
    if contains_forbidden_pii_pattern(raw) {
        return None;
    }
    let cleaned: String = raw
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        .take(64)
        .collect();
    if cleaned.is_empty() || contains_forbidden_pii_pattern(&cleaned) {
        None
    } else {
        Some(cleaned)
    }
}

pub fn sanitize_recovery_token(raw: &str) -> Option<String> {
    if contains_forbidden_pii_pattern(raw) {
        return None;
    }
    let cleaned: String = raw
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .take(48)
        .collect();
    if cleaned.is_empty() || contains_forbidden_pii_pattern(&cleaned) {
        None
    } else {
        Some(cleaned)
    }
}

fn contains_forbidden_pii_pattern(s: &str) -> bool {
    let lower = s.trim().to_ascii_lowercase();
    if lower.contains('\n') || lower.contains('\r') || lower.contains('\0') {
        return true;
    }
    const FORBIDDEN: &[&str] = &[
        "sk-",
        "pk_live_",
        "rk_live_",
        "ghp_",
        "gho_",
        "github_pat_",
        "akia",
        "bearer ",
        "-----begin",
        "xoxb-",
        "aiza",
        "/users/",
        "/home/",
        "/var/",
        "/etc/",
        "/private/",
        "c:\\",
        "d:\\",
        "\\\\",
    ];
    if FORBIDDEN.iter().any(|p| lower.contains(p)) {
        return true;
    }
    lower.contains('@')
}
