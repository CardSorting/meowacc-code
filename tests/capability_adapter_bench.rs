// [LAYER: UI]
//! Reproducible benchmarks & isolation proofs for HEAV3NS-MICRO's CapabilityIsolationAdapter,
//! paginated file cache, single-flight coalesced workspace search, and ToolExecutionCache.

use heav3ns_micro::core::capability_adapter::CapabilityIsolationAdapter;
use heav3ns_micro::core::engine::AgentEngine;
use heav3ns_micro::core::tool_governor::ToolExecutionCache;
use heav3ns_micro::domain::interfaces::ICapabilityIsolationAdapter;
use heav3ns_micro::domain::types::capability_lane::{CapabilityLane, CapabilityLanePolicy};
use heav3ns_micro::ui::files_rpc::handle_files_rpc;
use heav3ns_micro::ui::rpc_lanes::{classify_rpc_lane, execute_files_rpc_adapted};
use serde_json::json;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

fn create_bench_workspace(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("heav3ns-cap-bench-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src/domain")).expect("mkdir domain");
    fs::create_dir_all(dir.join("src/core")).expect("mkdir core");
    fs::create_dir_all(dir.join("src/ui")).expect("mkdir ui");

    for i in 0..40 {
        fs::write(
            dir.join(format!("src/domain/model_{i:02}.rs")),
            format!("// [LAYER: DOMAIN]\npub struct Model{i} {{ pub id: u64 }}\n"),
        )
        .expect("write domain");
        fs::write(
            dir.join(format!("src/core/service_{i:02}.rs")),
            format!("// [LAYER: CORE]\npub fn run_service_{i}() -> usize {{ {i} }}\n"),
        )
        .expect("write core");
        fs::write(
            dir.join(format!("src/ui/handler_{i:02}.rs")),
            format!("// [LAYER: UI]\npub fn handle_rpc_{i}() -> &'static str {{ \"ok\" }}\n"),
        )
        .expect("write ui");
    }

    let line = "pub fn paginated_benchmark_line(idx: usize) -> usize { idx.wrapping_mul(31) }\n";
    let mut big = String::with_capacity(1024 * 1024 + 256);
    while big.len() < 1024 * 1024 {
        big.push_str(line);
    }
    fs::write(dir.join("src/core/large_module.rs"), &big).expect("write large file");
    dir
}

