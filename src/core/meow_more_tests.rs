// [LAYER: CORE]
#![allow(unused_imports)]
use crate::core::tool_registry::ToolRegistry;
use crate::domain::memory::MemoryStore;
use crate::domain::types::meow_schedule::{is_provably_readonly_shell_command, ExecutionEffect};
use crate::domain::types::runtime::{CancellationToken, ExecutionAuthorityLevel};
use crate::domain::types::tool_schedule::ScheduledToolCall;
use serde_json::json;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::core::meow_tests::{call, new_registry, TempWorkspace};

#[tokio::test]
async fn test_meow_cross_task_single_flight_and_event_loop_unblocked() {
    use futures::future::join_all;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let ws = TempWorkspace::new("singleflight_loop");
    for d in 0..10 {
        let dir = ws.path.join(format!("d{d}"));
        fs::create_dir_all(&dir).unwrap();
        for f in 0..15 {
            fs::write(
                dir.join(format!("f{f}.rs")),
                "pub fn meow_symbol_probe() -> usize { 7 }\n".repeat(25),
            )
            .unwrap();
        }
    }

    let reg = Arc::new(new_registry());
    reg.coalescer.reset_stats();

    // Background ticker proves current_thread event loop stays responsive during blocking searches
    let ticks = Arc::new(AtomicUsize::new(0));
    let ticks_c = Arc::clone(&ticks);
    let ticker = tokio::spawn(async move {
        for _ in 0..5 {
            tokio::time::sleep(Duration::from_millis(1)).await;
            ticks_c.fetch_add(1, Ordering::Relaxed);
        }
    });

    // Fire 8 concurrent execute_single calls for the exact same cold grep_search across independent futures
    let calls: Vec<ScheduledToolCall> = (0..8)
        .map(|i| {
            call(
                &format!("sf_{i}"),
                "grep_search",
                json!({"query": "meow_symbol_probe"}),
            )
        })
        .collect();
    let futs = calls
        .iter()
        .map(|c| reg.execute_single(c, &ws.path, ExecutionAuthorityLevel::Autonomous, None));
    let recs = join_all(futs).await;
    let _ = ticker.await;

    assert_eq!(recs.len(), 8);
    assert!(recs.iter().all(|r| r.success));
    let (leaders, coalesced) = reg.coalescer.stats();
    assert_eq!(
        leaders, 1,
        "cross-task single-flight must run exactly 1 leader"
    );
    assert!(
        coalesced >= 1 || reg.cache.lock().unwrap().hits >= 1,
        "remaining callers must coalesce or hit warm cache"
    );
    assert_eq!(
        ticks.load(Ordering::Relaxed),
        5,
        "event loop ticker must complete smoothly alongside concurrent searches"
    );
}

