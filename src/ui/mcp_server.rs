// [LAYER: UI]
//! Hardened Native MCP Server (`heav3ns-micro mcp` / `--mcp`), JSON-RPC 2.0 over stdio.
//! Composes modular resilience layers:
//! - `mcp_transport`: BOM/CRLF/NUL-safe bounded `McpStreamReader`, broken-pipe-latching `McpFrameWriter`, `McpTransportStats`.
//! - `mcp_state`: strict `parse_jsonrpc_envelope`, `McpLifecycleState` gate, ABA-safe `InFlightRegistry`.
//! - `mcp_resources`: live `heav3ns://*` resources (including `heav3ns://telemetry`) and prompt templates.
//! - `mcp_tools`: 25 annotated headless controls with redaction, caps, timeouts, and cancellation.

use crate::core::bot_runtime_pool::BotRuntimePool;
use crate::core::engine::AgentEngine;
use crate::domain::types::overlay_types::OverlaySessionState;
use crate::domain::types::runtime::CancellationToken;
use crate::plumbing::hash_and_math::fnv1a_32;
use crate::ui::bot_worker_loop::{spawn_bot_worker_loop, BotWorkerContext};
use crate::ui::mcp_progress::{spawn_resource_subscription_watcher, McpCallProgress, McpNotificationSink};
use crate::ui::mcp_resources::{get_prompt, is_known_resource_uri, list_prompts, list_resources, read_resource};
use crate::ui::mcp_state::{canonical_id_key, is_valid_rpc_id, parse_jsonrpc_envelope, rpc_err, rpc_ok, McpLogLevel, McpServerState, ParsedMcpFrame, RegisterError, MAX_INFLIGHT_MCP_REQUESTS};
use crate::ui::mcp_tools::{call_mcp_tool_with_progress, list_mcp_tools, truncate_utf8_bytes, McpContext, MAX_MCP_TOOL_OUTPUT_BYTES};
use crate::ui::mcp_transport::{
    McpAsyncFrameDispatcher, McpFrameWriter, McpStreamReader, McpTransportStats, ReadFrameOutcome,
    MAX_MCP_FRAME_BYTES,
};
use serde_json::{json, Value};
use std::io;
use std::sync::atomic::AtomicI64;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufRead, BufReader};
use tokio::sync::{Notify, Semaphore};
use tokio::task::JoinSet;

/// Builds a bounded MCP `tools/call` response without duplicating payload bytes on truncation.
pub fn format_mcp_tool_response(id: Value, payload: Value, is_error: bool, max_bytes: usize) -> Value {
    let raw_text = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| payload.to_string());
    let (text, was_truncated) = truncate_utf8_bytes(&raw_text, max_bytes);
    let structured = if was_truncated {
        json!({ "truncated": true, "originalBytes": raw_text.len(), "limitBytes": max_bytes, "isError": is_error })
    } else {
        payload
    };
    rpc_ok(
        id,
        json!({ "content": [{ "type": "text", "text": text }], "structuredContent": structured, "isError": is_error }),
    )
}

/// Validates JSON-RPC 2.0 envelope and dispatches one MCP message (`None` for notifications).
pub async fn handle_mcp_message(
    ctx: &McpContext,
    state: &Arc<McpServerState>,
    msg: &Value,
    cancel: &CancellationToken,
) -> Option<Value> {
    handle_mcp_message_with_sink(ctx, state, msg, cancel, None).await
}

