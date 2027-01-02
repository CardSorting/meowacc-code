// [LAYER: UI]
//! REAP Tier-3 Pass-3 Mechanical Zero-Allocation CI Gate:
//! Proves **strictly 0 heap allocations** (or bounded exact O(1) output strings) on the newly
//! excavated hot paths across `PLUMBING`, `DOMAIN`, `INFRASTRUCTURE`, and `CORE`:
//! 1. In-place hysteresis screenshot & CUA DOM snapshot no-op scans over 64 messages (`0 allocs`).
//! 2. Streaming `estimate_json_slice_tokens` & `PrefixFingerprint::from_wire_prefix` (`0` buffer allocs).
//! 3. `normalize_transcript_tool_continuity_cow` valid 64-message tool transcript (`0 allocs`, `Cow::Borrowed`).
//! 4. `SessionCompactor::truncate_to_token_budget_owned` under-budget fast path (`0 allocs`).
//! 5. `classify_cua_execution_outcome` epistemic classifier (`0 allocs`).
//! 6. `FileProjectContextBridge::format_bridge_delta` cached unchanged-epoch fast path (`0` snapshot clones).

use heav3ns_micro::core::session_store::SessionCompactor;
use heav3ns_micro::domain::interfaces::IProjectContextBridge;
use heav3ns_micro::domain::prefix_and_manifest::PrefixFingerprint;
use heav3ns_micro::domain::types::messages::{Role, SessionMessage, ToolCall, ToolCallFunction};
use heav3ns_micro::infrastructure::project_context_bridge::FileProjectContextBridge;
use heav3ns_micro::infrastructure::wire_dialects::normalize_transcript_tool_continuity_cow;
use heav3ns_micro::plumbing::cua_wire_fastpath::{
    classify_cua_execution_outcome, fold_older_cua_snapshots_in_place,
    prune_older_screenshots_in_place, CuaOutcomeTier,
};
use heav3ns_micro::plumbing::hash_and_math::{estimate_json_slice_tokens, fnv1a_32};
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::borrow::Cow;
use std::cell::Cell;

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
static GLOBAL: CountingAlloc = CountingAlloc;

struct ScopedAllocCounter;
impl ScopedAllocCounter {
    fn start() -> Self {
        ALLOC_COUNT.with(|c| c.set(0));
        ALLOC_BYTES.with(|b| b.set(0));
        COUNTING_ACTIVE.with(|a| a.set(true));
        Self
    }
    fn stats(&self) -> (usize, usize) {
        COUNTING_ACTIVE.with(|a| a.set(false));
        (ALLOC_COUNT.with(Cell::get), ALLOC_BYTES.with(Cell::get))
    }
}
impl Drop for ScopedAllocCounter {
    fn drop(&mut self) {
        COUNTING_ACTIVE.with(|a| a.set(false));
    }
}

#[test]
fn test_reap_pass3_in_place_hysteresis_scans_and_outcome_classifier_zero_alloc() {
    let mut msgs: Vec<SessionMessage> = (0..64)
        .map(|i| SessionMessage::new(Role::User, format!("Regular coding message #{i} with fn main() {{}}")))
        .collect();
    let p_verified = json!({
        "ok": true,
        "transitionVerdict": { "stateChanged": true, "verificationStatus": "verified_transition", "signals": ["url_changed"], "reason": "nav" }
    });
    let p_noop = json!({
        "ok": true,
        "transitionVerdict": { "stateChanged": false, "verificationStatus": "verified_no_op", "signals": [], "reason": "unchanged" }
    });
    let p_precond = json!({
        "ok": true,
        "transitionVerdict": { "stateChanged": false, "verificationStatus": "precondition_blocked", "signals": [], "reason": "disabled" }
    });

    let guard = ScopedAllocCounter::start();
    let pruned = prune_older_screenshots_in_place(&mut msgs, |m| m.content.as_str(), |m| &mut m.content, 2, 5);
    let folded = fold_older_cua_snapshots_in_place(&mut msgs, |m| m.content.as_str(), |m| &mut m.content, 2, 4);
    let (t1, d1, _) = classify_cua_execution_outcome(&p_verified, true, "click");
    let (t2, d2, _) = classify_cua_execution_outcome(&p_noop, true, "click");
    let (t3, d3, _) = classify_cua_execution_outcome(&p_precond, true, "click");
    let (allocs, bytes) = guard.stats();
    drop(guard);

    assert_eq!(pruned, 0);
    assert_eq!(folded, 0);
    assert_eq!((t1, d1), (CuaOutcomeTier::PredicateVerified, 1));
    assert_eq!((t2, d2), (CuaOutcomeTier::Aborted, 0));
    assert_eq!((t3, d3), (CuaOutcomeTier::Aborted, 0));
    assert_eq!(
        allocs, 0,
        "In-place screenshot/CUA hysteresis no-op scans + classify_cua_execution_outcome must perform 0 heap allocs (got {allocs} / {bytes}B)"
    );
}

