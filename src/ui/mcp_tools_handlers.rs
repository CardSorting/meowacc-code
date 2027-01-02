// [LAYER: UI]
//! Focused MCP tool execution handlers extracted from `mcp_tools` for low cyclomatic complexity
//! across delegation, bot lifecycle, interactive bot chat, Kanban/Autopilot control, and read-only tool inspection.

use crate::core::orchestration_cohesion::{build_orchestration_snapshot, reconcile_orchestration_state};
use crate::domain::interfaces::bots::IBotJobDispatcher;
use crate::domain::types::autopilot_types::AutopilotMissionStatus;
use crate::domain::types::bot_kanban_types::BotKanbanColumn;
use crate::domain::types::bot_types::{BotHierarchyTier, BotJobPayload, BotProfile, BotRoutineSpec, DEFAULT_ROUTINE_CIRCUIT_BREAKER_LIMIT};
use crate::domain::types::messages::{Role, SessionMessage};
use crate::domain::types::runtime::{CancellationToken, EngineTickInput, ExecutionPosture};
use crate::domain::types::tool_schedule::ScheduledToolCall;
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::tenant_stream_seal::segregated_job_thread_key;
use crate::plumbing::text_tokens::canonical_tool_name;
use crate::ui::mcp_progress::{build_liveness_snapshot, McpCallProgress, DEFAULT_MCP_HEARTBEAT_SECS};
use crate::ui::mcp_state::McpContext;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

const INTERACTIVE_LOCK_WAIT_SECS: u64 = 15;

pub(crate) fn str_arg<'a>(args: &'a Value, key: &str) -> &'a str {
    args.get(key).and_then(Value::as_str).unwrap_or("").trim()
}

fn is_hidden_heav3ns_runtime_path(path_str: &str) -> bool {
    let norm = path_str.replace('\\', "/");
    norm.contains("/.heav3ns/") || norm.ends_with("/.heav3ns")
}

pub(crate) fn validate_optional_workspace(ctx: &McpContext, args: &Value) -> Result<Option<String>, String> {
    let (deliverables_root, _) = ctx.engine.studio_projects().deliverables_root_info();
    let raw = str_arg(args, "workspacePath");
    if raw.is_empty() {
        let ws_root_str = ctx.engine.workspace_root().to_string_lossy();
        if is_hidden_heav3ns_runtime_path(&ws_root_str) && !is_hidden_heav3ns_runtime_path(&deliverables_root) {
            return Ok(Some(deliverables_root));
        }
        return Ok(None);
    }
    let path = Path::new(raw);
    if !path.is_dir() {
        return Err(format!("INVALID_WORKSPACE_PATH: directory does not exist: '{raw}'"));
    }
    let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let s = canon.to_string_lossy();
    let blocked = canon == Path::new("/")
        || ["/etc", "/System", "/Library", "/private/etc"].iter().any(|p| s.as_ref() == *p || s.starts_with(&format!("{p}/")))
        || ["/.ssh", "/.aws", "/.gnupg", "/workspace-state"].iter().any(|p| s.contains(p));
    if blocked {
        return Err(format!("WORKSPACE_PATH_FORBIDDEN: refused sensitive or root directory '{s}'"));
    }
    if is_hidden_heav3ns_runtime_path(&s) {
        return Err(format!(
            "WORKSPACE_PATH_HIDDEN_RUNTIME: '{s}' is inside the hidden ~/.heav3ns runtime directory and not easily accessible in Finder. Use a visible folder under '{deliverables_root}' instead."
        ));
    }
    Ok(Some(s.into_owned()))
}

fn mcp_ok(v: Value) -> (Value, bool) {
    (v, false)
}

fn mcp_err(msg: String) -> (Value, bool) {
    (json!({ "error": msg }), true)
}

