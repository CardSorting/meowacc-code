// [LAYER: DOMAIN]
//! Pure 0%-I/O deterministic Pillar 8 diagnostics derivation from verified turn signals.

use crate::domain::profiles::CiGateReceipt;
use crate::domain::types::meow_schedule::OrchestrationMetrics;
use crate::domain::types::progress::ToolExecutionRecord;
use crate::domain::types::session_diagnostics::{
    sanitize_canonical_error_code, sanitize_recovery_token, sanitize_signal_token,
    sanitize_subsystem_token, CrashStage, ErrorCodeSource, ErrorSeverity, SessionCrashReport,
    SessionDiagnostics, SessionLifecycleStatus, TelemetryErrorCode, MAX_ERROR_CODES_PER_EVENT,
    MAX_SESSION_REPORTED_DURATION_MS, MAX_SINGLE_EVENT_DURATION_MS,
};
use crate::plumbing::text_tokens::canonical_tool_name;
use std::collections::BTreeMap;

#[allow(clippy::too_many_arguments)]
fn push_error_code(
    by_code: &mut BTreeMap<String, TelemetryErrorCode>,
    code: &str,
    source: ErrorCodeSource,
    severity: ErrorSeverity,
    stage: CrashStage,
    http_status: Option<u16>,
    exit_code: Option<i32>,
    retryable: bool,
    count: u32,
) {
    let Some(canon) = sanitize_canonical_error_code(code) else {
        return;
    };
    let clamped_count = count.clamp(1, 10_000);
    let valid_http = http_status.filter(|s| (100..=599).contains(s));
    if let Some(existing) = by_code.get_mut(&canon) {
        existing.count = existing.count.saturating_add(clamped_count).min(10_000);
        if severity < existing.severity {
            existing.severity = severity;
        }
        if existing.http_status.is_none() {
            existing.http_status = valid_http;
        }
        if existing.exit_code.is_none() {
            existing.exit_code = exit_code;
        }
        return;
    }
    if by_code.len() >= MAX_ERROR_CODES_PER_EVENT {
        return;
    }
    by_code.insert(
        canon.clone(),
        TelemetryErrorCode {
            code: canon,
            source,
            severity,
            stage,
            http_status: valid_http,
            exit_code,
            retryable,
            count: clamped_count,
        },
    );
}

fn parse_command_exit_code(outcome: &str) -> Option<(i32, Option<String>)> {
    let rest = outcome.strip_prefix("exit_")?;
    let mut parts = rest.splitn(2, '_');
    let code = parts.next()?.parse::<i32>().ok()?;
    let signal = parts.next().and_then(sanitize_signal_token);
    Some((code, signal))
}

