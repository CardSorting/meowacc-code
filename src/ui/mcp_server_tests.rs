// [LAYER: UI]
//! Adversarial stream-resilience, ABA-safety, protocol, and boundary tests for the native MCP server.

use crate::core::bot_runtime_pool::BotRuntimePool;
use crate::core::engine::AgentEngine;
use crate::domain::types::overlay_types::OverlaySessionState;
use crate::domain::types::runtime::CancellationToken;
use crate::plumbing::hash_and_math::now_ms;
use crate::ui::mcp_server::{format_mcp_tool_response, handle_mcp_message, serve_mcp_streams};
use crate::ui::mcp_state::{
    canonical_id_key, InFlightRegistry, McpLifecycle, McpServerState, RegisterError,
};
use crate::ui::mcp_tools::{redact_json_secrets, truncate_utf8_bytes, McpContext};
use crate::ui::mcp_transport::{
    McpFrameWriter, McpStreamReader, McpTransportStats, ReadFrameOutcome,
    MAX_CONSECUTIVE_FRAME_ERRORS,
};
use serde_json::json;
use std::io::{self, Write};
use std::sync::{Arc, Mutex};
use tokio::io::{BufReader, AsyncWriteExt};
use tokio::sync::Notify;

fn test_env() -> (Arc<McpContext>, Arc<McpServerState>, std::path::PathBuf) {
    static NEXT_TEST_DIR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = NEXT_TEST_DIR.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("heav3ns-mcp-zenith-{}-{seq}", now_ms()));
    let _ = std::fs::create_dir_all(&dir);
    let engine = Arc::new(AgentEngine::with_defaults(&dir));
    let ctx = Arc::new(McpContext {
        bot_pool: Arc::new(BotRuntimePool::new(Arc::clone(&engine))),
        engine,
        overlay_state: Arc::new(Mutex::new(OverlaySessionState::default())),
        worker_wake: Arc::new(Notify::new()),
        transport_stats: Arc::new(McpTransportStats::default()),
        local_only: true,
        allow_direct_tools: false,
    });
    (ctx, Arc::new(McpServerState::default()), dir)
}

#[derive(Clone, Default)]
struct SharedBuf(Arc<Mutex<Vec<u8>>>);
impl SharedBuf {
    fn parsed_frames(&self) -> Vec<serde_json::Value> {
        String::from_utf8(self.0.lock().unwrap().clone())
            .unwrap()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    async fn wait_for_frame_id(&self, target_id: u64, timeout: std::time::Duration) -> Vec<serde_json::Value> {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            let frames = self.parsed_frames();
            if frames.iter().any(|v| v.get("id") == Some(&json!(target_id))) {
                return frames;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "timed out waiting for MCP frame id={target_id}"
            );
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    }
}
impl Write for SharedBuf {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}

struct BrokenPipeSink;
impl Write for BrokenPipeSink {
    fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
        Err(io::Error::new(io::ErrorKind::BrokenPipe, "pipe closed"))
    }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}

#[tokio::test]
async fn stream_reader_handles_bom_crlf_nul_utf8_and_oversized_recovery() {
    let stats = Arc::new(McpTransportStats::default());
    let payload = b"\xef\xbb\xbf{\"ok\":\"\xf0\x9f\x9a\x80\"}\r\nbad\x00nul\n\xff\xfe\n123456789012345678901234567890\n{\"recovered\":true}\n";
    let mut reader = McpStreamReader::new(BufReader::new(&payload[..]), 24, Arc::clone(&stats));

    match reader.read_next().await {
        ReadFrameOutcome::Frame(s) => assert_eq!(s, "{\"ok\":\"🚀\"}"),
        other => panic!("expected first BOM+CRLF frame, got {other:?}"),
    }
    assert!(matches!(reader.read_next().await, ReadFrameOutcome::Malformed { oversized: false, .. }));
    assert!(matches!(reader.read_next().await, ReadFrameOutcome::Malformed { oversized: false, .. }));
    assert!(matches!(reader.read_next().await, ReadFrameOutcome::Malformed { oversized: true, .. }));
    match reader.read_next().await {
        ReadFrameOutcome::Frame(s) => assert_eq!(s, "{\"recovered\":true}"),
        other => panic!("expected recovery frame, got {other:?}"),
    }
    assert!(matches!(reader.read_next().await, ReadFrameOutcome::Eof));
    let snap = stats.snapshot();
    assert_eq!(snap.frames_read, 2);
    assert_eq!(snap.oversized_drops, 1);
    assert_eq!(snap.parse_errors, 3);
    assert_eq!(snap.consecutive_errors, 0);
}

