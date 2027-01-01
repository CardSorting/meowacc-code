// [LAYER: CORE]
//! Deterministic Zero-LLM-Call Direct HUD & Browser Navigation Command Fast Path.
//!
//! Intercepts unambiguous typed and spoken navigation commands (`"Switch to Budget tab"`,
//! `"Next tab"`, `"Previous tab"`, `"Reload page"`, `"Go back"`, `"Scroll down"`, `"Focus Chrome"`)
//! with:
//! - **0 LLM inference calls** (100% model-call reduction on eligible direct commands),
//! - **Zero `block_in_place` panic hazard** (pure synchronous bridge execution safe on any runtime),
//! - **Prose-free `TurnReceipt` (`heav3ns.receipt/v1`, `$0.00`) + `ObservabilityHub` + `CuaSnapshotLedger` sync**,
//! - **Ironclad denial/correction safety guards, `Plan` posture, Human Override, and `ActionBudget` gates**.

use crate::core::engine::AgentEngine;
use crate::domain::interfaces::IActionBudgetGuard;
use crate::domain::pricing_and_taxonomy::ProviderTokenUsage;
use crate::domain::turn_receipt::TurnReceipt;
use crate::domain::types::observability_types::ObsSeverity;
use crate::domain::types::progress::ToolExecutionRecord;
use crate::domain::types::runtime::{CancellationToken, ExecutionPosture};
use crate::plumbing::cua_direct_command_parser::{
    parse_direct_hud_command, DirectCommandParseVerdict, DirectHudCommand,
};
use crate::plumbing::hash_and_math::now_ms;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Result of attempting deterministic 0-LLM-call execution for a HUD/voice direct command.
#[derive(Debug, Clone)]
pub struct DirectHudCommandOutcome {
    pub command_label: String,
    pub executed: bool,
    pub safety_refused: bool,
    pub response_text: String,
    pub payload: Value,
    pub tool_records: Vec<ToolExecutionRecord>,
    pub receipt: TurnReceipt,
    pub duration_ms: u64,
}

fn prompt_references_hud_navigation(raw: &str) -> bool {
    let low = raw.to_ascii_lowercase();
    let tokens = [
        "tab", "page", "reload", "refresh", "scroll", "go back", "go forward",
        "chrome", "safari", "finder", "terminal", "slack", "window", "stay on",
    ];
    tokens.iter().any(|t| low.contains(t))
}

fn build_direct_turn_receipt(
    frame_index: u64,
    started_ms: u64,
    duration_ms: u64,
    posture: ExecutionPosture,
    command_label: &str,
    executed: bool,
    safety_refused: bool,
) -> TurnReceipt {
    let outcome = if safety_refused {
        "direct_safety_refused"
    } else if executed {
        "direct_completed"
    } else {
        "direct_failed"
    };
    TurnReceipt {
        schema: "heav3ns.receipt/v1".to_string(),
        turn_id: format!("direct_{started_ms}"),
        frame_index,
        timestamp_ms: now_ms(),
        provider: "local-deterministic".to_string(),
        model: "deterministic-hud-router".to_string(),
        posture: posture.slug().to_string(),
        outcome: outcome.to_string(),
        duration_ms,
        usage: ProviderTokenUsage::default(),
        billing_display: "$0.00 (0 model calls · local deterministic)".to_string(),
        billing_kind: "local_no_bill".to_string(),
        estimated_usd: Some(0.0),
        prefix_hash: String::new(),
        prefix_status: "bypassed_local_fast_path".to_string(),
        snapshot_before: None,
        snapshot_after: None,
        file_changes: Vec::new(),
        commands: Vec::new(),
        approvals: Vec::new(),
        tools_run: usize::from(executed),
        not_recorded: vec!["llm_inference_skipped_0_calls".to_string()],
        claim_ceiling: vec![format!(
            "Deterministic local HUD execution for '{command_label}' (0 LLM inference calls, 0 approval waits)"
        )],
        ci_gate: None,
        orchestration: None,
        diagnostics: None,
    }
}