/// Dispatches one MCP message with an optional live notification sink for streaming
/// `notifications/progress` and `notifications/message` frames while long-running tools execute.
pub async fn handle_mcp_message_with_sink(
    ctx: &McpContext,
    state: &Arc<McpServerState>,
    msg: &Value,
    cancel: &CancellationToken,
    sink: Option<McpNotificationSink>,
) -> Option<Value> {
    let (id, method, params) = match parse_jsonrpc_envelope(msg) {
        ParsedMcpFrame::Invalid { error_response } => return Some(error_response),
        ParsedMcpFrame::Notification { method, params } => {
            match method.as_str() {
                "notifications/initialized" => state.lifecycle.mark_ready(),
                "notifications/cancelled" => {
                    if let Some(rid) = params.get("requestId") {
                        let key = canonical_id_key(rid);
                        if !key.is_empty() && state.inflight.cancel(&key) {
                            ctx.transport_stats.record_cancelled();
                        }
                    }
                }
                _ => {}
            }
            return None;
        }
        ParsedMcpFrame::Request { id, method, params } => (id, method, params),
    };

    if method == "ping" {
        return Some(rpc_ok(id, json!({})));
    }
    if method == "initialize" {
        return match state.lifecycle.negotiate_and_begin(
            params.get("protocolVersion").and_then(Value::as_str),
            params.get("clientInfo"),
        ) {
            Ok(version) => Some(rpc_ok(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": {
                        "tools": { "listChanged": false },
                        "resources": { "subscribe": true, "listChanged": false },
                        "prompts": { "listChanged": false },
                        "logging": {}
                    },
                    "serverInfo": { "name": "heav3ns-micro", "version": env!("CARGO_PKG_VERSION") },
                    "instructions": "HEAV3NS-MICRO is a multi-bot orchestration runtime (MAJO/ceo-parent -> project-manager -> specialists [code-architect, desktop-automator, editorial-director, game-asset-creator, game-director, general-operator, looping-engineer, ops-watchdog] -> arbiter). ALWAYS delegate execution to the bot harness using `heav3ns_delegate` (mode='autopilot' for multi-step engineering missions, or mode='specialist' with botId='desktop-automator' and requiresGui=true for browser/GUI automation, or botId='editorial-director' for a 6-pillar Director's Editorial Sweep & native `heav3ns_pass` / `editorial_audit` visual craft verification of books/PDFs/UI deliverables, or botId='game-director' for an 8-pillar Game Director Sweep & native `game_director_audit` GDD Bible, MDA, SDT/Flow/Kishotenketsu psychology, gameplay loop, Machinations economy & UX ergonomics verification, or botId='game-asset-creator' for tandem native `xai_native` + Google Flow (`https://flow.google.com`) + Flow Music (`https://www.flowmusic.app/`) game art/audio production & `game_asset_audit` verification) and monitor completion/escalations with `heav3ns_wait_for_bots`, `heav3ns_kanban_snapshot`, and `heav3ns_blackboard_snapshot`. NEVER brute-force mutating, shell, browser, or desktop actions yourself via `heav3ns_run_tool` or `--allow-direct-tools`: `heav3ns_run_tool` is strictly read-only inspection by default and returns structured `DELEGATION_REQUIRED` routing. RESPONSIVE FEEDBACK PROTOCOL: Pass `returnOnChange: true`, `sinceFingerprint`, `sinceActivitySeq`, `compact: true`, and `heartbeatSeconds: 3` on `heav3ns_wait_for_bots` (and/or `_meta.progressToken` + `resources/subscribe` on `heav3ns://activity`), then relay `statusBanner` and `activityDelta` on every `verdict == 'progress_update'`."
                }),
            )),
            Err(err_msg) => Some(rpc_err(id, -32600, err_msg)),
        };
    }

    if !state.lifecycle.is_initialized() {
        return Some(rpc_err(id, -32002, "Server not initialized: call 'initialize' first"));
    }

    Some(match method.as_str() {
        "logging/setLevel" => {
            let Some(level_raw) = params.get("level").and_then(Value::as_str) else {
                return Some(rpc_err(id, -32602, "logging/setLevel requires string 'level'"));
            };
            let Some(level) = McpLogLevel::from_mcp_str(level_raw) else {
                return Some(rpc_err(id, -32602, &format!("Invalid logging level '{level_raw}'; expected RFC 5424 level (debug..emergency)")));
            };
            state.set_log_level(level);
            rpc_ok(id, json!({}))
        }
        "tools/list" => rpc_ok(id, json!({ "tools": list_mcp_tools() })),
        "tools/call" => {
            let Some(tool_name) = params.get("name").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
                return Some(rpc_err(id, -32602, "tools/call requires non-empty 'name'"));
            };
            let tool_args = match params.get("arguments") {
                None => json!({}),
                Some(v) if v.is_object() => v.clone(),
                Some(_) => return Some(rpc_err(id, -32602, "tools/call 'arguments' must be a JSON object")),
            };
            let progress_token = params
                .get("_meta")
                .and_then(|m| m.get("progressToken"))
                .filter(|v| v.is_string() || v.is_number())
                .cloned();
            let progress = McpCallProgress::new(
                sink,
                progress_token,
                Arc::clone(&ctx.transport_stats),
                Arc::clone(state),
                tool_name,
            );
            let (payload, is_error) = call_mcp_tool_with_progress(ctx, tool_name, &tool_args, cancel, &progress).await;
            format_mcp_tool_response(id, payload, is_error, MAX_MCP_TOOL_OUTPUT_BYTES)
        }
        "resources/list" => rpc_ok(id, json!({ "resources": list_resources() })),
        "resources/read" => {
            let Some(uri) = params.get("uri").and_then(Value::as_str) else {
                return Some(rpc_err(id, -32602, "resources/read requires 'uri'"));
            };
            match read_resource(ctx, state, uri) {
                Some(res) => rpc_ok(id, res),
                None => rpc_err(id, -32002, &format!("Resource not found: {uri}")),
            }
        }
        "resources/subscribe" => {
            let Some(uri) = params.get("uri").and_then(Value::as_str) else {
                return Some(rpc_err(id, -32602, "resources/subscribe requires 'uri'"));
            };
            if !is_known_resource_uri(uri) {
                return Some(rpc_err(id, -32002, &format!("Resource not found: {uri}")));
            }
            state.subscriptions.subscribe(uri);
            rpc_ok(id, json!({}))
        }
        "resources/unsubscribe" => {
            let Some(uri) = params.get("uri").and_then(Value::as_str) else {
                return Some(rpc_err(id, -32602, "resources/unsubscribe requires 'uri'"));
            };
            state.subscriptions.unsubscribe(uri);
            rpc_ok(id, json!({}))
        }
        "prompts/list" => rpc_ok(id, json!({ "prompts": list_prompts() })),
        "prompts/get" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return Some(rpc_err(id, -32602, "prompts/get requires 'name'"));
            };
            match get_prompt(name, params.get("arguments").unwrap_or(&Value::Null)) {
                Some(res) => rpc_ok(id, res),
                None => rpc_err(id, -32602, &format!("Unknown prompt: {name}")),
            }
        }
        _ => rpc_err(id, -32601, &format!("Method not found: {method}")),
    })
}