#[tokio::test]
async fn stream_reader_trips_consecutive_error_circuit_and_writer_latches_broken_pipe() {
    let stats = Arc::new(McpTransportStats::default());
    let mut garbage = Vec::new();
    for _ in 0..MAX_CONSECUTIVE_FRAME_ERRORS { garbage.extend_from_slice(b"\x00bad\n"); }
    let mut reader = McpStreamReader::new(BufReader::new(&garbage[..]), 1024, Arc::clone(&stats));
    for _ in 0..MAX_CONSECUTIVE_FRAME_ERRORS {
        let _ = reader.read_next().await;
    }
    assert!(stats.is_circuit_tripped());

    let w_stats = Arc::new(McpTransportStats::default());
    let shutdown = CancellationToken::new();
    let writer = McpFrameWriter::new(BrokenPipeSink, 1024, Arc::clone(&w_stats), shutdown.clone());
    assert!(!writer.write_frame(&json!({ "jsonrpc": "2.0", "id": 1, "result": {} })));
    assert!(w_stats.is_broken());
    assert!(shutdown.is_cancelled());

    // Oversized outbound frame emits compact -32004 error instead of corrupting stream.
    let buf = SharedBuf::default();
    let cap_stats = Arc::new(McpTransportStats::default());
    let cap_writer = McpFrameWriter::new(buf.clone(), 120, cap_stats, CancellationToken::new());
    assert!(cap_writer.write_frame(&json!({ "jsonrpc": "2.0", "id": 7, "result": "x".repeat(500) })));
    let written = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(written.trim()).unwrap();
    assert_eq!(parsed["error"]["code"], -32004);
    assert_eq!(parsed["id"], 7);
}

#[tokio::test]
async fn inflight_registry_prevents_duplicate_ids_and_aba_drop() {
    let reg = Arc::new(InFlightRegistry::default());
    let tok1 = CancellationToken::new();
    let g1 = reg.try_register("i:7".to_string(), tok1.clone()).unwrap();
    assert_eq!(reg.try_register("i:7".to_string(), CancellationToken::new()).err(), Some(RegisterError::DuplicateId));
    assert!(reg.cancel("i:7"));
    assert!(tok1.is_cancelled());
    drop(g1);
    assert_eq!(reg.len(), 0);

    // Re-registering same ID creates a distinct generation; stale remove_if_gen cannot erase it.
    let tok2 = CancellationToken::new();
    let g2 = reg.try_register("i:7".to_string(), tok2.clone()).unwrap();
    reg.remove_if_gen("i:7", 1);
    assert_eq!(reg.len(), 1);
    assert!(!tok2.is_cancelled());
    drop(g2);
    assert_eq!(reg.len(), 0);
    assert_eq!(canonical_id_key(&json!(42)), "i:42");
    assert_eq!(canonical_id_key(&json!("42")), "s:42");
}