#[tokio::test]
async fn benchmark_pass_comparison_workspace_rpcs_and_tool_cache() {
    let ws = create_bench_workspace("compare");
    let engine = Arc::new(AgentEngine::with_defaults(&ws));
    let adapter = CapabilityIsolationAdapter::new().into_shared();

    // --- 1. Paginated 1 MiB files.read (17 x 64 KiB pages): Baseline vs Adapted ---
    let t_base_read = Instant::now();
    let mut offset = 0usize;
    let mut base_pages = 0usize;
    let mut base_rev;
    loop {
        let resp = handle_files_rpc(
            "files.read",
            &json!({ "path": "src/core/large_module.rs", "offset": offset, "limit": 65536 }),
            &engine,
        );
        base_rev = resp["revision"].as_str().map(String::from);
        base_pages += 1;
        let more = resp["more"].as_bool().unwrap_or(false);
        offset = resp["nextOffset"].as_u64().unwrap_or(0) as usize;
        if !more || base_pages >= 32 {
            break;
        }
    }
    let base_read_us = t_base_read.elapsed().as_micros();

    let t_adapt_read = Instant::now();
    let mut offset = 0usize;
    let mut adapt_pages = 0usize;
    let mut adapt_rev;
    loop {
        let resp = execute_files_rpc_adapted(
            "files.read",
            &json!({ "path": "src/core/large_module.rs", "offset": offset, "limit": 65536 }),
            &engine,
            &adapter,
        )
        .await;
        adapt_rev = resp["revision"].as_str().map(String::from);
        adapt_pages += 1;
        let more = resp["more"].as_bool().unwrap_or(false);
        offset = resp["nextOffset"].as_u64().unwrap_or(0) as usize;
        if !more || adapt_pages >= 32 {
            break;
        }
    }
    let adapt_read_us = t_adapt_read.elapsed().as_micros();
    assert_eq!(base_pages, adapt_pages);
    assert!(base_rev.is_some());
    assert_eq!(
        base_rev, adapt_rev,
        "cached revision must match exact SHA-256"
    );

    // --- 2. 16x files.search omnibar burst: Baseline vs Adapted (single-flight + L1 cache) ---
    let t_base_search = Instant::now();
    for _ in 0..16 {
        let resp = handle_files_rpc("files.search", &json!({ "query": "service" }), &engine);
        assert!(resp["matched"].as_u64().unwrap_or(0) >= 40);
    }
    let base_search_us = t_base_search.elapsed().as_micros();

    let t_adapt_search = Instant::now();
    let mut handles = Vec::with_capacity(16);
    for _ in 0..16 {
        let eng = Arc::clone(&engine);
        let ad = Arc::clone(&adapter);
        handles.push(tokio::spawn(async move {
            execute_files_rpc_adapted("files.search", &json!({ "query": "service" }), &eng, &ad)
                .await
        }));
    }
    for h in handles {
        let resp = h.await.expect("join");
        assert!(resp["matched"].as_u64().unwrap_or(0) >= 40);
    }
    let adapt_search_us = t_adapt_search.elapsed().as_micros();

    // Warm 16x sequential adapted search (simulating repeated omnibar open)
    let t_warm_search = Instant::now();
    for _ in 0..16 {
        let resp = execute_files_rpc_adapted(
            "files.search",
            &json!({ "query": "service" }),
            &engine,
            &adapter,
        )
        .await;
        assert!(resp["matched"].as_u64().unwrap_or(0) >= 40);
    }
    let warm_search_us = t_warm_search.elapsed().as_micros();

    // --- 2b. Omnibar 7-keystroke distinct prefix storm ("s" -> "service"): Baseline vs WorkspaceFileIndex ---
    let prefixes = ["s", "se", "ser", "serv", "servi", "servic", "service"];
    let t_base_prefix = Instant::now();
    for q in &prefixes {
        let resp = handle_files_rpc("files.search", &json!({ "query": q }), &engine);
        assert!(resp["matched"].as_u64().unwrap_or(0) >= 40);
    }
    let base_prefix_us = t_base_prefix.elapsed().as_micros();

    // Fresh epoch so index is built from cold on first keystroke, then reused on keystrokes 2..7!
    adapter.bump_workspace_epoch();
    let t_adapt_prefix = Instant::now();
    for q in &prefixes {
        let resp =
            execute_files_rpc_adapted("files.search", &json!({ "query": q }), &engine, &adapter)
                .await;
        assert!(resp["matched"].as_u64().unwrap_or(0) >= 40);
    }
    let adapt_prefix_us = t_adapt_prefix.elapsed().as_micros();

    // --- 3. ToolExecutionCache: 400 stores + 2000 warm hits ---
    let mut cache = ToolExecutionCache::default();
    let payload = json!({
        "success": true,
        "content": "x".repeat(2048),
        "lines": 64
    });
    let keys: Vec<String> = (0..400).map(|i| format!("key_{i:04}")).collect();
    let t_cache = Instant::now();
    for (i, k) in keys.iter().enumerate() {
        cache.store(
            k.clone(),
            vec![PathBuf::from(format!("src/file_{i}.rs"))],
            payload.clone(),
        );
    }
    for _ in 0..5 {
        for k in &keys {
            assert!(cache.lookup(k).is_some());
        }
    }
    let tool_cache_us = t_cache.elapsed().as_micros();

    let stats = adapter.read_cache_stats();
    println!(
        "{}",
        json!({
            "paginated_1mib_read_base_us": base_read_us,
            "paginated_1mib_read_adapted_us": adapt_read_us,
            "paginated_read_speedup_x": (base_read_us as f64) / (adapt_read_us.max(1) as f64),
            "files_search_16x_base_us": base_search_us,
            "files_search_16x_concurrent_adapted_us": adapt_search_us,
            "files_search_16x_warm_adapted_us": warm_search_us,
            "files_search_concurrent_speedup_x": (base_search_us as f64) / (adapt_search_us.max(1) as f64),
            "files_search_warm_speedup_x": (base_search_us as f64) / (warm_search_us.max(1) as f64),
            "omnibar_7prefix_base_us": base_prefix_us,
            "omnibar_7prefix_adapted_us": adapt_prefix_us,
            "omnibar_7prefix_speedup_x": (base_prefix_us as f64) / (adapt_prefix_us.max(1) as f64),
            "tool_cache_400store_2000hit_us": tool_cache_us,
            "cache_stats": stats,
        })
    );
    let _ = fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn capability_adapter_isolates_external_network_flood_from_turns_and_control() {
    let mut overrides = HashMap::new();
    overrides.insert(
        CapabilityLane::ExternalNetwork,
        CapabilityLanePolicy {
            max_in_flight: 2,
            queue_wait_ms: 0,
            retry_after_ms: 250,
        },
    );
    let adapter = CapabilityIsolationAdapter::with_policies(overrides).into_shared();

    assert_eq!(
        classify_rpc_lane("git.push"),
        CapabilityLane::ExternalNetwork
    );
    assert_eq!(
        classify_rpc_lane("models.discover"),
        CapabilityLane::ExternalNetwork
    );
    assert_eq!(
        classify_rpc_lane("files.search"),
        CapabilityLane::WorkspaceIo
    );
    assert_eq!(
        classify_rpc_lane("task.submit"),
        CapabilityLane::TurnExecution
    );
    assert_eq!(classify_rpc_lane("task.cancel"), CapabilityLane::Control);

    // Saturate ExternalNetwork lane completely (2/2 permits held)
    let p1 = adapter
        .try_acquire(CapabilityLane::ExternalNetwork)
        .expect("net 1");
    let p2 = adapter
        .try_acquire(CapabilityLane::ExternalNetwork)
        .expect("net 2");
    let shed = adapter
        .try_acquire(CapabilityLane::ExternalNetwork)
        .err()
        .expect("3rd ExternalNetwork call must shed");
    assert_eq!(shed.code(), "CAPABILITY_LANE_SATURATED");
    assert_eq!(shed.retry_after_ms(), 250);

    // TurnExecution and Control remain 100% available!
    let p_turn = adapter
        .try_acquire(CapabilityLane::TurnExecution)
        .expect("TurnExecution must remain open while ExternalNetwork is saturated");
    let p_ctrl = adapter
        .try_acquire(CapabilityLane::Control)
        .expect("Control must remain open while ExternalNetwork is saturated");
    assert_eq!(p_turn.lane(), CapabilityLane::TurnExecution);
    assert_eq!(p_ctrl.lane(), CapabilityLane::Control);

    // Workspace epoch invalidation drops stale read cache immediately
    let ws = create_bench_workspace("inval");
    let engine = Arc::new(AgentEngine::with_defaults(&ws));
    let before = execute_files_rpc_adapted(
        "files.search",
        &json!({ "query": "brand_new_file" }),
        &engine,
        &adapter,
    )
    .await;
    assert_eq!(before["matched"].as_u64().unwrap_or(99), 0);

    fs::write(ws.join("src/core/brand_new_file.rs"), "// [LAYER: CORE]\n").expect("write new file");
    adapter.bump_workspace_epoch();
    let after = execute_files_rpc_adapted(
        "files.search",
        &json!({ "query": "brand_new_file" }),
        &engine,
        &adapter,
    )
    .await;
    assert_eq!(after["matched"].as_u64().unwrap_or(0), 1);

    drop(p1);
    drop(p2);
    drop(p_turn);
    drop(p_ctrl);
    let snap = adapter.snapshot_lane(CapabilityLane::ExternalNetwork);
    assert_eq!(snap.in_flight, 0);
    assert_eq!(snap.admitted_total, 2);
    assert_eq!(snap.shed_total, 1);
    let _ = fs::remove_dir_all(&ws);
}
