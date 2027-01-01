// [LAYER: UI]
//! Empirical acceptance tests for Pass 23 (`G175`–`G180`):
//! Sovereign Multi-Tenant Bot Stream Isolation, Hermetic Ephemeral Job Lanes,
//! Zero Cross-Bot Memory/Visual Backdoors, Segregated Job Threads, Tamper-Evident
//! SHA-256 Hash-Chained Stream Envelopes, and Cross-Tenant Card Ownership Containment.

use crate::core::bot_runtime_pool::BotRuntimePool;
use crate::core::engine::AgentEngine;
use crate::core::tool_governor::ToolExecutionCache;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::runtime_port::{core_runtime, ScriptedStepSpec};
use crate::domain::interfaces::IBotJobDispatcher;
use crate::domain::memory::MemoryStore;
use crate::domain::types::bot_types::BotJobPayload;
use crate::domain::types::messages::{Role, SessionMessage};
use crate::domain::types::overlay_types::OverlaySessionState;
use crate::domain::types::runtime::{AgentConfig, CancellationToken, EngineTickInput, EngineTickOutcome};
use crate::plumbing::tenant_stream_seal::{segregated_job_thread_key, verify_tenant_stream_chain, TenantStreamLane};
use serde_json::{json, Map};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

static ISO_TEST_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_ws(tag: &str) -> PathBuf {
    let n = ISO_TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "heav3ns_tenant_iso_{tag}_{}_{}",
        std::process::id(),
        n
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    dir
}

fn build_engine(ws: &std::path::Path, steps: Vec<ScriptedStepSpec>) -> Arc<AgentEngine> {
    crate::ensure_core_runtime();
    let rt = core_runtime();
    let provider = rt.create_scripted_provider(steps).as_llm_provider();
    let memory = Arc::new(Mutex::new(MemoryStore::new()));
    let tools = Arc::new(ToolRegistry::with_runtime(Arc::clone(&memory), rt.as_ref()));
    Arc::new(AgentEngine::with_shared_substrate(
        ws.to_path_buf(),
        AgentConfig::default(),
        provider,
        memory,
        tools,
    ))
}

