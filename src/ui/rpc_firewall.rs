// [LAYER: UI]
//! JSON-RPC dispatch for Zero-Trust `TITAN-FIREWALL` (`firewall.*`) and conflict-safe
//! bidirectional `REWIND` (`rewind.*`) (`G67`–`G74`).

use crate::core::engine::AgentEngine;
use crate::domain::types::autopilot_types::{EscalationGateKind, EscalationStatus};
use crate::plumbing::hash_and_math::lock_unpoison;
use crate::ui::worker_handlers::emit_jsonl_line;
use serde_json::{json, Value};
use std::io;
use std::sync::{Arc, Mutex};

fn ok_resp(out: &Arc<Mutex<io::Stdout>>, id: &str, result: Value) {
    emit_jsonl_line(
        out,
        &json!({ "v": 1, "kind": "response", "id": id, "result": result }),
    );
}

fn err_resp(out: &Arc<Mutex<io::Stdout>>, id: &str, message: &str) {
    emit_jsonl_line(
        out,
        &json!({
            "v": 1,
            "kind": "response",
            "id": id,
            "error": { "code": -32000, "message": message }
        }),
    );
}

/// Dispatches `firewall.*` and `rewind.*` JSON-RPC methods. Returns `true` if handled.
pub(crate) fn dispatch_firewall_and_rewind_rpc(
    method: &str,
    params: &Value,
    req_id: &str,
    engine: &Arc<AgentEngine>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
) -> bool {
    if method.starts_with("sandbox.") {
        return crate::ui::rpc_sandbox::dispatch_sandbox_rpc(
            method,
            params,
            req_id,
            engine,
            stdout_lock,
        );
    }
    if method.starts_with("keychain.") {
        return crate::ui::rpc_keychain::dispatch_keychain_rpc(
            method,
            params,
            req_id,
            engine,
            stdout_lock,
        );
    }
    match method {
        "firewall.status" => {
            let snap = engine.tools.titan_firewall.snapshot();
            ok_resp(
                stdout_lock,
                req_id,
                serde_json::to_value(snap).unwrap_or(json!({})),
            );
            true
        }
        "firewall.inspect" => {
            let agent_id = params
                .get("agentId")
                .and_then(Value::as_str)
                .unwrap_or("studio-main");
            if let Some(cmd) = params.get("command").and_then(Value::as_str) {
                match engine.tools.titan_firewall.inspect_shell_command(agent_id, cmd) {
                    Ok(token) => ok_resp(
                        stdout_lock,
                        req_id,
                        json!({
                            "verdict": "ALLOW",
                            "token": token,
                        }),
                    ),
                    Err((verdict, category, reason)) => ok_resp(
                        stdout_lock,
                        req_id,
                        json!({
                            "verdict": verdict,
                            "category": category,
                            "reason": reason,
                        }),
                    ),
                }
            } else if let Some(content) = params.get("content").and_then(Value::as_str) {
                let path = params
                    .get("path")
                    .and_then(Value::as_str)
                    .unwrap_or("patch.rs");
                match engine
                    .tools
                    .titan_firewall
                    .inspect_code_mutation(agent_id, "APPLY_CODE_PATCH", path, content)
                {
                    Ok(token) => ok_resp(
                        stdout_lock,
                        req_id,
                        json!({
                            "verdict": "ALLOW",
                            "token": token,
                        }),
                    ),
                    Err((verdict, category, reason)) => ok_resp(
                        stdout_lock,
                        req_id,
                        json!({
                            "verdict": verdict,
                            "category": category,
                            "reason": reason,
                        }),
                    ),
                }
            } else {
                err_resp(
                    stdout_lock,
                    req_id,
                    "firewall.inspect requires 'command' or 'content'",
                );
            }
            true
        }
        "firewall.unfreezeBot" => {
            let bot_id = params
                .get("botId")
                .or_else(|| params.get("agentId"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if bot_id.trim().is_empty() {
                err_resp(stdout_lock, req_id, "firewall.unfreezeBot requires 'botId'");
            } else {
                let unfrozen = engine.tools.titan_firewall.unfreeze_bot(bot_id);
                let snap = engine.tools.titan_firewall.snapshot();
                ok_resp(
                    stdout_lock,
                    req_id,
                    json!({ "unfrozen": unfrozen, "botId": bot_id, "firewall": snap }),
                );
            }
            true
        }
        "firewall.listBypasses" => {
            let tickets = engine.tools.titan_firewall.list_bypass_tickets();
            ok_resp(stdout_lock, req_id, json!({ "bypasses": tickets }));
            true
        }
        "firewall.approveBypass" => {
            let ticket_id = params
                .get("ticketId")
                .or_else(|| params.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let cause = params
                .get("causeOfAction")
                .or_else(|| params.get("cause"))
                .or_else(|| params.get("reason"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let ttl_ms = params.get("ttlMs").and_then(Value::as_u64);
            let unfreeze = params
                .get("unfreezeBot")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            match engine
                .tools
                .titan_firewall
                .approve_bypass(ticket_id, cause, ttl_ms, unfreeze)
            {
                Ok(ticket) => {
                    let _ = engine.blackboard().post_contract(
                        "studio-main",
                        "architecture",
                        &format!("Human Confirmed Firewall Bypass ({})", ticket.id),
                        &format!(
                            "Approved 1-time bypass for `{}` ({} -> {}) | Cause: {}",
                            ticket.agent_id, ticket.action, ticket.target_preview, cause
                        ),
                        Vec::new(),
                    );
                    let resolved_esc = auto_resolve_firewall_escalation(
                        engine,
                        &ticket.agent_id,
                        &format!(
                            "Human confirmed 1-time bypass [{}]: {cause}. Retry the confirmed action once.",
                            ticket.id
                        ),
                    );
                    let snap = engine.tools.titan_firewall.snapshot();
                    ok_resp(
                        stdout_lock,
                        req_id,
                        json!({
                            "ticket": ticket,
                            "resolvedEscalationId": resolved_esc,
                            "firewall": snap
                        }),
                    );
                }
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "firewall.denyBypass" => {
            let ticket_id = params
                .get("ticketId")
                .or_else(|| params.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let cause = params
                .get("causeOfAction")
                .or_else(|| params.get("cause"))
                .or_else(|| params.get("reason"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let unfreeze = params
                .get("unfreezeBot")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            match engine
                .tools
                .titan_firewall
                .deny_bypass(ticket_id, cause, unfreeze)
            {
                Ok(ticket) => {
                    let _ = engine.blackboard().post_contract(
                        "studio-main",
                        "blocker",
                        &format!("Human Denied Firewall Bypass ({})", ticket.id),
                        &format!(
                            "Denied bypass for `{}` ({} -> {}) | Guidance: {cause}",
                            ticket.agent_id, ticket.action, ticket.target_preview
                        ),
                        Vec::new(),
                    );
                    let resolved_esc = auto_resolve_firewall_escalation(
                        engine,
                        &ticket.agent_id,
                        &format!(
                            "Human DENIED action [{}]: {cause}. Do NOT retry that action; follow human guidance instead.",
                            ticket.id
                        ),
                    );
                    let snap = engine.tools.titan_firewall.snapshot();
                    ok_resp(
                        stdout_lock,
                        req_id,
                        json!({
                            "ticket": ticket,
                            "resolvedEscalationId": resolved_esc,
                            "firewall": snap
                        }),
                    );
                }
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "rewind.status" => {
            let status = lock_unpoison(&engine.tools.journal).rewind_status();
            ok_resp(stdout_lock, req_id, status);
            true
        }
        "rewind.checkpoint" => {
            let label = params
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("manual");
            let id = lock_unpoison(&engine.tools.journal).create_checkpoint(label);
            ok_resp(stdout_lock, req_id, json!({ "checkpointId": id, "label": label }));
            true
        }
        "rewind.restoreCheckpoint" => {
            let id = params
                .get("checkpointId")
                .or_else(|| params.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let force = params.get("force").and_then(Value::as_bool).unwrap_or(false);
            let res = lock_unpoison(&engine.tools.journal).restore_checkpoint_checked(id, force);
            if res.rolled_back_count > 0 {
                engine.tools.titan_firewall.bump_workspace_epoch();
            }
            ok_resp(
                stdout_lock,
                req_id,
                serde_json::to_value(res).unwrap_or(json!({})),
            );
            true
        }
        "rewind.prune" => {
            let max_age_ms = params
                .get("maxAgeMs")
                .and_then(Value::as_u64)
                .unwrap_or(24 * 60 * 60 * 1000);
            let max_checkpoints = params
                .get("maxCheckpoints")
                .and_then(Value::as_u64)
                .unwrap_or(32) as usize;
            let keep_min_cas = params
                .get("keepMinSnapshots")
                .and_then(Value::as_u64)
                .unwrap_or(6) as usize;
            let journal_report = lock_unpoison(&engine.tools.journal)
                .prune_stale_checkpoints(max_age_ms, max_checkpoints);
            let cas_report = match lock_unpoison(&engine.cas)
                .prune_stale_snapshots(max_age_ms, keep_min_cas)
            {
                Ok(stats) => json!({
                    "evictedManifests": stats.evicted_manifests,
                    "orphanBlobsRemoved": stats.orphan_blobs_removed,
                    "committedCasBytes": stats.committed_cas_bytes,
                }),
                Err(e) => json!({ "error": e }),
            };
            ok_resp(
                stdout_lock,
                req_id,
                json!({
                    "journal": journal_report,
                    "cas": cas_report,
                }),
            );
            true
        }
        "rewind.undo" => {
            let force = params.get("force").and_then(Value::as_bool).unwrap_or(false);
            let res = lock_unpoison(&engine.tools.journal).rollback_last_checked(force);
            if res.rolled_back_count > 0 {
                engine.tools.titan_firewall.bump_workspace_epoch();
            }
            ok_resp(
                stdout_lock,
                req_id,
                serde_json::to_value(res).unwrap_or(json!({})),
            );
            true
        }
        "rewind.redo" => {
            let res = lock_unpoison(&engine.tools.journal).redo_last();
            if res.rolled_back_count > 0 {
                engine.tools.titan_firewall.bump_workspace_epoch();
            }
            ok_resp(
                stdout_lock,
                req_id,
                serde_json::to_value(res).unwrap_or(json!({})),
            );
            true
        }
        _ => false,
    }
}

fn auto_resolve_firewall_escalation(
    engine: &Arc<AgentEngine>,
    agent_id: &str,
    resolution_note: &str,
) -> Option<String> {
    let snap = engine.autopilot().snapshot();
    let esc = snap.escalations.iter().rev().find(|e| {
        e.status == EscalationStatus::Open
            && e.gate_kind == EscalationGateKind::ApprovalGate
            && e.raised_by_bot_id == agent_id
    })?;
    if engine
        .autopilot()
        .resolve_escalation(&esc.id, resolution_note)
        .is_ok()
    {
        Some(esc.id.clone())
    } else {
        None
    }
}

/// Non-blocking idle background checkpoint & stale-CAS pruner called periodically by `bot_worker_loop` (`G87`).
/// Uses `try_lock()` so it NEVER contends with active tool executions or disk restores.
pub(crate) fn maybe_prune_idle_checkpoints(engine: &AgentEngine) {
    const IDLE_TTL_MS: u64 = 24 * 60 * 60 * 1000;
    if let Ok(mut j) = engine.tools.journal.try_lock() {
        let _ = j.prune_stale_checkpoints(IDLE_TTL_MS, 32);
    }
    if let Ok(mut cas) = engine.cas.try_lock() {
        let _ = cas.prune_stale_snapshots(IDLE_TTL_MS, 6);
    }
    let _ = engine.context_pool().sweep_all_pools(
        IDLE_TTL_MS,
        crate::domain::types::context_pool_types::DEFAULT_MAX_BATCHES_PER_BOT_POOL,
        crate::domain::types::context_pool_types::DEFAULT_MAX_BYTES_PER_BOT_POOL,
    );
}