pub(crate) fn handle_mcp_delegate(ctx: &McpContext, args: &Value) -> (Value, bool) {
    let roster = ctx.engine.bot_roster();
    let dispatcher = ctx.engine.bot_dispatcher();
    let ap = ctx.engine.autopilot();
    let objective = str_arg(args, "objective");
    if objective.is_empty() {
        return mcp_err("heav3ns_delegate requires non-empty 'objective'".to_string());
    }
    let ws_path = match validate_optional_workspace(ctx, args) {
        Ok(p) => p,
        Err(e) => return mcp_err(e),
    };
    match match str_arg(args, "mode") { "" => "autopilot", other => other } {
        "autopilot" => {
            let kb_check = dispatcher.kanban_snapshot(None, 0, 200, false);
            let existing = ap.snapshot().missions.into_iter().find(|m| {
                matches!(m.status, AutopilotMissionStatus::Running | AutopilotMissionStatus::Paused)
                    && m.objective.trim() == objective
                    && (ws_path.is_none() || kb_check.cards.iter().any(|c| c.mission_id.as_deref() == Some(&m.id) && c.workspace_path == ws_path))
            });
            if let Some(m) = existing {
                let live = build_liveness_snapshot(ctx, Some(&m.id), None);
                return mcp_ok(json!({
                    "delegated": true, "coalesced": true, "mode": "autopilot", "delegatedTo": "ceo-parent",
                    "orgChain": ["ceo-parent", "project-manager", "specialists", "arbiter"],
                    "missionId": m.id, "workspacePath": ws_path,
                    "stateFingerprint": live["stateFingerprint"],
                    "activityLogSeq": live["activityLogSeq"],
                    "statusBanner": live["statusBanner"],
                    "liveness": live,
                    "nextStep": "An identical mission is already active; call heav3ns_wait_for_bots(missionId, returnOnChange=true, sinceFingerprint=stateFingerprint, sinceActivitySeq=activityLogSeq, compact=true, heartbeatSeconds=3) for live responsive updates."
                }));
            }
            let req_gov = args.get("requireExecutiveGovernance").and_then(Value::as_bool).unwrap_or(false);
            let res = if req_gov {
                ap.start_mission_governed(objective, ws_path.clone(), None, None)
            } else {
                ap.start_mission(objective, ws_path.clone(), None)
            };
            match res {
                Ok((mission, job)) => {
                    ctx.transport_stats.record_delegation();
                    ctx.worker_wake.notify_waiters();
                    let live = build_liveness_snapshot(ctx, Some(&mission.id), None);
                    mcp_ok(json!({
                        "delegated": true, "coalesced": false, "mode": "autopilot", "delegatedTo": "ceo-parent",
                        "orgChain": ["ceo-parent", "project-manager", "specialists", "arbiter"],
                        "missionId": mission.id, "jobId": job.id, "workspacePath": ws_path,
                        "stateFingerprint": live["stateFingerprint"],
                        "activityLogSeq": live["activityLogSeq"],
                        "statusBanner": live["statusBanner"],
                        "liveness": live,
                        "nextStep": "Call heav3ns_wait_for_bots(missionId, returnOnChange=true, sinceFingerprint=stateFingerprint, sinceActivitySeq=activityLogSeq, compact=true, heartbeatSeconds=3) to receive deterministic live progress updates without multi-minute silence."
                    }))
                }
                Err(e) => mcp_err(e),
            }
        }
        "specialist" => {
            let bot_id = match str_arg(args, "botId") { "" => "code-architect", other => other };
            let requires_gui = args.get("requiresGui").and_then(Value::as_bool).unwrap_or(false);
            let Some(target) = roster.get_bot(bot_id) else { return mcp_err(format!("BOT_NOT_FOUND: '{bot_id}'")); };
            if target.paused { return mcp_err(format!("BOT_PAUSED: bot '{bot_id}' is paused; resume it with heav3ns_bot_pause(paused=false) first")); }
            if requires_gui && !target.allow_gui_control { return mcp_err(format!("GUI_CONTROL_DENIED: bot '{bot_id}' does not have allowGuiControl enabled")); }
            let title = Some(str_arg(args, "title")).filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| objective.chars().take(72).collect());
            let owned_files: Vec<String> = args.get("ownedFiles").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
            let idemp = Some(str_arg(args, "idempotencyKey")).filter(|s| !s.is_empty()).map(str::to_string);
            let strict_scope = !owned_files.is_empty();
            if let Err(admit_err) = dispatcher.governor().admit_delegated_job(
                heav3ns_shield::DelegationInterface::McpDelegate,
                "mcp",
                bot_id,
                objective,
                &owned_files,
                strict_scope,
                1,
                None,
                requires_gui,
                true,
            ) {
                return mcp_err(admit_err);
            }
            let payload = BotJobPayload { bot_id: bot_id.to_string(), title, prompt: objective.to_string(), thread_id: format!("bot:{bot_id}"), requires_gui, workspace_path: ws_path.clone(), owned_files, enforce_strict_scope: strict_scope, ..Default::default() };
            let priority = args.get("priority").and_then(Value::as_i64).unwrap_or(0).clamp(-100, 100) as i32;
            match dispatcher.enqueue_bot_job(payload, priority, 0, 2, idemp) {
                Ok(job) => {
                    ctx.transport_stats.record_delegation();
                    ctx.worker_wake.notify_waiters();
                    let live = build_liveness_snapshot(ctx, None, Some(&job.id));
                    mcp_ok(json!({
                        "delegated": true, "mode": "specialist", "delegatedTo": bot_id,
                        "jobId": job.id, "workspacePath": ws_path,
                        "stateFingerprint": live["stateFingerprint"],
                        "activityLogSeq": live["activityLogSeq"],
                        "statusBanner": live["statusBanner"],
                        "liveness": live,
                        "nextStep": "Call heav3ns_wait_for_bots(jobId, returnOnChange=true, sinceFingerprint=stateFingerprint, sinceActivitySeq=activityLogSeq, compact=true, heartbeatSeconds=3) to receive deterministic live progress updates."
                    }))
                }
                Err(e) => mcp_err(e),
            }
        }
        other => mcp_err(format!("Unsupported delegate mode '{other}'; expected 'autopilot' or 'specialist'")),
    }
}