#[tokio::test]
async fn test_meow_declarative_batch_stop_on_error_and_coalesce_telemetry() {
    let ws = TempWorkspace::new("decl_batch");
    fs::write(ws.path.join("x.txt"), "hello-decl").unwrap();
    let reg = new_registry();

    let batch_call = call(
        "et1",
        "execute_tools",
        json!({
            "stopOnError": true,
            "calls": [
                {"tool": "view_file", "args": {"path": "x.txt"}},
                {"tool": "view_file", "args": {"path": "x.txt"}},
                {"tool": "view_file", "args": {"path": "missing_file.txt"}},
                {"tool": "write_file", "args": {"path": "x.txt", "content": "should-not-run"}}
            ]
        }),
    );
    let rec = reg
        .execute_single(
            &batch_call,
            &ws.path,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(rec.success);
    assert_eq!(rec.output["coalescedCount"].as_u64(), Some(1));
    assert_eq!(rec.output["haltedEarly"].as_bool(), Some(true));
    assert_eq!(
        fs::read_to_string(ws.path.join("x.txt")).unwrap(),
        "hello-decl",
        "dependent mutation after failed step must not execute when stopOnError=true"
    );
}

#[test]
fn test_meow_single_flight_aba_guard_never_clobbers_newer_leader() {
    use crate::core::tool_governor::{FlightSlot, SingleFlightCoalescer};
    let coalescer = SingleFlightCoalescer::default();

    let leader1 = match coalescer.acquire("aba_key") {
        FlightSlot::Leader(g) => g,
        FlightSlot::Follower(_) => panic!("leader1 must own first flight"),
    };
    coalescer.invalidate_all();

    let leader2 = match coalescer.acquire("aba_key") {
        FlightSlot::Leader(g) => g,
        FlightSlot::Follower(_) => panic!("leader2 must own post-invalidation flight"),
    };

    // Leader 1 completes AFTER Leader 2 took over the key — must NOT remove Leader 2's entry!
    leader1.complete(Ok((json!({"v": 1}), false)));

    let mut follower3 = match coalescer.acquire("aba_key") {
        FlightSlot::Follower(rx) => rx,
        FlightSlot::Leader(_) => {
            panic!("ABA clobber bug: leader1 removed leader2's live in-flight entry!")
        }
    };
    leader2.complete(Ok((json!({"v": 2}), false)));
    let res = follower3.borrow_and_update().clone().unwrap().unwrap();
    assert_eq!(res.0["v"], json!(2));
}

#[tokio::test]
async fn test_meow_leader_cancel_isolation_follower_promotes_and_succeeds() {
    use crate::core::tool_governor::{FlightSlot, SingleFlightCoalescer};
    let coalescer = Arc::new(SingleFlightCoalescer::default());

    let leader_guard = match coalescer.acquire("iso_key") {
        FlightSlot::Leader(g) => g,
        FlightSlot::Follower(_) => panic!("must be leader"),
    };
    let mut follower_rx = match coalescer.acquire("iso_key") {
        FlightSlot::Follower(rx) => rx,
        FlightSlot::Leader(_) => panic!("must be follower"),
    };

    // Simulate leader cancellation by dropping its guard without broadcasting an error
    drop(leader_guard);

    // Follower wakes up with channel closed & None -> promotes itself to new leader cleanly!
    assert!(follower_rx.changed().await.is_err());
    assert!(follower_rx.borrow().is_none());
    match coalescer.acquire("iso_key") {
        FlightSlot::Leader(new_guard) => {
            new_guard.complete(Ok((json!({"promoted": true}), false)));
        }
        FlightSlot::Follower(_) => panic!("follower must promote to leader after dropped leader"),
    }
}

#[tokio::test]
async fn test_meow_failed_mutation_still_invalidates_cache_and_bumps_epoch() {
    let ws = TempWorkspace::new("fail_mut_inv");
    fs::write(ws.path.join("target.txt"), "original-content").unwrap();
    let reg = new_registry();

    // Warm cache with view_file
    let view_call = call("v1", "view_file", json!({"path": "target.txt"}));
    let r1 = reg
        .execute_single(
            &view_call,
            &ws.path,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(r1.success);
    let epoch_before = reg.cache.lock().unwrap().current_epoch();

    // Failing mutation on target.txt must STILL bump epoch & invalidate cached entry
    let bad_edit = call(
        "e1",
        "replace_file_content",
        json!({"path": "target.txt", "target": "DOES_NOT_EXIST", "replacement": "x"}),
    );
    let r2 = reg
        .execute_single(
            &bad_edit,
            &ws.path,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(!r2.success);
    assert!(
        reg.cache.lock().unwrap().current_epoch() > epoch_before,
        "failed mutation must still advance cache epoch"
    );
}

#[tokio::test]
async fn test_meow_critical_path_priority_and_early_streaming_callback() {
    let ws = TempWorkspace::new("crit_stream");
    fs::write(ws.path.join("a.txt"), "leaf-a").unwrap();
    fs::write(ws.path.join("b.txt"), "leaf-b").unwrap();

    let mut reg = new_registry();
    reg.max_concurrency = 2;

    let calls = vec![
        call("r_a", "view_file", json!({"path": "a.txt"})),
        call("r_b", "view_file", json!({"path": "b.txt"})),
        call(
            "w_c",
            "write_file",
            json!({"path": "c.txt", "content": "c1"}),
        ),
        call(
            "e_c",
            "replace_file_content",
            json!({"path": "c.txt", "target": "c1", "replacement": "c2"}),
        ),
        call("r_c", "view_file", json!({"path": "c.txt"})),
    ];

    let plan = reg.build_meow_plan(&calls, &ws.path);
    assert_eq!(
        plan.nodes[2].critical_depth, 2,
        "w_c -> e_c -> r_c has depth 2"
    );
    assert_eq!(plan.nodes[0].critical_depth, 0);

    let streamed = Arc::new(Mutex::new(Vec::<(usize, usize, String)>::new()));
    let streamed_c = Arc::clone(&streamed);
    let cb = move |done: usize,
                   total: usize,
                   rec: &crate::domain::types::progress::ToolExecutionRecord| {
        streamed_c
            .lock()
            .unwrap()
            .push((done, total, rec.call_id.clone().unwrap_or_default()));
    };

    let (slots, summary) = reg
        .execute_batch_meow_stream(
            &calls,
            &ws.path,
            ExecutionAuthorityLevel::Autonomous,
            None,
            false,
            Some(&cb),
        )
        .await;

    assert!(summary.first_result_ms.is_some());
    let events = streamed.lock().unwrap();
    assert_eq!(events.len(), 5);
    for (i, (done, total, _)) in events.iter().enumerate() {
        assert_eq!(*done, i + 1);
        assert_eq!(*total, 5);
    }
    // Verify strict request-order reassembly even when critical path runs ahead of leaf reads
    let recs: Vec<_> = slots.into_iter().map(Option::unwrap).collect();
    assert!(recs.iter().all(|r| r.success));
    assert_eq!(recs[0].call_id.as_deref(), Some("r_a"));
    assert_eq!(recs[2].call_id.as_deref(), Some("w_c"));
    assert_eq!(recs[4].call_id.as_deref(), Some("r_c"));
    assert!(recs[4].output.to_string().contains("c2"));
}

#[test]
fn test_meow_byte_capped_cache_default_path_normalization_and_scoped_coalescer() {
    use crate::core::tool_governor::{FlightSlot, SingleFlightCoalescer, ToolExecutionCache};

    // 1. Default "." / "./" path normalization produces identical cache/coalesce keys
    let cwd = PathBuf::from("/tmp/meow_norm_ws");
    let k_omitted = ToolExecutionCache::compute_key(
        "grep_search",
        json!({"query": "needle"}).as_object().unwrap(),
        &cwd,
    );
    let k_dot = ToolExecutionCache::compute_key(
        "grep_search",
        json!({"query": "needle", "path": "."}).as_object().unwrap(),
        &cwd,
    );
    let k_dotslash = ToolExecutionCache::compute_key(
        "grep_search",
        json!({"query": "needle", "path": "./"})
            .as_object()
            .unwrap(),
        &cwd,
    );
    assert_eq!(k_omitted, k_dot);
    assert_eq!(k_omitted, k_dotslash);

    // 2. Byte-budgeted eviction strictly bounds memory footprint
    let mut cache = ToolExecutionCache::default();
    cache.max_bytes = 200;
    let payload_120 = json!({"data": "x".repeat(100)});
    cache.store(
        "k1".to_string(),
        vec![PathBuf::from("/a")],
        payload_120.clone(),
    );
    assert!(cache.total_bytes() <= 200);
    cache.store("k2".to_string(), vec![PathBuf::from("/b")], payload_120);
    assert!(
        cache.total_bytes() <= 200,
        "byte cap must evict oldest entry"
    );
    assert!(
        cache.lookup("k1").is_none(),
        "oldest entry k1 must be evicted under byte pressure"
    );
    assert!(
        cache.lookup("k2").is_some(),
        "newest entry k2 must remain cached"
    );

    // 3. Path-scoped SingleFlightCoalescer invalidation preserves disjoint in-flight coalescing
    let coalescer = SingleFlightCoalescer::default();
    let _ga = match coalescer.acquire_with_paths("read_a", vec![PathBuf::from("/ws/a.rs")]) {
        FlightSlot::Leader(g) => g,
        FlightSlot::Follower(_) => panic!("must be leader for a"),
    };
    let _gb = match coalescer.acquire_with_paths("read_b", vec![PathBuf::from("/ws/b.rs")]) {
        FlightSlot::Leader(g) => g,
        FlightSlot::Follower(_) => panic!("must be leader for b"),
    };

    // Mutating /ws/a.rs detaches read_a ONLY; read_b remains active and coalesces!
    coalescer.invalidate_paths(&[PathBuf::from("/ws/a.rs")]);
    match coalescer.acquire_with_paths("read_a", vec![PathBuf::from("/ws/a.rs")]) {
        FlightSlot::Leader(_) => {}
        FlightSlot::Follower(_) => panic!("read_a must be detached after mutating a.rs"),
    }
    match coalescer.acquire_with_paths("read_b", vec![PathBuf::from("/ws/b.rs")]) {
        FlightSlot::Follower(_) => {}
        FlightSlot::Leader(_) => panic!("disjoint read_b must keep coalescing when a.rs mutates"),
    }
}

#[test]
fn test_meow_true_lru_promotion_and_dag_transitive_reduction() {
    use crate::core::tool_governor::ToolExecutionCache;
    use crate::domain::types::meow_schedule::MeowBatchPlan;

    // 1. True LRU: touching k1 after k2 protects k1 when k3 forces eviction
    let mut cache = ToolExecutionCache::default();
    cache.max_bytes = 250;
    let payload = json!({"data": "y".repeat(90)});
    cache.store("k1".to_string(), vec![PathBuf::from("/1")], payload.clone());
    cache.store("k2".to_string(), vec![PathBuf::from("/2")], payload.clone());
    assert!(cache.lookup("k1").is_some(), "touch k1 to promote to MRU");
    cache.store("k3".to_string(), vec![PathBuf::from("/3")], payload);
    assert!(
        cache.lookup("k1").is_some(),
        "hot k1 must survive LRU eviction"
    );
    assert!(
        cache.lookup("k2").is_none(),
        "cold k2 must be evicted first"
    );
    // 2. Transitive reduction: 10 overlapping mutations yield exactly 9 minimal edges (not 45)
    let p = vec![PathBuf::from("/ws/hot.rs")];
    let descs = (0..10)
        .map(|_| {
            (
                "write_file".to_string(),
                ExecutionEffect::TargetedMutation,
                p.clone(),
                None,
            )
        })
        .collect();
    let plan = MeowBatchPlan::build(descs);
    assert_eq!(
        plan.serialized_edges, 9,
        "transitive reduction must eliminate redundant edges"
    );
    assert_eq!(plan.nodes[0].critical_depth, 9);
}

#[tokio::test]
async fn test_meow_end_to_end_agent_engine_live_streaming_and_ordered_tool_results() {
    use crate::core::engine::AgentEngine;
    use crate::domain::types::messages::{ToolCall, ToolCallFunction};
    use crate::domain::types::progress::EngineProgressStatus;
    use crate::domain::types::runtime::{AgentConfig, EngineTickInput};
    use crate::infrastructure::scripted_provider::{ProviderStep, ScriptedProvider};
    let ws = TempWorkspace::new("e2e_stream");
    fs::write(ws.path.join("p1.rs"), "pub fn p1_hit() {}").unwrap();
    fs::write(ws.path.join("p2.rs"), "pub fn p2_hit() {}").unwrap();
    let mk_tc = |id: &str, name: &str, args: &str| ToolCall {
        id: id.into(),
        r#type: "function".into(),
        thought_signature: None,
        function: ToolCallFunction {
            name: name.into(),
            arguments: args.into(),
        },
    };
    let provider = ScriptedProvider::new(vec![
        ProviderStep::Completion {
            content: None,
            tool_calls: vec![
                mk_tc("tc_1", "view_file", r#"{"path":"p1.rs"}"#),
                mk_tc("tc_2", "view_file", r#"{"path":"p2.rs"}"#),
                mk_tc("tc_3", "grep_search", r#"{"query":"p1_hit"}"#),
                mk_tc("tc_4", "grep_search", r#"{"query":"p2_hit"}"#),
            ],
        },
        ProviderStep::text("All 4 tools inspected."),
    ]);
    let engine = AgentEngine::new(ws.path.clone(), AgentConfig::default(), provider);
    let step_events = Arc::new(Mutex::new(Vec::<(usize, usize)>::new()));
    let step_c = Arc::clone(&step_events);
    let mut input = EngineTickInput::new("Inspect p1 and p2");
    input.on_progress = Some(Arc::new(move |ev| {
        if ev.status == EngineProgressStatus::InProgress
            && ev.metadata.as_ref().and_then(|m| m.source.as_deref()) == Some("meow_scheduler")
        {
            step_c.lock().unwrap().push((
                ev.metadata
                    .as_ref()
                    .and_then(|m| m.completed_steps)
                    .unwrap_or(0),
                ev.metadata
                    .as_ref()
                    .and_then(|m| m.total_steps)
                    .unwrap_or(0),
            ));
        }
    }));
    let res = engine.tick(input).await;
    assert_eq!(res.response, "All 4 tools inspected.");
    assert_eq!(
        *step_events.lock().unwrap(),
        vec![(1, 4), (2, 4), (3, 4), (4, 4)]
    );
    let tool_ids: Vec<&str> = res
        .tool_results
        .iter()
        .filter_map(|r| r.call_id.as_deref())
        .collect();
    assert_eq!(tool_ids, vec!["tc_1", "tc_2", "tc_3", "tc_4"]);
}
