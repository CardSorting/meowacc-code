// [LAYER: UI]
//! JSON-RPC dispatch for Sovereign Self-Driving Auto-Pilot Mode (`autopilot.*` — `G20`–`G26`).

use crate::core::engine::AgentEngine;
use crate::domain::types::autopilot_types::AutopilotMissionStatus;
use crate::ui::worker_handlers::{emit_jsonl_line, emit_seq_event};
use serde_json::{json, Value};
use std::io;
use std::sync::atomic::AtomicI64;
use std::sync::{Arc, Mutex};

fn ok_resp(out: &Arc<Mutex<io::Stdout>>, id: &str, result: Value) {
    emit_jsonl_line(out, &json!({ "v": 1, "kind": "response", "id": id, "result": result }));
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

fn emit_autopilot_changed(
    out: &Arc<Mutex<io::Stdout>>,
    seq: &Arc<AtomicI64>,
    ws_id: &str,
    sess_id: &str,
    engine: &Arc<AgentEngine>,
) {
    let snap = engine.autopilot().snapshot();
    emit_seq_event(
        out,
        seq,
        json!({
            "v": 1,
            "kind": "event",
            "workspace": ws_id,
            "session": sess_id,
            "runtime": "heav3ns-micro",
            "type": "autopilot.changed",
            "payload": snap
        }),
    );
}

/// Shared references passed into `autopilot.*` JSON-RPC dispatch.
pub(crate) struct AutopilotRpcCtx<'a> {
    pub req_id: &'a str,
    pub ws_id: &'a str,
    pub sess_id: &'a str,
    pub engine: &'a Arc<AgentEngine>,
    pub stdout_lock: &'a Arc<Mutex<io::Stdout>>,
    pub event_seq: &'a Arc<AtomicI64>,
    pub worker_wake: &'a Arc<tokio::sync::Notify>,
}