pub(crate) fn handle_mcp_bot_mgmt(ctx: &McpContext, name: &str, args: &Value) -> (Value, bool) {
    let roster = ctx.engine.bot_roster();
    let dispatcher = ctx.engine.bot_dispatcher();
    match name {
        "heav3ns_bots_list" => {
            let ov = lock_unpoison(&ctx.overlay_state).human_override_active;
            let snap = dispatcher.kanban_snapshot(None, 0, 100, ov);
            mcp_ok(json!({ "bots": roster.list_bots(), "locks": ctx.engine.job_queue().list_locks(), "guiLockHolder": snap.gui_lock_holder, "humanOverrideActive": ov }))
        }
        "heav3ns_bot_create" => {
            let bot_name = str_arg(args, "name");
            if bot_name.is_empty() { return mcp_err("BOT_NAME_REQUIRED: 'name' must be non-empty".to_string()); }
            let id = Some(str_arg(args, "id")).filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| format!("bot-{}", now_ms()));
            let role = Some(str_arg(args, "role")).filter(|s| !s.is_empty()).unwrap_or("Shared-computer autonomous teammate").to_string();
            let system_prompt = Some(str_arg(args, "systemPrompt")).filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| format!("You are {bot_name}, a local teammate bot sharing this Mac."));
            if !heav3ns_shield::detect_trojan_unicode_positions(&system_prompt).is_empty() {
                return mcp_err("BOT_PROMPT_TROJAN_UNICODE_REJECTED: systemPrompt contains hidden Trojan/bidi/zero-width Unicode characters".to_string());
            }
            let prag = crate::domain::interfaces::IPragmatismGuardEngine::evaluate_prompt_injection(
                crate::core::pragmatism_guard_engine::shared_pragmatism_guard().as_ref(),
                "mcp",
                &system_prompt,
            );
            if prag.verdict.is_blocked() {
                return mcp_err(format!("{}: {}", prag.code, prag.reason));
            }
            let profile = BotProfile {
                id, name: bot_name.to_string(), role, system_prompt,
                tier: BotHierarchyTier::Specialist, reports_to: Some("project-manager".to_string()), hired_by: Some("mcp".to_string()),
                mission_id: None, avatar_symbol: "cpu".to_string(), accent_hex: "#F0AD92".to_string(),
                profile_id: "joyzoning-architect".to_string(), default_posture: ExecutionPosture::AutoReview,
                model_override: None, provider_override: None, workspace_path: None, skills: Vec::new(),
                allow_gui_control: args.get("allowGuiControl").and_then(Value::as_bool).unwrap_or(false),
                paused: false, built_in: false, created_at_ms: 0, updated_at_ms: now_ms(), routines: Vec::new(),
            };
            match roster.upsert_bot(profile) { Ok(saved) => { ctx.bot_pool.invalidate(&saved.id); mcp_ok(json!({ "bot": saved })) }, Err(e) => mcp_err(e) }
        }
        "heav3ns_bot_pause" => {
            let bot_id = str_arg(args, "botId");
            let Some(paused) = args.get("paused").and_then(Value::as_bool) else { return mcp_err("INVALID_ARGS: 'paused' boolean is required".to_string()); };
            let Some(mut bot) = roster.get_bot(bot_id) else { return mcp_err(format!("BOT_NOT_FOUND: '{bot_id}'")); };
            bot.paused = paused;
            bot.updated_at_ms = now_ms();
            match roster.upsert_bot(bot) { Ok(saved) => { ctx.bot_pool.invalidate(&saved.id); mcp_ok(json!({ "bot": saved })) }, Err(e) => mcp_err(e) }
        }
        "heav3ns_bot_delete" => {
            let bot_id = str_arg(args, "botId");
            match roster.delete_bot(bot_id) { Ok(deleted) => { ctx.bot_pool.invalidate(bot_id); mcp_ok(json!({ "deleted": deleted, "botId": bot_id })) }, Err(e) => mcp_err(e) }
        }
        "heav3ns_bot_thread" => {
            let bot_id = str_arg(args, "botId");
            let lane = if str_arg(args, "lane") == "jobs" { "jobs" } else { "interactive" };
            let key = if lane == "jobs" { segregated_job_thread_key(bot_id) } else { bot_id.to_string() };
            let all = roster.load_thread(&key);
            let total = all.len();
            let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(50).clamp(1, 200) as usize;
            let slice: Vec<_> = all.into_iter().skip(offset).take(limit).collect();
            let next_offset = (offset + slice.len() < total).then_some(offset + slice.len());
            mcp_ok(json!({ "botId": bot_id, "lane": lane, "total": total, "offset": offset, "nextOffset": next_offset, "messages": slice }))
        }
        "heav3ns_bot_enqueue_job" => {
            let bot_id = str_arg(args, "botId");
            let prompt = str_arg(args, "prompt");
            if prompt.is_empty() { return mcp_err("heav3ns_bot_enqueue_job requires non-empty 'prompt'".to_string()); }
            let requires_gui = args.get("requiresGui").and_then(Value::as_bool).unwrap_or(false);
            let Some(target) = roster.get_bot(bot_id) else { return mcp_err(format!("BOT_NOT_FOUND: '{bot_id}'")); };
            if requires_gui && !target.allow_gui_control { return mcp_err(format!("GUI_CONTROL_DENIED: bot '{bot_id}' does not have allowGuiControl enabled")); }
            let ws_path = match validate_optional_workspace(ctx, args) { Ok(p) => p, Err(e) => return mcp_err(e) };
            let title = Some(str_arg(args, "title")).filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| prompt.chars().take(72).collect());
            let owned_files: Vec<String> = args.get("ownedFiles").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
            let strict_scope = !owned_files.is_empty();
            if let Err(admit_err) = dispatcher.governor().admit_delegated_job(
                heav3ns_shield::DelegationInterface::McpEnqueueJob,
                "mcp",
                bot_id,
                prompt,
                &owned_files,
                strict_scope,
                1,
                None,
                requires_gui,
                true,
            ) {
                return mcp_err(admit_err);
            }
            let payload = BotJobPayload { bot_id: bot_id.to_string(), title, prompt: prompt.to_string(), thread_id: format!("bot:{bot_id}"), requires_gui, workspace_path: ws_path, owned_files, enforce_strict_scope: strict_scope, ..Default::default() };
            let priority = args.get("priority").and_then(Value::as_i64).unwrap_or(0).clamp(-100, 100) as i32;
            match dispatcher.enqueue_bot_job(payload, priority, 0, 2, None) { Ok(job) => { ctx.worker_wake.notify_waiters(); mcp_ok(json!({ "job": job })) }, Err(e) => mcp_err(e) }
        }
        "heav3ns_bot_routine_create" => {
            let bot_id = str_arg(args, "botId");
            let prompt = str_arg(args, "prompt");
            if prompt.is_empty() { return mcp_err("heav3ns_bot_routine_create requires non-empty 'prompt'".to_string()); }
            let interval_ms = match args.get("intervalMs").or_else(|| args.get("intervalSeconds")) {
                Some(v) => {
                    let mult = if args.get("intervalMs").is_some() { 1 } else { 1_000 };
                    match v.as_i64() { Some(n) if n > 0 => (n as u64).saturating_mul(mult), _ => return mcp_err("ROUTINE_INTERVAL_INVALID: interval must be >= 5000ms (5s)".to_string()) }
                }
                None => 300_000,
            };
            let requires_gui = args.get("requiresGui").and_then(Value::as_bool).unwrap_or(false);
            let Some(target) = roster.get_bot(bot_id) else { return mcp_err(format!("BOT_NOT_FOUND: '{bot_id}'")); };
            if requires_gui && !target.allow_gui_control { return mcp_err(format!("GUI_CONTROL_DENIED: bot '{bot_id}' does not have allowGuiControl enabled")); }
            let title = Some(str_arg(args, "title")).filter(|s| !s.is_empty()).unwrap_or("Scheduled Routine").to_string();
            let routine = BotRoutineSpec { id: format!("routine-{}", now_ms()), bot_id: bot_id.to_string(), title, prompt: prompt.to_string(), interval_ms, requires_gui, paused: false, consecutive_failures: 0, max_consecutive_failures: DEFAULT_ROUTINE_CIRCUIT_BREAKER_LIMIT, run_sequence: 0, next_run_at_ms: Some(now_ms().saturating_add(interval_ms)), last_error: None };
            match roster.upsert_routine(routine) { Ok(saved) => { let job = dispatcher.schedule_routine_next_tick(&saved, false).ok().flatten(); ctx.worker_wake.notify_waiters(); mcp_ok(json!({ "routine": saved, "scheduledJob": job })) }, Err(e) => mcp_err(e) }
        }
        other => mcp_err(format!("Unknown bot mgmt MCP tool '{other}'")),
    }
}