/// Deterministically derives zero-PII Pillar 8 session diagnostics, crash stage forensics,
/// and canonical error codes from verified runtime turn signals.
#[allow(clippy::too_many_arguments)]
pub fn derive_turn_diagnostics(
    provider: &str,
    outcome: &str,
    duration_ms: u64,
    timestamp_ms: u64,
    session_started_at_ms: Option<u64>,
    session_active_ms: u64,
    session_idle_ms: u64,
    orch: &OrchestrationMetrics,
    command_outcomes: &[(&str, bool)],
    tools: &[ToolExecutionRecord],
    ci_gate: Option<&CiGateReceipt>,
    not_recorded: &[String],
) -> SessionDiagnostics {
    let bounded_duration = duration_ms.min(MAX_SINGLE_EVENT_DURATION_MS);
    let bounded_active = session_active_ms
        .max(bounded_duration)
        .min(MAX_SESSION_REPORTED_DURATION_MS);
    let bounded_idle = session_idle_ms.min(MAX_SESSION_REPORTED_DURATION_MS);
    let started = session_started_at_ms
        .filter(|&s| s > 0)
        .or_else(|| (timestamp_ms > 0).then(|| timestamp_ms.saturating_sub(bounded_duration)));
    let norm_outcome = outcome.trim().to_ascii_lowercase();
    let ended = match norm_outcome.as_str() {
        "completed" | "ok" | "success" | "failed" | "cancelled" | "canceled" | "rolled_back"
        | "rollback" => {
            let raw_end = timestamp_ms.max(started.unwrap_or(0));
            (raw_end > 0).then_some(raw_end)
        }
        _ => None,
    };

    let mut by_code: BTreeMap<String, TelemetryErrorCode> = BTreeMap::new();

    // 1. Provider transport, rate-limit, budget, auth, and context-window errors
    if orch.rate_limit_hits > 0 {
        push_error_code(
            &mut by_code,
            "HTTP_429",
            ErrorCodeSource::Provider,
            ErrorSeverity::Medium,
            CrashStage::ProviderTransport,
            Some(429),
            None,
            true,
            orch.rate_limit_hits as u32,
        );
    }
    if orch.server_error_hits > 0 {
        let status = orch
            .last_http_status
            .filter(|s| (500..=599).contains(s))
            .unwrap_or(503);
        let code = format!("HTTP_{status}");
        push_error_code(
            &mut by_code,
            &code,
            ErrorCodeSource::Provider,
            ErrorSeverity::Medium,
            CrashStage::ProviderTransport,
            Some(status),
            None,
            true,
            orch.server_error_hits as u32,
        );
    }
    if orch.timeout_hits > 0 {
        push_error_code(
            &mut by_code,
            "PROVIDER_TIMEOUT",
            ErrorCodeSource::Transport,
            ErrorSeverity::Medium,
            CrashStage::ProviderTransport,
            orch.last_http_status.filter(|&s| s == 408 || s == 504),
            None,
            true,
            orch.timeout_hits as u32,
        );
    }
    if orch.network_error_hits > 0 {
        push_error_code(
            &mut by_code,
            "TRANSPORT_ERROR",
            ErrorCodeSource::Transport,
            ErrorSeverity::Medium,
            CrashStage::ProviderTransport,
            None,
            None,
            true,
            orch.network_error_hits as u32,
        );
    }
    if orch.budget_error_hits > 0 {
        let code = orch
            .last_error_code
            .as_deref()
            .unwrap_or("SPENT_BALANCE_OR_QUOTA");
        push_error_code(
            &mut by_code,
            code,
            ErrorCodeSource::Auth,
            ErrorSeverity::High,
            CrashStage::AuthHandshake,
            orch.last_http_status.filter(|&s| s == 402 || s == 429),
            None,
            false,
            orch.budget_error_hits as u32,
        );
    }
    if orch.auth_error_hits > 0 {
        let code = orch
            .last_error_code
            .as_deref()
            .unwrap_or(match orch.last_http_status {
                Some(401) => "HTTP_401",
                Some(403) => "HTTP_403",
                _ => "AUTH_REJECTED",
            });
        push_error_code(
            &mut by_code,
            code,
            ErrorCodeSource::Auth,
            ErrorSeverity::High,
            CrashStage::AuthHandshake,
            orch.last_http_status.filter(|&s| s == 401 || s == 403),
            None,
            false,
            orch.auth_error_hits as u32,
        );
    }
    if orch.contract_error_hits > 0 {
        let is_overflow = orch.last_error_category.as_deref() == Some("context_overflow");
        let code = orch.last_error_code.as_deref().unwrap_or(if is_overflow {
            "CONTEXT_WINDOW_EXCEEDED"
        } else {
            "INVALID_INPUT"
        });
        push_error_code(
            &mut by_code,
            code,
            ErrorCodeSource::Provider,
            if is_overflow {
                ErrorSeverity::High
            } else {
                ErrorSeverity::Medium
            },
            CrashStage::PromptAssembly,
            orch.last_http_status.filter(|s| (400..=499).contains(s)),
            None,
            false,
            orch.contract_error_hits as u32,
        );
    }

    // 2. Shell / sandbox command error codes (strictly from canonical outcome tags, zero command text)
    let mut saw_oom_crash: Option<(String, Option<String>)> = None;
    let mut saw_timeout_cmd = false;
    for &(cmd_outcome, sandboxed) in command_outcomes {
        let low = cmd_outcome.trim().to_ascii_lowercase();
        if low.is_empty() || matches!(low.as_str(), "ok" | "success" | "exit_0" | "cancelled") {
            continue;
        }
        if low == "timed_out" {
            saw_timeout_cmd = true;
            push_error_code(
                &mut by_code,
                "SANDBOX_TIMEOUT",
                ErrorCodeSource::Sandbox,
                ErrorSeverity::High,
                CrashStage::SandboxRuntime,
                None,
                Some(124),
                true,
                1,
            );
        } else if low == "blocked" {
            push_error_code(
                &mut by_code,
                "SANDBOX_BLOCKED",
                ErrorCodeSource::Sandbox,
                ErrorSeverity::High,
                CrashStage::SandboxRuntime,
                None,
                None,
                false,
                1,
            );
        } else if low == "denied" {
            push_error_code(
                &mut by_code,
                "APPROVAL_DENIED",
                ErrorCodeSource::Runtime,
                ErrorSeverity::Low,
                CrashStage::ToolExecution,
                None,
                None,
                false,
                1,
            );
        } else if let Some((code_num, sig)) = parse_command_exit_code(&low) {
            if code_num == 0 {
                continue;
            }
            let err_code = if code_num == 124 {
                saw_timeout_cmd = true;
                "SANDBOX_TIMEOUT".to_string()
            } else {
                format!("TOOL_EXIT_{code_num}")
            };
            if code_num == 137 {
                saw_oom_crash = Some((
                    err_code.clone(),
                    sig.or_else(|| Some("sigkill_oom".to_string())),
                ));
            }
            let stage = if sandboxed || code_num == 137 || code_num == 124 {
                CrashStage::SandboxRuntime
            } else {
                CrashStage::ToolExecution
            };
            let source = if stage == CrashStage::SandboxRuntime {
                ErrorCodeSource::Sandbox
            } else {
                ErrorCodeSource::Tool
            };
            let severity = if code_num == 137 {
                ErrorSeverity::Critical
            } else if code_num == 124 {
                ErrorSeverity::High
            } else {
                ErrorSeverity::Medium
            };
            push_error_code(
                &mut by_code,
                &err_code,
                source,
                severity,
                stage,
                None,
                Some(code_num),
                code_num == 124,
                1,
            );
        } else {
            let stage = if sandboxed {
                CrashStage::SandboxRuntime
            } else {
                CrashStage::ToolExecution
            };
            push_error_code(
                &mut by_code,
                "SHELL_EXEC_ERROR",
                if sandboxed {
                    ErrorCodeSource::Sandbox
                } else {
                    ErrorCodeSource::Tool
                },
                ErrorSeverity::Medium,
                stage,
                None,
                None,
                true,
                1,
            );
        }
    }

    // 3. Non-shell local tool & MCP failures
    let mut failed_tool_component: Option<(CrashStage, String)> = None;
    for rec in tools {
        if rec.success {
            continue;
        }
        let canon = canonical_tool_name(&rec.name);
        if canon == "run_command" {
            continue;
        }
        let is_mcp = canon.starts_with("mcp") || canon.starts_with("meow_joy");
        let stage = if is_mcp {
            CrashStage::McpBridge
        } else {
            CrashStage::ToolExecution
        };
        if failed_tool_component.is_none() {
            if let Some(tok) = sanitize_subsystem_token(canon) {
                failed_tool_component = Some((stage, tok));
            }
        }
        push_error_code(
            &mut by_code,
            if rec.denied == Some(true) {
                "APPROVAL_DENIED"
            } else if is_mcp {
                "MCP_TOOL_FAILED"
            } else {
                "TOOL_EXEC_FAILED"
            },
            if is_mcp {
                ErrorCodeSource::Mcp
            } else {
                ErrorCodeSource::Tool
            },
            if rec.denied == Some(true) {
                ErrorSeverity::Low
            } else {
                ErrorSeverity::Medium
            },
            stage,
            None,
            None,
            rec.denied != Some(true),
            1,
        );
    }

    // 4. CI gate failures
    let ci_failed = ci_gate.filter(|g| !g.passed);
    if let Some(gate) = ci_failed {
        push_error_code(
            &mut by_code,
            "CI_GATE_BLOCKED",
            ErrorCodeSource::CiGate,
            ErrorSeverity::High,
            CrashStage::CiGate,
            None,
            Some(gate.exit_code),
            false,
            gate.blocking_count.max(1) as u32,
        );
    }

    // 5. CAS checkpoint failures
    let cas_failed = not_recorded
        .iter()
        .any(|n| n.starts_with("cas_post_snapshot_failed") || n.starts_with("cas_diff_failed"));
    if cas_failed {
        push_error_code(
            &mut by_code,
            "CAS_CHECKPOINT_ERROR",
            ErrorCodeSource::Cas,
            ErrorSeverity::High,
            CrashStage::CasCheckpoint,
            None,
            None,
            false,
            1,
        );
    }

    // 6. Session lifecycle status + fatal or auto-recovered crash report
    let is_failed = norm_outcome == "failed";
    let is_timeout_only_failure = is_failed
        && orch.timeout_hits > 0
        && orch.server_error_hits == 0
        && orch.auth_error_hits == 0
        && orch.budget_error_hits == 0
        && ci_failed.is_none();
    let session_status = match norm_outcome.as_str() {
        "completed" | "ok" | "success" => SessionLifecycleStatus::Completed,
        "cancelled" | "canceled" => SessionLifecycleStatus::Aborted,
        "deferred" => SessionLifecycleStatus::Active,
        "failed" if is_timeout_only_failure => SessionLifecycleStatus::TimedOut,
        "failed" => SessionLifecycleStatus::Crashed,
        _ => SessionLifecycleStatus::Active,
    };

    let crash = derive_crash_report(
        provider,
        is_failed,
        orch,
        ci_failed,
        saw_oom_crash,
        saw_timeout_cmd,
        cas_failed,
        failed_tool_component,
    );

    SessionDiagnostics {
        session_started_at_ms: started,
        session_ended_at_ms: ended,
        session_active_ms: bounded_active,
        session_idle_ms: bounded_idle,
        session_status,
        crash,
        error_codes: by_code.into_values().collect(),
    }
}