impl AgentEngine {
    /// Synchronous, panic-free direct HUD command executor safe to call from BOTH multi-threaded
    /// and `current_thread` Tokio runtimes (as well as synchronous RPC handlers).
    pub fn try_execute_direct_hud_command_sync(
        &self,
        prompt: &str,
        effective_posture: ExecutionPosture,
        cancel_token: Option<&CancellationToken>,
        force_hud_surface: bool,
        frame_index: u64,
    ) -> Option<DirectHudCommandOutcome> {
        let has_hud = force_hud_surface
            || self.desktop_bridge().is_some()
            || self.browser_bridge().is_some();
        if !has_hud {
            return None;
        }
        let started_ms = now_ms();
        match parse_direct_hud_command(prompt) {
            DirectCommandParseVerdict::NotEligible => None,
            DirectCommandParseVerdict::RefusedSafetyGuard { reason } => {
                if !force_hud_surface && !prompt_references_hud_navigation(prompt) {
                    return None;
                }
                let duration_ms = now_ms().saturating_sub(started_ms);
                self.record_direct_hud_telemetry("safety_guard_refused", "refused", &reason, duration_ms);
                Some(DirectHudCommandOutcome {
                    command_label: "safety_guard_refused".to_string(),
                    executed: false,
                    safety_refused: true,
                    response_text: format!(
                        "No navigation action performed (safety guard preserved: {reason}). Staying on the current tab."
                    ),
                    payload: json!({
                        "directCommand": true,
                        "modelCalls": 0,
                        "executed": false,
                        "safetyPreserved": true,
                        "reason": reason
                    }),
                    tool_records: Vec::new(),
                    receipt: build_direct_turn_receipt(
                        frame_index, started_ms, duration_ms, effective_posture,
                        "safety_guard_refused", false, true,
                    ),
                    duration_ms,
                })
            }
            DirectCommandParseVerdict::Eligible(cmd) => {
                let label = cmd.canonical_label();
                if let Some((reason, msg)) = self.check_direct_command_preconditions(&cmd, effective_posture) {
                    let duration_ms = now_ms().saturating_sub(started_ms);
                    self.record_direct_hud_telemetry(&label, "blocked", reason, duration_ms);
                    return Some(DirectHudCommandOutcome {
                        command_label: label.clone(),
                        executed: false,
                        safety_refused: true,
                        response_text: msg,
                        payload: json!({
                            "directCommand": true,
                            "modelCalls": 0,
                            "executed": false,
                            "safetyPreserved": true,
                            "reason": reason
                        }),
                        tool_records: Vec::new(),
                        receipt: build_direct_turn_receipt(
                            frame_index, started_ms, duration_ms, effective_posture, &label, false, true,
                        ),
                        duration_ms,
                    });
                }

                let exec_res = self.dispatch_direct_hud_command_sync(&cmd, cancel_token);
                let duration_ms = now_ms().saturating_sub(started_ms);
                match exec_res {
                    Ok((tool_name, args_val, out_val, summary)) => {
                        self.tools().sync_browser_observation_revision(&out_val);
                        self.record_direct_hud_telemetry(&label, "executed", "ok", duration_ms);
                        let rec = ToolExecutionRecord {
                            name: tool_name.to_string(),
                            call_id: Some(format!("direct_{started_ms}")),
                            args: Some(args_val),
                            output: out_val.clone(),
                            success: true,
                            denied: None,
                            output_limited: None,
                            error: None,
                            duration_ms,
                        };
                        Some(DirectHudCommandOutcome {
                            command_label: label.clone(),
                            executed: true,
                            safety_refused: false,
                            response_text: summary,
                            payload: json!({
                                "directCommand": true,
                                "modelCalls": 0,
                                "executed": true,
                                "result": out_val
                            }),
                            tool_records: vec![rec],
                            receipt: build_direct_turn_receipt(
                                frame_index, started_ms, duration_ms, effective_posture, &label, true, false,
                            ),
                            duration_ms,
                        })
                    }
                    Err(err) => {
                        let is_safety_or_match_refusal = err.starts_with("TAB_AMBIGUOUS:")
                            || err.starts_with("TAB_NOT_FOUND:")
                            || err.starts_with("TAB_INDEX_OUT_OF_RANGE:")
                            || err.starts_with("CHROME_NO_TABS:")
                            || err.starts_with("PAGE_LIVE_REFRESH_IN_PROGRESS:")
                            || err.starts_with("PAGE_IDENTITY_CHANGED:")
                            || err.starts_with("PAGE_TAB_CHANGED:")
                            || err.starts_with("human_has_control:");
                        if is_safety_or_match_refusal || force_hud_surface {
                            self.record_direct_hud_telemetry(&label, "refused", &err, duration_ms);
                            Some(DirectHudCommandOutcome {
                                command_label: label.clone(),
                                executed: false,
                                safety_refused: is_safety_or_match_refusal,
                                response_text: err.clone(),
                                payload: json!({
                                    "directCommand": true,
                                    "modelCalls": 0,
                                    "executed": false,
                                    "error": err
                                }),
                                tool_records: Vec::new(),
                                receipt: build_direct_turn_receipt(
                                    frame_index, started_ms, duration_ms, effective_posture,
                                    &label, false, is_safety_or_match_refusal,
                                ),
                                duration_ms,
                            })
                        } else {
                            None
                        }
                    }
                }
            }
        }
    }

    /// Async wrapper for `AgentEngine::tick` (zero `block_in_place` panic risk).
    pub async fn try_execute_direct_hud_command(
        &self,
        prompt: &str,
        effective_posture: ExecutionPosture,
        cancel_token: Option<&CancellationToken>,
        force_hud_surface: bool,
    ) -> Option<DirectHudCommandOutcome> {
        self.try_execute_direct_hud_command_sync(
            prompt,
            effective_posture,
            cancel_token,
            force_hud_surface,
            0,
        )
    }