pub(crate) async fn handle_mcp_bot_chat(
    ctx: &McpContext,
    args: &Value,
    cancel: &CancellationToken,
    progress: &McpCallProgress,
) -> (Value, bool) {
    let roster = ctx.engine.bot_roster();
    let bot_id = str_arg(args, "botId");
    let prompt = str_arg(args, "prompt");
    if prompt.is_empty() { return mcp_err("heav3ns_bot_chat requires non-empty 'prompt'".to_string()); }
    let Some(mut bot) = roster.get_bot(bot_id) else { return mcp_err(format!("BOT_NOT_FOUND: '{bot_id}'")); };
    if bot.paused { return mcp_err(format!("BOT_PAUSED: bot '{bot_id}' is paused; resume it with heav3ns_bot_pause(paused=false) first")); }
    let ws_path = match validate_optional_workspace(ctx, args) { Ok(p) => p, Err(e) => return mcp_err(e) };
    if let Some(ws) = ws_path { bot.workspace_path = Some(ws); }
    let ephemeral = args.get("ephemeral").and_then(Value::as_bool).unwrap_or(false);
    let reset_thread = args.get("resetThread").and_then(Value::as_bool).unwrap_or(false);
    let preempt = args.get("preempt").and_then(Value::as_bool).unwrap_or(false);
    let max_rounds_override = args.get("maxRounds").and_then(Value::as_u64).map(|n| n.clamp(1, 64) as usize);
    let prog_cb = progress.clone();
    let prog_bot_id = bot.id.clone();

    if ephemeral {
        let job_tag = format!("mcp-chat-{}", now_ms());
        let isolated = ctx.bot_pool.fork_ephemeral_job_engine(&bot, &job_tag);
        let _hb = progress.spawn_heartbeat(&format!("Running ephemeral turn with bot '{}'", bot.id), Duration::from_secs(DEFAULT_MCP_HEARTBEAT_SECS), cancel.clone());
        let res = isolated.tick(EngineTickInput {
            prompt: prompt.to_string(),
            posture: Some(bot.default_posture),
            cancel_token: Some(cancel.clone()),
            on_progress: Some(Arc::new(move |ev| prog_cb.emit_engine_progress(&prog_bot_id, &ev))),
            max_tool_rounds_override: max_rounds_override,
            ..Default::default()
        }).await;
        return mcp_ok(json!({ "botId": bot.id, "ephemeral": true, "reply": res.response, "outcome": format!("{:?}", res.outcome), "durationMs": res.duration_ms }));
    }

    if preempt {
        let _ = ctx.bot_pool.preempt_active_interactive_turn(&bot.id);
    }
    let lock = ctx.bot_pool.interactive_turn_lock(&bot.id);
    let _guard = tokio::select! {
        biased;
        _ = cancel.cancelled() => return mcp_err("CANCELLED: request cancelled while waiting for bot turn lock".to_string()),
        acquired = tokio::time::timeout(Duration::from_secs(INTERACTIVE_LOCK_WAIT_SECS), lock.lock_owned()) => match acquired {
            Ok(g) => g,
            Err(_) => return mcp_err(format!("BOT_BUSY_LOCK_TIMEOUT: bot '{}' is busy running a previous turn (waited {INTERACTIVE_LOCK_WAIT_SECS}s). Pass preempt=true to cancel the previous turn, or ephemeral=true for an isolated turn.", bot.id)),
        }
    };
    if reset_thread {
        let _ = roster.delete_thread(&bot.id);
        ctx.bot_pool.invalidate(&bot.id);
    }
    let _cancel_guard = ctx.bot_pool.register_active_interactive_cancel(&bot.id, cancel.clone());
    let isolated = ctx.bot_pool.engine_for_bot(&bot);
    {
        let mut sess = isolated.session().lock().unwrap_or_else(|e| e.into_inner());
        let cur_tok = crate::domain::types::messages::estimate_messages_tokens(sess.messages());
        if sess.messages().len() > 20 || cur_tok > 18_000 {
            let _ = sess.fold_older_cua_snapshots_hysteresis(1, 0);
            let _ = sess.micro_compact_historical_tools(1, 1_600);
            let _ = sess.compact_session(
                &crate::core::session_store::SessionCompactor::default(),
                &crate::domain::compaction::CompactionPolicy {
                    max_messages: Some(12),
                    max_input_tokens: Some(10_000),
                    trigger_input_tokens: Some(10_000),
                    target_input_tokens: Some(6_500),
                    preserve_recent_turns: 2,
                    summary_max_tokens: 1_200,
                    force: true,
                    ..Default::default()
                },
            );
        }
    }
    let r_append = Arc::clone(roster);
    let bid_u = bot.id.clone();
    let u_msg = SessionMessage::new(Role::User, prompt.to_string());
    let _ = tokio::task::spawn_blocking(move || r_append.append_thread_message(&bid_u, u_msg)).await;
    let _hb = progress.spawn_heartbeat(&format!("Chatting with bot '{}'", bot.id), Duration::from_secs(DEFAULT_MCP_HEARTBEAT_SECS), cancel.clone());
    let res = isolated.tick(EngineTickInput {
        prompt: prompt.to_string(),
        posture: Some(bot.default_posture),
        cancel_token: Some(cancel.clone()),
        on_progress: Some(Arc::new(move |ev| prog_cb.emit_engine_progress(&prog_bot_id, &ev))),
        max_tool_rounds_override: max_rounds_override,
        ..Default::default()
    }).await;
    if !cancel.is_cancelled() {
        let r_reply = Arc::clone(roster);
        let bid_a = bot.id.clone();
        let a_msg = SessionMessage::new(Role::Assistant, res.response.clone());
        let _ = tokio::task::spawn_blocking(move || r_reply.append_thread_message(&bid_a, a_msg)).await;
    }
    mcp_ok(json!({ "botId": bot.id, "ephemeral": false, "reply": res.response, "outcome": format!("{:?}", res.outcome), "durationMs": res.duration_ms }))
}

