// [LAYER: UI]
//! Empirical 50-step CUA Profiler Benchmark & Typed-vs-Value CDP AXTree A/B Verification.
//!
//! Run in release mode for real RSS & macOS `sample` CPU profiling:
//!   cargo test --release --test reap_cua_profiler_bench -- --nocapture --ignored
//!   HEAV3NS_CUA_PROFILE_STEPS=500 /usr/bin/time -l <bench_bin> --nocapture --ignored

use heav3ns_micro::domain::cua_snapshot_ledger::CuaSnapshotLedger;
use heav3ns_micro::domain::types::computer_use_types::UiElement;
use heav3ns_micro::plumbing::cdp_protocol::{
    cdp_json_matches_rpc_id, encode_ws_client_frame_into, try_decode_ws_frame, WsOpcode,
};
use heav3ns_micro::plumbing::cua_context_budget::{
    extract_deterministic_cua_screen_hash, is_routine_progressing_cua_tool_slice,
    project_cua_tool_output_for_wire,
};
use heav3ns_micro::plumbing::cua_perception::{
    evaluate_pixel_guard_rgba, parse_visual_regions_rgba, DecodedRgbaImage,
};
use heav3ns_micro::plumbing::web_a11y_cdp::normalize_cdp_ax_tree_scoped;
use heav3ns_micro::plumbing::web_a11y_cdp_typed::normalize_cdp_ax_tree_from_rpc_json;
use heav3ns_micro::plumbing::web_a11y_diff::diff_a11y_snapshots;
use heav3ns_micro::plumbing::web_a11y_query::query_a11y_nodes;
use heav3ns_micro::plumbing::web_a11y_tree::{A11yQueryFilter, A11ySnapshotOptions};
use serde_json::{json, Value};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

struct CountingAlloc;
static COUNTING_ON: AtomicBool = AtomicBool::new(false);
static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);
static ALLOC_BYTES: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING_ON.load(Ordering::Relaxed) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
            ALLOC_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

fn measure_allocs<T, F: FnOnce() -> T>(f: F) -> (T, usize, usize, u128) {
    ALLOC_COUNT.store(0, Ordering::SeqCst);
    ALLOC_BYTES.store(0, Ordering::SeqCst);
    COUNTING_ON.store(true, Ordering::SeqCst);
    let t0 = Instant::now();
    let res = f();
    let us = t0.elapsed().as_micros();
    COUNTING_ON.store(false, Ordering::SeqCst);
    (
        res,
        ALLOC_COUNT.load(Ordering::SeqCst),
        ALLOC_BYTES.load(Ordering::SeqCst),
        us,
    )
}

