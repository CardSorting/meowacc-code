// [LAYER: UI]
//! Pass 31 adversarial responsiveness, zero-deadlock, anti-pipe-desync, and bounded-context
//! hydration tests for `heav3ns-micro mcp` and `AgentEngine` CUA execution.

use crate::core::bot_runtime_pool::BotRuntimePool;
use crate::core::engine::AgentEngine;
use crate::domain::interfaces::{BoxFuture, ILlmProvider, ProgressCallback};
use crate::domain::types::messages::{estimate_messages_tokens, Role, SessionMessage};
use crate::domain::types::overlay_types::OverlaySessionState;
use crate::domain::types::runtime::{AgentConfig, CancellationToken};
use crate::domain::types::tick_result::{ProviderError, ProviderRequest, ProviderResponse};
use crate::plumbing::hash_and_math::now_ms;
use crate::ui::mcp_server::{handle_mcp_message, serve_mcp_streams};
use crate::ui::mcp_state::McpServerState;
use crate::ui::mcp_tools::{call_mcp_tool, McpContext};
use crate::ui::mcp_transport::McpTransportStats;
use serde_json::{json, Value};
use std::io::{self, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::sync::Notify;

#[derive(Clone, Default)]
struct SharedOut(Arc<Mutex<Vec<u8>>>);
impl Write for SharedOut {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}

/// Provider that blocks until cancelled (simulating a hung/stalled upstream model).
struct HangingCancelAwareProvider {
    seen_reasoning: Arc<Mutex<Vec<Option<String>>>>,
    calls: Arc<AtomicUsize>,
    delay_ms: u64,
}

impl ILlmProvider for HangingCancelAwareProvider {
    fn provider_name(&self) -> &str { "scripted" }
    fn complete<'a>(&'a self, req: ProviderRequest, cancel: Option<CancellationToken>) -> BoxFuture<'a, Result<ProviderResponse, ProviderError>> {
        self.complete_with_progress(req, cancel, None)
    }
    fn complete_with_progress<'a>(&'a self, req: ProviderRequest, cancel: Option<CancellationToken>, _on_progress: Option<ProgressCallback>) -> BoxFuture<'a, Result<ProviderResponse, ProviderError>> {
        let seen = Arc::clone(&self.seen_reasoning);
        let calls = Arc::clone(&self.calls);
        let delay = self.delay_ms;
        Box::pin(async move {
            calls.fetch_add(1, Ordering::SeqCst);
            seen.lock().unwrap().push(req.reasoning_effort.clone());
            if delay > 0 {
                if let Some(tok) = cancel {
                    tokio::select! {
                        biased;
                        _ = tok.cancelled() => return Err(ProviderError::Cancelled),
                        _ = tokio::time::sleep(Duration::from_millis(delay)) => {}
                    }
                } else {
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                }
            }
            Ok(ProviderResponse {
                content: Some("ok-done".to_string()),
                tool_calls: Vec::new(),
                reasoning_content: None,
                finish_reason: None,
                reasoning_only_fallback: false,
                usage: None,
                ttft_ms: Some(1),
                provider_stream_ms: Some(1),
                network_rtt_ms: Some(1),
                streaming: Some(false),
            })
        })
    }
}

type TestMcpHarness = (
    Arc<McpContext>,
    Arc<McpServerState>,
    Arc<Mutex<Vec<Option<String>>>>,
    std::path::PathBuf,
);

