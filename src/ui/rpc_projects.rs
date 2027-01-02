// [LAYER: UI]
//! JSON-RPC dispatch for seamless in-chat Studio Projects and the deliberation-first MAJO
//! "Team Builder" agency workflow (`projects.*`).

use crate::core::bot_runtime_pool::BotRuntimePool;
use crate::core::engine::AgentEngine;
use crate::core::studio_project_service::{
    abort_project_for_mission, apply_team_builder_reply, archive_project_with_cleanup,
    complete_project_for_mission, launch_project_team, reconcile_projects_with_autopilot,
    record_project_escalation_for_mission, rename_project, set_project_workspace,
    sweep_touchless_storage,
};
use crate::domain::types::messages::{Role, SessionMessage};
use crate::domain::types::runtime::{CancellationToken, EngineTickInput, ExecutionPosture};
use crate::domain::types::studio_project_types::StudioProjectPhase;
use crate::plumbing::project_classifier::{derive_project_title, is_user_launch_approval, should_auto_promote_to_project};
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

fn emit_project_event(
    out: &Arc<Mutex<io::Stdout>>,
    seq: &Arc<AtomicI64>,
    ws_id: &str,
    sess_id: &str,
    event_type: &str,
    payload: Value,
) {
    emit_seq_event(
        out,
        seq,
        json!({
            "v": 1,
            "kind": "event",
            "workspace": ws_id,
            "session": sess_id,
            "runtime": "heav3ns-micro",
            "type": event_type,
            "payload": payload
        }),
    );
}

/// Shared references passed into `projects.*` JSON-RPC dispatch.
pub(crate) struct ProjectsRpcCtx<'a> {
    pub req_id: &'a str,
    pub ws_id: &'a str,
    pub sess_id: &'a str,
    pub engine: &'a Arc<AgentEngine>,
    pub bot_pool: &'a Arc<BotRuntimePool>,
    pub stdout_lock: &'a Arc<Mutex<io::Stdout>>,
    pub event_seq: &'a Arc<AtomicI64>,
    pub worker_wake: &'a Arc<tokio::sync::Notify>,
}