/// Generates a realistic 4,500-node Chrome CDP `Accessibility.getFullAXTree` JSON-RPC envelope
/// complete with real Blink bloat (`chromeRole`, `ignoredReasons`, `sources`, `properties`, `relatedNodes`).
fn build_realistic_chrome_4500_node_rpc_json(step_seed: usize) -> String {
    let total = 4_500usize;
    let mut nodes = Vec::with_capacity(total + 2);
    let mut top_children = Vec::with_capacity(3);
    top_children.push(json!("nav_lm"));
    top_children.push(json!("main_lm"));
    nodes.push(json!({
        "nodeId": "root",
        "ignored": false,
        "role": { "type": "role", "value": "RootWebArea" },
        "chromeRole": { "type": "internalRole", "value": 144 },
        "name": { "type": "computedString", "value": "Enterprise Checkout Console", "sources": [{ "type": "attribute", "attribute": "title" }] },
        "childIds": top_children
    }));

    let nav_children: Vec<Value> = (1..=120).map(|i| json!(format!("nav_{i}"))).collect();
    nodes.push(json!({
        "nodeId": "nav_lm",
        "ignored": false,
        "role": { "type": "role", "value": "navigation" },
        "chromeRole": { "type": "internalRole", "value": 118 },
        "name": { "type": "computedString", "value": "Primary Nav" },
        "childIds": nav_children
    }));
    for i in 1..=120usize {
        nodes.push(json!({
            "nodeId": format!("nav_{i}"),
            "ignored": false,
            "backendDOMNodeId": 10_000 + i as i64,
            "role": { "type": "role", "value": "link" },
            "chromeRole": { "type": "internalRole", "value": 97 },
            "name": {
                "type": "computedString",
                "value": format!("Section Link {i}"),
                "sources": [{ "type": "contents", "value": { "type": "computedString", "value": format!("Section Link {i}") } }]
            },
            "properties": [
                { "name": "focusable", "value": { "type": "booleanOrUndefined", "value": true } },
                { "name": "url", "value": { "type": "string", "value": format!("/section/{i}") } }
            ]
        }));
    }

    let main_count = total - 122;
    let main_children: Vec<Value> = (0..main_count).map(|i| json!(format!("m_{i}"))).collect();
    nodes.push(json!({
        "nodeId": "main_lm",
        "ignored": false,
        "role": { "type": "role", "value": "main" },
        "chromeRole": { "type": "internalRole", "value": 105 },
        "name": { "type": "computedString", "value": "Checkout Workspace" },
        "childIds": main_children
    }));

    for i in 0..main_count {
        if i % 10 < 7 {
            // 70% ignored / generic layout wrappers (typical React/Angular/Material DOM ratio)
            nodes.push(json!({
                "nodeId": format!("m_{i}"),
                "ignored": i % 2 == 0,
                "ignoredReasons": [
                    { "name": "uninteresting", "value": { "type": "boolean", "value": true } }
                ],
                "role": { "type": "role", "value": if i % 2 == 0 { "none" } else { "generic" } },
                "chromeRole": { "type": "internalRole", "value": 81 },
                "properties": [
                    { "name": "focusable", "value": { "type": "booleanOrUndefined", "value": false } }
                ]
            }));
        } else if i % 30 == 7 {
            nodes.push(json!({
                "nodeId": format!("m_{i}"),
                "ignored": false,
                "backendDOMNodeId": 20_000 + i as i64,
                "role": { "type": "role", "value": "textbox" },
                "chromeRole": { "type": "internalRole", "value": 173 },
                "name": {
                    "type": "computedString",
                    "value": if i == 7 { "Order Reference" } else { "Field Input" },
                    "sources": [{ "type": "relatedElement", "attribute": "aria-labelledby" }]
                },
                "value": { "type": "string", "value": format!("ORD-{step_seed}-{i}") },
                "properties": [
                    { "name": "focusable", "value": { "type": "booleanOrUndefined", "value": true } },
                    { "name": "focused", "value": { "type": "booleanOrUndefined", "value": i == 7 } },
                    { "name": "required", "value": { "type": "booleanOrUndefined", "value": true } },
                    { "name": "describedby", "value": { "type": "idrefList", "relatedNodes": [{ "backendDOMNodeId": 99_001, "text": "Enter invoice code" }] } }
                ]
            }));
        } else {
            nodes.push(json!({
                "nodeId": format!("m_{i}"),
                "ignored": false,
                "backendDOMNodeId": 30_000 + i as i64,
                "role": { "type": "role", "value": "button" },
                "chromeRole": { "type": "internalRole", "value": 24 },
                "name": {
                    "type": "computedString",
                    "value": if i == 27 { "Submit Payment" } else { "Row Action" },
                    "sources": [{ "type": "contents" }]
                },
                "properties": [
                    { "name": "focusable", "value": { "type": "booleanOrUndefined", "value": true } },
                    { "name": "disabled", "value": { "type": "booleanOrUndefined", "value": false } }
                ]
            }));
        }
    }

    serde_json::to_string(&json!({
        "id": 42,
        "sessionId": "SID-BENCH-1",
        "result": { "nodes": nodes }
    }))
    .unwrap()
}

