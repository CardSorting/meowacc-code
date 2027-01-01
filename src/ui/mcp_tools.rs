// [LAYER: UI]
//! Headless MCP tool catalog & hardened dispatcher for `HEAV3NS-MICRO` & `MEOWACC`.
//! Enforces MCP `2025-03-26` tool annotations, strict argument validation, secret redaction,
//! output byte caps, per-tool timeout deadlines, and cooperative `CancellationToken` abort.

use crate::core::flight_runner::run_agent_flight_test;
use crate::core::joy_tools::dispatch_meow_joy_tool;
use crate::core::tool_specs::builtin_tool_specs;
use crate::domain::interfaces::bots::IBotJobDispatcher;
use crate::domain::types::bot_kanban_types::BotKanbanColumn;
use crate::domain::types::provider_registry::PROVIDER_DESCRIPTORS;
use crate::domain::types::runtime::{CancellationToken, EngineTickInput};
use crate::plumbing::hash_and_math::lock_unpoison;
use crate::ui::cli_presenter::Heav3nsUserConfig;
use crate::ui::mcp_progress::{build_liveness_snapshot, run_wait_for_bots, McpCallProgress, DEFAULT_MCP_HEARTBEAT_SECS};
pub use crate::ui::mcp_state::{redact_json_secrets, truncate_utf8_bytes, McpContext};
use crate::ui::mcp_state::McpServerState;
use crate::ui::mcp_tools_handlers::{handle_mcp_autopilot_and_ops, handle_mcp_bot_chat, handle_mcp_bot_mgmt, handle_mcp_delegate, handle_mcp_run_tool, str_arg};
use serde_json::{json, Map, Value};
use std::sync::Arc;
use std::time::Duration;

pub const MAX_MCP_TOOL_OUTPUT_BYTES: usize = 256 * 1024;
pub const MAX_MCP_TOOL_TIMEOUT_SECS: u64 = 120;
pub const DEFAULT_MCP_CHAT_TIMEOUT_SECS: u64 = 180;
pub const MAX_MCP_CHAT_TIMEOUT_SECS: u64 = 300;

#[derive(Clone, Copy)]
struct ToolHints {
    title: &'static str,
    read_only: bool,
    destructive: bool,
    idempotent: bool,
    open_world: bool,
}

fn tool_def(name: &str, description: &str, schema: Value, h: ToolHints) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": schema,
        "annotations": {
            "title": h.title,
            "readOnlyHint": h.read_only,
            "destructiveHint": h.destructive,
            "idempotentHint": h.idempotent,
            "openWorldHint": h.open_world
        }
    })
}

fn obj_schema(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required, "additionalProperties": false })
}