#[tokio::test]
async fn g175_to_g180_hermetic_lanes_memory_isolation_hash_chains_and_card_ownership() {
    let ws = temp_ws("full_isolation");
    let engine = build_engine(
        &ws,
        vec![
            ScriptedStepSpec::Text("interactive reply alpha".to_string()),
            ScriptedStepSpec::Text("job reply beta".to_string()),
        ],
    );
    let pool = Arc::new(BotRuntimePool::new(Arc::clone(&engine)));
    let arch = engine.bot_roster().get_bot("code-architect").expect("arch");
    let ops = engine.bot_roster().get_bot("ops-watchdog").expect("ops");

    // 1. G176 + G178: Zero cross-bot MemoryStore / visual_context_ring / auto_roll_plan leakage,
    //    while pure workspace-global read cache & coalescer stay safely shared (no tenant tools cacheable!).
    let arch_interactive = pool.engine_for_bot(&arch);
    let ops_interactive = pool.engine_for_bot(&ops);
    assert!(!Arc::ptr_eq(&arch_interactive.memory, &ops_interactive.memory));
    assert!(!Arc::ptr_eq(&arch_interactive.memory, &engine.memory));
    assert!(!Arc::ptr_eq(
        &arch_interactive.tools.visual_context_ring,
        &ops_interactive.tools.visual_context_ring
    ));
    assert!(!Arc::ptr_eq(
        &arch_interactive.tools.auto_roll_plan,
        &ops_interactive.tools.auto_roll_plan
    ));
    assert!(Arc::ptr_eq(&arch_interactive.tools.cache, &ops_interactive.tools.cache));
    assert!(Arc::ptr_eq(
        &arch_interactive.tools.coalescer,
        &ops_interactive.tools.coalescer
    ));
    for tenant_tool in [
        "bot_coordinate",
        "sovereign_vault",
        "looping_engineer",
        "queue_control",
        "memory_recall",
        "memory_save",
    ] {
        assert!(
            !ToolExecutionCache::is_cacheable(tenant_tool),
            "Tenant-scoped tool '{tenant_tool}' must NEVER be cacheable in shared workspace cache"
        );
    }

    arch_interactive
        .memory
        .lock()
        .unwrap()
        .save_memory("private_secret", "TOP_SECRET_ARCH_ONLY", "fact");
    assert!(
        ops_interactive.memory.lock().unwrap().list_memories().is_empty(),
        "Bot A private memory must NEVER bleed into Bot B's MemoryStore"
    );

    // 2. G175: Hermetic Ephemeral Job Lane NEVER loads or clobbers the Interactive User Lane!
    engine
        .bot_roster()
        .append_thread_message(&arch.id, SessionMessage::new(Role::User, "Human private chat 1"))
        .unwrap();
    let _ = arch_interactive
        .tick(EngineTickInput {
            prompt: "Human private chat 1".to_string(),
            ..Default::default()
        })
        .await;
    let interactive_msg_count_before = arch_interactive.session.lock().unwrap().messages().len();
    assert!(interactive_msg_count_before >= 3);

    let job_lane_1 = pool.fork_ephemeral_job_engine(&arch, "job-42");
    let job_lane_2 = pool.fork_ephemeral_job_engine(&arch, "job-43");
    assert!(!Arc::ptr_eq(&job_lane_1, &arch_interactive));
    assert!(!Arc::ptr_eq(&job_lane_1, &job_lane_2));
    assert!(!Arc::ptr_eq(&job_lane_1.memory, &arch_interactive.memory));
    {
        let job_sess = job_lane_1.session.lock().unwrap();
        assert_eq!(job_sess.session_id, "bot:code-architect:job:job-42");
        assert_eq!(
            job_sess.messages().len(),
            1,
            "Ephemeral job lane must start strictly clean with ONLY System prompt (zero human chat history!)"
        );
    }
    let _ = job_lane_1
        .tick(EngineTickInput {
            prompt: "Execute isolated Kanban brief".to_string(),
            ..Default::default()
        })
        .await;
    assert_eq!(
        arch_interactive.session.lock().unwrap().messages().len(),
        interactive_msg_count_before,
        "Executing an ephemeral job lane must NEVER mutate or reset the interactive chat session!"
    );

    // 3. G179: Fail-closed tenant identity mismatch guard on engine.tick()!
    job_lane_2.tools.set_bot_owner_id("spoofed-bot");
    let mismatch_res = job_lane_2
        .tick(EngineTickInput {
            prompt: "Attempt spoofed turn".to_string(),
            ..Default::default()
        })
        .await;
    assert_eq!(mismatch_res.outcome, EngineTickOutcome::Failed);
    assert!(mismatch_res.response.contains("TENANT_IDENTITY_MISMATCH"));

    // 4. G179: Cryptographic SHA-256 hash-chained TenantStreamEnvelope tamper & cross-stream detection!
    let guard = engine.bot_dispatcher().stream_guard();
    let e1 = guard.seal_event(
        "code-architect",
        TenantStreamLane::HeadlessJob,
        Some("job-42"),
        "job.started",
        "start",
    );
    let e2 = guard.seal_event(
        "code-architect",
        TenantStreamLane::HeadlessJob,
        Some("job-42"),
        "job.completed",
        "done",
    );
    assert_eq!(e1.stream_seq, 1);
    assert_eq!(e2.stream_seq, 2);
    assert_eq!(e2.prev_hash, e1.entry_hash);
    assert!(verify_tenant_stream_chain(
        "code-architect",
        TenantStreamLane::HeadlessJob,
        &[e1.clone(), e2.clone()]
    )
    .is_ok());

    let mut tampered_payload = e2.clone();
    tampered_payload.payload_sha256 = "deadbeef".to_string();
    assert!(verify_tenant_stream_chain(
        "code-architect",
        TenantStreamLane::HeadlessJob,
        &[e1.clone(), tampered_payload]
    )
    .unwrap_err()
    .contains("TENANT_STREAM_TAMPERED"));

    let mut crossed_bot = e2.clone();
    crossed_bot.tenant_bot_id = "ops-watchdog".to_string();
    assert!(verify_tenant_stream_chain(
        "code-architect",
        TenantStreamLane::HeadlessJob,
        &[e1.clone(), crossed_bot]
    )
    .unwrap_err()
    .contains("TENANT_STREAM_BOT_MISMATCH"));

    let mut crossed_lane = e2.clone();
    crossed_lane.stream_lane = TenantStreamLane::Interactive;
    assert!(verify_tenant_stream_chain(
        "code-architect",
        TenantStreamLane::HeadlessJob,
        &[e1, crossed_lane]
    )
    .unwrap_err()
    .contains("TENANT_STREAM_LANE_MISMATCH"));

    let integrity_snap = guard.verify_all_streams();
    assert_eq!(integrity_snap["allChainsValid"], true);
    assert!(integrity_snap["identityViolations"].as_u64().unwrap_or(0) >= 1);

    // 5. G180: Cross-tenant Kanban card ownership containment!
    let arch_job = engine
        .bot_dispatcher()
        .enqueue_bot_job(
            BotJobPayload {
                bot_id: "code-architect".to_string(),
                title: "Architect Owned Card".to_string(),
                prompt: "Build module".to_string(),
                ..BotJobPayload::default()
            },
            5,
            0,
            1,
            None,
        )
        .unwrap();
    let mut move_args = Map::new();
    move_args.insert("action".to_string(), json!("move_card"));
    move_args.insert("jobId".to_string(), json!(arch_job.id));
    move_args.insert("column".to_string(), json!("done"));
    let hijack_err = ops_interactive
        .tools
        .dispatch_bot_coordinate(&move_args, &ws)
        .unwrap_err();
    assert!(
        hijack_err.contains("TENANT_CARD_OWNERSHIP_DENIED"),
        "Specialist ops-watchdog must NOT be allowed to move code-architect's card: {hijack_err}"
    );
    let owner_ok = arch_interactive
        .tools
        .dispatch_bot_coordinate(&move_args, &ws);
    assert!(owner_ok.is_ok(), "Owning bot must be allowed to move its own card");

    // 6. G177: Cross-tenant tampered thread file on disk is forensically quarantined on cold load!
    let threads_dir = crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir(&ws)
        .join("bots")
        .join("threads");
    fs::create_dir_all(&threads_dir).unwrap();
    let tampered_path = threads_dir.join("docs-scribe.jsonb");
    fs::write(
        &tampered_path,
        serde_json::to_vec(&json!({
            "version": 1,
            "bot_id": "code-architect",
            "messages": [{"role": "user", "content": "FORGED CROSS-TENANT STREAM", "timestamp": 1}]
        }))
        .unwrap(),
    )
    .unwrap();
    let loaded_docs = engine.bot_roster().load_thread("docs-scribe");
    assert!(
        loaded_docs.is_empty(),
        "Tampered cross-tenant thread file must NOT be loaded into docs-scribe"
    );
    let quarantined: Vec<_> = fs::read_dir(&threads_dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().contains("docs-scribe.jsonb.corrupt."))
        .collect();
    assert_eq!(quarantined.len(), 1);

    let _ = fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn g177_worker_loop_segregates_job_stream_from_interactive_human_thread() {
    let ws = temp_ws("segregated_threads");
    let engine = build_engine(&ws, vec![ScriptedStepSpec::Text("autonomous job complete".to_string())]);
    engine
        .bot_roster()
        .append_thread_message(
            "code-architect",
            SessionMessage::new(Role::User, "Pure human interactive message"),
        )
        .unwrap();

    let bot_pool = Arc::new(BotRuntimePool::new(Arc::clone(&engine)));
    let wake = Arc::new(Notify::new());
    let shutdown = CancellationToken::new();
    let ctx = crate::ui::bot_worker_loop::BotWorkerContext {
        engine: Arc::clone(&engine),
        bot_pool,
        overlay_state: Arc::new(Mutex::new(OverlaySessionState::default())),
        stdout_lock: None,
        event_seq: Arc::new(AtomicI64::new(0)),
        ws_id: "ws-seg".to_string(),
        sess_id: "sess-seg".to_string(),
        wake: Arc::clone(&wake),
    };
    let handle = crate::ui::bot_worker_loop::spawn_bot_worker_loop(ctx, shutdown.clone());

    let job = engine
        .bot_dispatcher()
        .enqueue_bot_job(
            BotJobPayload {
                bot_id: "code-architect".to_string(),
                title: "Background Audit".to_string(),
                prompt: "Audit cache module".to_string(),
                ..BotJobPayload::default()
            },
            5,
            0,
            1,
            None,
        )
        .unwrap();
    wake.notify_one();

    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        if engine.job_queue().get_job(&job.id).unwrap().state.is_terminal() {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "Background job did not settle in time");
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    shutdown.cancel();
    let _ = handle.await;

    // Interactive human thread MUST remain 100% pure (only the 1 human message)!
    let interactive_thread = engine.bot_roster().load_thread("code-architect");
    assert_eq!(interactive_thread.len(), 1);
    assert_eq!(interactive_thread[0].content, "Pure human interactive message");

    // Segregated job-stream thread MUST contain the job prompt + assistant reply!
    let job_thread = engine
        .bot_roster()
        .load_thread(&segregated_job_thread_key("code-architect"));
    assert_eq!(job_thread.len(), 2);
    assert!(job_thread[0].content.contains("Background Audit"));
    assert_eq!(job_thread[1].content, "autonomous job complete");

    // Cryptographic tenant stream ledger MUST verify clean with >= 2 sealed envelopes (started + completed)!
    let integrity = engine.bot_dispatcher().stream_guard().verify_all_streams();
    assert_eq!(integrity["allChainsValid"], true);
    assert!(integrity["totalEnvelopesSealed"].as_u64().unwrap_or(0) >= 2);
    assert_eq!(integrity["activeEphemeralJobLanes"], 0);

    let _ = fs::remove_dir_all(&ws);
}

/// Pass 24 (`G181`–`G184`): Fragile-stream & flaky-connection resilience tests:
/// 1. `G181`: Mid-stream SSE drops (0-frame EOF, cut-off JSON frame without `[DONE]`,
///    truncated tool-call arguments JSON without `[DONE]`) return retryable `PREMATURE_STREAM_EOF`
///    instead of silently succeeding with broken output.
/// 2. `G182` + `G183`: Durable JSONB `FileTenantStreamStore` survives full engine restart with
///    UNBROKEN SHA-256 hash-chain continuity, resumable `replay_since(afterSeq)` works cleanly,
///    and corrupt `tenant_streams.jsonb` is forensically quarantined on restart.
/// 3. `G184`: Transient stream error classification (`is_transient_stream_failure`) distinguishes
///    network/EOF/429/503 hiccups from permanent errors.
#[test]
fn g181_to_g184_sse_truncation_durable_stream_restart_replay_and_quarantine() {
    use crate::infrastructure::sse_and_response_parsers::parse_multidialect_sse_stream;
    use crate::plumbing::tenant_stream_seal::is_transient_stream_failure;
    fn no_usage(_: &serde_json::Value) -> Option<crate::domain::pricing_and_taxonomy::ProviderTokenUsage> {
        None
    }

    // 1a. G181: Empty 0-frame SSE stream (TCP FIN right after 200 OK) -> retryable PREMATURE_STREAM_EOF!
    let err_empty = parse_multidialect_sse_stream("", "openai", no_usage).unwrap_err();
    assert!(
        err_empty.to_string().contains("PREMATURE_STREAM_EOF"),
        "Empty SSE stream must fail with PREMATURE_STREAM_EOF, got: {err_empty}"
    );

    // 1b. G181: Cut-off JSON frame mid-stream without [DONE] -> retryable PREMATURE_STREAM_EOF!
    let truncated_frame = "data: {\"choices\":[{\"delta\":{\"content\":\"Hello \"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"wor";
    let err_trunc =
        parse_multidialect_sse_stream(truncated_frame, "openai", no_usage).unwrap_err();
    assert!(
        err_trunc.to_string().contains("PREMATURE_STREAM_EOF"),
        "Mid-JSON truncated SSE stream must fail with PREMATURE_STREAM_EOF, got: {err_trunc}"
    );

    // 1c. G181: Truncated tool-call JSON arguments without [DONE] -> retryable PREMATURE_STREAM_EOF!
    let truncated_tool = concat!(
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"function\":{\"name\":\"write_file\",\"arguments\":\"{\\\"path\\\":\\\"src/a.rs\\\",\\\"content\\\":\\\"fn mai\"}}]}}]}\n\n"
    );
    let err_tool =
        parse_multidialect_sse_stream(truncated_tool, "openai", no_usage).unwrap_err();
    assert!(
        err_tool.to_string().contains("PREMATURE_STREAM_EOF"),
        "Truncated tool-call args SSE must fail with PREMATURE_STREAM_EOF, got: {err_tool}"
    );

    // 1d. Valid complete SSE stream with [DONE] succeeds cleanly!
    let valid_sse = "data: {\"choices\":[{\"delta\":{\"content\":\"OK\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
    let ok_resp = parse_multidialect_sse_stream(valid_sse, "openai", no_usage)
        .expect("valid SSE must succeed");
    assert_eq!(ok_resp.content.as_deref(), Some("OK"));

    // 2. G182 + G183: Durable TenantStreamGuard survives engine restart with unbroken SHA-256 chain!
    let ws = temp_ws("durable_stream_restart");
    let (e1_hash, e2_hash) = {
        let eng1 = build_engine(&ws, vec![ScriptedStepSpec::Text("ok".to_string())]);
        let g1 = eng1.bot_dispatcher().stream_guard();
        let e1 = g1.seal_event("code-architect", TenantStreamLane::Interactive, None, "interactive.turn", "turn-1");
        let e2 = g1.seal_event("code-architect", TenantStreamLane::Interactive, None, "interactive.turn", "turn-2");
        assert_eq!(e1.stream_seq, 1);
        assert_eq!(e2.stream_seq, 2);
        (e1.entry_hash, e2.entry_hash)
    };

    // Simulate full process/worker restart on the exact same workspace!
    let eng2 = build_engine(&ws, vec![ScriptedStepSpec::Text("ok".to_string())]);
    let g2 = eng2.bot_dispatcher().stream_guard();
    let e3 = g2.seal_event("code-architect", TenantStreamLane::Interactive, None, "interactive.turn", "turn-3");
    assert_eq!(e3.stream_seq, 3, "stream_seq must continue monotonically across restart");
    assert_eq!(e3.prev_hash, e2_hash, "entry 3 must hash-chain directly onto persisted entry 2");
    assert_ne!(e1_hash, e2_hash);

    // Resumable replay cursor afterSeq=1 returns [2, 3] with valid chain and no gap!
    let replay = g2.replay_since("code-architect", TenantStreamLane::Interactive, 1);
    assert_eq!(replay["count"], 2);
    assert_eq!(replay["latestSeq"], 3);
    assert_eq!(replay["gapDetected"], false);
    assert_eq!(replay["chainValid"], true);
    assert_eq!(replay["envelopes"][0]["streamSeq"], 2);
    assert_eq!(replay["envelopes"][1]["streamSeq"], 3);
    assert_eq!(g2.verify_all_streams()["allChainsValid"], true);
    assert_eq!(g2.verify_all_streams()["durableCheckpointsEnabled"], true);

    // 2b. Corrupt tenant_streams.jsonb on disk is forensically quarantined on restart!
    let bots_dir = crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir(&ws).join("bots");
    let stream_file = bots_dir.join("tenant_streams.jsonb");
    fs::write(&stream_file, b"CORRUPTED_BINARY_STREAM_GARBAGE!!!").unwrap();
    let eng3 = build_engine(&ws, vec![ScriptedStepSpec::Text("ok".to_string())]);
    let snap3 = eng3.bot_dispatcher().stream_guard().verify_all_streams();
    assert_eq!(snap3["allChainsValid"], true);
    assert_eq!(snap3["corruptCheckpointsQuarantined"], 1);
    let quarantined: Vec<_> = fs::read_dir(&bots_dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().contains("tenant_streams.jsonb.corrupt."))
        .collect();
    assert_eq!(quarantined.len(), 1);
    assert!(!ws.join(".heav3ns").exists());

    // 3. G184: Transient stream/connection failure classifier.
    assert!(is_transient_stream_failure("PREMATURE_STREAM_EOF: dropped"));
    assert!(is_transient_stream_failure("HTTP 503 Service Temporarily Unavailable"));
    assert!(is_transient_stream_failure("429 Rate Limit Exceeded"));
    assert!(!is_transient_stream_failure("TENANT_CARD_OWNERSHIP_DENIED"));

    let _ = fs::remove_dir_all(&ws);
}

/// Pass 25 (`G188`, `G189`): Proves per-tenant retry jitter desynchronizes concurrent bots
/// AND multi-threaded `TenantStreamGuard::seal_event` maintains unbroken SHA-256 chains under
/// lock-free-during-fsync monotonic checkpointing with clean restart recovery.
#[test]
fn g188_g189_tenant_jitter_desynchronization_and_concurrent_monotonic_persistence() {
    use crate::domain::pricing_and_taxonomy::{
        compute_tenant_jittered_retry_delay_ms, ErrorCategory,
    };
    use std::collections::BTreeSet;

    // 1. G188: Distinct tenant bots on identical attempt/category desynchronize retry delays!
    let bots = [
        "code-architect",
        "ops-watchdog",
        "docs-scribe",
        "arbiter",
        "project-manager",
        "ceo-parent",
        "looping-engineer",
        "desktop-automator",
    ];
    let delays: BTreeSet<u64> = bots
        .iter()
        .map(|b| {
            compute_tenant_jittered_retry_delay_ms(b, 1, ErrorCategory::RateLimit, None, false)
        })
        .collect();
    assert!(
        delays.len() >= 3,
        "Per-tenant jitter must desynchronize concurrent bots instead of constant retry delay: {delays:?}"
    );
    let ra_delays: BTreeSet<u64> = bots
        .iter()
        .map(|b| {
            compute_tenant_jittered_retry_delay_ms(
                b,
                1,
                ErrorCategory::RateLimit,
                Some(2_000),
                false,
            )
        })
        .collect();
    assert!(
        ra_delays.len() >= 3 && ra_delays.iter().all(|&d| (2_000..=2_350).contains(&d)),
        "Retry-After must remain bounded with per-tenant decorrelation: {ra_delays:?}"
    );

    // 2. G189: 4 parallel threads sealing events across 4 distinct tenant bots with durable persistence!
    let ws = temp_ws("concurrent_stream_persist");
    let eng = build_engine(&ws, vec![ScriptedStepSpec::Text("ok".to_string())]);
    let guard = Arc::clone(eng.bot_dispatcher().stream_guard());
    let mut handles = Vec::new();
    for bot_name in ["code-architect", "ops-watchdog", "docs-scribe", "arbiter"] {
        let g = Arc::clone(&guard);
        let b = bot_name.to_string();
        handles.push(std::thread::spawn(move || {
            for i in 1..=6u64 {
                let env = g.seal_event(
                    &b,
                    TenantStreamLane::HeadlessJob,
                    Some(&format!("job-{i}")),
                    "job.completed",
                    &format!("payload-{b}-{i}"),
                );
                assert_eq!(env.stream_seq, i);
            }
        }));
    }
    for h in handles {
        h.join().expect("thread join");
    }
    let snap = guard.verify_all_streams();
    assert_eq!(snap["allChainsValid"], true);
    assert_eq!(snap["trackedStreams"], 4);
    assert!(snap["persistFlushes"].as_u64().unwrap_or(0) >= 1);

    // Cold restart restores all 4 chains intact!
    let eng2 = build_engine(&ws, vec![ScriptedStepSpec::Text("ok".to_string())]);
    let snap2 = eng2.bot_dispatcher().stream_guard().verify_all_streams();
    assert_eq!(snap2["allChainsValid"], true);
    assert_eq!(snap2["trackedStreams"], 4);
    for bot_name in ["code-architect", "ops-watchdog", "docs-scribe", "arbiter"] {
        let rep = eng2.bot_dispatcher().stream_guard().replay_since(
            bot_name,
            TenantStreamLane::HeadlessJob,
            3,
        );
        assert_eq!(rep["latestSeq"], 6);
        assert_eq!(rep["count"], 3);
        assert_eq!(rep["chainValid"], true);
        assert_eq!(rep["gapDetected"], false);
    }

    let _ = fs::remove_dir_all(&ws);
}