/// Core stream pump parameterized over generic async reader & sync writer for hermetic fuzz/duplex testing.
pub async fn serve_mcp_streams<R, W>(
    reader_src: R,
    writer_sink: W,
    ctx: Arc<McpContext>,
    state: Arc<McpServerState>,
    shutdown: CancellationToken,
) where
    R: AsyncBufRead + Unpin,
    W: io::Write + Send + 'static,
{
    let raw_writer = McpFrameWriter::new(
        writer_sink,
        MAX_MCP_FRAME_BYTES,
        Arc::clone(&ctx.transport_stats),
        shutdown.clone(),
    );
    let writer = Arc::new(McpAsyncFrameDispatcher::spawn(
        raw_writer,
        Arc::clone(&ctx.transport_stats),
        shutdown.clone(),
    ));
    let mut reader = McpStreamReader::new(reader_src, MAX_MCP_FRAME_BYTES, Arc::clone(&ctx.transport_stats));
    let sem = Arc::new(Semaphore::new(MAX_INFLIGHT_MCP_REQUESTS));
    let mut tasks = JoinSet::new();
    let sub_writer = Arc::clone(&writer);
    let sub_sink: McpNotificationSink = Arc::new(move |frame| sub_writer.write_notification(frame));
    let sub_watcher = spawn_resource_subscription_watcher(
        Arc::clone(&ctx),
        Arc::clone(&state),
        sub_sink,
        shutdown.clone(),
    );

    loop {
        if shutdown.is_cancelled() || writer.is_broken_or_tripped() {
            break;
        }
        while tasks.try_join_next().is_some() {}
        let outcome = tokio::select! {
            biased;
            _ = shutdown.cancelled() => break,
            res = reader.read_next() => res,
        };
        let line = match outcome {
            ReadFrameOutcome::Frame(s) => s,
            ReadFrameOutcome::Blank => continue,
            ReadFrameOutcome::Eof => break,
            ReadFrameOutcome::Malformed { message, .. } => {
                if !writer.write_response(&rpc_err(Value::Null, -32700, &format!("Parse error: {message}"))) {
                    break;
                }
                if ctx.transport_stats.is_circuit_tripped() {
                    eprintln!("[heav3ns-mcp] consecutive malformed frame circuit tripped; closing stream");
                    break;
                }
                continue;
            }
            ReadFrameOutcome::FatalIo(e) => {
                eprintln!("[heav3ns-mcp] fatal stream read error: {e}");
                break;
            }
        };

        let parsed: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                ctx.transport_stats.record_parse_error();
                let hint = if line.starts_with("Content-Length:") {
                    " (MCP stdio uses newline-delimited JSON, not Content-Length headers)"
                } else {
                    ""
                };
                if !writer.write_response(&rpc_err(Value::Null, -32700, &format!("Parse error: {e}{hint}"))) {
                    break;
                }
                if ctx.transport_stats.is_circuit_tripped() {
                    eprintln!("[heav3ns-mcp] consecutive parse error circuit tripped; closing stream");
                    break;
                }
                continue;
            }
        };

        // Handle notifications, `ping`, `initialize`, `logging/setLevel`, and resource subscriptions inline so they never stall behind busy tool slots.
        let is_fast = parsed.as_object().is_some_and(|o| {
            o.get("id").is_none_or(Value::is_null)
                || matches!(
                    o.get("method").and_then(Value::as_str),
                    Some("ping" | "initialize" | "logging/setLevel" | "resources/subscribe" | "resources/unsubscribe")
                )
        });
        if is_fast {
            if let Some(resp) = handle_mcp_message_with_sink(&ctx, &state, &parsed, &shutdown, None).await {
                if !writer.write_response(&resp) { break; }
            }
            continue;
        }

        let Ok(permit) = Arc::clone(&sem).try_acquire_owned() else {
            ctx.transport_stats.record_overloaded();
            let id = parsed.get("id").filter(|v| is_valid_rpc_id(v)).cloned().unwrap_or(Value::Null);
            if !writer.write_response(&rpc_err(id, -32003, "Server overloaded: max in-flight MCP requests reached")) {
                break;
            }
            continue;
        };

        let req_cancel = CancellationToken::new();
        let key = parsed.get("id").map(canonical_id_key).unwrap_or_default();
        let guard = if !key.is_empty() {
            match state.inflight.try_register(key, req_cancel.clone()) {
                Ok(g) => Some(g),
                Err(RegisterError::DuplicateId) => {
                    ctx.transport_stats.record_duplicate_id();
                    let id = parsed.get("id").cloned().unwrap_or(Value::Null);
                    if !writer.write_response(&rpc_err(id, -32600, "Invalid Request: duplicate in-flight request id")) {
                        break;
                    }
                    continue;
                }
                Err(RegisterError::CapacityExceeded) => {
                    ctx.transport_stats.record_overloaded();
                    let id = parsed.get("id").cloned().unwrap_or(Value::Null);
                    if !writer.write_response(&rpc_err(id, -32003, "Server overloaded: cancellation registry full")) {
                        break;
                    }
                    continue;
                }
            }
        } else {
            None
        };

        let (ctx_c, state_c, writer_c) = (Arc::clone(&ctx), Arc::clone(&state), Arc::clone(&writer));
        tasks.spawn(async move {
            let _permit = permit;
            let guard = guard;
            let sink_writer = Arc::clone(&writer_c);
            let sink: McpNotificationSink = Arc::new(move |frame| sink_writer.write_notification(frame));
            if let Some(resp) = handle_mcp_message_with_sink(&ctx_c, &state_c, &parsed, &req_cancel, Some(sink)).await {
                // Per MCP 2025-03-26 cancellation semantics: suppress response frames for requests
                // explicitly cancelled via `notifications/cancelled` to prevent stdio pipe desync.
                let client_cancelled = guard.as_ref().is_some_and(crate::ui::mcp_state::InFlightGuard::was_client_cancelled);
                if !client_cancelled {
                    let _ = writer_c.write_response(&resp);
                }
            }
        });
    }

    shutdown.cancel();
    sub_watcher.abort();
    state.inflight.cancel_all();
    let _ = tokio::time::timeout(Duration::from_secs(2), async {
        while tasks.join_next().await.is_some() {}
    })
    .await;
    tasks.abort_all();
    writer.finish_and_join();
}

