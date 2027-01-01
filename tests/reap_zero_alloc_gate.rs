// [LAYER: UI]
//! REAP Tier-3 Mechanical Zero-Allocation CI Gate & Tier-4 Compile-Time Struct Proofs.
//!
//! Adapted directly from `reap-case-study` Pattern 1 (`ScopedAllocCounter`) & Pattern 4
//! (`static_assert(sizeof)`). Wraps `std::alloc::System` inside this standalone integration
//! test binary so production builds carry zero allocator overhead while CI mechanically fails
//! on even a single unintended heap allocation on guarded hot paths.

use heav3ns_micro::core::equilibrium_controller::{classify_rpc_method, EquilibriumController};
use heav3ns_micro::core::striped_session_bus::StripedSessionBus;
use heav3ns_micro::domain::arena::{ArenaAllocator, SlabBufferSnapshot};
use heav3ns_micro::domain::interfaces::interop::{
    ControlTransportStats, ControlWireFormat, IControlTransport,
};
use heav3ns_micro::domain::types::equilibrium_types::EquilibriumConfig;
use heav3ns_micro::domain::types::resource_profile::{
    ResourceBudgetLimits, ResourceBudgetProfile,
};
use heav3ns_micro::infrastructure::interop_transport::StreamJsonlTransport;
use heav3ns_micro::plumbing::crc32::{crc32, crc32_two};
use heav3ns_micro::plumbing::egress_guard::is_loopback_endpoint;
use heav3ns_micro::plumbing::hash_and_math::fnv1a_32;
use heav3ns_micro::plumbing::latency_window::StaticLatencyWindow;
use heav3ns_micro::plumbing::liveness_guard::{
    DecisionLivenessGuard, LivenessStats, LivenessStepInput, LivenessVerdict,
};
use heav3ns_micro::plumbing::sequence_guard::{
    classify_wrapping_sequence, ActionFrameEnvelope, ActionGuardVerdict, ActionSequenceGuard,
    SequenceGuardConfig, SequenceGuardStats, SequenceOrder,
};
use heav3ns_micro::plumbing::text_tokens::{
    constant_time_eq, estimate_text_tokens, safe_utf8_prefix,
};
use heav3ns_micro::plumbing::traversal_guard::{
    buffer_looks_binary, is_ignored_workspace_dir, is_likely_binary_extension,
};
use heav3ns_micro::plumbing::wire_cursor::{
    decode_hctl_frame_into, encode_hctl_frame_into, scan_jsonl_envelope_zero_copy,
    ControlFrameHeader, WireCursor, HCTL_FLAG_JSON, HCTL_HEADER_LEN,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::VecDeque;
use std::io::Cursor;
use std::sync::Arc;

struct CountingAlloc;

thread_local! {
    static COUNTING_ACTIVE: Cell<bool> = const { Cell::new(false) };
    static ALLOC_COUNT: Cell<usize> = const { Cell::new(0) };
    static ALLOC_BYTES: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        COUNTING_ACTIVE.with(|active| {
            if active.get() {
                ALLOC_COUNT.with(|c| c.set(c.get().saturating_add(1)));
                ALLOC_BYTES.with(|b| b.set(b.get().saturating_add(layout.size())));
            }
        });
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        COUNTING_ACTIVE.with(|active| {
            if active.get() {
                ALLOC_COUNT.with(|c| c.set(c.get().saturating_add(1)));
                ALLOC_BYTES.with(|b| b.set(b.get().saturating_add(new_size)));
            }
        });
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL_COUNTING_ALLOC: CountingAlloc = CountingAlloc;

struct ScopedAllocCounter {
    prev_active: bool,
    prev_count: usize,
    prev_bytes: usize,
}

impl ScopedAllocCounter {
    fn start() -> Self {
        let prev_active = COUNTING_ACTIVE.with(|a| {
            let old = a.get();
            a.set(true);
            old
        });
        let prev_count = ALLOC_COUNT.with(|c| {
            let old = c.get();
            c.set(0);
            old
        });
        let prev_bytes = ALLOC_BYTES.with(|b| {
            let old = b.get();
            b.set(0);
            old
        });
        Self {
            prev_active,
            prev_count,
            prev_bytes,
        }
    }

    fn stats(&self) -> (usize, usize) {
        (ALLOC_COUNT.with(Cell::get), ALLOC_BYTES.with(Cell::get))
    }
}

impl Drop for ScopedAllocCounter {
    fn drop(&mut self) {
        COUNTING_ACTIVE.with(|a| a.set(self.prev_active));
        ALLOC_COUNT.with(|c| c.set(self.prev_count));
        ALLOC_BYTES.with(|b| b.set(self.prev_bytes));
    }
}

// ============================================================================
// TIER-4 COMPILE-TIME STRUCT SIZE PROOFS (cannot compile if layouts regress)
// ============================================================================
const _: () = {
    assert!(std::mem::size_of::<SlabBufferSnapshot>() <= 32);
    assert!(std::mem::size_of::<SequenceOrder>() <= 2);
    assert!(std::mem::size_of::<SequenceGuardConfig>() <= 48);
    assert!(std::mem::size_of::<SequenceGuardStats>() <= 80);
    assert!(std::mem::size_of::<LivenessStats>() <= 80);
    assert!(std::mem::size_of::<LivenessVerdict>() <= 96);
    assert!(std::mem::size_of::<ControlFrameHeader>() == HCTL_HEADER_LEN);
    assert!(std::mem::size_of::<ControlWireFormat>() == 1);
    assert!(std::mem::size_of::<ControlTransportStats>() == 48);
    assert!(std::mem::size_of::<ResourceBudgetProfile>() == 1);
    assert!(std::mem::size_of::<ResourceBudgetLimits>() <= 64);
    assert!(std::mem::size_of::<StaticLatencyWindow<256>>() <= 2_112);
};

#[test]
fn test_reap_t3_plumbing_hot_paths_zero_alloc() {
    let payload = b"heav3ns-micro-sovereign-frame-payload-0123456789abcdef";
    let hdr = b"HOEJ\x01\x01\x01\x00\x36\x00\x00\x00";
    let text = "The quick brown fox jumps over the constrained edge runtime.";
    let methods = [
        "hello",
        "snapshot",
        "cancel",
        "approval.grant",
        "equilibrium.status",
        "files.read",
        "queue.enqueue",
        "turn.submit",
        "unknown.custom",
    ];

    let guard = ScopedAllocCounter::start();
    let mut acc = 0u64;
    for i in 0..512u32 {
        acc = acc.wrapping_add(crc32(payload) as u64);
        acc = acc.wrapping_add(crc32_two(hdr, payload) as u64);
        acc = acc.wrapping_add(fnv1a_32(payload) as u64);
        acc = acc.wrapping_add(constant_time_eq(payload, payload) as u64);
        acc = acc.wrapping_add(estimate_text_tokens(text) as u64);
        acc = acc.wrapping_add(safe_utf8_prefix(text, 24).len() as u64);
        acc = acc.wrapping_add(is_loopback_endpoint("http://127.0.0.1:11434/v1") as u64);
        acc = acc.wrapping_add(is_ignored_workspace_dir("node_modules") as u64);
        acc = acc.wrapping_add(is_likely_binary_extension("archive.tar.gz") as u64);
        acc = acc.wrapping_add(buffer_looks_binary(payload) as u64);
        let _cls = classify_rpc_method(methods[(i as usize) % methods.len()]);
    }
    let (allocs, bytes) = guard.stats();
    drop(guard);

    assert_ne!(acc, 0);
    assert_eq!(
        allocs, 0,
        "Plumbing + RPC classification hot loop must perform 0 heap allocations (got {allocs} allocs / {bytes}B)"
    );
}

#[test]
fn test_reap_t3_arena_lazy_commit_and_steady_state_zero_alloc() {
    let mut arena = ArenaAllocator::for_profile(ResourceBudgetProfile::MicroEdge);
    assert_eq!(arena.committed_bytes(), 0, "Lazy ArenaAllocator must commit 0 bytes until first write");
    assert_eq!(arena.capacity_bytes(), 256 * 1024);
    let _ = arena.allocate_node(1, 0xFF).unwrap();
    arena.reset();

    let guard = ScopedAllocCounter::start();
    for cycle in 0..128u32 {
        let _node = arena.allocate_node(cycle, 0xAA).unwrap();
        let (off, len) = arena.allocate_str("constrained-edge-payload").unwrap();
        let s = arena.read_str(off, len).unwrap();
        assert_eq!(s.len(), 24);
        arena.reset();
    }
    let (allocs, bytes) = guard.stats();
    drop(guard);

    assert_eq!(
        allocs, 0,
        "ArenaAllocator steady-state allocate/read/reset loop must perform 0 heap allocations (got {allocs} allocs / {bytes}B)"
    );
}

#[test]
fn test_reap_t3_equilibrium_static_window_and_sequence_validate_zero_alloc() {
    let mut window: VecDeque<u32> = VecDeque::with_capacity(64);
    for s in 1..=32u32 {
        window.push_back(s);
    }
    let eq = EquilibriumController::new(EquilibriumConfig::default());
    let mut seq_guard = ActionSequenceGuard::new(SequenceGuardConfig {
        max_actions_per_window: 1_000,
        min_mutating_cooldown_ms: 0,
        ..SequenceGuardConfig::default()
    });
    let mut frame = ActionFrameEnvelope {
        seq: 1,
        timestamp_ms: 1_000,
        action_kind: "click".to_string(),
        x: Some(100.0),
        y: Some(200.0),
        mutating: false,
    };
    for s in 1..=64u32 {
        frame.seq = s;
        frame.timestamp_ms = 1_000 + (s as u64) * 5;
        let _ = seq_guard.validate(&frame);
    }
    eq.record_class_a_latency_at(150, 1_000);

    let mut stat_win: StaticLatencyWindow<256> = StaticLatencyWindow::new();
    let sample_jsonl = r#"{"v":1,"id":"req-99","method":"files.read","params":{"path":"src/lib.rs"}}"#;
    let mut hdr_bytes = [0u8; HCTL_HEADER_LEN];
    hdr_bytes[0..4].copy_from_slice(b"HCTL");
    hdr_bytes[4] = 1;
    hdr_bytes[5] = 0;

    let guard = ScopedAllocCounter::start();
    for step in 0..128u32 {
        let s = 65 + step;
        let ord = classify_wrapping_sequence(Some(s - 1), &window, s);
        assert_eq!(ord, SequenceOrder::Forward { large_gap: false });
        let _state = eq.record_class_a_latency_at(120 + (step as u64) * 3, 2_000 + (step as u64) * 10);
        stat_win.record(200 + step as u64);
        let _ = stat_win.p99_us();
        let _ = stat_win.percentiles_us();
        let env = scan_jsonl_envelope_zero_copy(sample_jsonl);
        assert_eq!(env.method, Some("files.read"));
        let _hdr = ControlFrameHeader::decode_bytes(&hdr_bytes).unwrap();
        let mut cur = WireCursor::from_slice(&hdr_bytes);
        let _ = cur.take_u32_le().unwrap();
        if step < 48 {
            frame.seq = s;
            frame.timestamp_ms = 5_000 + (step as u64) * 50;
            assert!(matches!(seq_guard.validate(&frame), ActionGuardVerdict::Accepted { .. }));
        }
    }
    let (allocs, bytes) = guard.stats();
    drop(guard);

    assert_eq!(
        allocs, 0,
        "Equilibrium StaticLatencyWindow + SequenceGuard + WireCursor hot loop must perform 0 heap allocations (got {allocs} allocs / {bytes}B)"
    );
}

#[test]
fn test_reap_t3_stream_jsonl_transport_slab_reuse_zero_alloc() {
    let mut wire = Vec::new();
    for i in 0..64u32 {
        wire.extend_from_slice(format!("{{\"v\":1,\"id\":\"r{i}\",\"method\":\"hello\"}}\n").as_bytes());
    }
    let mut transport = StreamJsonlTransport::new(
        Cursor::new(wire),
        Vec::<u8>::with_capacity(4096),
        "test-jsonl",
        64 * 1024,
    );
    let mut scratch = Vec::with_capacity(1024);

    let guard = ScopedAllocCounter::start();
    let mut count = 0usize;
    while let Some(n) = transport.recv_frame_into(&mut scratch).unwrap() {
        assert!(n > 10);
        let line = std::str::from_utf8(&scratch).unwrap();
        assert_eq!(scan_jsonl_envelope_zero_copy(line).method, Some("hello"));
        count += 1;
    }
    let (allocs, bytes) = guard.stats();
    drop(guard);

    assert_eq!(count, 64);
    assert_eq!(
        allocs, 0,
        "StreamJsonlTransport::recv_frame_into with pre-reserved scratch slab must perform 0 heap allocations (got {allocs} allocs / {bytes}B)"
    );
}

#[test]
fn test_reap_t3_liveness_striped_bus_and_hctl_slab_zero_alloc() {
    let mut liv = DecisionLivenessGuard::default();
    let mut step = LivenessStepInput {
        app: "Chrome".to_string(),
        window: "Main".to_string(),
        action: "click".to_string(),
        x: Some(120.0),
        y: Some(240.0),
        screen_hash: 1,
        tick: 1,
    };
    let bus = Arc::new(StripedSessionBus::default());
    let (_g1, rx1) = bus.register_guarded(1);
    let (_g2, rx2) = bus.register_guarded(2);
    let shared_msg = Arc::new(serde_json::json!({ "kind": "tick" }));
    let mut tx_slab = Vec::with_capacity(512);
    let mut rx_slab = Vec::with_capacity(512);
    let raw_payload = br#"{"v":1,"id":"h1","method":"ping"}"#;

    // Warm one cycle
    let _ = liv.record_step(&step);
    let _ = bus.broadcast_arc(&shared_msg);
    let _ = rx1.try_recv();
    let _ = rx2.try_recv();
    encode_hctl_frame_into(raw_payload, HCTL_FLAG_JSON, 64 * 1024, &mut tx_slab).unwrap();
    decode_hctl_frame_into(&tx_slab, 64 * 1024, &mut rx_slab).unwrap();

    let guard = ScopedAllocCounter::start();
    for i in 2..=129u64 {
        step.screen_hash = i;
        step.tick = i;
        assert!(matches!(liv.record_step(&step), LivenessVerdict::Progressing { .. }));
        let rep = bus.broadcast_arc(&shared_msg);
        assert_eq!(rep.attempted, 2);
        let _ = rx1.try_recv();
        let _ = rx2.try_recv();
        encode_hctl_frame_into(raw_payload, HCTL_FLAG_JSON, 64 * 1024, &mut tx_slab).unwrap();
        decode_hctl_frame_into(&tx_slab, 64 * 1024, &mut rx_slab).unwrap();
        assert_eq!(rx_slab.as_slice(), raw_payload);
    }
    let (allocs, bytes) = guard.stats();
    drop(guard);

    assert_eq!(
        allocs, 0,
        "DecisionLivenessGuard + StripedSessionBus bitmask broadcast + HCTL v1 slab RX/TX must perform 0 heap allocations (got {allocs} allocs / {bytes}B)"
    );
}

#[test]
fn test_reap_t3_pass3_secret_redactor_slicing8_and_glxb_parity() {
    use heav3ns_micro::plumbing::crc32::crc32_const;
    use heav3ns_micro::plumbing::secret_redactor::{CredentialDenyScope, DeterministicSecretRedactor};
    use meow_joy::plumbing::jsonb::{
        decode_jsonb_shard, encode_compressed_jsonb_shard, encode_raw_jsonb_shard,
    };

    // Warm OnceLock<RegexSet> once before zero-alloc measurement
    let clean_text = "fn process_frame(seq: u64, bytes: &[u8]) -> usize { bytes.len() + seq as usize }";
    assert!(matches!(
        DeterministicSecretRedactor::redact_cow(clean_text),
        std::borrow::Cow::Borrowed(_)
    ));
    let dirty = "Authorization: Bearer super_secret_token_value_1234567890";
    assert!(DeterministicSecretRedactor::redact(dirty).contains("[REDACTED:bearer_token]"));

    let paths = [
        "src/core/engine.rs",
        "docs/reap-constrained-edge/README.md",
        "C:\\Users\\dev\\.env.example",
        "/home/app/.ssh/id_rsa",
        "nested/a/../b/.aws/credentials",
        "workspace/.env.production",
    ];
    let mut crc_buf = [0u8; 129];
    for (i, b) in crc_buf.iter_mut().enumerate() {
        *b = ((i as u32).wrapping_mul(73).wrapping_add(19) & 0xFF) as u8;
    }

    let guard = ScopedAllocCounter::start();
    let mut acc = 0u64;
    for i in 0..128usize {
        let p = paths[i % paths.len()];
        acc = acc.wrapping_add(
            DeterministicSecretRedactor::classify_sensitive_path(p, CredentialDenyScope::ModelContext)
                .is_some() as u64,
        );
        acc = acc.wrapping_add(
            DeterministicSecretRedactor::classify_sensitive_path(p, CredentialDenyScope::Process)
                .is_some() as u64,
        );
        let cow = DeterministicSecretRedactor::redact_cow(clean_text);
        acc = acc.wrapping_add(cow.len() as u64);
        let slice = &crc_buf[..=i];
        let c = crc32(slice);
        assert_eq!(c, crc32_const(slice));
        acc = acc.wrapping_add(c as u64);
    }
    let (allocs, bytes) = guard.stats();
    drop(guard);

    assert_ne!(acc, 0);
    assert_eq!(
        allocs, 0,
        "Pass-3 classify_sensitive_path + redact_cow(clean) + Slicing-by-8 crc32 must perform 0 heap allocations (got {allocs} allocs / {bytes}B)"
    );

    // Verify single-buffer GLXB v3 compressed & raw shard roundtrip parity
    let records: Vec<(u32, String)> = (0..16u32)
        .map(|k| (k, format!("sovereign-record-payload-repeated-block-{k}")))
        .collect();
    let (compressed, raw_len, was_compressed) = encode_compressed_jsonb_shard(&records).unwrap();
    assert!(was_compressed && raw_len > compressed.len());
    let decoded_c: Vec<(u32, String)> = decode_jsonb_shard(&compressed).unwrap();
    assert_eq!(decoded_c, records);

    let (raw_frame, raw_len2, was_c2) = encode_raw_jsonb_shard(&records).unwrap();
    assert!(!was_c2 && raw_len2 == raw_len);
    let decoded_r: Vec<(u32, String)> = decode_jsonb_shard(&raw_frame).unwrap();
    assert_eq!(decoded_r, records);
}

#[test]
fn test_reap_t3_pass4_tool_cache_streaming_sha256_single_alloc_key() {
    use heav3ns_micro::core::tool_governor::ToolExecutionCache;
    use std::path::Path;

    let mut args_dot = serde_json::Map::new();
    args_dot.insert("path".to_string(), serde_json::json!("."));
    args_dot.insert("query".to_string(), serde_json::json!("EquilibriumController"));
    args_dot.insert("max_results".to_string(), serde_json::json!(25));

    let mut args_nodot = serde_json::Map::new();
    args_nodot.insert("query".to_string(), serde_json::json!("EquilibriumController"));
    args_nodot.insert("max_results".to_string(), serde_json::json!(25));

    let cwd = Path::new("/workspace/project");
    let k1 = ToolExecutionCache::compute_key("grep_search", &args_dot, cwd);
    let k2 = ToolExecutionCache::compute_key("grep_search", &args_nodot, cwd);
    assert_eq!(k1, k2, "streaming SHA-256 must produce identical key when stripping default path");
    assert_eq!(k1.len(), 64);

    // Measure allocations per compute_key call: MUST be <= 1 (ONLY the returned 64-byte hex String;
    // 0 Map::clone() and 0 intermediate serde_json::to_string allocations!)
    let guard = ScopedAllocCounter::start();
    let mut acc = 0usize;
    for _ in 0..64 {
        let k = ToolExecutionCache::compute_key("grep_search", &args_dot, cwd);
        acc = acc.wrapping_add(k.len());
    }
    let (allocs, bytes) = guard.stats();
    drop(guard);

    assert_eq!(acc, 64 * 64);
    assert!(
        allocs <= 64,
        "Streaming ToolExecutionCache::compute_key must perform <= 1 alloc/call (got {allocs} allocs / {bytes}B for 64 calls)"
    );
}

#[test]
fn test_reap_t3_pass5_cua_pixel_guard_and_a11y_query_hot_paths() {
    use heav3ns_micro::plumbing::cua_perception::{
        evaluate_pixel_guard_rgba, DecodedRgbaImage, PixelGuardVerdict,
    };
    use heav3ns_micro::plumbing::web_a11y_query::query_a11y_nodes;
    use heav3ns_micro::plumbing::web_a11y_tree::{A11yNode, A11yQueryFilter};

    // 1. Pixel Guard bounded relocation search must perform 0 heap allocations
    let w = 64u32;
    let h = 64u32;
    let mut base_rgba = vec![20u8; (w * h * 4) as usize];
    let mut cur_rgba = vec![20u8; (w * h * 4) as usize];
    for y in 24..36u32 {
        for x in 24..36u32 {
            let bi = ((y * w + x) * 4) as usize;
            base_rgba[bi] = 220;
            base_rgba[bi + 1] = 180;
            base_rgba[bi + 2] = 40;
            base_rgba[bi + 3] = 255;
            // Relocate target by (+3, -2)
            let ci = (((y - 2) * w + (x + 3)) * 4) as usize;
            cur_rgba[ci] = 220;
            cur_rgba[ci + 1] = 180;
            cur_rgba[ci + 2] = 40;
            cur_rgba[ci + 3] = 255;
        }
    }
    let base_img = DecodedRgbaImage { width: w, height: h, rgba: base_rgba };
    let cur_img = DecodedRgbaImage { width: w, height: h, rgba: cur_rgba };

    let guard = ScopedAllocCounter::start();
    let v_ok = evaluate_pixel_guard_rgba(&base_img, &base_img, 30, 30, 6, 8);
    let v_rel = evaluate_pixel_guard_rgba(&base_img, &cur_img, 30, 30, 6, 8);
    let (pg_allocs, pg_bytes) = guard.stats();
    drop(guard);

    assert_eq!(v_ok, PixelGuardVerdict::Ok);
    assert_eq!(v_rel, PixelGuardVerdict::Relocated { dx: 3, dy: -2 });
    assert_eq!(
        pg_allocs, 0,
        "evaluate_pixel_guard_rgba must perform 0 heap allocations (got {pg_allocs} allocs / {pg_bytes}B)"
    );

    // 2. Playwright-style A11y query over 256 nodes must NOT allocate per-node lowercase Strings
    let nodes: Vec<A11yNode> = (0..256u32)
        .map(|i| {
            let mut n = A11yNode::structural(
                format!("e{i}"),
                format!("n{i}"),
                if i % 4 == 0 { "button".into() } else { "link".into() },
                if i == 128 { "Submit Payment".into() } else { format!("Action Control #{i}") },
                if i % 2 == 0 { "main".into() } else { "navigation".into() },
                1,
                None,
            );
            n.interactive = true;
            n
        })
        .collect();
    let filter = A11yQueryFilter {
        role: Some("button".into()),
        name: Some("submit".into()),
        landmark: Some("main".into()),
        interactive_only: true,
        ..A11yQueryFilter::default()
    };

    let guard2 = ScopedAllocCounter::start();
    let hits = query_a11y_nodes(&nodes, &filter);
    let (q_allocs, q_bytes) = guard2.stats();
    drop(guard2);

    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].a11y_ref, "e128");
    // Previously allocated ~1,024 Strings (4 * 256 nodes); now only O(1) query prep + output Vec!
    assert!(
        q_allocs <= 8,
        "query_a11y_nodes over 256 nodes must perform O(1) allocations (got {q_allocs} allocs / {q_bytes}B)"
    );

    // 3. CUA wire-tool classification and modifier token parsing must be strictly 0 allocations
    use heav3ns_micro::plumbing::cua_context_budget::is_cua_wire_tool;
    use heav3ns_micro::plumbing::cua_input_primitives::parse_single_modifier_token;
    let guard3 = ScopedAllocCounter::start();
    assert!(is_cua_wire_tool("  BROWSER_CLICK  "));
    assert!(is_cua_wire_tool("Desktop_Click"));
    assert!(!is_cua_wire_tool("read_file"));
    assert!(parse_single_modifier_token("  Cmd ").is_ok());
    assert!(parse_single_modifier_token("SHIFT").is_ok());
    assert!(parse_single_modifier_token("Control").is_ok());
    let (tok_allocs, tok_bytes) = guard3.stats();
    drop(guard3);
    assert!(parse_single_modifier_token("unknown_key").is_err());
    assert_eq!(
        tok_allocs, 0,
        "is_cua_wire_tool + parse_single_modifier_token must perform 0 allocations (got {tok_allocs} allocs / {tok_bytes}B)"
    );

    // 4. diff_a11y_snapshots over 256 identical nodes must perform O(1) allocations (no per-node key Strings!)
    use heav3ns_micro::plumbing::web_a11y_diff::diff_a11y_snapshots;
    use heav3ns_micro::plumbing::web_a11y_tree::NormalizedA11ySnapshot;
    let snap = NormalizedA11ySnapshot {
        url: "https://example.test/app".into(),
        title: "App".into(),
        total_raw_nodes: nodes.len(),
        retained_nodes: nodes.len(),
        interactive_count: nodes.len(),
        truncated: false,
        omitted_by_landmark: std::collections::BTreeMap::new(),
        frame_count: 1,
        active_modal: None,
        focused_ref: None,
        discovered_shortcuts: Vec::new(),
        landmarks: Vec::new(),
        headings: Vec::new(),
        skip_links: Vec::new(),
        live_regions: Vec::new(),
        validation_errors: Vec::new(),
        nodes,
        aria_yaml: String::new(),
    };
    let guard4 = ScopedAllocCounter::start();
    let diff = diff_a11y_snapshots(&snap, &snap);
    let (d_allocs, d_bytes) = guard4.stats();
    drop(guard4);
    assert!(!diff.has_changes);
    // Previously allocated ~768+ key Strings + 2 HashMaps/HashSets; now 1 HashMap + 2 URL clones = <= 5 allocs!
    assert!(
        d_allocs <= 6,
        "diff_a11y_snapshots over 256 identical nodes must perform O(1) allocations (got {d_allocs} allocs / {d_bytes}B)"
    );

    // 5. CUA delivery/motion/timing enum parsers must be strictly 0 allocations
    use heav3ns_micro::plumbing::cua_hardening::{CuaDeliveryMode, CursorMotionStyle, CursorMotionTiming};
    let guard5 = ScopedAllocCounter::start();
    assert_eq!(CuaDeliveryMode::parse(Some("  Background_Strict ")), CuaDeliveryMode::BackgroundStrict);
    assert_eq!(CuaDeliveryMode::parse(Some("FG")), CuaDeliveryMode::Foreground);
    assert_eq!(CursorMotionStyle::parse(Some("SPRING_SETTLE")), CursorMotionStyle::SpringSettle);
    assert_eq!(CursorMotionStyle::parse(Some("comet-swoop")), CursorMotionStyle::CometSwoop);
    assert_eq!(CursorMotionTiming::parse(Some("FITTS")), CursorMotionTiming::Fitts);
    let (enum_allocs, enum_bytes) = guard5.stats();
    drop(guard5);
    assert_eq!(
        enum_allocs, 0,
        "CuaDeliveryMode/CursorMotionStyle/CursorMotionTiming::parse must perform 0 allocations (got {enum_allocs} allocs / {enum_bytes}B)"
    );

    // 6. normalize_cdp_ax_tree_scoped over 300 CDP nodes (260 ignored/generic + 40 interactive)
    //    must skip ignored nodes with 0 property HashMaps and keep total allocs tightly bounded.
    use heav3ns_micro::plumbing::web_a11y_cdp::normalize_cdp_ax_tree_scoped;
    use heav3ns_micro::plumbing::web_a11y_tree::A11ySnapshotOptions;
    let mut raw_nodes = Vec::with_capacity(301);
    let child_ids: Vec<serde_json::Value> = (1..=300).map(|i| serde_json::json!(format!("n{i}"))).collect();
    raw_nodes.push(serde_json::json!({
        "nodeId": "root",
        "role": { "value": "RootWebArea" },
        "name": { "value": "Checkout" },
        "childIds": child_ids
    }));
    for i in 1..=300usize {
        if i <= 260 {
            raw_nodes.push(serde_json::json!({
                "nodeId": format!("n{i}"),
                "ignored": i % 2 == 0,
                "role": { "value": "generic" },
                "properties": [
                    { "name": "focusable", "value": { "value": false } },
                    { "name": "disabled", "value": { "value": false } }
                ]
            }));
        } else {
            raw_nodes.push(serde_json::json!({
                "nodeId": format!("n{i}"),
                "role": { "value": "button" },
                "name": { "value": format!("Action {i}") },
                "properties": [
                    { "name": "focusable", "value": { "value": true } },
                    { "name": "disabled", "value": { "value": false } }
                ]
            }));
        }
    }
    let opts = A11ySnapshotOptions {
        max_nodes: 160,
        include_yaml: false,
        ..A11ySnapshotOptions::default()
    };
    let guard6 = ScopedAllocCounter::start();
    let cdp_snap = normalize_cdp_ax_tree_scoped(&raw_nodes, &[], "https://shop.test", "Checkout", &opts);
    let (cdp_allocs, cdp_bytes) = guard6.stats();
    drop(guard6);
    assert_eq!(cdp_snap.retained_nodes, 40);
    // Previously allocated ~1,800+ allocs (2 HashMaps + key/value clones per node * 300 nodes + String stack/visited)!
    assert!(
        cdp_allocs <= 350,
        "normalize_cdp_ax_tree_scoped over 300 nodes (40 kept) must avoid per-node HashMaps (got {cdp_allocs} allocs / {cdp_bytes}B)"
    );

    // 7. is_sensitive_a11y_field & is_skip_link_candidate must be strictly 0 allocations
    use heav3ns_micro::plumbing::web_a11y_tree::{
        is_sensitive_a11y_field, is_skip_link_candidate, render_aria_yaml_snapshot,
    };
    let guard7 = ScopedAllocCounter::start();
    assert!(is_sensitive_a11y_field("AXTextField", "Enter CVV Code", "", false));
    assert!(is_sensitive_a11y_field("textbox", "Login", "section-blue current-password", false));
    assert!(!is_sensitive_a11y_field("button", "Submit Order", "off", false));
    assert!(is_skip_link_candidate("link", "Skip to main content", "#main"));
    assert!(!is_skip_link_candidate("link", "Pricing", "/pricing"));
    let (sens_allocs, sens_bytes) = guard7.stats();
    drop(guard7);
    assert_eq!(
        sens_allocs, 0,
        "is_sensitive_a11y_field + is_skip_link_candidate must perform 0 allocations (got {sens_allocs} allocs / {sens_bytes}B)"
    );

    // 8. render_aria_yaml_snapshot over 200 nodes must perform O(1) allocations (single out + line buffer!)
    let guard8 = ScopedAllocCounter::start();
    let yaml = render_aria_yaml_snapshot(&snap.nodes, 200, 12_000);
    let (yaml_allocs, yaml_bytes) = guard8.stats();
    drop(guard8);
    assert!(!yaml.is_empty());
    // Previously allocated ~1,600 Strings (indent + format! + replace per node * 200); now <= 4!
    assert!(
        yaml_allocs <= 4,
        "render_aria_yaml_snapshot over 200 nodes must perform O(1) allocations (got {yaml_allocs} allocs / {yaml_bytes}B)"
    );

    // 9. CUA screen-hash (explicit + recursive timing-scrubbed fallback), routine-progressing,
    //    budget-exhaustion, cursor-mode, sensitive-form, surface-kind, SHA-1, and WS frame reuse: 0 allocs!
    use heav3ns_micro::plumbing::cdp_protocol::{
        encode_ws_client_frame_into, sha1_digest, try_decode_ws_frame, WsOpcode,
    };
    use heav3ns_micro::plumbing::cua_context_budget::{
        classify_budget_exhaustion_body, extract_deterministic_cua_screen_hash,
        is_routine_progressing_cua_tool_slice,
    };
    use heav3ns_micro::plumbing::cua_focus_trap::SimulatedCursorMode;
    use heav3ns_micro::plumbing::cua_form_planner::is_sensitive_form_field;
    use heav3ns_micro::plumbing::cua_surface_verification::CuaSurfaceKind;

    let explicit_out = serde_json::json!({
        "postSnapshot": { "stateHash": "abc123def456" },
        "checkedAfter": true,
        "transitionVerdict": { "stateChanged": true }
    });
    let fallback_out_a = serde_json::json!({
        "ok": true, "url": "https://app.test/form", "timingMs": 14, "settleMs": 22,
        "items": ["Alpha", "Beta", 42]
    });
    let fallback_out_b = serde_json::json!({
        "ok": true, "url": "https://app.test/form", "timingMs": 999, "settleMs": 888,
        "items": ["Alpha", "Beta", 42]
    });
    let routine_entries = [("browser_use", "{\"ok\":true,\"stateChanged\":true,\"error\":null}")];
    let ws_payload = [0x5Au8; 513];
    let mut ws_buf = Vec::with_capacity(ws_payload.len() + 16);

    let guard9 = ScopedAllocCounter::start();
    let h_exp = extract_deterministic_cua_screen_hash(&explicit_out);
    let h_fa = extract_deterministic_cua_screen_hash(&fallback_out_a);
    let h_fb = extract_deterministic_cua_screen_hash(&fallback_out_b);
    let is_routine = is_routine_progressing_cua_tool_slice(&routine_entries);
    let is_budget = classify_budget_exhaustion_body(429, "Error: INSUFFICIENT_QUOTA on account");
    let mode = SimulatedCursorMode::from_action_kind("DOUBLE_CLICK", "Acting");
    let sens_form = is_sensitive_form_field("AXSecureTextField", "Card CVV");
    let surf = CuaSurfaceKind::parse("WebGL2");
    let sha1_out = sha1_digest(b"dGhlIHNhbXBsZSBub25jZQ==258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    encode_ws_client_frame_into(WsOpcode::Text, &ws_payload, [0x12, 0x34, 0x56, 0x78], &mut ws_buf);
    let (z_allocs, z_bytes) = guard9.stats();
    drop(guard9);

    assert_ne!(h_exp, 0);
    assert_eq!(h_fa, h_fb, "volatile timing keys must not alter deterministic CUA screen hash");
    assert!(is_routine);
    assert!(is_budget);
    assert_eq!(mode, SimulatedCursorMode::DoubleClicking);
    assert!(sens_form);
    assert_eq!(surf, CuaSurfaceKind::WebGl2);
    assert_eq!(sha1_out[0], 0xb3); // RFC 6455 known-answer vector first byte
    let (decoded, consumed) = try_decode_ws_frame(&ws_buf).expect("valid ws frame").expect("complete");
    assert_eq!(consumed, ws_buf.len());
    assert_eq!(decoded.payload, ws_payload);
    assert_eq!(
        z_allocs, 0,
        "CUA screen-hash, routine/budget/focus/form/surface classifiers, SHA-1, and WS encode_into must perform 0 allocs (got {z_allocs} allocs / {z_bytes}B)"
    );
}