#[test]
fn test_reap_pass3_streaming_tool_tokens_and_prefix_fingerprint_parity() {
    let sys = "You are HEAV3NS-MICRO, a sovereign Rust engineering agent.";
    let tools: Vec<serde_json::Value> = (0..20)
        .map(|i| {
            json!({
                "type": "function",
                "function": {
                    "name": format!("tool_{i}"),
                    "description": "Compact schema description for streaming FNV-1a parity proof",
                    "parameters": { "type": "object", "properties": { "path": { "type": "string" } }, "required": ["path"] }
                }
            })
        })
        .collect();

    // Compute ground-truth legacy hashes once outside the measurement window
    let serialized = serde_json::to_string(&tools).unwrap();
    let expected_tokens = serialized.len().div_ceil(4);
    let expected_tools_hash = format!("{:08x}", fnv1a_32(serialized.as_bytes()));
    let mut combined = Vec::with_capacity(sys.len() + serialized.len() + 1);
    combined.extend_from_slice(sys.as_bytes());
    combined.push(0x1f);
    combined.extend_from_slice(serialized.as_bytes());
    let expected_comb_hash = format!("{:08x}", fnv1a_32(&combined));

    // 1. Streaming token estimation over 20 JSON schemas MUST perform strictly 0 allocations!
    let guard_tok = ScopedAllocCounter::start();
    let got_tokens = estimate_json_slice_tokens(&tools);
    let (tok_allocs, tok_bytes) = guard_tok.stats();
    drop(guard_tok);
    assert_eq!(got_tokens, expected_tokens);
    assert_eq!(
        tok_allocs, 0,
        "estimate_json_slice_tokens must perform 0 heap allocations (got {tok_allocs} / {tok_bytes}B)"
    );

    // 2. Streaming PrefixFingerprint::from_wire_prefix must match byte-for-byte with ONLY the 3 tiny 8-byte hex Strings (<= 4 allocs, < 128B total)!
    let guard_fp = ScopedAllocCounter::start();
    let fp = PrefixFingerprint::from_wire_prefix(sys, &tools);
    let (fp_allocs, fp_bytes) = guard_fp.stats();
    drop(guard_fp);
    assert_eq!(fp.tools_hash, expected_tools_hash);
    assert_eq!(fp.combined_hash, expected_comb_hash);
    assert!(
        fp_allocs <= 4 && fp_bytes <= 128,
        "Streaming PrefixFingerprint must allocate only its 3 hex strings (got {fp_allocs} allocs / {fp_bytes}B)"
    );
}

#[test]
fn test_reap_pass3_cow_continuity_and_owned_budget_truncation_zero_alloc() {
    let mut transcript = Vec::with_capacity(66);
    transcript.push(SessionMessage::new(Role::System, "System prompt"));
    transcript.push(SessionMessage::new(Role::User, "Fix the bug"));
    for i in 0..32usize {
        let mut a = SessionMessage::new(Role::Assistant, "");
        a.tool_calls = Some(vec![ToolCall {
            id: format!("call_{i}"),
            r#type: "function".into(),
            function: ToolCallFunction {
                name: "view_file".into(),
                arguments: r#"{"path":"src/lib.rs"}"#.into(),
            },
            thought_signature: None,
        }]);
        transcript.push(a);
        transcript.push(SessionMessage::tool_result(
            format!("call_{i}"),
            "view_file",
            r#"{"success":true,"output":{"content":"fn main() {}"}}"#,
        ));
    }

    let guard = ScopedAllocCounter::start();
    let cow = normalize_transcript_tool_continuity_cow(&transcript);
    let is_borrowed = matches!(cow, Cow::Borrowed(_));
    let len = cow.len();
    drop(cow);
    let kept = SessionCompactor::truncate_to_token_budget_owned(transcript, 100_000);
    let kept_len = kept.len();
    let (allocs, bytes) = guard.stats();
    drop(guard);

    assert!(is_borrowed);
    assert_eq!(len, 66);
    assert_eq!(kept_len, 66);
    assert_eq!(
        allocs, 0,
        "Valid transcript Cow continuity + under-budget owned truncation must perform 0 heap allocs (got {allocs} / {bytes}B)"
    );
}

#[test]
fn test_reap_pass3_project_bridge_unchanged_delta_zero_snapshot_clone() {
    let dir = std::env::temp_dir().join(format!("heav3ns_pass3_zalloc_br_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bridge = FileProjectContextBridge::open_for_workspace(&dir, None);
    let ep = bridge
        .record_deliberation_summary("alpha", "Build billing", vec!["stack: rust".into()])
        .unwrap();
    // Warm cache once
    assert!(bridge.format_bridge_delta("alpha", "bot-1", ep, 1200).is_none());

    let guard = ScopedAllocCounter::start();
    let delta = bridge.format_bridge_delta("alpha", "bot-1", ep, 1200);
    let (allocs, bytes) = guard.stats();
    drop(guard);

    assert!(delta.is_none());
    // At most 2 tiny slug strings (< 64B) — ZERO ProjectContextBridgeSnapshot deep clones!
    assert!(
        allocs <= 3 && bytes <= 128,
        "Cached unchanged format_bridge_delta must not clone ProjectContextBridgeSnapshot (got {allocs} allocs / {bytes}B)"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