/// Runs the resilient native MCP JSON-RPC 2.0 server over stdio until EOF or broken pipe.
pub async fn run_mcp_server(engine: Arc<AgentEngine>, local_only: bool, allow_direct_tools: bool) {
    // Attach real local OS desktop (screencapture/AX/CGEvent) + live Chrome CDP browser bridges
    // so `desktop-automator`, `computer_use`, and `browser_use` operate against live macOS & Chrome.
    let _ = engine.attach_live_cua_bridges();
    // Sweep any dead-PID Active ghost jobs, orphaned locks, and zero-work cancelled missions from
    // prior SIGKILLed sessions BEFORE spawning the worker loop so dead jobs never re-run in duplicate.
    let _ = crate::core::orchestration_cohesion::reconcile_orchestration_state(&engine);
    let overlay_state = Arc::new(Mutex::new(OverlaySessionState::default()));
    let bot_pool = Arc::new(BotRuntimePool::new(Arc::clone(&engine)));
    let worker_wake = Arc::new(Notify::new());
    let transport_stats = Arc::new(McpTransportStats::default());
    let shutdown = CancellationToken::new();
    let root_bytes = engine.workspace_root().to_string_lossy().as_bytes().to_vec();
    let ws_id = format!("ws-{:08x}", fnv1a_32(&root_bytes));
    let sess_id = format!("mcp-{:08x}", fnv1a_32(&root_bytes));

    // Pass `stdout_lock: None` so autonomous worker events NEVER corrupt MCP JSON-RPC 2.0 stdout.
    let worker_task = spawn_bot_worker_loop(
        BotWorkerContext {
            engine: Arc::clone(&engine),
            bot_pool: Arc::clone(&bot_pool),
            overlay_state: Arc::clone(&overlay_state),
            stdout_lock: None,
            event_seq: Arc::new(AtomicI64::new(0)),
            ws_id,
            sess_id,
            wake: Arc::clone(&worker_wake),
        },
        shutdown.clone(),
    );

    let ctx = Arc::new(McpContext { engine, bot_pool, overlay_state, worker_wake, transport_stats, local_only, allow_direct_tools });
    let state = Arc::new(McpServerState::default());
    serve_mcp_streams(BufReader::new(tokio::io::stdin()), io::stdout(), ctx, state, shutdown).await;
    // Allow `spawn_bot_worker_loop` to drain & settle in-flight jobs as `WORKER_SHUTDOWN_CANCELLED`
    // so interrupted jobs NEVER leak as Active ghosts that re-run in duplicate on the next MCP start.
    let mut worker_task = worker_task;
    if tokio::time::timeout(Duration::from_secs(3), &mut worker_task)
        .await
        .is_err()
    {
        worker_task.abort();
    }
}