    fn check_direct_command_preconditions(
        &self,
        cmd: &DirectHudCommand,
        effective_posture: ExecutionPosture,
    ) -> Option<(&'static str, String)> {
        if self.bot_dispatcher().is_human_override_active() {
            return Some((
                "human_override_active",
                "Direct command paused: Human Override is active.".to_string(),
            ));
        }
        if self.action_budget().snapshot().manual_circuit_tripped {
            return Some((
                "action_budget_circuit_tripped",
                "Direct command blocked: ActionBudget circuit breaker is tripped.".to_string(),
            ));
        }
        if effective_posture == ExecutionPosture::Plan && cmd.is_destructive_mutation() {
            return Some((
                "execution_posture_plan_read_only",
                format!(
                    "Blocked destructive direct command '{}' in read-only Plan posture.",
                    cmd.canonical_label()
                ),
            ));
        }
        None
    }

    fn record_direct_hud_telemetry(&self, label: &str, outcome: &str, detail: &str, duration_ms: u64) {
        let mut attrs = BTreeMap::new();
        attrs.insert("command".to_string(), label.to_string());
        attrs.insert("model_calls".to_string(), "0".to_string());
        attrs.insert("duration_ms".to_string(), duration_ms.to_string());
        attrs.insert("detail".to_string(), detail.chars().take(120).collect());
        self.record_resilience_event(
            if outcome == "executed" { ObsSeverity::Info } else { ObsSeverity::Warn },
            "cua_direct_command",
            "fast_path",
            label,
            outcome,
            attrs,
        );
    }

    fn dispatch_direct_hud_command_sync(
        &self,
        cmd: &DirectHudCommand,
        cancel_token: Option<&CancellationToken>,
    ) -> Result<(&'static str, Value, Value, String), String> {
        match cmd {
            DirectHudCommand::FocusApp { app_name } => {
                let args = json!({ "action": "focus_app", "app": app_name });
                if let Some(bridge) = self.desktop_bridge() {
                    if bridge.is_connected() {
                        let req = crate::domain::types::overlay_types::DesktopBridgeRequest {
                            request_id: format!("direct_focus_{}", now_ms()),
                            action: "focus_app".to_string(),
                            params: json!({ "app": app_name }),
                            timeout_ms: 4_000,
                            exclude_overlay_self: true,
                            gui_lock_token: None,
                            fencing_epoch: None,
                        };
                        let resp = bridge.execute_native(req, cancel_token)?;
                        if resp.ok {
                            return Ok((
                                "computer_use",
                                args,
                                resp.payload,
                                format!("Focused {app_name} (deterministic local command, 0 model calls)."),
                            ));
                        }
                        return Err(resp.error.unwrap_or_else(|| format!("Failed focusing {app_name}")));
                    }
                }
                Err(format!("DESKTOP_BRIDGE_UNAVAILABLE: cannot focus '{app_name}' locally"))
            }
            _ => {
                let Some(bridge) = self.browser_bridge() else {
                    return Err("BROWSER_BRIDGE_UNAVAILABLE: no browser bridge attached".to_string());
                };
                let (args, summary_prefix) = match cmd {
                    DirectHudCommand::SwitchTabByQuery { query } => (
                        json!({ "action": "switch_tab_by_query", "query": query }),
                        format!("Switched to tab matching '{query}'"),
                    ),
                    DirectHudCommand::SwitchTabRelative { delta } => {
                        let act = if *delta > 0 { "next_tab" } else { "prev_tab" };
                        let lbl = if *delta > 0 { "Switched to next tab" } else { "Switched to previous tab" };
                        (json!({ "action": act }), lbl.to_string())
                    }
                    DirectHudCommand::SwitchTabByIndex { index_1based } => (
                        json!({ "action": "switch_tab_index", "index": index_1based }),
                        format!("Switched to tab #{index_1based}"),
                    ),
                    DirectHudCommand::SwitchTabLast => (
                        json!({ "action": "last_tab" }),
                        "Switched to last tab".to_string(),
                    ),
                    DirectHudCommand::NewTab => (
                        json!({ "action": "new_tab" }),
                        "Opened new browser tab".to_string(),
                    ),
                    DirectHudCommand::ReopenClosedTab => (
                        json!({ "action": "reopen_closed_tab" }),
                        "Reopened last closed tab".to_string(),
                    ),
                    DirectHudCommand::ListTabs => (
                        json!({ "action": "tabs" }),
                        "Listed open browser tabs".to_string(),
                    ),
                    DirectHudCommand::NavigateHistory { action } => (
                        json!({ "action": action }),
                        format!("Executed browser '{action}'"),
                    ),
                    DirectHudCommand::CloseActiveTab => (
                        json!({ "action": "close_tab" }),
                        "Closed active browser tab".to_string(),
                    ),
                    DirectHudCommand::ScrollViewport { direction, delta_y } => (
                        json!({ "action": "scroll", "delta_x": 0, "delta_y": delta_y }),
                        format!("Scrolled {direction}"),
                    ),
                    DirectHudCommand::FocusApp { .. } => unreachable!(),
                };
                let out = bridge.execute_browser(&args, cancel_token)?;
                let title = out
                    .get("title")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(|t| format!(": {t}"))
                    .unwrap_or_default();
                let summary = format!("{summary_prefix}{title} (deterministic local command, 0 model calls).");
                Ok(("browser_use", args, out, summary))
            }
        }
    }
}