/// Dispatches `projects.*` JSON-RPC methods. Returns `true` if handled.
pub(crate) fn dispatch_projects_rpc(
    method: &str,
    params: &Value,
    ctx: &ProjectsRpcCtx<'_>,
) -> bool {
    let store = ctx.engine.studio_projects();
    let roster = ctx.engine.bot_roster();

    match method {
        "projects.list" => {
            let projects = reconcile_projects_with_autopilot(ctx.engine);
            let mut file_counts = serde_json::Map::new();
            let mut recent_files_map = serde_json::Map::new();
            for p in &projects {
                let (c, files) = store.visible_deliverables_summary(&p.workspace_path, 12);
                file_counts.insert(p.id.clone(), json!(c));
                recent_files_map.insert(p.id.clone(), json!(files));
            }
            let (deliverables_root, location_label) = store.deliverables_root_info();
            ok_resp(
                ctx.stdout_lock,
                ctx.req_id,
                json!({
                    "projects": projects,
                    "fileCounts": file_counts,
                    "recentFiles": recent_files_map,
                    "deliverablesRoot": deliverables_root,
                    "locationLabel": location_label
                }),
            );
            true
        }
        "projects.create" => {
            let raw_title = params
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("New Project");
            let auto_promoted = params
                .get("autoPromoted")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let attached_ws = params
                .get("workspacePath")
                .and_then(Value::as_str)
                .map(str::to_string);
            match store.create_project(raw_title, auto_promoted, attached_ws) {
                Ok(project) => {
                    emit_project_event(
                        ctx.stdout_lock,
                        ctx.event_seq,
                        ctx.ws_id,
                        ctx.sess_id,
                        "project.updated",
                        json!({ "project": project }),
                    );
                    ok_resp(ctx.stdout_lock, ctx.req_id, json!({ "project": project }));
                }
                Err(msg) => err_resp(ctx.stdout_lock, ctx.req_id, &msg),
            }
            true
        }
        "projects.thread" => {
            let project_id = params
                .get("projectId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let Some(project) = store.ensure_project_workspace_healthy(project_id) else {
                err_resp(
                    ctx.stdout_lock,
                    ctx.req_id,
                    &format!("PROJECT_NOT_FOUND: '{project_id}'"),
                );
                return true;
            };
            let messages = roster.load_thread(&project.thread_key);
            let (file_count, recent_files) =
                store.visible_deliverables_summary(&project.workspace_path, 12);
            ok_resp(
                ctx.stdout_lock,
                ctx.req_id,
                json!({
                    "project": project,
                    "threadKey": project.thread_key,
                    "fileCount": file_count,
                    "recentFiles": recent_files,
                    "messages": messages
                }),
            );
            true
        }
        "projects.rename" => {
            let project_id = params
                .get("projectId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let title = params
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let prev_ws = store.get_project(project_id).map(|p| p.workspace_path);
            match rename_project(ctx.engine, project_id, title) {
                Ok(project) => {
                    if prev_ws.as_deref() != Some(project.workspace_path.as_str()) {
                        ctx.bot_pool.invalidate(&project.thread_key);
                    }
                    let (file_count, recent_files) =
                        store.visible_deliverables_summary(&project.workspace_path, 12);
                    emit_project_event(
                        ctx.stdout_lock,
                        ctx.event_seq,
                        ctx.ws_id,
                        ctx.sess_id,
                        "project.updated",
                        json!({
                            "project": project,
                            "fileCount": file_count,
                            "recentFiles": recent_files
                        }),
                    );
                    ok_resp(
                        ctx.stdout_lock,
                        ctx.req_id,
                        json!({
                            "project": project,
                            "fileCount": file_count,
                            "recentFiles": recent_files
                        }),
                    );
                }
                Err(msg) => err_resp(ctx.stdout_lock, ctx.req_id, &msg),
            }
            true
        }
        "projects.sweep" => {
            let report = sweep_touchless_storage(ctx.engine, Some(ctx.bot_pool));
            ok_resp(ctx.stdout_lock, ctx.req_id, report);
            true
        }
        "projects.bridge" => {
            let project_id = params.get("projectId").and_then(Value::as_str).unwrap_or("").trim();
            if store.get_project(project_id).is_none() {
                err_resp(ctx.stdout_lock, ctx.req_id, &format!("PROJECT_NOT_FOUND: '{project_id}'"));
                return true;
            }
            let snap = ctx.engine.project_bridge().snapshot_for_project(project_id);
            let chain_valid = ctx.engine.project_bridge().verify_settlement_chain(project_id);
            ok_resp(ctx.stdout_lock, ctx.req_id, json!({ "bridge": snap, "chainValid": chain_valid }));
            true
        }
        "projects.reconcile" => {
            let project_id = params.get("projectId").and_then(Value::as_str).unwrap_or("").trim();
            match crate::core::studio_project_service::reconcile_project_knowledge(ctx.engine, project_id) {
                Ok(report) => {
                    let bridge = ctx.engine.project_bridge().snapshot_for_project(project_id);
                    ok_resp(ctx.stdout_lock, ctx.req_id, json!({ "report": report, "bridge": bridge }));
                }
                Err(msg) => err_resp(ctx.stdout_lock, ctx.req_id, &msg),
            }
            true
        }
        "projects.setWorkspace" => {
            let project_id = params
                .get("projectId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let workspace_path = params
                .get("workspacePath")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            match set_project_workspace(ctx.engine, project_id, workspace_path) {
                Ok(project) => {
                    ctx.bot_pool.invalidate(&project.thread_key);
                    emit_project_event(
                        ctx.stdout_lock,
                        ctx.event_seq,
                        ctx.ws_id,
                        ctx.sess_id,
                        "project.updated",
                        json!({ "project": project }),
                    );
                    ok_resp(ctx.stdout_lock, ctx.req_id, json!({ "project": project }));
                }
                Err(msg) => err_resp(ctx.stdout_lock, ctx.req_id, &msg),
            }
            true
        }
        "projects.archive" => {
            let project_id = params
                .get("projectId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            match archive_project_with_cleanup(ctx.engine, project_id) {
                Ok((archived, aborted_mid)) => {
                    ctx.bot_pool.invalidate(&format!("project-{project_id}-lead"));
                    emit_project_event(
                        ctx.stdout_lock,
                        ctx.event_seq,
                        ctx.ws_id,
                        ctx.sess_id,
                        "project.archived",
                        json!({
                            "projectId": project_id,
                            "archived": archived,
                            "abortedMissionId": aborted_mid
                        }),
                    );
                    if aborted_mid.is_some() {
                        emit_project_event(
                            ctx.stdout_lock,
                            ctx.event_seq,
                            ctx.ws_id,
                            ctx.sess_id,
                            "autopilot.changed",
                            serde_json::to_value(ctx.engine.autopilot().snapshot())
                                .unwrap_or_else(|_| json!({})),
                        );
                    }
                    ok_resp(
                        ctx.stdout_lock,
                        ctx.req_id,
                        json!({
                            "projectId": project_id,
                            "archived": archived,
                            "abortedMissionId": aborted_mid
                        }),
                    );
                }
                Err(msg) => err_resp(ctx.stdout_lock, ctx.req_id, &msg),
            }
            true
        }
        "projects.abort" => {
            let project_id = params
                .get("projectId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let Some(project) = store.get_project(project_id) else {
                err_resp(
                    ctx.stdout_lock,
                    ctx.req_id,
                    &format!("PROJECT_NOT_FOUND: '{project_id}'"),
                );
                return true;
            };
            let Some(mid) = project.mission_id.clone() else {
                err_resp(
                    ctx.stdout_lock,
                    ctx.req_id,
                    "PROJECT_NOT_EXECUTING: This project does not have a running team.",
                );
                return true;
            };
            let _ = ctx.engine.autopilot().set_mission_status(
                &mid,
                crate::domain::types::autopilot_types::AutopilotMissionStatus::Aborted,
            );
            notify_project_mission_aborted(ctx.engine, &mid, None, |t, p| {
                emit_project_event(ctx.stdout_lock, ctx.event_seq, ctx.ws_id, ctx.sess_id, t, p)
            });
            emit_project_event(
                ctx.stdout_lock,
                ctx.event_seq,
                ctx.ws_id,
                ctx.sess_id,
                "autopilot.changed",
                serde_json::to_value(ctx.engine.autopilot().snapshot())
                    .unwrap_or_else(|_| json!({})),
            );
            let latest = store.get_project(project_id).unwrap_or(project);
            ok_resp(ctx.stdout_lock, ctx.req_id, json!({ "project": latest }))
            ;
            true
        }
        "projects.launch" => {
            let project_id = params
                .get("projectId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let override_ws = params
                .get("workspacePath")
                .and_then(Value::as_str)
                .map(str::to_string);
            match launch_project_team(ctx.engine, project_id, override_ws) {
                Ok((project, mission, job, summary)) => {
                    ctx.worker_wake.notify_one();
                    emit_project_event(
                        ctx.stdout_lock,
                        ctx.event_seq,
                        ctx.ws_id,
                        ctx.sess_id,
                        "project.updated",
                        json!({ "project": project }),
                    );
                    emit_project_event(
                        ctx.stdout_lock,
                        ctx.event_seq,
                        ctx.ws_id,
                        ctx.sess_id,
                        "project.threadUpdated",
                        json!({
                            "projectId": project.id,
                            "reply": summary,
                            "badge": "Team Launched",
                            "phase": project.phase.as_str()
                        }),
                    );
                    emit_project_event(
                        ctx.stdout_lock,
                        ctx.event_seq,
                        ctx.ws_id,
                        ctx.sess_id,
                        "autopilot.changed",
                        serde_json::to_value(ctx.engine.autopilot().snapshot())
                            .unwrap_or_else(|_| json!({})),
                    );
                    ok_resp(
                        ctx.stdout_lock,
                        ctx.req_id,
                        json!({ "project": project, "mission": mission, "job": job }),
                    );
                }
                Err(msg) => err_resp(ctx.stdout_lock, ctx.req_id, &msg),
            }
            true
        }
        "projects.chat" => {
            let prompt = params
                .get("prompt")
                .or_else(|| params.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if prompt.is_empty() {
                err_resp(ctx.stdout_lock, ctx.req_id, "projects.chat requires non-empty 'prompt'");
                return true;
            }
            let explicit_project = params
                .get("explicitProject")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let auto_promote = params
                .get("autoPromote")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let requested_id = params
                .get("projectId")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());

            let (project, was_created) = if let Some(pid) = requested_id {
                match store.get_project(pid) {
                    Some(existing) => {
                        if existing.phase == StudioProjectPhase::Archived {
                            err_resp(
                                ctx.stdout_lock,
                                ctx.req_id,
                                "PROJECT_ARCHIVED: Cannot send messages to an archived project.",
                            );
                            return true;
                        }
                        (existing, false)
                    }
                    None => {
                        err_resp(ctx.stdout_lock, ctx.req_id, &format!("PROJECT_NOT_FOUND: '{pid}'"));
                        return true;
                    }
                }
            } else {
                if !explicit_project && (!auto_promote || !should_auto_promote_to_project(&prompt)) {
                    ok_resp(ctx.stdout_lock, ctx.req_id, json!({ "promoted": false }));
                    return true;
                }
                let title = derive_project_title(&prompt);
                let attached_ws = params
                    .get("workspacePath")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                match store.create_project(&title, !explicit_project, attached_ws) {
                    Ok(created) => (created, true),
                    Err(msg) => {
                        err_resp(ctx.stdout_lock, ctx.req_id, &msg);
                        return true;
                    }
                }
            };

            if was_created {
                emit_project_event(
                    ctx.stdout_lock,
                    ctx.event_seq,
                    ctx.ws_id,
                    ctx.sess_id,
                    "project.updated",
                    json!({ "project": project, "created": true }),
                );
            }

            // Natural-language approval gate: if Team Builder already proposed a brief + team
            // and the user replies with a clear go-ahead ("looks good, go", "launch", etc.),
            // seamlessly launch the team right inside the same conversation!
            if project.phase == StudioProjectPhase::Proposed && is_user_launch_approval(&prompt) {
                if !heav3ns_shield::detect_trojan_unicode_positions(&project.brief).is_empty() {
                    err_resp(
                        ctx.stdout_lock,
                        ctx.req_id,
                        "PROJECT_BRIEF_TROJAN_UNICODE_REJECTED: Proposed project brief contains hidden Trojan/bidi Unicode characters; inspect and sanitize before launch.",
                    );
                    return true;
                }
                let _ = roster.append_thread_message(
                    &project.thread_key,
                    SessionMessage::new(Role::User, prompt.clone()),
                );
                match launch_project_team(ctx.engine, &project.id, None) {
                    Ok((launched, mission, job, summary)) => {
                        ctx.worker_wake.notify_one();
                        emit_project_event(
                            ctx.stdout_lock,
                            ctx.event_seq,
                            ctx.ws_id,
                            ctx.sess_id,
                            "project.updated",
                            json!({ "project": launched }),
                        );
                        emit_project_event(
                            ctx.stdout_lock,
                            ctx.event_seq,
                            ctx.ws_id,
                            ctx.sess_id,
                            "project.threadUpdated",
                            json!({
                                "projectId": launched.id,
                                "reply": summary,
                                "badge": "Team Launched",
                                "phase": launched.phase.as_str()
                            }),
                        );
                        emit_project_event(
                            ctx.stdout_lock,
                            ctx.event_seq,
                            ctx.ws_id,
                            ctx.sess_id,
                            "autopilot.changed",
                            serde_json::to_value(ctx.engine.autopilot().snapshot())
                                .unwrap_or_else(|_| json!({})),
                        );
                        ok_resp(
                            ctx.stdout_lock,
                            ctx.req_id,
                            json!({
                                "accepted": true,
                                "promoted": true,
                                "launched": true,
                                "project": launched,
                                "mission": mission,
                                "job": job
                            }),
                        );
                    }
                    Err(msg) => err_resp(ctx.stdout_lock, ctx.req_id, &msg),
                }
                return true;
            }

            // Admit turn under bounded per-session capacity and serialize inside `turn_lock`;
            // fork `isolated_engine` BEFORE persisting the new user message so prior turns load cleanly!
            let (turn_lock, turn_permit) = match ctx.bot_pool.try_admit_interactive_turn(&project.thread_key) {
                Ok(admitted) => admitted,
                Err(msg) => {
                    err_resp(ctx.stdout_lock, ctx.req_id, &msg);
                    return true;
                }
            };
            let pool_bg = Arc::clone(ctx.bot_pool);
            let out_bg = Arc::clone(ctx.stdout_lock);
            let seq_bg = Arc::clone(ctx.event_seq);
            let engine_bg = Arc::clone(ctx.engine);
            let ws_bg = ctx.ws_id.to_string();
            let sess_bg = ctx.sess_id.to_string();
            let req_id_bg = ctx.req_id.to_string();
            let project_bg = project.clone();

            ok_resp(
                ctx.stdout_lock,
                ctx.req_id,
                json!({
                    "accepted": true,
                    "promoted": true,
                    "launched": false,
                    "project": project
                }),
            );

            tokio::spawn(async move {
                let _permit = turn_permit;
                let _turn_guard = turn_lock.lock_owned().await;
                let latest_project = engine_bg
                    .studio_projects()
                    .ensure_project_workspace_healthy(&project_bg.id)
                    .unwrap_or(project_bg);
                let bot_profile = latest_project.team_builder_bot_profile();
                let posture = if latest_project.phase.is_deliberation_locked() {
                    ExecutionPosture::Plan
                } else {
                    bot_profile.default_posture
                };
                // Warm fingerprint-checked engine reuse: automatically re-forks on phase/folder/brief
                // changes and stays warm across consecutive deliberation turns (always BEFORE append).
                let isolated_engine = pool_bg.engine_for_bot(&bot_profile);
                let _ = engine_bg.bot_roster().append_thread_message(
                    &latest_project.thread_key,
                    SessionMessage::new(Role::User, prompt.clone()),
                );
                let token = CancellationToken::new();
                let res = isolated_engine
                    .tick(EngineTickInput {
                        prompt,
                        posture: Some(posture),
                        cancel_token: Some(token),
                        ..Default::default()
                    })
                    .await;
                let latest_id = latest_project.id.clone();
                let prev_workspace = latest_project.workspace_path.clone();
                let (updated_project, cleaned_reply, proposal_updated) = apply_team_builder_reply(
                    &engine_bg,
                    &latest_id,
                    latest_project,
                    &res.response,
                );
                if updated_project.workspace_path != prev_workspace {
                    pool_bg.invalidate(&updated_project.thread_key);
                }
                if !cleaned_reply.trim().is_empty() {
                    let _ = engine_bg.bot_roster().append_thread_message(
                        &updated_project.thread_key,
                        SessionMessage::new(Role::Assistant, cleaned_reply.clone()),
                    );
                }
                let (file_count, recent_files) = engine_bg
                    .studio_projects()
                    .visible_deliverables_summary(&updated_project.workspace_path, 12);
                if proposal_updated {
                    emit_project_event(
                        &out_bg,
                        &seq_bg,
                        &ws_bg,
                        &sess_bg,
                        "project.updated",
                        json!({
                            "project": updated_project,
                            "fileCount": file_count,
                            "recentFiles": recent_files
                        }),
                    );
                }
                if let Some(ref rc) = res.receipt {
                    if !rc.file_changes.is_empty() {
                        let hashes: std::collections::BTreeMap<String, String> = rc.file_changes.iter().map(|f| (f.path.clone(), f.after_hash.clone())).collect();
                        let _ = engine_bg.project_bridge().record_interactive_receipt(&updated_project.id, &updated_project.thread_key, &rc.turn_id, &cleaned_reply, hashes);
                    }
                }
                let receipt_summary = res.receipt.as_ref().map(|rc| json!({
                    "turnId": rc.turn_id, "filesChanged": rc.file_changes.len(), "prefixStatus": rc.prefix_status, "verified": true
                }));
                let badge = if updated_project.phase == StudioProjectPhase::Proposed {
                    "Proposal Ready"
                } else if updated_project.phase == StudioProjectPhase::Deliberating {
                    "Team Builder"
                } else {
                    "Project Lead"
                };
                emit_project_event(
                    &out_bg,
                    &seq_bg,
                    &ws_bg,
                    &sess_bg,
                    "project.threadUpdated",
                    json!({
                        "requestId": req_id_bg,
                        "projectId": updated_project.id,
                        "reply": cleaned_reply,
                        "outcome": format!("{:?}", res.outcome),
                        "badge": badge,
                        "phase": updated_project.phase.as_str(),
                        "durationMs": res.duration_ms,
                        "fileCount": file_count,
                        "recentFiles": recent_files,
                        "receiptSummary": receipt_summary
                    }),
                );
            });
            true
        }
        _ => false,
    }
}

/// Persists and emits project-scoped escalation updates when an autonomous mission owned by a
/// Studio Project raises an escalation, keeping escalations isolated from Direct Chat.
pub(crate) fn notify_project_mission_escalation<F>(
    engine: &Arc<AgentEngine>,
    mission_id: &str,
    escalation_id: &str,
    gate_kind: &str,
    title: &str,
    detail: &str,
    emit: F,
) where
    F: Fn(&str, Value),
{
    if let Some((proj, esc_msg)) =
        record_project_escalation_for_mission(engine, mission_id, gate_kind, title, detail)
    {
        emit(
            "project.threadUpdated",
            json!({
                "projectId": proj.id,
                "escalationId": escalation_id,
                "reply": esc_msg,
                "badge": "Action Needed",
                "phase": proj.phase.as_str()
            }),
        );
    }
}

/// Persists terminal settlement into the owning Studio Project when its linked autonomous
/// mission finishes (`Completed` -> Completed; `Failed`/`Aborted` -> recovered to Proposed/Deliberating),
/// emitting `project.updated` and `project.threadUpdated`.
pub(crate) fn notify_project_mission_completed<F>(
    engine: &Arc<AgentEngine>,
    mission_id: &str,
    status: crate::domain::types::autopilot_types::AutopilotMissionStatus,
    executive_summary: Option<&str>,
    emit: F,
) where
    F: Fn(&str, Value),
{
    if status != crate::domain::types::autopilot_types::AutopilotMissionStatus::Completed {
        notify_project_mission_aborted(
            engine,
            mission_id,
            executive_summary.or(Some(
                "The previous run stopped due to an error. You can adjust the brief or re-launch anytime.",
            )),
            emit,
        );
        return;
    }
    if let Some((proj, summary)) =
        complete_project_for_mission(engine, mission_id, executive_summary)
    {
        let (file_count, recent_files) = engine
            .studio_projects()
            .visible_deliverables_summary(&proj.workspace_path, 12);
        emit(
            "project.updated",
            json!({ "project": proj, "fileCount": file_count, "recentFiles": recent_files }),
        );
        emit(
            "project.threadUpdated",
            json!({
                "projectId": proj.id,
                "reply": summary,
                "badge": "Completed",
                "phase": proj.phase.as_str(),
                "fileCount": file_count,
                "recentFiles": recent_files
            }),
        );
    }
}

/// Synchronizes and emits project updates when a project's running mission is aborted,
/// transitioning `Executing` cleanly back to `Proposed`/`Deliberating` and reaping specialists.
pub(crate) fn notify_project_mission_aborted<F>(
    engine: &Arc<AgentEngine>,
    mission_id: &str,
    reason: Option<&str>,
    emit: F,
) where
    F: Fn(&str, Value),
{
    if let Some((proj, note)) = abort_project_for_mission(engine, mission_id, reason) {
        let (file_count, recent_files) = engine
            .studio_projects()
            .visible_deliverables_summary(&proj.workspace_path, 12);
        emit(
            "project.updated",
            json!({ "project": proj, "fileCount": file_count, "recentFiles": recent_files }),
        );
        emit(
            "project.threadUpdated",
            json!({
                "projectId": proj.id,
                "reply": note,
                "badge": "Stopped",
                "phase": proj.phase.as_str(),
                "fileCount": file_count,
                "recentFiles": recent_files
            }),
        );
    }
}