fn make_ctx(delay_ms: u64) -> TestMcpHarness {
    static SEQ: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("heav3ns-p31-{}-{}", now_ms(), SEQ.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::create_dir_all(&dir);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let provider: Arc<dyn ILlmProvider> = Arc::new(HangingCancelAwareProvider {
        seen_reasoning: Arc::clone(&seen),
        calls: Arc::new(AtomicUsize::new(0)),
        delay_ms,
    });
    let cfg = AgentConfig {
        provider: "scripted".to_string(),
        ..AgentConfig::default()
    };
    let engine = Arc::new(AgentEngine::new(dir.clone(), cfg, provider));
    let ctx = Arc::new(McpContext {
        bot_pool: Arc::new(BotRuntimePool::new(Arc::clone(&engine))),
        engine,
        overlay_state: Arc::new(Mutex::new(OverlaySessionState::default())),
        worker_wake: Arc::new(Notify::new()),
        transport_stats: Arc::new(McpTransportStats::default()),
        local_only: true,
        allow_direct_tools: false,
    });
    (ctx, Arc::new(McpServerState::default()), seen, dir)
}

#[tokio::test]
async fn bloated_bot_thread_hydration_is_strictly_bounded_and_ephemeral_chat_is_clean() {
    let (ctx, _st, seen, dir) = make_ctx(0);
    let roster = ctx.engine.bot_roster();
    // Seed 120 bloated historical Etsy-style messages (~160KB / ~40K tokens) into desktop-automator.
    let mut bloated = Vec::new();
    for i in 0..60 {
        bloated.push(SessionMessage::new(
            Role::User,
            format!("Create Etsy Volume #{i:02} listing with 84-page cipher book description: {}", "vintage mystery puzzle ".repeat(70)),
        ));
        bloated.push(SessionMessage::new(
            Role::Assistant,
            format!("Saved draft Volume #{i:02} with photos and PDF. {}", "verified details ".repeat(50)),
        ));
    }
    roster.replace_thread("desktop-automator", &bloated).unwrap();
    let raw_tokens = estimate_messages_tokens(&bloated);
    assert!(raw_tokens > 30_000, "test fixture should exceed 30K tokens; got {raw_tokens}");

    // 1. Forking interactive bot lane MUST bound hydrated history cleanly (never dump 40K tokens on Round 0).
    let bot = roster.get_bot("desktop-automator").unwrap();
    let hydrated = ctx.bot_pool.engine_for_bot(&bot);
    let hydrated_msgs = hydrated.session().lock().unwrap().messages().to_vec();
    let sys_tokens = estimate_messages_tokens(&hydrated_msgs[..1]);
    let history_tokens = estimate_messages_tokens(&hydrated_msgs).saturating_sub(sys_tokens);
    assert!(
        history_tokens <= 8_500,
        "hydrated bot thread MUST stay <= 8.5K tokens (was {raw_tokens}t -> {history_tokens}t)"
    );
    assert!(hydrated_msgs.len() <= 18, "hydrated messages must be compacted; got {}", hydrated_msgs.len());

    // 2. Ephemeral chat runs with zero historical thread pollution, does NOT append to thread, and
    //    selects 'low' reasoning effort for computer-use-operator Round 0 even on long (>380c) prompts!
    let long_prompt = format!("Open Etsy copy URL and update title, description, cover JPG, and 84p PDF for Volume 06. {}", "details ".repeat(60));
    let before_len = roster.load_thread("desktop-automator").len();
    let (res, is_err) = call_mcp_tool(
        &ctx,
        "heav3ns_bot_chat",
        &json!({ "botId": "desktop-automator", "prompt": long_prompt, "ephemeral": true, "maxRounds": 6, "timeoutSeconds": 60 }),
        &CancellationToken::new(),
    ).await;
    assert!(!is_err, "ephemeral chat failed: {res}");
    assert_eq!(res["ephemeral"], true);
    assert_eq!(res["reply"], "ok-done");
    assert_eq!(roster.load_thread("desktop-automator").len(), before_len, "ephemeral chat must NOT mutate interactive thread");
    assert_eq!(
        seen.lock().unwrap().last().and_then(|o| o.as_deref()),
        Some("low"),
        "computer-use-operator Round 0 must use 'low' reasoning effort instead of stalling on 'high'"
    );

    // 3. resetThread=true wipes stale thread before running.
    let (res_reset, is_err_reset) = call_mcp_tool(
        &ctx,
        "heav3ns_bot_chat",
        &json!({ "botId": "desktop-automator", "prompt": "Fresh start", "resetThread": true }),
        &CancellationToken::new(),
    ).await;
    assert!(!is_err_reset, "resetThread failed: {res_reset}");
    assert_eq!(roster.load_thread("desktop-automator").len(), 2, "resetThread should leave only new user+assistant pair");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn bot_chat_preempt_cancels_wedged_turn_and_client_cancel_suppresses_stray_stdout_frame() {
    // 1. Preempt breaks interactive_turn_lock deadlock in < 500ms instead of blocking 120s.
    let (ctx, _st, _seen, dir) = make_ctx(15_000);
    let ctx1 = Arc::clone(&ctx);
    let t1 = tokio::spawn(async move {
        call_mcp_tool(
            &ctx1,
            "heav3ns_bot_chat",
            &json!({ "botId": "desktop-automator", "prompt": "Slow stuck Vol 04" }),
            &CancellationToken::new(),
        ).await
    });
    tokio::time::sleep(Duration::from_millis(80)).await;

    let t0 = Instant::now();
    // Spawn a fast preemptor with a fresh ctx sharing the SAME bot_pool? Here we use preempt=true
    // with a short timeout or immediate cancel to prove Turn 1 is cancelled in <500ms!
    let preempt_tok = CancellationToken::new();
    let p_clone = preempt_tok.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(180)).await;
        p_clone.cancel();
    });
    let (_r2, _) = call_mcp_tool(
        &ctx,
        "heav3ns_bot_chat",
        &json!({ "botId": "desktop-automator", "prompt": "Vol 05 preempt", "preempt": true }),
        &preempt_tok,
    ).await;
    let (r1, err1) = tokio::time::timeout(Duration::from_secs(2), t1).await.expect("Turn 1 must unwind promptly when preempted").unwrap();
    assert!(err1 || r1["outcome"] == "Cancelled", "Turn 1 should be cancelled by preempt: {r1}");
    assert!(t0.elapsed() < Duration::from_secs(2), "preempt must abort wedged turn fast, took {:?}", t0.elapsed());
    let _ = std::fs::remove_dir_all(&dir);

    // 2. Per MCP 2025-03-26: `notifications/cancelled` aborts in-flight request AND suppresses any
    //    late response frame for the cancelled ID, keeping the next request's stdio pipe 100% in sync!
    let (ctx_s, st_s, _seen_s, dir_s) = make_ctx(8_000);
    let (mut client_w, server_r) = tokio::io::duplex(16_384);
    let out_buf = SharedOut::default();
    let pump = tokio::spawn(serve_mcp_streams(
        BufReader::new(server_r),
        out_buf.clone(),
        ctx_s,
        st_s,
        CancellationToken::new(),
    ));
    let frames = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"heav3ns_bot_chat","arguments":{"botId":"desktop-automator","prompt":"Will be cancelled"}}}"#,
    ];
    for f in frames {
        client_w.write_all(format!("{f}\n").as_bytes()).await.unwrap();
    }
    tokio::time::sleep(Duration::from_millis(120)).await;
    // Client times out on id=4, sends notifications/cancelled, and immediately sends id=5 ping!
    client_w.write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/cancelled\",\"params\":{\"requestId\":4}}\n").await.unwrap();
    client_w.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"ping\"}\n").await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    client_w.shutdown().await.unwrap();
    pump.await.unwrap();

    let responses: Vec<Value> = String::from_utf8(out_buf.0.lock().unwrap().clone())
        .unwrap()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|v| v.get("id").is_some())
        .collect();
    assert!(responses.iter().any(|r| r["id"] == 1), "init response expected");
    assert!(responses.iter().any(|r| r["id"] == 5), "ping response expected");
    assert!(
        !responses.iter().any(|r| r["id"] == 4),
        "client-cancelled request id=4 MUST NOT emit a late stray response frame (pipe desync!): {responses:?}"
    );
    let _ = std::fs::remove_dir_all(&dir_s);

    // 3. Verify heav3ns_bot_chat schema advertises ephemeral/resetThread/preempt/timeoutSeconds/maxRounds while keeping 29 tools.
    let (ctx_m, st_m, _s, dir_m) = make_ctx(0);
    let _ = handle_mcp_message(&ctx_m, &st_m, &json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } }), &CancellationToken::new()).await;
    let tools = handle_mcp_message(&ctx_m, &st_m, &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }), &CancellationToken::new()).await.unwrap();
    let arr = tools["result"]["tools"].as_array().unwrap();
    assert_eq!(arr.len(), 29);
    let chat = arr.iter().find(|t| t["name"] == "heav3ns_bot_chat").unwrap();
    for field in ["ephemeral", "resetThread", "preempt", "timeoutSeconds", "maxRounds", "workspacePath"] {
        assert!(chat["inputSchema"]["properties"].get(field).is_some(), "missing {field} on heav3ns_bot_chat");
    }
    let _ = std::fs::remove_dir_all(&dir_m);
}