/// Proves bit-for-bit semantic parity between typed zero-`Value` CDP AXTree normalization and
/// legacy `serde_json::Value` normalization, and asserts >= 3x allocation/byte savings.
#[test]
fn test_reap_t3_typed_cdp_ax_tree_parity_and_allocation_reduction() {
    let rpc_json = build_realistic_chrome_4500_node_rpc_json(1);
    assert!(cdp_json_matches_rpc_id(&rpc_json, 42));
    assert!(!cdp_json_matches_rpc_id(&rpc_json, 43));

    let opts = A11ySnapshotOptions {
        max_nodes: 160,
        include_yaml: true,
        ..A11ySnapshotOptions::default()
    };

    let (snap_val, val_allocs, val_bytes, val_us) = measure_allocs(|| {
        let env: Value = serde_json::from_str(&rpc_json).unwrap();
        let raw_nodes = env["result"]["nodes"].as_array().unwrap();
        normalize_cdp_ax_tree_scoped(raw_nodes, &[], "https://shop.test/checkout", "Checkout", &opts)
    });

    let (snap_typed, typed_allocs, typed_bytes, typed_us) = measure_allocs(|| {
        normalize_cdp_ax_tree_from_rpc_json(
            &rpc_json,
            &[],
            "https://shop.test/checkout",
            "Checkout",
            &opts,
        )
        .unwrap()
    });

    assert_eq!(
        snap_typed, snap_val,
        "Typed zero-Value CDP AXTree normalizer MUST produce bit-for-bit identical NormalizedA11ySnapshot"
    );
    eprintln!(
        "[REAP CDP 4500-node A/B] json={}KB | Value: {} allocs / {}KB / {}us | Typed: {} allocs / {}KB / {}us | reduction: {:.2}x allocs, {:.2}x bytes, {:.2}x speed",
        rpc_json.len() / 1024,
        val_allocs,
        val_bytes / 1024,
        val_us,
        typed_allocs,
        typed_bytes / 1024,
        typed_us,
        val_allocs as f64 / typed_allocs.max(1) as f64,
        val_bytes as f64 / typed_bytes.max(1) as f64,
        val_us as f64 / typed_us.max(1) as f64,
    );
    assert!(
        typed_allocs * 10 <= val_allocs,
        "Typed CDP AXTree must cut allocations by >= 10x (Value={val_allocs}, Typed={typed_allocs})"
    );
    assert!(
        typed_bytes * 3 <= val_bytes,
        "Typed CDP AXTree must cut allocated bytes by >= 3x (Value={val_bytes}, Typed={typed_bytes})"
    );
}