const RO: ToolHints = ToolHints { title: "", read_only: true, destructive: false, idempotent: true, open_world: false };
const MUT: ToolHints = ToolHints { title: "", read_only: false, destructive: false, idempotent: false, open_world: false };
const MUT_IDEM: ToolHints = ToolHints { title: "", read_only: false, destructive: false, idempotent: true, open_world: false };
const DESTR: ToolHints = ToolHints { title: "", read_only: false, destructive: true, idempotent: false, open_world: false };
const OPEN_MUT: ToolHints = ToolHints { title: "", read_only: false, destructive: false, idempotent: false, open_world: true };
const fn titled(mut h: ToolHints, title: &'static str) -> ToolHints { h.title = title; h }

/// Fail-closed allowlist of genuinely side-effect-free inspection tools permitted via
/// `heav3ns_run_tool` when `--allow-direct-tools` is NOT enabled.
/// Excludes meta-executors (`execute_tools`) and multiplexed tools (`meow_joy`, `queue_control`,
/// `workspace_hygiene`, `skill_forge`, `bot_coordinate`) whose `is_mutating` spec flag is false.
pub const MCP_READ_ONLY_INSPECTION_TOOLS: &[&str] = &[
    "list_dir",
    "view_file",
    "grep_search",
    "find_files",
    "search_symbols",
    "file_info",
    "directory_tree",
    "get_workspace_diff",
    "search_memory",
    "retrieve_spill_content",
    "list_skills",
    "editorial_audit",
    "game_asset_audit",
    "game_director_audit",
    "heav3ns_pass",
];

/// Canonical MCP tool catalog (29 bots-first headless controls with `2025-03-26` annotations).
/// Delegation entrypoints appear first; `heav3ns_run_tool` is last and allowlist-restricted by default.
pub fn list_mcp_tools() -> Vec<Value> {
    vec![
        tool_def("heav3ns_delegate", "[PRIMARY] Delegate an objective to the HEAV3NS-MICRO multi-bot team instead of tunneling into project files directly. mode='autopilot' (default) launches a governed MAJO mission (ceo-parent -> project-manager -> specialists -> arbiter) with active-mission coalescing. mode='specialist' enqueues directly to botId with optional idempotencyKey. Pass workspacePath to target a specific project.", obj_schema(json!({ "objective": { "type": "string" }, "mode": { "type": "string", "enum": ["autopilot", "specialist"] }, "botId": { "type": "string" }, "title": { "type": "string" }, "workspacePath": { "type": "string" }, "idempotencyKey": { "type": "string" }, "requiresGui": { "type": "boolean" }, "priority": { "type": "integer", "minimum": -100, "maximum": 100 }, "ownedFiles": { "type": "array", "items": { "type": "string" } }, "requireExecutiveGovernance": { "type": "boolean" } }), &["objective"]), titled(MUT, "Delegate to Bot Team")),
        tool_def("heav3ns_wait_for_bots", "[PRIMARY] Event-driven wait for a delegated missionId or jobId. Emits live MCP notifications/progress + notifications/message heartbeats every heartbeatSeconds (default 3s) and wakes immediately on bot activity. Set returnOnChange=true (with optional sinceFingerprint, sinceActivitySeq incremental tail cursor, compact=true lightweight watch mode, and coalesceMs burst-settling window, default 1000ms) to return promptly with statusBanner, verdict='progress_update', activityDelta, and recentMilestones whenever bots advance phase, edit files, or bump Blackboard epoch — preventing multi-minute silent waits without noisy chatter.", obj_schema(json!({ "missionId": { "type": "string" }, "jobId": { "type": "string" }, "timeoutSeconds": { "type": "integer", "minimum": 1, "maximum": 110 }, "pollIntervalMs": { "type": "integer", "minimum": 100, "maximum": 5000 }, "returnOnChange": { "type": "boolean" }, "sinceFingerprint": { "type": "string" }, "sinceActivitySeq": { "type": "integer", "minimum": 0 }, "compact": { "type": "boolean" }, "heartbeatSeconds": { "type": "integer", "minimum": 1, "maximum": 30 }, "coalesceMs": { "type": "integer", "minimum": 0, "maximum": 10000 } }), &[]), titled(RO, "Wait for Bot Team")),
        tool_def("heav3ns_status", "Return live runtime status, orchestration mode, workspace root, model/provider, posture, keychain backend, bot count, Kanban counts, and firewall summary.", obj_schema(json!({}), &[]), titled(RO, "Runtime Status")),
        tool_def("heav3ns_bots_list", "List the multi-bot org chart (tiers, reportsTo, allowGuiControl, paused, skills, routines) and active locks.", obj_schema(json!({}), &[]), titled(RO, "List Bots")),
        tool_def("heav3ns_bot_enqueue_job", "Enqueue a durable Kanban job for a specific bot (enforces BOT_NOT_FOUND and GUI_CONTROL_DENIED; accepts optional workspacePath).", obj_schema(json!({ "botId": { "type": "string" }, "title": { "type": "string" }, "prompt": { "type": "string" }, "workspacePath": { "type": "string" }, "requiresGui": { "type": "boolean" }, "priority": { "type": "integer", "minimum": -100, "maximum": 100 }, "ownedFiles": { "type": "array", "items": { "type": "string" } } }), &["botId", "prompt"]), titled(MUT, "Enqueue Bot Job")),
        tool_def("heav3ns_bot_chat", "Execute a cancellable chat turn with a specific bot (e.g. 'desktop-automator', 'code-architect', 'ceo-parent'). Set ephemeral=true for clean isolated automation turns (zero stale thread carryover, zero interactive lock contention); pass resetThread=true to clear prior history, preempt=true to cancel any stuck prior turn on this bot, workspacePath to target a directory, maxRounds to bound tool rounds, and timeoutSeconds (5..=300, default 180).", obj_schema(json!({ "botId": { "type": "string" }, "prompt": { "type": "string" }, "ephemeral": { "type": "boolean" }, "resetThread": { "type": "boolean" }, "preempt": { "type": "boolean" }, "workspacePath": { "type": "string" }, "maxRounds": { "type": "integer", "minimum": 1, "maximum": 64 }, "timeoutSeconds": { "type": "integer", "minimum": 5, "maximum": 300 } }), &["botId", "prompt"]), titled(OPEN_MUT, "Chat With Bot")),
        tool_def("heav3ns_bot_thread", "Read a paginated slice of a bot's interactive or background job transcript.", obj_schema(json!({ "botId": { "type": "string" }, "lane": { "type": "string", "enum": ["interactive", "jobs"] }, "offset": { "type": "integer", "minimum": 0 }, "limit": { "type": "integer", "minimum": 1, "maximum": 200 } }), &["botId"]), titled(RO, "Read Bot Thread")),
        tool_def("heav3ns_bot_create", "Create a custom specialist bot (tier clamped to specialist; empty name rejected).", obj_schema(json!({ "id": { "type": "string" }, "name": { "type": "string" }, "role": { "type": "string" }, "systemPrompt": { "type": "string" }, "allowGuiControl": { "type": "boolean" } }), &["name"]), titled(MUT, "Create Bot")),
        tool_def("heav3ns_bot_pause", "Pause or resume a bot cleanly without deleting its history or routines.", obj_schema(json!({ "botId": { "type": "string" }, "paused": { "type": "boolean" } }), &["botId", "paused"]), titled(MUT_IDEM, "Pause/Resume Bot")),
        tool_def("heav3ns_bot_delete", "Delete a custom bot (built-in executive triad ceo-parent, project-manager, arbiter, etc. are protected).", obj_schema(json!({ "botId": { "type": "string" } }), &["botId"]), titled(DESTR, "Delete Custom Bot")),
        tool_def("heav3ns_bot_routine_create", "Schedule a recurring bot routine (intervalSeconds or intervalMs >= 5000ms; GUI-guarded).", obj_schema(json!({ "botId": { "type": "string" }, "title": { "type": "string" }, "prompt": { "type": "string" }, "intervalSeconds": { "type": "integer", "minimum": 5 }, "intervalMs": { "type": "integer", "minimum": 5000 }, "requiresGui": { "type": "boolean" } }), &["botId", "prompt"]), titled(MUT, "Create Bot Routine")),
        tool_def("heav3ns_autopilot_status", "Inspect active Autopilot mission, phase plan, escalations, arbiter state, and org chart.", obj_schema(json!({}), &[]), titled(RO, "Autopilot Status")),
        tool_def("heav3ns_autopilot_control", "Control Autopilot lifecycle: start (accepts workspacePath), pause, resume, abort, resolve_escalation, or verify_phase_gate.", obj_schema(json!({ "action": { "type": "string", "enum": ["start", "pause", "resume", "abort", "resolve_escalation", "verify_phase_gate"] }, "objective": { "type": "string" }, "workspacePath": { "type": "string" }, "missionId": { "type": "string" }, "escalationId": { "type": "string" }, "requesterBotId": { "type": "string" }, "note": { "type": "string" }, "passed": { "type": "boolean" } }), &["action"]), titled(MUT, "Autopilot Control")),
        tool_def("heav3ns_kanban_snapshot", "Read the paginated 4-column Kanban board (backlog, in_progress, review, done), counts, locks, and GUI override state.", obj_schema(json!({ "botId": { "type": "string" }, "offset": { "type": "integer", "minimum": 0 }, "limit": { "type": "integer", "minimum": 1, "maximum": 200 } }), &[]), titled(RO, "Kanban Snapshot")),
        tool_def("heav3ns_kanban_move", "Move a Kanban job card to backlog, in_progress, review, or done.", obj_schema(json!({ "jobId": { "type": "string" }, "column": { "type": "string", "enum": ["backlog", "in_progress", "review", "done"] } }), &["jobId", "column"]), titled(MUT_IDEM, "Move Kanban Card")),
        tool_def("heav3ns_gui_override", "Take over (pause bots) or resume the shared macOS GUI lane.", obj_schema(json!({ "action": { "type": "string", "enum": ["take_over", "resume"] }, "reason": { "type": "string" } }), &["action"]), titled(MUT_IDEM, "GUI Override")),
        tool_def("heav3ns_provide_form_field", "Provide a missing form field value requested by a bot. Automatically routes secrets & PII into encrypted AgentKeychain (zero plaintext exposed, returns opaque kch:// handle) and non-sensitive reusable facts into FormKnowledgeStore for future forms, unblocking any waiting request_field prompt.", obj_schema(json!({ "label": { "type": "string" }, "value": { "type": "string" }, "domain": { "type": "string" }, "scope": { "type": "string", "enum": ["workspace", "global"] }, "requestId": { "type": "string" }, "botId": { "type": "string" } }), &["label", "value"]), titled(MUT, "Provide Missing Form Field")),
        tool_def("heav3ns_sweep_cua_media", "Audit or sweep transient computer-use screenshots, ephemeral ring captures, FFmpeg keyframes/recordings, CUA VOD staging bundles, empty legacy media dirs, stale CUA session scopes, and proven-orphaned workspace/CAS buckets so images and dead temp state never clog the user's drive (strictly preserves live projects, keychain, form knowledge pool, active sessions, and symlinks).", obj_schema(json!({ "scope": { "type": "string", "enum": ["workspace", "global"] }, "dryRun": { "type": "boolean" }, "force": { "type": "boolean" }, "clearEphemeralCaptures": { "type": "boolean" }, "pruneOrphanedWorkspaces": { "type": "boolean" }, "maxScreenshots": { "type": "integer" }, "maxMediaBytes": { "type": "integer" }, "maxAgeHours": { "type": "integer" }, "pruneStaleSessions": { "type": "boolean" } }), &[]), titled(MUT, "Sweep CUA Screenshots & Sessions")),
        tool_def("heav3ns_blackboard_snapshot", "Inspect Project Blackboard contracts, open blockers, doc-drift epoch, and dirty paths.", obj_schema(json!({}), &[]), titled(RO, "Blackboard Snapshot")),
        tool_def("heav3ns_orchestration_reconcile", "Reconcile stuck jobs, orphan locks, and inspect cryptographic tenant stream integrity.", obj_schema(json!({}), &[]), titled(MUT_IDEM, "Reconcile Orchestration")),
        tool_def("heav3ns_firewall_status", "Inspect TITAN-FIREWALL stats, frozen bots, and pending bypass tickets.", obj_schema(json!({}), &[]), titled(RO, "Firewall Status")),
        tool_def("heav3ns_context", "Inspect token budget, KV-cache prefix hash, active vs on-demand tools, and workspace governance metadata.", obj_schema(json!({ "samplePrompt": { "type": "string" } }), &[]), titled(RO, "Context Budget")),
        tool_def("heav3ns_models", "List active model/provider and supported sovereign provider routes (secrets redacted).", obj_schema(json!({}), &[]), titled(RO, "Models & Providers")),
        tool_def("heav3ns_tools_list", "List all built-in HEAV3NS-MICRO tools (core vs on-demand, mutating, descriptions).", obj_schema(json!({}), &[]), titled(RO, "Built-in Tools")),
        tool_def("heav3ns_smoke", "Run deterministic runtime self-check (memory fast path, stats, flight summary).", obj_schema(json!({}), &[]), titled(MUT, "Runtime Smoke Check")),
        tool_def("heav3ns_flight_test", "Run the 5-scenario Agent Flight Test suite (FT-01..FT-05).", obj_schema(json!({}), &[]), titled(RO, "Agent Flight Suite")),
        tool_def("heav3ns_receipts", "Return prose-free CAS turn receipts recorded in this runtime.", obj_schema(json!({ "lastOnly": { "type": "boolean" } }), &[]), titled(RO, "Turn Receipts")),
        tool_def("heav3ns_doctor", "Run 5-pillar native MEOW-JOY workspace doctor (Joyzoning, Repo Rot, Trust, Docs, Hygiene).", obj_schema(json!({}), &[]), titled(RO, "Workspace Doctor")),
        tool_def("heav3ns_run_tool", "[INSPECTION ONLY BY DEFAULT] Execute a read-only built-in tool for quick verification. Mutating/exec tools are blocked unless started with --allow-direct-tools; delegate edits and commands through heav3ns_delegate instead.", obj_schema(json!({ "name": { "type": "string" }, "args": { "type": "object" } }), &["name"]), titled(RO, "Inspect via Read-Only Tool")),
    ]
}

pub fn build_status_snapshot(ctx: &McpContext) -> Value {
    let cfg = ctx.engine.config_snapshot();
    let ov = lock_unpoison(&ctx.overlay_state).human_override_active;
    let kb = ctx.engine.bot_dispatcher().kanban_snapshot(None, 0, 200, ov);
    let (mut backlog, mut in_progress, mut review, mut done) = (0usize, 0usize, 0usize, 0usize);
    for c in &kb.cards {
        match c.column {
            BotKanbanColumn::Backlog => backlog += 1,
            BotKanbanColumn::InProgress => in_progress += 1,
            BotKanbanColumn::Review => review += 1,
            BotKanbanColumn::Done => done += 1,
        }
    }
    let liveness = build_liveness_snapshot(ctx, None, None);
    let runtime_state_dir = crate::domain::interfaces::runtime_port::core_runtime()
        .workspace_runtime_dir(ctx.engine.workspace_root());
    let runtime_media_dir = runtime_state_dir.join("media");
    let workspace_isolated = !runtime_state_dir.starts_with(ctx.engine.workspace_root());
    let (deliverables_root, deliverables_label) = ctx.engine.studio_projects().deliverables_root_info();
    json!({
        "statusBanner": liveness["statusBanner"],
        "runtime": "heav3ns-micro",
        "version": env!("CARGO_PKG_VERSION"),
        "workspaceRoot": ctx.engine.workspace_root().display().to_string(),
        "deliverablesRoot": deliverables_root,
        "deliverablesLabel": deliverables_label,
        "runtimeStateDir": runtime_state_dir.display().to_string(),
        "runtimeMediaDir": runtime_media_dir.display().to_string(),
        "workspaceIsolated": workspace_isolated,
        "localOnly": ctx.local_only,
        "provider": cfg.provider,
        "model": cfg.model_name,
        "posture": ctx.engine.current_posture().slug(),
        "toolCount": builtin_tool_specs().len(),
        "botCount": ctx.engine.bot_roster().list_bots().len(),
        "kanbanCounts": { "total": kb.total, "backlog": backlog, "inProgress": in_progress, "review": review, "done": done, "limited": kb.limited },
        "humanOverrideActive": ov,
        "activeMissionId": ctx.engine.autopilot().snapshot().active_mission_id,
        "firewall": ctx.engine.tools.titan_firewall.snapshot(),
        "pragmatismGuard": crate::domain::interfaces::IPragmatismGuardEngine::snapshot(
            crate::core::pragmatism_guard_engine::shared_pragmatism_guard().as_ref()
        ),
        "keychainBackend": ctx.engine.secret_vault_backend(),
        "orchestrationMode": if ctx.allow_direct_tools { "direct_tools_enabled" } else { "bots_first" },
        "directMutatingToolsAllowed": ctx.allow_direct_tools,
        "desktopBridgeConnected": ctx.engine.desktop_bridge().is_some_and(|b| b.is_connected()),
        "browserBridgeConnected": ctx.engine.browser_bridge().is_some_and(|b| b.is_connected()),
        "browserBridge": ctx.engine.browser_bridge().map(|b| b.probe_status()),
        "cuaContext": crate::core::session_settlement_bridge::build_unified_cua_context_snapshot(&ctx.engine, ov),
        "liveness": liveness,
        "mcpTransport": ctx.transport_stats.snapshot(),
    })
}

/// Executes an MCP tool call with cooperative cancellation, timeout deadline, redaction, and output cap.
pub async fn call_mcp_tool(ctx: &McpContext, name: &str, args: &Value, cancel: &CancellationToken) -> (Value, bool) {
    let progress = McpCallProgress::noop(Arc::clone(&ctx.transport_stats), Arc::new(McpServerState::default()), name);
    call_mcp_tool_with_progress(ctx, name, args, cancel, &progress).await
}

/// Executes an MCP tool call with streaming progress notifications, cancellation, timeout, and redaction.
pub async fn call_mcp_tool_with_progress(
    ctx: &McpContext,
    name: &str,
    args: &Value,
    cancel: &CancellationToken,
    progress: &McpCallProgress,
) -> (Value, bool) {
    if !args.is_object() {
        return (json!({ "error": "INVALID_ARGS: tool 'arguments' must be a JSON object" }), true);
    }
    let timeout_secs = if name == "heav3ns_bot_chat" {
        args.get("timeoutSeconds")
            .and_then(Value::as_u64)
            .unwrap_or(DEFAULT_MCP_CHAT_TIMEOUT_SECS)
            .clamp(5, MAX_MCP_CHAT_TIMEOUT_SECS)
    } else {
        MAX_MCP_TOOL_TIMEOUT_SECS
    };
    let timeout = Duration::from_secs(timeout_secs);
    let outcome = tokio::select! {
        _ = cancel.cancelled() => (json!({ "error": "CANCELLED: request cancelled by client" }), true),
        res = tokio::time::timeout(timeout, dispatch_mcp_tool_inner(ctx, name, args, cancel, progress)) => match res {
            Ok(pair) => pair,
            Err(_) => {
                cancel.cancel();
                (json!({ "error": format!("TOOL_TIMEOUT: '{name}' exceeded {timeout_secs}s deadline") }), true)
            }
        }
    };
    (redact_json_secrets(&outcome.0), outcome.1)
}

async fn dispatch_mcp_tool_inner(
    ctx: &McpContext,
    name: &str,
    args: &Value,
    cancel: &CancellationToken,
    progress: &McpCallProgress,
) -> (Value, bool) {
    let ok = |v: Value| (v, false);
    let err = |msg: String| (json!({ "error": msg }), true);

    match name {
        "heav3ns_delegate" => handle_mcp_delegate(ctx, args),
        "heav3ns_wait_for_bots" => run_wait_for_bots(ctx, args, cancel, progress).await,
        "heav3ns_status" => ok(build_status_snapshot(ctx)),
        "heav3ns_context" => ok(serde_json::to_value(ctx.engine.inspect_context_snapshot(str_arg(args, "samplePrompt"))).unwrap_or_else(|_| json!({}))),
        "heav3ns_models" => {
            let cfg = ctx.engine.config_snapshot();
            let raw_cfg = Heav3nsUserConfig::load();
            let user_cfg = raw_cfg.as_ref().map(|c| c.redacted_for_display());
            let key_health = raw_cfg.as_ref().map(crate::ui::config_keys_cli::key_health_summary_json);
            let providers: Vec<Value> = PROVIDER_DESCRIPTORS.iter().filter(|d| !d.retired).map(|d| json!({ "id": d.id, "displayName": d.display_name, "wireDialect": d.wire_dialect.as_str(), "defaultModel": d.default_model })).collect();
            ok(json!({ "activeProvider": cfg.provider, "activeModel": cfg.model_name, "userConfig": user_cfg, "keyHealth": key_health, "providerCount": providers.len(), "providers": providers }))
        }
        "heav3ns_tools_list" => {
            let specs = builtin_tool_specs();
            let tools: Vec<Value> = specs.iter().map(|t| json!({ "name": t.name, "description": t.description, "isCore": t.is_core, "mutating": t.is_mutating })).collect();
            ok(json!({ "count": tools.len(), "tools": tools }))
        }
        "heav3ns_smoke" => {
            let _hb = progress.spawn_heartbeat("Running runtime smoke check + flight suite", Duration::from_secs(DEFAULT_MCP_HEARTBEAT_SECS), cancel.clone());
            let r1 = ctx.engine.tick(EngineTickInput::new("remember: MCP smoke check verified.")).await;
            let r2 = ctx.engine.tick(EngineTickInput::new("/stats")).await;
            let flight = run_agent_flight_test().await;
            ok(json!({ "smoke": if flight.summary.failed == 0 { "PASS" } else { "FAIL" }, "memoryFastPath": r1.response, "stats": serde_json::from_str::<Value>(&r2.response).unwrap_or(Value::String(r2.response)), "flightSummary": flight.summary }))
        }
        "heav3ns_flight_test" => {
            let _hb = progress.spawn_heartbeat("Running Agent Flight Test suite (FT-01..FT-05)", Duration::from_secs(DEFAULT_MCP_HEARTBEAT_SECS), cancel.clone());
            let report = run_agent_flight_test().await;
            let failed = report.summary.failed > 0;
            (serde_json::to_value(report).unwrap_or_else(|_| json!({})), failed)
        }
        "heav3ns_receipts" => {
            let last_only = args.get("lastOnly").and_then(Value::as_bool).unwrap_or(false);
            if last_only { ok(serde_json::to_value(ctx.engine.latest_receipt()).unwrap_or(Value::Null)) }
            else { ok(serde_json::to_value(ctx.engine.receipts_snapshot()).unwrap_or_else(|_| json!([]))) }
        }
        "heav3ns_doctor" => {
            let _hb = progress.spawn_heartbeat("Running 5-pillar native MEOW-JOY workspace doctor", Duration::from_secs(DEFAULT_MCP_HEARTBEAT_SECS), cancel.clone());
            let root = ctx.engine.workspace_root().to_path_buf();
            let joy = ctx.engine.joy_engine();
            let mut m = Map::new();
            m.insert("action".to_string(), json!("doctor"));
            match tokio::task::spawn_blocking(move || dispatch_meow_joy_tool(&m, &root, joy.as_ref())).await {
                Ok(Ok((val, is_err))) => (val, is_err),
                Ok(Err(e)) => err(e),
                Err(e) => err(format!("doctor task failed: {e}")),
            }
        }
        "heav3ns_bots_list"
        | "heav3ns_bot_create"
        | "heav3ns_bot_pause"
        | "heav3ns_bot_delete"
        | "heav3ns_bot_thread"
        | "heav3ns_bot_enqueue_job"
        | "heav3ns_bot_routine_create" => handle_mcp_bot_mgmt(ctx, name, args),
        "heav3ns_bot_chat" => handle_mcp_bot_chat(ctx, args, cancel, progress).await,
        "heav3ns_kanban_snapshot"
        | "heav3ns_kanban_move"
        | "heav3ns_gui_override"
        | "heav3ns_provide_form_field"
        | "heav3ns_sweep_cua_media"
        | "heav3ns_blackboard_snapshot"
        | "heav3ns_autopilot_status"
        | "heav3ns_autopilot_control"
        | "heav3ns_orchestration_reconcile"
        | "heav3ns_firewall_status" => handle_mcp_autopilot_and_ops(ctx, name, args),
        "heav3ns_run_tool" => handle_mcp_run_tool(ctx, args, cancel, MCP_READ_ONLY_INSPECTION_TOOLS).await,
        _ => err(format!("Unknown MCP tool '{name}'")),
    }
}

#[cfg(test)]
mod tests {
    use super::{build_status_snapshot, call_mcp_tool, McpContext};
    use crate::core::bot_runtime_pool::BotRuntimePool;
    use crate::core::engine::AgentEngine;
    use crate::domain::types::overlay_types::OverlaySessionState;
    use crate::domain::types::runtime::CancellationToken;
    use crate::plumbing::hash_and_math::now_ms;
    use crate::ui::mcp_transport::McpTransportStats;
    use serde_json::json;
    use std::sync::{Arc, Mutex};
    use tokio::sync::Notify;

    #[tokio::test]
    async fn bots_first_blocks_browser_bypass_with_structured_delegation_and_isolates_media() {
        let dir = std::env::temp_dir().join(format!("heav3ns-mcp-delegation-{}", now_ms()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let engine = Arc::new(AgentEngine::with_defaults(&dir));
        let ctx = McpContext {
            bot_pool: Arc::new(BotRuntimePool::new(Arc::clone(&engine))),
            engine,
            overlay_state: Arc::new(Mutex::new(OverlaySessionState::default())),
            worker_wake: Arc::new(Notify::new()),
            transport_stats: Arc::new(McpTransportStats::default()),
            local_only: true,
            allow_direct_tools: false,
        };
        let status = build_status_snapshot(&ctx);
        assert_eq!(status["workspaceIsolated"], true);
        let media = status["runtimeMediaDir"].as_str().unwrap_or("");
        assert!(!media.starts_with(&dir.display().to_string()), "runtimeMediaDir leaked into workspace: {media}");
        assert!(!dir.join(".heav3ns").exists(), "status must not create workspace .heav3ns/");

        let (payload, is_err) = call_mcp_tool(
            &ctx,
            "heav3ns_run_tool",
            &json!({ "name": "browser_use", "args": { "action": "snapshot" } }),
            &CancellationToken::new(),
        )
        .await;
        assert!(is_err, "direct browser_use must be blocked in bots_first mode");
        assert_eq!(payload["errorCode"], "DELEGATION_REQUIRED");
        assert_eq!(payload["blockedTool"], "browser_use");
        assert_eq!(payload["recommendedDelegation"]["tool"], "heav3ns_delegate");
        assert_eq!(payload["recommendedDelegation"]["arguments"]["botId"], "desktop-automator");
        assert_eq!(payload["recommendedDelegation"]["arguments"]["requiresGui"], true);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
