// [LAYER: UI]
//! JSON-RPC dispatch for per-bot pseudo-Docker "Padded Room" container isolation (`sandbox.*`).
//! All mutating and status governance methods are `ClassACritical` under Project Equilibrium.

use crate::core::engine::AgentEngine;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::types::sandbox_container_types::{
    ContainerEgressPolicy, ContainerMountMode, ContainerResourceQuota, IsolationTier,
};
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

/// Dispatches `sandbox.*` pseudo-Docker padded-room RPC methods. Returns `true` if handled.
pub(crate) fn dispatch_sandbox_rpc(
    method: &str,
    params: &Value,
    req_id: &str,
    engine: &Arc<AgentEngine>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
) -> bool {
    let rooms = engine.tools.titan_firewall.padded_rooms();
    match method {
        "sandbox.status" => {
            let containers = rooms.snapshot_all();
            ok_resp(
                stdout_lock,
                req_id,
                json!({
                    "activeCount": containers.len(),
                    "quarantinedBots": rooms.quarantined_bots(),
                    "sandboxBackend": crate::domain::interfaces::runtime_port::core_runtime().active_sandbox_backend(),
                    "localOnlyEgressLocked": crate::plumbing::egress_guard::is_local_only_egress_locked(),
                    "strictAirGapLocked": crate::plumbing::egress_guard::is_strict_air_gap_locked(),
                    "containers": containers,
                }),
            );
            true
        }
        "sandbox.setAirGap" => {
            let mode = params
                .get("mode")
                .and_then(Value::as_str)
                .unwrap_or("strict_air_gap")
                .trim()
                .to_ascii_lowercase();
            match mode.as_str() {
                "strict" | "strict_air_gap" | "air_gap" | "airgap" => {
                    crate::plumbing::egress_guard::set_strict_air_gap_lock(true);
                }
                "local" | "local_only" | "loopback" => {
                    crate::plumbing::egress_guard::set_strict_air_gap_lock(false);
                    crate::plumbing::egress_guard::set_local_only_egress_lock(true);
                }
                "off" | "disabled" => {
                    crate::plumbing::egress_guard::set_strict_air_gap_lock(false);
                    crate::plumbing::egress_guard::set_local_only_egress_lock(false);
                }
                _ => {
                    err_resp(
                        stdout_lock,
                        req_id,
                        "sandbox.setAirGap requires 'mode' in [strict_air_gap|local_only|off]",
                    );
                    return true;
                }
            }
            ok_resp(
                stdout_lock,
                req_id,
                json!({
                    "mode": mode,
                    "localOnlyEgressLocked": crate::plumbing::egress_guard::is_local_only_egress_locked(),
                    "strictAirGapLocked": crate::plumbing::egress_guard::is_strict_air_gap_locked(),
                }),
            );
            true
        }
        "sandbox.inspect" => {
            let bot_id = params
                .get("botId")
                .or_else(|| params.get("agentId"))
                .and_then(Value::as_str)
                .unwrap_or("studio-main");
            let snap = rooms.snapshot_one(bot_id);
            let disk_bytes = core_runtime().padded_room_disk_bytes(&engine.workspace_root, bot_id);
            ok_resp(
                stdout_lock,
                req_id,
                json!({
                    "container": snap,
                    "diskUsageBytes": disk_bytes,
                }),
            );
            true
        }
        "sandbox.quarantine" => {
            let bot_id = params
                .get("botId")
                .or_else(|| params.get("agentId"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if bot_id.trim().is_empty() {
                err_resp(stdout_lock, req_id, "sandbox.quarantine requires 'botId'");
                return true;
            }
            let reason = params
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("Manual operator quarantine");
            let safe_alt = params
                .get("safeAlternative")
                .and_then(Value::as_str)
                .unwrap_or("Review bot intent and release via sandbox.releaseQuarantine.");
            let pol = engine
                .tools
                .titan_firewall
                .quarantine_bot(bot_id, reason, Some(safe_alt));
            core_runtime().record_padded_room_quarantine_manifest(
                &engine.workspace_root,
                &pol,
                reason,
                safe_alt,
            );
            let _ = engine.blackboard().post_contract(
                "studio-main",
                "blocker",
                &format!("Operator Quarantined Bot '{bot_id}'"),
                reason,
                Vec::new(),
            );
            ok_resp(
                stdout_lock,
                req_id,
                json!({
                    "botId": bot_id,
                    "policy": pol,
                    "firewall": engine.tools.titan_firewall.snapshot(),
                }),
            );
            true
        }
        "sandbox.releaseQuarantine" => {
            let bot_id = params
                .get("botId")
                .or_else(|| params.get("agentId"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let cause = params
                .get("causeOfAction")
                .or_else(|| params.get("cause"))
                .or_else(|| params.get("reason"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let target_tier = params
                .get("targetTier")
                .and_then(Value::as_str)
                .and_then(IsolationTier::from_slug)
                .unwrap_or(IsolationTier::Monitored);
            let unfreeze = params
                .get("unfreezeBot")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            match engine.tools.titan_firewall.release_bot_quarantine(
                bot_id,
                target_tier,
                cause,
                unfreeze,
            ) {
                Ok(pol) => {
                    let _ = engine.blackboard().post_contract(
                        "studio-main",
                        "architecture",
                        &format!("Human Released Bot Quarantine '{bot_id}'"),
                        &format!("Step-down tier: {} | Cause: {cause}", pol.tier.as_slug()),
                        Vec::new(),
                    );
                    ok_resp(
                        stdout_lock,
                        req_id,
                        json!({
                            "botId": bot_id,
                            "policy": pol,
                            "firewall": engine.tools.titan_firewall.snapshot(),
                        }),
                    );
                }
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        "sandbox.setTier" => {
            let bot_id = params
                .get("botId")
                .or_else(|| params.get("agentId"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let tier_str = params.get("tier").and_then(Value::as_str).unwrap_or("");
            let Some(tier) = IsolationTier::from_slug(tier_str) else {
                err_resp(
                    stdout_lock,
                    req_id,
                    "sandbox.setTier requires 'tier' in [nominal|monitored|restricted|quarantined|frozen]",
                );
                return true;
            };
            if bot_id.trim().is_empty() {
                err_resp(stdout_lock, req_id, "sandbox.setTier requires 'botId'");
                return true;
            }
            let reason = params
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("Updated by operator");
            let pol = rooms.set_tier(bot_id, tier, reason);
            if tier == IsolationTier::Frozen {
                engine.tools.titan_firewall.freeze_bot(bot_id, reason);
            } else {
                engine.tools.titan_firewall.unfreeze_bot(bot_id);
            }
            ok_resp(stdout_lock, req_id, json!({ "botId": bot_id, "policy": pol }));
            true
        }
        "sandbox.updatePolicy" => {
            let bot_id = params
                .get("botId")
                .or_else(|| params.get("agentId"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if bot_id.trim().is_empty() {
                err_resp(stdout_lock, req_id, "sandbox.updatePolicy requires 'botId'");
                return true;
            }
            let mount_mode = params
                .get("mountMode")
                .and_then(|v| serde_json::from_value::<ContainerMountMode>(v.clone()).ok());
            let egress = params
                .get("egress")
                .and_then(|v| serde_json::from_value::<ContainerEgressPolicy>(v.clone()).ok());
            let extra_denied = params.get("extraDeniedReadPaths").and_then(|v| {
                serde_json::from_value::<Vec<String>>(v.clone()).ok()
            });
            let quota = params
                .get("quota")
                .and_then(|v| serde_json::from_value::<ContainerResourceQuota>(v.clone()).ok());
            let pol = rooms.update_policy(bot_id, mount_mode, egress, extra_denied, quota);
            ok_resp(stdout_lock, req_id, json!({ "botId": bot_id, "policy": pol }));
            true
        }
        "sandbox.purgeScratch" => {
            let bot_id = params
                .get("botId")
                .or_else(|| params.get("agentId"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if bot_id.trim().is_empty() {
                err_resp(stdout_lock, req_id, "sandbox.purgeScratch requires 'botId'");
                return true;
            }
            match core_runtime().purge_padded_room_scratch(&engine.workspace_root, bot_id) {
                Ok(reclaimed) => ok_resp(
                    stdout_lock,
                    req_id,
                    json!({ "botId": bot_id, "reclaimedBytes": reclaimed }),
                ),
                Err(msg) => err_resp(stdout_lock, req_id, &msg),
            }
            true
        }
        _ => false,
    }
}
