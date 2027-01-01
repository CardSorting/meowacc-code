// [LAYER: UI]
//! Extended adversarial MCP burst coalescing, resource subscription, persistent activity ledger,
//! and orchestration live-audit remediation tests (split from `mcp_server_tests.rs` for Tier-1 <=800 lines).

use crate::core::bot_runtime_pool::BotRuntimePool;
use crate::core::engine::AgentEngine;
use crate::domain::types::overlay_types::OverlaySessionState;
use crate::domain::types::runtime::CancellationToken;
use crate::plumbing::hash_and_math::now_ms;
use crate::ui::mcp_server::serve_mcp_streams;
use crate::ui::mcp_state::McpServerState;
use crate::ui::mcp_tools::McpContext;
use crate::ui::mcp_transport::McpTransportStats;
use serde_json::json;
use std::io::{self, Write};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::sync::Notify;

fn test_env() -> (Arc<McpContext>, Arc<McpServerState>, std::path::PathBuf) {
    static NEXT_TEST_DIR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = NEXT_TEST_DIR.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("heav3ns-mcp-more-{}-{seq}", now_ms()));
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

    async fn wait_for_method(&self, method: &str, timeout: std::time::Duration) -> Vec<serde_json::Value> {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            let frames = self.parsed_frames();
            if frames
                .iter()
                .any(|v| v.get("method").and_then(|m| m.as_str()) == Some(method))
            {
                return frames;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "timed out waiting for MCP notification method={method}"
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
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn mcp_wait_coalesces_rapid_burst_and_emits_periodic_heartbeats_during_silence() {
    use crate::domain::types::progress::{
        EngineProgressEvent, EngineProgressPhase, EngineProgressStatus,
    };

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

    let init_req = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-03-26\"}}\n";
    let init_notif = "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n";
    let delegate = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{{\"name\":\"heav3ns_delegate\",\"arguments\":{{\"objective\":\"Burst & silence test\",\"workspacePath\":\"{}\"}}}}}}\n",
        dir.to_string_lossy()
    );
    for l in [init_req, init_notif, &delegate] {
        client_w.write_all(l.as_bytes()).await.unwrap();
    }
    let frames0 = out_buf.wait_for_frame_id(2, std::time::Duration::from_secs(5)).await;
    let del = frames0
        .iter()
        .find(|v| v.get("id") == Some(&json!(2)))
        .unwrap();
    let mission_id = del["result"]["structuredContent"]["missionId"]
        .as_str()
        .unwrap()
        .to_string();
    let job_id = del["result"]["structuredContent"]["jobId"]
        .as_str()
        .unwrap()
        .to_string();
    let init_fp = del["result"]["structuredContent"]["stateFingerprint"]
        .as_str()
        .unwrap()
        .to_string();

    let burst_jid = job_id.clone();
    let burst_task = tokio::spawn(async move {
        let gov = ctx_bg.engine.bot_dispatcher().governor();
        tokio::time::sleep(std::time::Duration::from_millis(60)).await;
        gov.register_live_run(&burst_jid, "code-architect", false, CancellationToken::new());
        for (idx, msg) in [
            "Inspecting package.json",
            "Reading src/main.rs",
            "Editing src/app.rs",
            "Running cargo test",
        ]
        .iter()
        .enumerate()
        {
            gov.record_live_progress_event(
                &burst_jid,
                &EngineProgressEvent {
                    activity_id: format!("b-{idx}"),
                    phase: EngineProgressPhase::Tool,
                    status: EngineProgressStatus::InProgress,
                    message: (*msg).to_string(),
                    detail: None,
                    timestamp: now_ms(),
                    elapsed_ms: Some((idx as u64 + 1) * 20),
                    sequence: idx as u64 + 1,
                    metadata: None,
                },
            );
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    });

    let wait_burst = json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {
            "name": "heav3ns_wait_for_bots",
            "_meta": { "progressToken": "tok-burst" },
            "arguments": {
                "missionId": mission_id,
                "timeoutSeconds": 6,
                "pollIntervalMs": 100,
                "heartbeatSeconds": 1,
                "returnOnChange": true,
                "coalesceMs": 300,
                "sinceFingerprint": init_fp
            }
        }
    });
    client_w
        .write_all(format!("{wait_burst}\n").as_bytes())
        .await
        .unwrap();
    burst_task.await.unwrap();
    let _ = out_buf.wait_for_frame_id(3, std::time::Duration::from_secs(5)).await;

    let wait_silent = json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": {
            "name": "heav3ns_wait_for_bots",
            "_meta": { "progressToken": "tok-silent" },
            "arguments": {
                "missionId": mission_id,
                "timeoutSeconds": 2,
                "pollIntervalMs": 200,
                "heartbeatSeconds": 1,
                "returnOnChange": false
            }
        }
    });
    client_w
        .write_all(format!("{wait_silent}\n").as_bytes())
        .await
        .unwrap();
    let _ = out_buf.wait_for_frame_id(4, std::time::Duration::from_secs(6)).await;
    client_w.shutdown().await.unwrap();
    pump.await.unwrap();

    let all: Vec<serde_json::Value> = String::from_utf8(out_buf.0.lock().unwrap().clone())
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();

    let burst_resp = all
        .iter()
        .find(|v| v.get("id") == Some(&json!(3)))
        .unwrap();
    let bsc = &burst_resp["result"]["structuredContent"];
    assert_eq!(bsc["verdict"], "progress_update");
    let milestones = bsc["liveness"]["recentMilestones"].as_array().unwrap();
    assert!(milestones
        .iter()
        .any(|m| m.as_str().unwrap().contains("Running cargo test")));
    assert!(milestones
        .iter()
        .any(|m| m.as_str().unwrap().contains("Editing src/app.rs")));

    let silent_progs: Vec<&serde_json::Value> = all
        .iter()
        .filter(|f| {
            f.get("method").and_then(|v| v.as_str()) == Some("notifications/progress")
                && f["params"]["progressToken"] == "tok-silent"
        })
        .collect();
    assert!(
        silent_progs.len() >= 2,
        "expected >= 2 periodic heartbeats during 2s silence, got {}",
        silent_progs.len()
    );
    let silent_resp = all
        .iter()
        .find(|v| v.get("id") == Some(&json!(4)))
        .unwrap();
    assert_eq!(
        silent_resp["result"]["structuredContent"]["verdict"],
        "timed_out"
    );
    assert!(
        silent_resp["result"]["structuredContent"]["heartbeatCount"]
            .as_u64()
            .unwrap()
            >= 2
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn mcp_resource_subscriptions_persistent_activity_ledger_and_compact_cursor() {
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

    let init_req = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-03-26\"}}\n";
    let init_notif = "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n";
    let bad_sub = "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"resources/subscribe\",\"params\":{\"uri\":\"heav3ns://does-not-exist\"}}\n";
    let ok_sub = "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"resources/subscribe\",\"params\":{\"uri\":\"heav3ns://activity\"}}\n";
    let delegate = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{{\"name\":\"heav3ns_delegate\",\"arguments\":{{\"objective\":\"Subscription & ledger test\",\"workspacePath\":\"{}\"}}}}}}\n",
        dir.to_string_lossy()
    );
    for l in [init_req, init_notif, bad_sub, ok_sub, &delegate] {
        client_w.write_all(l.as_bytes()).await.unwrap();
    }
    let snap0 = out_buf.wait_for_frame_id(4, std::time::Duration::from_secs(5)).await;
    let init_r = snap0
        .iter()
        .find(|v| v.get("id") == Some(&json!(1)))
        .unwrap();
    assert_eq!(init_r["result"]["capabilities"]["resources"]["subscribe"], true);
    assert_eq!(
        snap0.iter().find(|v| v.get("id") == Some(&json!(2))).unwrap()["error"]["code"],
        -32002
    );
    assert!(snap0
        .iter()
        .find(|v| v.get("id") == Some(&json!(3)))
        .unwrap()
        .get("result")
        .is_some());

    let del_sc = &snap0
        .iter()
        .find(|v| v.get("id") == Some(&json!(4)))
        .unwrap()["result"]["structuredContent"];
    let mission_id = del_sc["missionId"].as_str().unwrap().to_string();
    let job_id = del_sc["jobId"].as_str().unwrap().to_string();
    let init_fp = del_sc["stateFingerprint"].as_str().unwrap().to_string();
    let init_seq = del_sc["activityLogSeq"].as_u64().unwrap();
    assert!(del_sc["statusBanner"].as_str().unwrap().contains('['));

    let gov = ctx_bg.engine.bot_dispatcher().governor();
    gov.register_live_run(&job_id, "code-architect", false, CancellationToken::new());
    gov.record_live_progress_detail(&job_id, "tool", "Compiled mobile bundle cleanly");
    gov.unregister_live_run(&job_id);
    let _ = out_buf
        .wait_for_method("notifications/resources/updated", std::time::Duration::from_secs(5))
        .await;

    let wait_compact = json!({
        "jsonrpc": "2.0",
        "id": 5,
        "method": "tools/call",
        "params": {
            "name": "heav3ns_wait_for_bots",
            "arguments": {
                "missionId": mission_id,
                "timeoutSeconds": 5,
                "returnOnChange": true,
                "coalesceMs": 0,
                "compact": true,
                "sinceFingerprint": init_fp,
                "sinceActivitySeq": init_seq
            }
        }
    });
    let unsub = json!({ "jsonrpc": "2.0", "id": 6, "method": "resources/unsubscribe", "params": { "uri": "heav3ns://activity" } });
    let tel = json!({ "jsonrpc": "2.0", "id": 7, "method": "resources/read", "params": { "uri": "heav3ns://telemetry" } });
    for req in [wait_compact, unsub, tel] {
        client_w
            .write_all(format!("{req}\n").as_bytes())
            .await
            .unwrap();
    }
    let _ = out_buf.wait_for_frame_id(7, std::time::Duration::from_secs(5)).await;
    client_w.shutdown().await.unwrap();
    pump.await.unwrap();

    let all: Vec<serde_json::Value> = String::from_utf8(out_buf.0.lock().unwrap().clone())
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();

    let sub_pushes: Vec<&serde_json::Value> = all
        .iter()
        .filter(|f| {
            f.get("method").and_then(|v| v.as_str()) == Some("notifications/resources/updated")
        })
        .collect();
    assert!(
        !sub_pushes.is_empty(),
        "expected push notifications/resources/updated for subscribed heav3ns://activity"
    );
    assert_eq!(sub_pushes[0]["params"]["uri"], "heav3ns://activity");

    let w_sc = &all
        .iter()
        .find(|v| v.get("id") == Some(&json!(5)))
        .unwrap()["result"]["structuredContent"];
    assert_eq!(w_sc["verdict"], "progress_update");
    assert!(w_sc["statusBanner"].as_str().unwrap().contains('['));
    assert!(
        w_sc.get("kanban").is_none(),
        "compact intermediate progress_update should omit full kanban"
    );
    assert!(
        w_sc.get("blackboard").is_none(),
        "compact intermediate progress_update should omit full blackboard"
    );
    let delta = w_sc["activityDelta"].as_array().unwrap();
    assert!(delta
        .iter()
        .any(|r| r["activity"].as_str().unwrap().contains("Compiled mobile bundle cleanly")));
    assert!(delta.iter().any(|r| r["kind"] == "finished"));
    assert!(w_sc["nextActivitySeq"].as_u64().unwrap() > init_seq);

    let tel_text = all
        .iter()
        .find(|v| v.get("id") == Some(&json!(7)))
        .unwrap()["result"]["contents"][0]["text"]
        .as_str()
        .unwrap();
    let tel_json: serde_json::Value = serde_json::from_str(tel_text).unwrap();
    assert_eq!(tel_json["subscribedResources"].as_array().unwrap().len(), 0);
    assert!(tel_json["transport"]["resourceUpdatesSent"].as_u64().unwrap() >= 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn orchestration_live_audit_remediations_lock_auth_compact_scope_and_fingerprint() {
    use crate::core::bot_dag_wavefront::{JobDagWavefrontContext, WavefrontAdmission};
    use crate::core::orchestration_activity_log::{compact_activity_text, BotActivityLog};
    use crate::domain::interfaces::bots::IBotJobDispatcher;
    use crate::domain::types::bot_types::BotJobPayload;
    use crate::domain::types::queue_types::QueueJobState;
    use crate::ui::mcp_progress::build_liveness_snapshot;
    use std::collections::BTreeSet;

    let raw_401 = "Provider attempt 1 failed: HTTP 401: {\n  \"error\": {\n    \"message\": \"Your API key sk-live-1234567890abcdefghij has expired.\",\n    \"type\": \"invalid_request_error\"\n  }\n}";
    let compacted = compact_activity_text(raw_401);
    assert!(
        !compacted.contains('\n'),
        "compacted must be single-line: {compacted}"
    );
    assert!(compacted.contains("HTTP 401:"));
    assert!(compacted.contains("has expired."));
    assert!(!compacted.contains("sk-live-1234567890abcdefghij"));

    let log = BotActivityLog::default();
    let s1 = log.record("j1", "code-architect", "progress", "connecting", "Waiting...");
    let _s2 = log.record("j1", "code-architect", "progress", "connecting", "Waiting...");
    let (recs, dropped) = log.since_with_meta(0, 10);
    assert_eq!(recs.len(), 1);
    assert_eq!(dropped, 0, "in-place dedupe must not report phantom drops (s1={s1})");
    for i in 0..5 {
        log.record("j1", "code-architect", "progress", "tool", &format!("Step {i}"));
    }
    let (limited, lim_dropped) = log.since_with_meta(0, 2);
    assert_eq!(limited.len(), 2);
    assert_eq!(lim_dropped, 4);

    let (ctx, _st, dir) = test_env();
    let disp = ctx.engine.bot_dispatcher();
    let q = ctx.engine.job_queue();
    let _j_overlap_a = disp
        .enqueue_bot_job(
            BotJobPayload {
                bot_id: "code-architect".to_string(),
                title: "Job A".to_string(),
                prompt: "Edit render.js".to_string(),
                thread_id: "bot:code-architect".to_string(),
                owned_files: vec!["src/ui/render.js".to_string()],
                ..Default::default()
            },
            0,
            0,
            3,
            None,
        )
        .unwrap();
    let j_overlap_b = disp
        .enqueue_bot_job(
            BotJobPayload {
                bot_id: "code-architect".to_string(),
                title: "Job B".to_string(),
                prompt: "Also edit render.js".to_string(),
                thread_id: "bot:code-architect".to_string(),
                owned_files: vec!["src/ui/render.js".to_string()],
                ..Default::default()
            },
            0,
            0,
            3,
            None,
        )
        .unwrap();
    let first_claim = disp
        .claim_fair_headless_dag_aware("w1", 2, 30_000, &BTreeSet::new())
        .unwrap();
    assert_eq!(
        first_claim.len(),
        1,
        "same-bot overlapping owned_files must NOT be double-claimed in one batch"
    );
    let wf = JobDagWavefrontContext::build(q.as_ref());
    assert_eq!(
        wf.evaluate_queue("bot.code-architect.headless", &BTreeSet::new()),
        WavefrontAdmission::DeferFileConflict,
        "second job for SAME bot on overlapping file must defer until first completes"
    );

    let c0 = &first_claim[0];
    assert!(q
        .fail_claim(
            &c0.job.id,
            &c0.token,
            "BotExecutionFailed",
            "AUTH_REJECTED: expired key",
            Some("AUTH_REJECTED".to_string())
        )
        .unwrap());
    let rec0 = q.get_job(&c0.job.id).unwrap();
    assert_eq!(
        rec0.state,
        QueueJobState::Failed,
        "AUTH_REJECTED must fail permanently without retry"
    );
    assert_eq!(rec0.attempts_made, 1);

    let (m, _mj) = ctx
        .engine
        .autopilot()
        .start_mission("Old unrelated mission", None, None)
        .unwrap();
    let _esc = ctx
        .engine
        .autopilot()
        .raise_escalation(
            &m.id,
            "ceo-parent",
            crate::domain::types::autopilot_types::EscalationGateKind::AmbiguousRequirement,
            "Old gate",
            "Needs review",
            None,
        )
        .unwrap();
    let gov = disp.governor();
    gov.register_live_run(
        &j_overlap_b.id,
        "code-architect",
        false,
        CancellationToken::new(),
    );
    gov.record_live_progress_detail(&j_overlap_b.id, "tool", "Editing render.js");
    let snap1 = build_liveness_snapshot(&ctx, None, Some(&j_overlap_b.id));
    tokio::time::sleep(std::time::Duration::from_millis(1_150)).await;
    let snap2 = build_liveness_snapshot(&ctx, None, Some(&j_overlap_b.id));
    assert_eq!(
        snap1["state"], "active_progressing",
        "unrelated mission escalation must NOT mark specialist job escalated"
    );
    assert_eq!(snap1["healthy"], true);
    assert_eq!(snap1["openEscalations"], 0);
    assert_eq!(snap1["otherOpenEscalations"], 1);
    assert_eq!(
        snap1["stateFingerprint"], snap2["stateFingerprint"],
        "stateFingerprint must stay invariant when only wall-clock seconds tick"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