pub(crate) fn handle_mcp_autopilot_and_ops(ctx: &McpContext, name: &str, args: &Value) -> (Value, bool) {
    let roster = ctx.engine.bot_roster();
    let dispatcher = ctx.engine.bot_dispatcher();
    let ap = ctx.engine.autopilot();
    match name {
        "heav3ns_kanban_snapshot" => {
            let filter = Some(str_arg(args, "botId")).filter(|s| !s.is_empty());
            let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(100).clamp(1, 200) as usize;
            let ov = lock_unpoison(&ctx.overlay_state).human_override_active;
            mcp_ok(serde_json::to_value(dispatcher.kanban_snapshot(filter, offset, limit, ov)).unwrap_or_else(|_| json!({})))
        }
        "heav3ns_kanban_move" => {
            let job_id = str_arg(args, "jobId");
            let col_raw = str_arg(args, "column");
            let Some(col) = BotKanbanColumn::from_slug(col_raw) else { return mcp_err(format!("Invalid kanban column '{col_raw}'")); };
            match dispatcher.move_kanban_card(job_id, col) { Ok(moved) => { ctx.worker_wake.notify_waiters(); mcp_ok(json!({ "moved": moved, "jobId": job_id, "column": col_raw })) }, Err(e) => mcp_err(e) }
        }
        "heav3ns_gui_override" => match str_arg(args, "action") {
            "take_over" => match dispatcher.human_take_over_gui(Some(str_arg(args, "reason")).filter(|s| !s.is_empty()).unwrap_or("mcp_take_over")) {
                Ok(_) => { lock_unpoison(&ctx.overlay_state).human_override_active = true; mcp_ok(json!({ "takenOver": true, "humanOverrideActive": true })) }, Err(e) => mcp_err(e)
            },
            "resume" => match dispatcher.resume_gui_lane() {
                Ok(resumed) => { lock_unpoison(&ctx.overlay_state).human_override_active = false; ctx.worker_wake.notify_waiters(); mcp_ok(json!({ "resumed": resumed, "humanOverrideActive": false })) }, Err(e) => mcp_err(e)
            },
            other => mcp_err(format!("Unsupported action '{other}'; expected take_over or resume")),
        },
        "heav3ns_provide_form_field" => handle_provide_form_field(ctx, args),
        "heav3ns_sweep_cua_media" => {
            let mut policy = crate::domain::types::cua_media_sweeper_types::CuaMediaSweepPolicy::default();
            let global = str_arg(args, "scope").eq_ignore_ascii_case("global");
            if let Some(d) = args.get("dryRun").and_then(Value::as_bool) { policy.dry_run = d; }
            if let Some(f) = args.get("force").and_then(Value::as_bool) { policy.force = f; }
            if let Some(c) = args.get("clearEphemeralCaptures").and_then(Value::as_bool) { policy.clear_ephemeral_captures = c; }
            if let Some(o) = args.get("pruneOrphanedWorkspaces").and_then(Value::as_bool) { policy.prune_orphaned_workspaces = o; }
            if let Some(n) = args.get("maxScreenshots").and_then(Value::as_u64) { policy.max_screenshots_per_workspace = n.clamp(1, 256) as usize; }
            if let Some(b) = args.get("maxMediaBytes").and_then(Value::as_u64) { policy.max_media_bytes_per_workspace = b.max(1024 * 1024); }
            if let Some(h) = args.get("maxAgeHours").and_then(Value::as_u64) { policy.screenshot_ttl_ms = h.saturating_mul(3_600_000); }
            if let Some(p) = args.get("pruneStaleSessions").and_then(Value::as_bool) { policy.prune_stale_sessions = p; }
            let report = crate::domain::interfaces::runtime_port::core_runtime()
                .sweep_cua_media_and_sessions(ctx.engine.workspace_root(), global, &policy);
            mcp_ok(serde_json::to_value(report).unwrap_or_else(|_| json!({})))
        }
        "heav3ns_blackboard_snapshot" => mcp_ok(json!({ "blackboard": ctx.engine.blackboard().snapshot(), "locks": ctx.engine.job_queue().list_locks() })),
        "heav3ns_autopilot_status" => mcp_ok(json!({ "autopilot": ap.snapshot(), "orgChart": roster.list_bots() })),
        "heav3ns_autopilot_control" => match str_arg(args, "action") {
            "start" => {
                let ws_path = match validate_optional_workspace(ctx, args) { Ok(p) => p, Err(e) => return mcp_err(e) };
                match ap.start_mission(str_arg(args, "objective"), ws_path, None) { Ok((mission, job)) => { ctx.worker_wake.notify_waiters(); mcp_ok(json!({ "mission": mission, "job": job })) }, Err(e) => mcp_err(e) }
            }
            "pause" | "resume" | "abort" => {
                let mid = Some(str_arg(args, "missionId")).filter(|s| !s.is_empty()).map(str::to_string).or_else(|| ap.snapshot().active_mission_id).unwrap_or_default();
                let target = match str_arg(args, "action") { "pause" => AutopilotMissionStatus::Paused, "resume" => AutopilotMissionStatus::Running, _ => AutopilotMissionStatus::Aborted };
                match ap.set_mission_status(&mid, target) { Ok(m) => { if target == AutopilotMissionStatus::Running { ctx.worker_wake.notify_waiters(); } mcp_ok(json!({ "mission": m })) }, Err(e) => mcp_err(e) }
            }
            "resolve_escalation" => match ap.resolve_escalation(str_arg(args, "escalationId"), Some(str_arg(args, "note")).filter(|s| !s.is_empty()).unwrap_or("Approved via MCP")) {
                Ok((esc, job)) => { ctx.worker_wake.notify_waiters(); mcp_ok(json!({ "escalation": esc, "resumedJob": job })) }, Err(e) => mcp_err(e)
            },
            "verify_phase_gate" => {
                let requester = Some(str_arg(args, "requesterBotId")).filter(|s| !s.is_empty()).unwrap_or("ceo-parent");
                let mid = Some(str_arg(args, "missionId")).filter(|s| !s.is_empty()).map(str::to_string).or_else(|| ap.snapshot().active_mission_id);
                let passed = args.get("passed").and_then(Value::as_bool).unwrap_or(false);
                let note = Some(str_arg(args, "note")).filter(|s| !s.is_empty()).unwrap_or("Verified via MCP");
                match ap.verify_phase_gate(requester, mid.as_deref(), passed, note) { Ok(res) => { ctx.worker_wake.notify_waiters(); mcp_ok(serde_json::to_value(res).unwrap_or_else(|_| json!({}))) }, Err(e) => mcp_err(e) }
            }
            other => mcp_err(format!("Unsupported autopilot action '{other}'")),
        },
        "heav3ns_orchestration_reconcile" => {
            let report = reconcile_orchestration_state(&ctx.engine);
            let ov = lock_unpoison(&ctx.overlay_state).human_override_active;
            mcp_ok(json!({ "report": report, "snapshot": build_orchestration_snapshot(&ctx.engine, ov) }))
        }
        "heav3ns_firewall_status" => mcp_ok(json!({ "firewall": ctx.engine.tools.titan_firewall.snapshot(), "pendingBypasses": ctx.engine.tools.titan_firewall.list_bypass_tickets() })),
        other => mcp_err(format!("Unknown ops MCP tool '{other}'")),
    }
}