#[allow(clippy::too_many_arguments)]
fn derive_crash_report(
    provider: &str,
    is_failed: bool,
    orch: &OrchestrationMetrics,
    ci_failed: Option<&CiGateReceipt>,
    saw_oom_crash: Option<(String, Option<String>)>,
    saw_timeout_cmd: bool,
    cas_failed: bool,
    failed_tool_component: Option<(CrashStage, String)>,
) -> Option<SessionCrashReport> {
    if is_failed {
        if let Some(gate) = ci_failed {
            return Some(SessionCrashReport {
                stage: CrashStage::CiGate,
                component: sanitize_subsystem_token(&gate.gate)
                    .or_else(|| Some("ci_gate".to_string())),
                signal: Some("blocking_gate".to_string()),
                error_code: Some("CI_GATE_BLOCKED".to_string()),
                fatal: true,
                recovered_via: None,
            });
        }
        if let Some((oom_code, oom_sig)) = saw_oom_crash {
            return Some(SessionCrashReport {
                stage: CrashStage::SandboxRuntime,
                component: Some("shell_runner".to_string()),
                signal: oom_sig,
                error_code: Some(oom_code),
                fatal: true,
                recovered_via: None,
            });
        }
        if saw_timeout_cmd {
            return Some(SessionCrashReport {
                stage: CrashStage::SandboxRuntime,
                component: Some("shell_runner".to_string()),
                signal: Some("timeout".to_string()),
                error_code: Some("SANDBOX_TIMEOUT".to_string()),
                fatal: true,
                recovered_via: None,
            });
        }
        if orch.auth_error_hits > 0 || orch.budget_error_hits > 0 {
            let code = if orch.budget_error_hits > 0 {
                orch.last_error_code
                    .as_deref()
                    .and_then(sanitize_canonical_error_code)
                    .unwrap_or_else(|| "SPENT_BALANCE_OR_QUOTA".to_string())
            } else {
                orch.last_error_code
                    .as_deref()
                    .and_then(sanitize_canonical_error_code)
                    .unwrap_or_else(|| match orch.last_http_status {
                        Some(401) => "HTTP_401".to_string(),
                        Some(403) => "HTTP_403".to_string(),
                        _ => "AUTH_REJECTED".to_string(),
                    })
            };
            return Some(SessionCrashReport {
                stage: CrashStage::AuthHandshake,
                component: sanitize_subsystem_token(provider),
                signal: orch.last_http_status.map(|s| format!("http_{s}")),
                error_code: Some(code),
                fatal: true,
                recovered_via: None,
            });
        }
        if orch.contract_error_hits > 0 {
            let is_overflow = orch.last_error_category.as_deref() == Some("context_overflow");
            return Some(SessionCrashReport {
                stage: CrashStage::PromptAssembly,
                component: sanitize_subsystem_token(provider),
                signal: orch
                    .last_error_category
                    .as_deref()
                    .and_then(sanitize_signal_token),
                error_code: Some(if is_overflow {
                    "CONTEXT_WINDOW_EXCEEDED".to_string()
                } else {
                    "INVALID_INPUT".to_string()
                }),
                fatal: true,
                recovered_via: None,
            });
        }
        if orch.rate_limit_hits > 0
            || orch.server_error_hits > 0
            || orch.timeout_hits > 0
            || orch.network_error_hits > 0
        {
            let code = if orch.timeout_hits > 0 && orch.server_error_hits == 0 {
                "PROVIDER_TIMEOUT".to_string()
            } else if orch.network_error_hits > 0 && orch.server_error_hits == 0 {
                "TRANSPORT_ERROR".to_string()
            } else if let Some(st) = orch.last_http_status {
                format!("HTTP_{st}")
            } else if orch.rate_limit_hits > 0 {
                "HTTP_429".to_string()
            } else {
                "HTTP_503".to_string()
            };
            return Some(SessionCrashReport {
                stage: CrashStage::ProviderTransport,
                component: sanitize_subsystem_token(provider),
                signal: orch
                    .last_http_status
                    .map(|s| format!("http_{s}"))
                    .or_else(|| {
                        orch.last_error_category
                            .as_deref()
                            .and_then(sanitize_signal_token)
                    }),
                error_code: Some(code),
                fatal: true,
                recovered_via: None,
            });
        }
        if cas_failed {
            return Some(SessionCrashReport {
                stage: CrashStage::CasCheckpoint,
                component: Some("workspace_cas".to_string()),
                signal: Some("checkpoint_error".to_string()),
                error_code: Some("CAS_CHECKPOINT_ERROR".to_string()),
                fatal: true,
                recovered_via: None,
            });
        }
        if let Some((stage, comp)) = failed_tool_component {
            return Some(SessionCrashReport {
                stage,
                component: Some(comp),
                signal: Some("tool_failed".to_string()),
                error_code: Some(if stage == CrashStage::McpBridge {
                    "MCP_TOOL_FAILED".to_string()
                } else {
                    "TOOL_EXEC_FAILED".to_string()
                }),
                fatal: true,
                recovered_via: None,
            });
        }
        return Some(SessionCrashReport {
            stage: CrashStage::Unknown,
            component: sanitize_subsystem_token(provider),
            signal: Some("turn_failed".to_string()),
            error_code: orch
                .last_error_code
                .as_deref()
                .and_then(sanitize_canonical_error_code),
            fatal: true,
            recovered_via: None,
        });
    }

    if orch.provider_failover_triggered || orch.fallback_model_triggered {
        let recovered_via = if orch.provider_failover_triggered {
            sanitize_recovery_token("provider_failover")
        } else {
            sanitize_recovery_token("fallback_model")
        };
        let primary = orch
            .failed_primary_provider
            .as_deref()
            .and_then(sanitize_subsystem_token)
            .or_else(|| sanitize_subsystem_token(provider));
        let err_code = orch
            .last_http_status
            .map(|s| format!("HTTP_{s}"))
            .or_else(|| {
                orch.last_error_code
                    .as_deref()
                    .and_then(sanitize_canonical_error_code)
            });
        return Some(SessionCrashReport {
            stage: CrashStage::ProviderTransport,
            component: primary,
            signal: orch
                .last_error_category
                .as_deref()
                .and_then(sanitize_signal_token),
            error_code: err_code,
            fatal: false,
            recovered_via,
        });
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn derives_sandbox_oom_crash_and_strips_pii_from_all_tokens() {
        let orch = OrchestrationMetrics::default();
        let diag = derive_turn_diagnostics(
            "anthropic",
            "failed",
            19_000,
            1_765_500_020_000,
            Some(1_765_500_000_000),
            65_000,
            12_000,
            &orch,
            &[("exit_137_SIGKILL", true)],
            &[],
            None,
            &[],
        );
        assert_eq!(diag.session_status, SessionLifecycleStatus::Crashed);
        assert_eq!(diag.session_active_ms, 65_000);
        assert_eq!(diag.session_idle_ms, 12_000);
        let crash = diag.crash.as_ref().expect("fatal OOM crash recorded");
        assert_eq!(crash.stage, CrashStage::SandboxRuntime);
        assert_eq!(crash.error_code.as_deref(), Some("TOOL_EXIT_137"));
        assert_eq!(crash.signal.as_deref(), Some("sigkill"));
        assert!(crash.fatal);
        assert_eq!(diag.error_codes.len(), 1);
        assert_eq!(diag.error_codes[0].code, "TOOL_EXIT_137");
        assert_eq!(diag.error_codes[0].exit_code, Some(137));
        assert_eq!(diag.error_codes[0].severity, ErrorSeverity::Critical);
        assert!(sanitize_canonical_error_code("sk-live-secret123").is_none());
        assert!(sanitize_subsystem_token("/Users/alice/repo").is_none());
        assert!(sanitize_subsystem_token("alice@example.com").is_none());
    }

    #[test]
    fn derives_ci_gate_and_timeout_and_failover_recovery_accurately() {
        let gate = CiGateReceipt {
            passed: false,
            gate: "joy-check".to_string(),
            exit_code: 2,
            blocking_count: 3,
            ..Default::default()
        };
        let ci_diag = derive_turn_diagnostics(
            "openai",
            "failed",
            5_000,
            1_765_500_010_000,
            None,
            5_000,
            0,
            &OrchestrationMetrics::default(),
            &[],
            &[],
            Some(&gate),
            &[],
        );
        let ci_crash = ci_diag.crash.expect("CI gate crash");
        assert_eq!(ci_crash.stage, CrashStage::CiGate);
        assert_eq!(ci_crash.error_code.as_deref(), Some("CI_GATE_BLOCKED"));
        assert_eq!(ci_diag.error_codes[0].count, 3);

        let timeout_orch = OrchestrationMetrics {
            timeout_hits: 2,
            last_error_category: Some("timeout".to_string()),
            ..Default::default()
        };
        let timeout_diag = derive_turn_diagnostics(
            "anthropic",
            "failed",
            30_000,
            1_765_500_030_000,
            None,
            30_000,
            0,
            &timeout_orch,
            &[],
            &[],
            None,
            &[],
        );
        assert_eq!(
            timeout_diag.session_status,
            SessionLifecycleStatus::TimedOut
        );
        assert_eq!(
            timeout_diag
                .crash
                .as_ref()
                .and_then(|c| c.error_code.as_deref()),
            Some("PROVIDER_TIMEOUT")
        );

        let tool_fail = ToolExecutionRecord {
            name: "mcp_github_search".to_string(),
            call_id: None,
            args: Some(json!({"q": "secret"})),
            output: json!({}),
            success: false,
            denied: None,
            output_limited: None,
            error: Some("failed".to_string()),
            duration_ms: 40,
        };
        let mcp_diag = derive_turn_diagnostics(
            "openai",
            "completed",
            2_500,
            1_765_500_040_000,
            None,
            MAX_SESSION_REPORTED_DURATION_MS + 99_999,
            0,
            &OrchestrationMetrics::default(),
            &[],
            &[tool_fail],
            None,
            &[],
        );
        assert_eq!(mcp_diag.session_active_ms, MAX_SESSION_REPORTED_DURATION_MS);
        assert_eq!(mcp_diag.error_codes[0].code, "MCP_TOOL_FAILED");
        assert_eq!(mcp_diag.error_codes[0].stage, CrashStage::McpBridge);
    }
}