/// Dispatches `autopilot.*` JSON-RPC methods. Returns `true` if handled.
pub(crate) fn dispatch_autopilot_rpc(
    method: &str,
    params: &Value,
    ctx: &AutopilotRpcCtx<'_>,
) -> bool {
    let ap = ctx.engine.autopilot();
    match method {
        "autopilot.status" => {
            let snap = ap.snapshot();
            let bots = ctx.engine.bot_roster().list_bots();
            ok_resp(
                ctx.stdout_lock,
                ctx.req_id,
                json!({
                    "autopilot": snap,
                    "orgChart": bots
                }),
            );
            true
        }
        "autopilot.start" => {
            let objective = params
                .get("objective")
                .or_else(|| params.get("prompt"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let workspace_path = params
                .get("workspacePath")
                .and_then(Value::as_str)
                .map(str::to_string);
            let max_hired = params
                .get("maxHiredBots")
                .and_then(Value::as_u64)
                .map(|v| v as usize);
            let require_gov = params
                .get("requireExecutiveGovernance")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let weight_override = params
                .get("directiveWeight")
                .and_then(Value::as_str)
                .map(crate::domain::types::executive_types::DirectiveWeight::from_slug);
            let start_res = if require_gov || weight_override.is_some() {
                ap.start_mission_governed(objective, workspace_path, max_hired, weight_override)
            } else {
                ap.start_mission(objective, workspace_path, max_hired)
            };
            match start_res {
                Ok((mission, job)) => {
                    ctx.worker_wake.notify_one();
                    emit_autopilot_changed(
                        ctx.stdout_lock,
                        ctx.event_seq,
                        ctx.ws_id,
                        ctx.sess_id,
                        ctx.engine,
                    );
                    ok_resp(ctx.stdout_lock, ctx.req_id, json!({ "mission": mission, "job": job }))
                }
                Err(msg) => err_resp(ctx.stdout_lock, ctx.req_id, &msg),
            }
            true
        }
        "autopilot.resolveEscalation" => {
            let esc_id = params
                .get("escalationId")
                .or_else(|| params.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let note = params
                .get("resolutionNote")
                .or_else(|| params.get("note"))
                .and_then(Value::as_str)
                .unwrap_or("Approved by user");
            match ap.resolve_escalation(esc_id, note) {
                Ok((esc, resumed_job)) => {
                    ctx.worker_wake.notify_one();
                    emit_autopilot_changed(
                        ctx.stdout_lock,
                        ctx.event_seq,
                        ctx.ws_id,
                        ctx.sess_id,
                        ctx.engine,
                    );
                    ok_resp(
                        ctx.stdout_lock,
                        ctx.req_id,
                        json!({ "escalation": esc, "resumedJob": resumed_job }),
                    )
                }
                Err(msg) => err_resp(ctx.stdout_lock, ctx.req_id, &msg),
            }
            true
        }
        "autopilot.pause" | "autopilot.resume" | "autopilot.abort" => {
            let mid = params
                .get("missionId")
                .or_else(|| params.get("id"))
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| ap.snapshot().active_mission_id)
                .unwrap_or_default();
            let target = match method {
                "autopilot.pause" => AutopilotMissionStatus::Paused,
                "autopilot.resume" => AutopilotMissionStatus::Running,
                _ => AutopilotMissionStatus::Aborted,
            };
            match ap.set_mission_status(&mid, target) {
                Ok(mission) => {
                    if target == AutopilotMissionStatus::Running {
                        ctx.worker_wake.notify_one();
                    } else if target == AutopilotMissionStatus::Aborted {
                        crate::ui::rpc_projects::notify_project_mission_aborted(
                            ctx.engine,
                            &mid,
                            None,
                            |event_type, payload| {
                                emit_seq_event(
                                    ctx.stdout_lock,
                                    ctx.event_seq,
                                    json!({
                                        "v": 1,
                                        "kind": "event",
                                        "workspace": ctx.ws_id,
                                        "session": ctx.sess_id,
                                        "runtime": "heav3ns-micro",
                                        "type": event_type,
                                        "payload": payload
                                    }),
                                );
                            },
                        );
                    }
                    emit_autopilot_changed(
                        ctx.stdout_lock,
                        ctx.event_seq,
                        ctx.ws_id,
                        ctx.sess_id,
                        ctx.engine,
                    );
                    ok_resp(ctx.stdout_lock, ctx.req_id, json!({ "mission": mission }))
                }
                Err(msg) => err_resp(ctx.stdout_lock, ctx.req_id, &msg),
            }
            true
        }
        "autopilot.docsBrief" => {
            let role = params
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or("Software Engineer");
            let skills: Vec<String> = params
                .get("skills")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default();
            let files: Vec<String> = params
                .get("files")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default();
            let brief = ap.docs_brief(role, &skills, &files);
            ok_resp(
                ctx.stdout_lock,
                ctx.req_id,
                json!({
                    "digest": brief.digest,
                    "requiredDocsCount": brief.required_docs_count,
                    "allowedZones": brief.allowed_zones,
                    "wikiChapters": brief.wiki_chapters,
                    "adrs": brief.adrs,
                    "playbooks": brief.playbooks,
                    "kbSymptoms": brief.kb_symptoms,
                    "constitutionalLaws": brief.constitutional_laws,
                    "postmortems": brief.postmortems,
                    "matchedDocs": brief.matched_docs,
                    "activeRoadmapItems": brief.active_roadmap_items,
                    "verificationCommands": brief.verification_commands,
                    "renderedMarkdown": brief.rendered_markdown
                }),
            );
            true
        }
        "autopilot.governance" => {
            let mission_id = params.get("missionId").and_then(Value::as_str);
            let mut args = serde_json::Map::new();
            args.insert("action".to_string(), json!("executive_status"));
            if let Some(mid) = mission_id {
                args.insert("missionId".to_string(), json!(mid));
            }
            let status = ap
                .dispatch_executive_coordinate_action("studio-main", "executive_status", &args)
                .and_then(Result::ok)
                .map(|(v, _)| v)
                .unwrap_or_else(|| json!({ "ok": false, "error": "Executive governance unavailable" }));
            let audit = ap
                .executive_governance()
                .map(|ex| ex.verify_ledger_integrity())
                .unwrap_or_else(|| json!({ "healthy": false }));
            ok_resp(
                ctx.stdout_lock,
                ctx.req_id,
                json!({
                    "governance": status,
                    "audit": audit
                }),
            );
            true
        }
        "autopilot.ledger" => {
            let mission_id = params.get("missionId").and_then(Value::as_str);
            let snap = ap.ledger_snapshot(mission_id);
            ok_resp(
                ctx.stdout_lock,
                ctx.req_id,
                serde_json::to_value(snap).unwrap_or(json!({})),
            );
            true
        }
        "autopilot.phases" => {
            let mission_id = params.get("missionId").and_then(Value::as_str);
            let plan = ap.phase_plan_snapshot(mission_id);
            let roadmap = plan
                .as_ref()
                .map(|p| p.render_roadmap_markdown())
                .unwrap_or_default();
            ok_resp(
                ctx.stdout_lock,
                ctx.req_id,
                json!({
                    "phasePlan": plan,
                    "roadmapMarkdown": roadmap
                }),
            );
            true
        }
        "autopilot.verifyPhaseGate" => {
            let mission_id = params.get("missionId").and_then(Value::as_str);
            let passed = params.get("passed").and_then(Value::as_bool).unwrap_or(true);
            let evidence = params
                .get("evidence")
                .or_else(|| params.get("summary"))
                .and_then(Value::as_str)
                .unwrap_or("Verified via Studio UI");
            match ap.verify_phase_gate("studio-main", mission_id, passed, evidence) {
                Ok((plan, outcome)) => {
                    emit_autopilot_changed(
                        ctx.stdout_lock,
                        ctx.event_seq,
                        ctx.ws_id,
                        ctx.sess_id,
                        ctx.engine,
                    );
                    ok_resp(
                        ctx.stdout_lock,
                        ctx.req_id,
                        json!({
                            "phasePlan": plan,
                            "outcome": outcome,
                            "roadmapMarkdown": plan.render_roadmap_markdown()
                        }),
                    )
                }
                Err(msg) => err_resp(ctx.stdout_lock, ctx.req_id, &msg),
            }
            true
        }
        "autopilot.arbiter" => {
            let mission_id = params.get("missionId").and_then(Value::as_str);
            let epoch = ctx.engine.tools.titan_firewall.workspace_epoch();
            match ap.arbiter_snapshot(mission_id) {
                Some((mid, state)) => {
                    let readiness = state.attestation_ledger.readiness_summary(epoch);
                    ok_resp(
                        ctx.stdout_lock,
                        ctx.req_id,
                        json!({
                            "missionId": mid,
                            "arbiterBotId": crate::domain::types::autopilot_types::DEFAULT_ARBITER_BOT_ID,
                            "workspaceEpoch": epoch,
                            "arbiter": state,
                            "attestationReadiness": readiness,
                            "pinnedArbiterTools": crate::core::arbiter_tooling::ARBITER_PINNED_TOOLS,
                            "roadmapSection": state.render_roadmap_section()
                        }),
                    )
                }
                None => ok_resp(
                    ctx.stdout_lock,
                    ctx.req_id,
                    json!({
                        "missionId": Value::Null,
                        "arbiterBotId": crate::domain::types::autopilot_types::DEFAULT_ARBITER_BOT_ID,
                        "workspaceEpoch": epoch,
                        "arbiter": Value::Null,
                        "pinnedArbiterTools": crate::core::arbiter_tooling::ARBITER_PINNED_TOOLS,
                        "roadmapSection": ""
                    }),
                ),
            }
            true
        }
        "context.pools" => {
            let pools = ctx.engine.context_pool().list_all_pools();
            let integrity = ctx.engine.context_pool().verify_all_shards_integrity();
            ok_resp(
                ctx.stdout_lock,
                ctx.req_id,
                json!({
                    "poolCount": pools.len(),
                    "pools": pools,
                    "integrity": integrity
                }),
            );
            true
        }
        "context.sweepPools" => {
            let max_age = params
                .get("maxAgeMs")
                .and_then(Value::as_u64)
                .unwrap_or(crate::domain::types::context_pool_types::DEFAULT_CONTEXT_BATCH_TTL_MS);
            let max_batches = params
                .get("maxBatches")
                .and_then(Value::as_u64)
                .unwrap_or(crate::domain::types::context_pool_types::DEFAULT_MAX_BATCHES_PER_BOT_POOL as u64)
                as usize;
            let max_bytes = params
                .get("maxBytes")
                .and_then(Value::as_u64)
                .unwrap_or(crate::domain::types::context_pool_types::DEFAULT_MAX_BYTES_PER_BOT_POOL as u64)
                as usize;
            let res = if let Some(bot_id) = params.get("botId").and_then(Value::as_str) {
                ctx.engine.context_pool().sweep_pool(bot_id, max_age, max_batches, max_bytes)
            } else {
                ctx.engine.context_pool().sweep_all_pools(max_age, max_batches, max_bytes)
            };
            match res {
                Ok(report) => ok_resp(ctx.stdout_lock, ctx.req_id, report),
                Err(msg) => err_resp(ctx.stdout_lock, ctx.req_id, &msg),
            }
            true
        }
        _ => false,
    }
}