fn handle_provide_form_field(ctx: &McpContext, args: &Value) -> (Value, bool) {
    let label = str_arg(args, "label");
    let value = str_arg(args, "value");
    if label.is_empty() || value.is_empty() {
        return mcp_err("heav3ns_provide_form_field requires non-empty 'label' and 'value'".to_string());
    }
    let domain = str_arg(args, "domain");
    let global_scope = str_arg(args, "scope").eq_ignore_ascii_case("global");
    let bot_id = match str_arg(args, "botId") { "" => "desktop-automator", other => other };
    let req_id = str_arg(args, "requestId");
    let rt = crate::domain::interfaces::runtime_port::core_runtime();
    let canonical_provided = crate::plumbing::form_field_classifier::canonicalize_form_field_key(label, "");
    let matched_req_id = if !req_id.is_empty() {
        Some(req_id.to_string())
    } else {
        rt.read_active_missing_field_prompt().and_then(|p| {
            if p.canonical_key.eq_ignore_ascii_case(&canonical_provided) || p.label.eq_ignore_ascii_case(label) {
                Some(p.request_id)
            } else {
                None
            }
        })
    };
    if let Some(rid) = matched_req_id {
        let _ = rt.write_missing_field_reply(
            &crate::domain::types::cua_form_types::MissingFieldPromptReply {
                request_id: rid,
                provided: true,
                skipped: false,
                value: value.to_string(),
                scope: if global_scope { "global".into() } else { "workspace".into() },
                replied_at_ms: now_ms(),
            },
        );
    }
    match crate::core::cua_operation_factory::ingest_user_provided_form_field(
        ctx.engine.workspace_root(),
        &ctx.engine.tools.agent_keychain,
        bot_id,
        &format!("bot:{bot_id}"),
        domain,
        label,
        value,
        global_scope,
    ) {
        Ok(receipt) => mcp_ok(receipt),
        Err(e) => mcp_err(e),
    }
}