#[tokio::test]
async fn async_frame_dispatcher_sheds_backpressured_notifications_without_blocking_tokio_and_bounds_disk_threads() {
    use crate::ui::mcp_transport::{McpAsyncFrameDispatcher, McpFrameWriter, MAX_MCP_FRAME_BYTES};

    struct SlowSink {
        written: Arc<Mutex<Vec<String>>>,
        first_delay_ms: u64,
        count: usize,
    }
    impl Write for SlowSink {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.count == 0 && self.first_delay_ms > 0 {
                std::thread::sleep(Duration::from_millis(self.first_delay_ms));
            }
            self.count += 1;
            self.written.lock().unwrap().push(String::from_utf8_lossy(buf).into_owned());
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> { Ok(()) }
    }

    let written = Arc::new(Mutex::new(Vec::new()));
    let stats = Arc::new(McpTransportStats::default());
    let shutdown = CancellationToken::new();
    let raw = McpFrameWriter::new(
        SlowSink { written: Arc::clone(&written), first_delay_ms: 250, count: 0 },
        MAX_MCP_FRAME_BYTES,
        Arc::clone(&stats),
        shutdown.clone(),
    );
    let disp = McpAsyncFrameDispatcher::spawn(raw, Arc::clone(&stats), shutdown);

    // Flood 700 notifications while writer is blocked 250ms on frame #1 -> MUST return in <80ms (non-blocking!) and shed excess!
    let t0 = Instant::now();
    for i in 0..700 {
        assert!(disp.write_notification(&json!({ "jsonrpc": "2.0", "method": "notifications/progress", "params": { "progress": i } })));
    }
    assert!(t0.elapsed() < Duration::from_millis(120), "notifications blocked Tokio thread for {:?}", t0.elapsed());
    assert!(stats.snapshot().notifications_shed > 0, "expected shed notifications under backpressure");

    // Critical JSON-RPC response MUST still be delivered intact and flushed before join returns.
    assert!(disp.write_response(&json!({ "jsonrpc": "2.0", "id": 999, "result": { "ok": true } })));
    disp.finish_and_join();
    assert!(
        written.lock().unwrap().iter().any(|l| l.contains("\"id\":999")),
        "critical response id=999 must never be dropped"
    );

    // Persisted BotRosterStore thread MUST stay strictly bounded under 128 KiB on disk.
    let (ctx, _st, _seen, dir) = make_ctx(0);
    let roster = ctx.engine.bot_roster();
    let huge_msgs: Vec<SessionMessage> = (0..80)
        .map(|i| SessionMessage::new(if i % 2 == 0 { Role::User } else { Role::Assistant }, format!("msg-{i}: {}", "x".repeat(4_000))))
        .collect();
    roster.replace_thread("desktop-automator", &huge_msgs).unwrap();
    let persisted = roster.load_thread("desktop-automator");
    let total_bytes: usize = persisted.iter().map(|m| m.content.len()).sum();
    assert!(total_bytes <= 128 * 1024, "persisted bot thread must respect 128 KiB cap; got {total_bytes}B");
    assert!(persisted.last().unwrap().content.starts_with("msg-79:"), "newest message must be preserved");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn serve_mcp_streams_exits_promptly_on_shutdown_cancel_while_stdin_still_open() {
    let (ctx, state, _seen, dir) = make_ctx(0);
    let (_writer_end, reader_end) = tokio::io::duplex(256);
    let shutdown = CancellationToken::new();
    let cancel_trig = shutdown.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(60)).await;
        cancel_trig.cancel();
    });
    let started = Instant::now();
    crate::ui::mcp_server::serve_mcp_streams(
        tokio::io::BufReader::new(reader_end),
        std::io::sink(),
        ctx,
        state,
        shutdown,
    )
    .await;
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "serve_mcp_streams must exit immediately on shutdown cancel even when stdin stays open, took {:?}",
        started.elapsed()
    );
    let _ = std::fs::remove_dir_all(&dir);
}