/// 50-step (or `HEAV3NS_CUA_PROFILE_STEPS`) full CUA pipeline benchmark for release profiling
/// via `/usr/bin/time -l` and macOS `sample <pid>`.
#[test]
#[ignore]
fn bench_cua_50_step_live_profiler_trace() {
    let steps: usize = std::env::var("HEAV3NS_CUA_PROFILE_STEPS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(50);

    // Pre-build 4 rotating realistic 4,500-node Chrome payloads (simulating state mutations)
    let payloads: Vec<String> = (0..4)
        .map(build_realistic_chrome_4500_node_rpc_json)
        .collect();
    let opts = A11ySnapshotOptions {
        max_nodes: 160,
        include_yaml: true,
        ..A11ySnapshotOptions::default()
    };
    let filter = A11yQueryFilter {
        role: Some("button".into()),
        name: Some("submit".into()),
        landmark: Some("main".into()),
        interactive_only: true,
        ..A11yQueryFilter::default()
    };

    // Synthetic 640x400 RGBA screenshot buffer for PixelGuard + SoM visual region perception
    let w = 640u32;
    let h = 400u32;
    let mut base_rgba = vec![24u8; (w * h * 4) as usize];
    for y in 60..110 {
        for x in 120..300 {
            let i = ((y * w + x) * 4) as usize;
            base_rgba[i] = 220;
            base_rgba[i + 1] = 230;
            base_rgba[i + 2] = 245;
            base_rgba[i + 3] = 255;
        }
    }
    let img = DecodedRgbaImage { width: w, height: h, rgba: base_rgba };

    let mut ledger = CuaSnapshotLedger::new();
    let mut ws_buf = Vec::with_capacity(256 * 1024);
    let mut prev_snap = None;

    let mut t_cdp_us = 0u128;
    let mut t_query_diff_us = 0u128;
    let mut t_ledger_us = 0u128;
    let mut t_budget_us = 0u128;
    let mut t_vision_us = 0u128;
    let mut t_ws_us = 0u128;

    let t_total = Instant::now();
    for step in 0..steps {
        let rpc = &payloads[step % payloads.len()];

        let t0 = Instant::now();
        let snap = normalize_cdp_ax_tree_from_rpc_json(
            rpc,
            &[],
            "https://shop.test/checkout",
            "Checkout",
            &opts,
        )
        .unwrap();
        t_cdp_us += t0.elapsed().as_micros();

        let t1 = Instant::now();
        let hits = query_a11y_nodes(&snap.nodes, &filter);
        assert!(!hits.is_empty());
        if let Some(ref prev) = prev_snap {
            let _diff = diff_a11y_snapshots(prev, &snap);
        }
        t_query_diff_us += t1.elapsed().as_micros();

        let t2 = Instant::now();
        let ui_els: Vec<UiElement> = snap
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| UiElement {
                id: n.a11y_ref.clone(),
                som_id: (i + 1) as u32,
                role: n.role.clone(),
                label: n.name.clone(),
                value: n.value.clone(),
                bounds: [(i as i32 * 10) % 1200, (i as i32 * 24) % 700, 120, 32],
                enabled: !n.disabled,
                focused: n.focused,
            })
            .collect();
        let (_stored, _changed, _removed, _inc) =
            ledger.record_snapshot("workspace:bench", 1001, "win-1", ui_els, true);
        t_ledger_us += t2.elapsed().as_micros();

        let t3 = Instant::now();
        let tool_out = json!({
            "ok": true,
            "url": snap.url,
            "stateHash": format!("h_{step}"),
            "interactiveCount": snap.interactive_count,
            "ariaYaml": snap.aria_yaml,
            "timingMs": 12
        });
        let _h = extract_deterministic_cua_screen_hash(&tool_out);
        let _wire = project_cua_tool_output_for_wire("browser_use", &tool_out);
        let _routine = is_routine_progressing_cua_tool_slice(&[(
            "browser_use",
            "{\"ok\":true,\"stateChanged\":true,\"error\":null}",
        )]);
        t_budget_us += t3.elapsed().as_micros();

        let t4 = Instant::now();
        let _pg = evaluate_pixel_guard_rgba(&img, &img, 200, 85, 8, 8);
        let _regions = parse_visual_regions_rgba(&img, "bench_digest".to_string(), 0.25, 48, true);
        t_vision_us += t4.elapsed().as_micros();

        let t5 = Instant::now();
        encode_ws_client_frame_into(WsOpcode::Text, &rpc.as_bytes()[..4096], [1, 2, 3, 4], &mut ws_buf);
        let (_frame, _) = try_decode_ws_frame(&ws_buf).unwrap().unwrap();
        t_ws_us += t5.elapsed().as_micros();

        prev_snap = Some(snap);
    }
    let total_ms = t_total.elapsed().as_secs_f64() * 1000.0;
    let sum_us = (t_cdp_us + t_query_diff_us + t_ledger_us + t_budget_us + t_vision_us + t_ws_us).max(1) as f64;
    eprintln!(
        "\n[REAP 50-STEP CUA PROFILE] steps={} total={:.2}ms ({:.3}ms/step)\n  cdp_typed_ax_tree: {:>7}us ({:>5.1}%)\n  query_and_diff:    {:>7}us ({:>5.1}%)\n  snapshot_ledger:   {:>7}us ({:>5.1}%)\n  budget_and_hash:   {:>7}us ({:>5.1}%)\n  vision_pg_som:     {:>7}us ({:>5.1}%)\n  ws_frame_codec:    {:>7}us ({:>5.1}%)",
        steps,
        total_ms,
        total_ms / steps as f64,
        t_cdp_us, (t_cdp_us as f64 * 100.0) / sum_us,
        t_query_diff_us, (t_query_diff_us as f64 * 100.0) / sum_us,
        t_ledger_us, (t_ledger_us as f64 * 100.0) / sum_us,
        t_budget_us, (t_budget_us as f64 * 100.0) / sum_us,
        t_vision_us, (t_vision_us as f64 * 100.0) / sum_us,
        t_ws_us, (t_ws_us as f64 * 100.0) / sum_us,
    );
}