pub(crate) async fn handle_mcp_run_tool(
    ctx: &McpContext,
    args: &Value,
    cancel: &CancellationToken,
    read_only_allowlist: &[&str],
) -> (Value, bool) {
    let tool_name = str_arg(args, "name");
    if tool_name.is_empty() { return mcp_err("heav3ns_run_tool requires 'name'".to_string()); }
    let tool_args = match args.get("args") {
        None => json!({}),
        Some(v) if v.is_object() => v.clone(),
        Some(_) => return mcp_err("INVALID_ARGS: 'args' must be a JSON object".to_string()),
    };
    let canonical = canonical_tool_name(tool_name);
    if !ctx.allow_direct_tools && !read_only_allowlist.contains(&canonical) {
        ctx.transport_stats.record_bypass_block();
        let is_gui = matches!(canonical, "browser_use" | "computer_use" | "spatial_interact" | "vision_inspect");
        let recommended_bot = if is_gui { "desktop-automator" } else { "code-architect" };
        return (json!({
            "error": format!(
                "DIRECT_TOOL_BYPASS_BLOCKED: Direct tool '{canonical}' is disabled in MCP bots_first orchestration mode (only allowlisted read-only inspection tools are permitted) so external agents delegate to the bot harness instead of brute-forcing tools manually. Delegate through heav3ns_delegate (mode='specialist', botId='{recommended_bot}', requiresGui={is_gui}) or mode='autopilot'."
            ),
            "errorCode": "DELEGATION_REQUIRED",
            "blockedTool": canonical,
            "orchestrationMode": "bots_first",
            "recommendedDelegation": {
                "tool": "heav3ns_delegate",
                "arguments": {
                    "mode": if is_gui { "specialist" } else { "autopilot" },
                    "botId": recommended_bot,
                    "requiresGui": is_gui,
                    "objective": format!("Execute the required {canonical} workflow autonomously and verify the result.")
                }
            }
        }), true);
    }
    let call = ScheduledToolCall { id: format!("mcp-{}", now_ms()), name: tool_name.to_string(), args: tool_args };
    let authority = ctx.engine.current_posture().to_authority_level();
    let record = ctx.engine.tools.execute_single(&call, ctx.engine.workspace_root(), authority, Some(cancel)).await;
    (serde_json::to_value(&record).unwrap_or_else(|_| json!({})), !record.success)
}