#[tokio::test]
async fn mcp_lifecycle_guards_truncation_no_duplication_and_duplex_stream() {
    let (ctx, state, dir) = test_env();
    let cancel = CancellationToken::new();

    // Reject non-object, missing jsonrpc, invalid id, invalid params, pre-init calls.
    assert_eq!(handle_mcp_message(&ctx, &state, &json!(["batch"]), &cancel).await.unwrap()["error"]["code"], -32600);
    assert_eq!(handle_mcp_message(&ctx, &state, &json!({ "id": 1, "method": "ping" }), &cancel).await.unwrap()["error"]["code"], -32600);
    assert_eq!(handle_mcp_message(&ctx, &state, &json!({ "jsonrpc": "2.0", "id": true, "method": "ping" }), &cancel).await.unwrap()["error"]["code"], -32600);
    assert_eq!(handle_mcp_message(&ctx, &state, &json!({ "jsonrpc": "2.0", "id": 1, "method": "ping", "params": [1] }), &cancel).await.unwrap()["error"]["code"], -32602);
    assert_eq!(handle_mcp_message(&ctx, &state, &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }), &cancel).await.unwrap()["error"]["code"], -32002);

    // Initialize + double-init rejection + Ready transition.
    let init = handle_mcp_message(&ctx, &state, &json!({
        "jsonrpc": "2.0", "id": 3, "method": "initialize",
        "params": { "protocolVersion": "2024-11-05", "clientInfo": { "name": "test-host", "version": "1.0" } }
    }), &cancel).await.unwrap();
    assert_eq!(init["result"]["protocolVersion"], "2024-11-05");
    assert!(init["result"]["instructions"].as_str().unwrap().contains("heav3ns_delegate"));
    assert_eq!(state.lifecycle.phase(), McpLifecycle::Initializing);
    assert_eq!(handle_mcp_message(&ctx, &state, &json!({ "jsonrpc": "2.0", "id": 4, "method": "initialize" }), &cancel).await.unwrap()["error"]["code"], -32600);
    assert!(handle_mcp_message(&ctx, &state, &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }), &cancel).await.is_none());
    assert_eq!(state.lifecycle.phase(), McpLifecycle::Ready);

    // Verify 29 annotated tools with heav3ns_delegate FIRST and heav3ns_run_tool LAST.
    let tools = handle_mcp_message(&ctx, &state, &json!({ "jsonrpc": "2.0", "id": "t1", "method": "tools/list" }), &cancel).await.unwrap()["result"]["tools"].clone();
    let arr = tools.as_array().unwrap();
    assert_eq!(arr.len(), 29);
    assert_eq!(arr[0]["name"], "heav3ns_delegate");
    assert_eq!(arr[1]["name"], "heav3ns_wait_for_bots");
    assert_eq!(arr.last().unwrap()["name"], "heav3ns_run_tool");

    // Mutating, meta-executor, and multiplexed tools are all fail-closed by default allowlist.
    for blocked_tool in ["write_file", "run_command", "execute_tools", "meow_joy", "workspace_hygiene", "queue_control", "skill_forge", "bot_coordinate"] {
        let br = handle_mcp_message(&ctx, &state, &json!({
            "jsonrpc": "2.0", "id": 8, "method": "tools/call",
            "params": { "name": "heav3ns_run_tool", "arguments": { "name": blocked_tool, "args": {} } }
        }), &cancel).await.unwrap();
        assert_eq!(br["result"]["isError"], true, "{blocked_tool}");
        let msg = br["result"]["structuredContent"]["error"].as_str().unwrap();
        assert!(msg.contains("DIRECT_TOOL_BYPASS_BLOCKED") && msg.contains("heav3ns_delegate"), "{blocked_tool}: {msg}");
    }
    assert_eq!(ctx.transport_stats.snapshot().direct_bypass_blocks, 8);

    // Read-only inspection still works without bypass flag.
    let ro = handle_mcp_message(&ctx, &state, &json!({
        "jsonrpc": "2.0", "id": 8, "method": "tools/call",
        "params": { "name": "heav3ns_run_tool", "arguments": { "name": "list_dir", "args": { "path": "." } } }
    }), &cancel).await.unwrap();
    assert_eq!(ro["result"]["isError"], false);

    // Sensitive & nonexistent workspace paths are refused cleanly.
    for bad_path in ["/definitely/missing/dir/xyz", "/", "/etc"] {
        let bad_ws = handle_mcp_message(&ctx, &state, &json!({
            "jsonrpc": "2.0", "id": 8, "method": "tools/call",
            "params": { "name": "heav3ns_delegate", "arguments": { "objective": "Do work", "workspacePath": bad_path } }
        }), &cancel).await.unwrap();
        assert_eq!(bad_ws["result"]["isError"], true, "{bad_path}");
    }

    // Autopilot delegation coalesces identical active objectives; specialist checks BOT_PAUSED & idempotency.
    let ap1 = handle_mcp_message(&ctx, &state, &json!({
        "jsonrpc": "2.0", "id": 8, "method": "tools/call",
        "params": { "name": "heav3ns_delegate", "arguments": { "objective": "Ship feature X", "workspacePath": dir.to_string_lossy() } }
    }), &cancel).await.unwrap();
    let ap2 = handle_mcp_message(&ctx, &state, &json!({
        "jsonrpc": "2.0", "id": 8, "method": "tools/call",
        "params": { "name": "heav3ns_delegate", "arguments": { "objective": "Ship feature X", "workspacePath": dir.to_string_lossy() } }
    }), &cancel).await.unwrap();
    assert_eq!(ap1["result"]["structuredContent"]["coalesced"], false);
    assert_eq!(ap2["result"]["structuredContent"]["coalesced"], true);
    assert_eq!(ap1["result"]["structuredContent"]["missionId"], ap2["result"]["structuredContent"]["missionId"]);

    let _ = handle_mcp_message(&ctx, &state, &json!({
        "jsonrpc": "2.0", "id": 8, "method": "tools/call",
        "params": { "name": "heav3ns_bot_pause", "arguments": { "botId": "code-architect", "paused": true } }
    }), &cancel).await.unwrap();
    let paused_del = handle_mcp_message(&ctx, &state, &json!({
        "jsonrpc": "2.0", "id": 8, "method": "tools/call",
        "params": { "name": "heav3ns_delegate", "arguments": { "objective": "Audit repo", "mode": "specialist", "botId": "code-architect" } }
    }), &cancel).await.unwrap();
    assert!(paused_del["result"]["structuredContent"]["error"].as_str().unwrap().contains("BOT_PAUSED"));
    let paused_chat = handle_mcp_message(&ctx, &state, &json!({
        "jsonrpc": "2.0", "id": 8, "method": "tools/call",
        "params": { "name": "heav3ns_bot_chat", "arguments": { "botId": "code-architect", "prompt": "hi" } }
    }), &cancel).await.unwrap();
    assert!(paused_chat["result"]["structuredContent"]["error"].as_str().unwrap().contains("BOT_PAUSED"));
    let _ = handle_mcp_message(&ctx, &state, &json!({
        "jsonrpc": "2.0", "id": 8, "method": "tools/call",
        "params": { "name": "heav3ns_bot_pause", "arguments": { "botId": "code-architect", "paused": false } }
    }), &cancel).await.unwrap();

    // wait_for_bots fails fast on unknown IDs instead of sleeping for timeoutSeconds.
    let t0 = std::time::Instant::now();
    let wait_missing = handle_mcp_message(&ctx, &state, &json!({
        "jsonrpc": "2.0", "id": 8, "method": "tools/call",
        "params": { "name": "heav3ns_wait_for_bots", "arguments": { "missionId": "missing", "timeoutSeconds": 30, "pollIntervalMs": 500 } }
    }), &cancel).await.unwrap();
    assert_eq!(wait_missing["result"]["isError"], true);
    assert_eq!(wait_missing["result"]["structuredContent"]["verdict"], "not_found");
    assert!(t0.elapsed() < std::time::Duration::from_secs(2));
    let deny = handle_mcp_message(&ctx, &state, &json!({
        "jsonrpc": "2.0", "id": 9, "method": "tools/call",
        "params": { "name": "heav3ns_bot_enqueue_job", "arguments": { "botId": "code-architect", "prompt": "click", "requiresGui": true } }
    }), &cancel).await.unwrap();
    assert_eq!(deny["result"]["isError"], true);
    let tel = handle_mcp_message(&ctx, &state, &json!({ "jsonrpc": "2.0", "id": 10, "method": "resources/read", "params": { "uri": "heav3ns://telemetry" } }), &cancel).await.unwrap();
    assert!(tel["result"]["contents"][0]["text"].as_str().unwrap().contains("test-host"));

    let big_resp = format_mcp_tool_response(json!(99), json!({ "data": "a".repeat(2000) }), false, 200);
    assert_eq!(big_resp["result"]["structuredContent"]["truncated"], true);
    assert!(big_resp["result"]["structuredContent"].get("preview").is_none());
    assert!(redact_json_secrets(&json!({ "k": "Bearer sk-live-1234567890abcdefghij" }))["k"].as_str().unwrap() != "Bearer sk-live-1234567890abcdefghij");
    assert!(truncate_utf8_bytes("hello 🚀 world", 8).1);

    // Full async duplex stream pump test (Content-Length hint, init, ping, resources, clean EOF).
    let (mut client_w, server_r) = tokio::io::duplex(8192);
    let out_buf = SharedBuf::default();
    let (ctx2, st2, dir2) = test_env();
    let pump = tokio::spawn(serve_mcp_streams(BufReader::new(server_r), out_buf.clone(), ctx2, st2, CancellationToken::new()));
    for l in [
        "Content-Length: 10\n",
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-03-26\"}}\n",
        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n",
    ] {
        client_w.write_all(l.as_bytes()).await.unwrap();
    }
    client_w.shutdown().await.unwrap();
    pump.await.unwrap();
    let lines: Vec<serde_json::Value> = String::from_utf8(out_buf.0.lock().unwrap().clone()).unwrap()
        .lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines.len(), 3);
    assert!(lines[0]["error"]["message"].as_str().unwrap().contains("newline-delimited JSON"));
    assert_eq!(lines[1]["id"], 1);
    assert_eq!(lines[2]["id"], 2);

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}

#[tokio::test]
async fn mcp_streaming_progress_logging_delta_wait_and_live_activity_resource() {
    use crate::core::orchestration_governor::classify_job_liveness;
    use crate::domain::types::progress::{EngineProgressEvent, EngineProgressPhase, EngineProgressStatus};
    use crate::ui::mcp_state::McpLogLevel;

    // 1. Verify deterministic liveness classification thresholds.
    assert_eq!(classify_job_liveness(1_500, 300_000), "active_progressing");
    assert_eq!(classify_job_liveness(45_000, 300_000), "thinking_or_waiting_llm");
    assert_eq!(classify_job_liveness(150_000, 300_000), "slow_warning");
    assert_eq!(classify_job_liveness(300_000, 300_000), "idle_stalled");

    // 2. Verify live duplex streaming: capabilities.logging, logging/setLevel, notifications/progress
    //    with monotonic progress + secret redaction, returnOnChange instant delta wakeup, and heav3ns://activity.
    let (mut client_w, server_r) = tokio::io::duplex(32_768);
    let out_buf = SharedBuf::default();
    let (ctx, st, dir) = test_env();
    let ctx_bg = Arc::clone(&ctx);
    let pump = tokio::spawn(serve_mcp_streams(
        BufReader::new(server_r),
        out_buf.clone(),
        Arc::clone(&ctx),
        Arc::clone(&st),
        CancellationToken::new(),
    ));

    // Initialize + setLevel + delegate a mission.
    let init_req = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-03-26\"}}\n";
    let init_notif = "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n";
    let bad_level = "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"logging/setLevel\",\"params\":{\"level\":\"bogus\"}}\n";
    let ok_level = "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"logging/setLevel\",\"params\":{\"level\":\"info\"}}\n";
    let delegate = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{{\"name\":\"heav3ns_delegate\",\"arguments\":{{\"objective\":\"Ship responsive UX\",\"workspacePath\":\"{}\"}}}}}}\n",
        dir.to_string_lossy()
    );
    for line in [init_req, init_notif, bad_level, ok_level, &delegate] {
        client_w.write_all(line.as_bytes()).await.unwrap();
    }

    // Extract missionId & initial stateFingerprint from delegate response via deterministic poll, then simulate a live bot
    // recording real progress into a returnOnChange=true wait_for_bots call with progressToken.
    let snap_before = out_buf.wait_for_frame_id(4, std::time::Duration::from_secs(5)).await;
    let init_resp = snap_before.iter().find(|v| v.get("id") == Some(&json!(1))).unwrap();
    assert!(init_resp["result"]["capabilities"].get("logging").is_some(), "initialize must advertise logging capability");
    let bad_lv_resp = snap_before.iter().find(|v| v.get("id") == Some(&json!(2))).unwrap();
    assert_eq!(bad_lv_resp["error"]["code"], -32602);
    assert_eq!(st.log_level(), McpLogLevel::Info);

    let del_resp = snap_before.iter().find(|v| v.get("id") == Some(&json!(4))).unwrap();
    let mission_id = del_resp["result"]["structuredContent"]["missionId"].as_str().unwrap().to_string();
    let job_id = del_resp["result"]["structuredContent"]["jobId"].as_str().unwrap().to_string();
    let init_fp = del_resp["result"]["structuredContent"]["stateFingerprint"].as_str().unwrap().to_string();
    assert!(init_fp.starts_with("fp-"));

    // Spawn a simulated live bot run that records an EngineProgressEvent with a secret-like string 100ms later.
    let sim_jid = job_id.clone();
    let sim_task = tokio::spawn(async move {
        let gov = ctx_bg.engine.bot_dispatcher().governor();
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let tok = CancellationToken::new();
        gov.register_live_run(&sim_jid, "code-architect", false, tok);
        gov.record_live_progress_event(
            &sim_jid,
            &EngineProgressEvent {
                activity_id: "act-1".to_string(),
                phase: EngineProgressPhase::Tool,
                status: EngineProgressStatus::InProgress,
                message: "Running edit_file".to_string(),
                detail: Some("src/app.rs with Bearer sk-live-1234567890abcdefghij".to_string()),
                timestamp: now_ms(),
                elapsed_ms: Some(100),
                sequence: 1,
                metadata: None,
            },
        );
    });

    let wait_call = json!({
        "jsonrpc": "2.0",
        "id": 5,
        "method": "tools/call",
        "params": {
            "name": "heav3ns_wait_for_bots",
            "_meta": { "progressToken": "tok-wait-5" },
            "arguments": {
                "missionId": mission_id,
                "timeoutSeconds": 10,
                "pollIntervalMs": 100,
                "heartbeatSeconds": 1,
                "returnOnChange": true,
                "coalesceMs": 0,
                "sinceFingerprint": init_fp
            }
        }
    });
    let act_read = json!({
        "jsonrpc": "2.0",
        "id": 6,
        "method": "resources/read",
        "params": { "uri": "heav3ns://activity" }
    });
    let res_list = json!({ "jsonrpc": "2.0", "id": 7, "method": "resources/list" });
    let t_wait = std::time::Instant::now();
    client_w.write_all(format!("{wait_call}\n").as_bytes()).await.unwrap();
    sim_task.await.unwrap();
    let _ = out_buf.wait_for_frame_id(5, std::time::Duration::from_secs(5)).await;
    client_w.write_all(format!("{act_read}\n{res_list}\n").as_bytes()).await.unwrap();
    client_w.shutdown().await.unwrap();
    pump.await.unwrap();

    // Must wake up rapidly on change (well under the 10s timeout!).
    assert!(t_wait.elapsed() < std::time::Duration::from_secs(4));

    let all_frames: Vec<serde_json::Value> = String::from_utf8(out_buf.0.lock().unwrap().clone())
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();

    // Verify notifications/progress & notifications/message were emitted with monotonic progress and secret redaction.
    let prog_frames: Vec<&serde_json::Value> = all_frames
        .iter()
        .filter(|f| f.get("method").and_then(|v| v.as_str()) == Some("notifications/progress"))
        .collect();
    assert!(!prog_frames.is_empty(), "expected at least 1 notifications/progress frame");
    let mut prev_p = 0u64;
    for pf in &prog_frames {
        assert_eq!(pf["params"]["progressToken"], "tok-wait-5");
        let p = pf["params"]["progress"].as_u64().unwrap();
        assert!(p > prev_p, "progress must be strictly monotonic");
        prev_p = p;
        assert!(!pf["params"]["message"].as_str().unwrap().contains("sk-live-1234567890abcdefghij"));
    }
    let log_frames: Vec<&serde_json::Value> = all_frames
        .iter()
        .filter(|f| f.get("method").and_then(|v| v.as_str()) == Some("notifications/message"))
        .collect();
    assert!(!log_frames.is_empty(), "expected notifications/message log frames");

    // Verify wait_for_bots returned verdict='progress_update' with live activity and updated stateFingerprint.
    let wait_resp = all_frames.iter().find(|v| v.get("id") == Some(&json!(5))).unwrap();
    let sc = &wait_resp["result"]["structuredContent"];
    assert_eq!(sc["verdict"], "progress_update");
    assert_eq!(sc["changed"], true);
    assert_ne!(sc["stateFingerprint"], init_fp);
    assert_eq!(sc["liveness"]["state"], "active_progressing");
    assert_eq!(sc["liveness"]["healthy"], true);
    assert_eq!(sc["liveness"]["activeWorkerCount"], 1);
    let act_text = sc["liveness"]["activeWorkers"][0]["lastActivity"].as_str().unwrap();
    assert!(act_text.contains("edit_file"), "expected live tool activity, got: {act_text}");
    assert!(!act_text.contains("sk-live-1234567890abcdefghij"), "live activity must redact secrets");

    // Verify heav3ns://activity resource is listed (7 total) and readable.
    let rl_resp = all_frames.iter().find(|v| v.get("id") == Some(&json!(7))).unwrap();
    assert_eq!(rl_resp["result"]["resources"].as_array().unwrap().len(), 7);
    let act_resp = all_frames.iter().find(|v| v.get("id") == Some(&json!(6))).unwrap();
    let act_body = act_resp["result"]["contents"][0]["text"].as_str().unwrap();
    assert!(act_body.contains("active_progressing") && act_body.contains("edit_file"));

    // Verify lock-free transport stats counted notifications and delta wakeup.
    let ts = ctx.transport_stats.snapshot();
    assert!(ts.progress_notifications_sent >= 1);
    assert!(ts.log_notifications_sent >= 1);
    assert!(ts.wait_delta_wakeups >= 1);

    let _ = std::fs::remove_dir_all(&dir);
}

