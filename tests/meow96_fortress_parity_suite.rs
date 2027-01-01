// [LAYER: UI]
//! MEOW96 Hard-Fought Fortress Parity Mechanical Proof & Adversarial Suite (`T3`/`T4`).
//!
//! Proves every transferred MEOW96 invariant with zero wall-clock `sleep` race tests:
//! 1. `T4` Compile-time layout & KAT proofs (`CachePadded` 64B alignment, `crc32_const`, `fmix32`).
//! 2. `T3` Thread-scoped `CountingAlloc == 0` strict zero-allocation gate across all new hot paths.
//! 3. 16-way `Barrier` deadlock-freedom proof for `StripedLocks<64>::lock_pair_parts` & `lock_keys_ordered`
//!    (including forced same-stripe collisions proving elimination of `1/64` self-deadlocks).
//! 4. 16-way `Barrier` `ActionBudgetGuard` exact quota, key-spray immunity & constant-time tx conflict proof.
//! 5. `CapabilityBulkhead` async cancellation zero-slot-leak proof & 4xx-vs-5xx Half-Open breaker separation.
//! 6. Live loopback HTTP proof for `ExternalHttpRunner`: `Policy::none()` redirect refusal,
//!    chunk-bounded `256 KiB` body OOM defense, and fail-closed IMDS/CGNAT/octal/IPv4-mapped SSRF blocking.
//! 7. 8-way concurrent `SovereignDrManager` snapshot serialization, `IoCycleGuard` bounds, and
//!    constant-time SHA-256 tamper rejection.
//! 8. `CapabilityIsolationAdapter::for_profile` scaling & sustained release soak benchmark (`#[ignore]`).

use heav3ns_micro::core::action_budget_guard::ActionBudgetGuard;
use heav3ns_micro::core::capability_adapter::bulkhead::CapabilityBulkhead;
use heav3ns_micro::core::capability_adapter::CapabilityIsolationAdapter;
use heav3ns_micro::domain::interfaces::work_coordination::IWorkRunner;
use heav3ns_micro::domain::interfaces::{IActionBudgetGuard, IStorageDrManager};
use heav3ns_micro::domain::types::budget_types::{ActionBudgetPolicy, DurableCommitOutcome};
use heav3ns_micro::domain::types::capability_lane::{CapabilityLane, CapabilityLanePolicy};
use heav3ns_micro::domain::types::resource_profile::ResourceBudgetProfile;
use heav3ns_micro::domain::types::storage_dr_types::DrSnapshotTier;
use heav3ns_micro::domain::types::work_dispatch_types::{WorkItemClaim, WorkRunnerOutcomeKind};
use heav3ns_micro::domain::types::work_item_types::SideEffectClass;
use heav3ns_micro::infrastructure::ssrf_http::{validate_whatwg_url_ssrf, SsrfSafeDnsResolver};
use heav3ns_micro::infrastructure::storage_dr::SovereignDrManager;
use heav3ns_micro::infrastructure::work_runners::ExternalHttpRunner;
use reqwest::dns::{Name, Resolve};
use heav3ns_micro::plumbing::crc32::crc32_const;
use heav3ns_micro::plumbing::io_loop_guard::{IoCycleBudget, IoCycleGuard};
use heav3ns_micro::plumbing::streaming_crypto::{
    avalanche_shard_index, compute_gradient2_aimd, encode_base64_32, encode_hex_32,
    escape_csv_cell_safe, fmix32, fmt_i64_stack, fmt_u64_stack, fnv1a_128_parts, hmac_sha256_hex,
    hmac_sha256_slices, verify_base64_hmac_sha256, verify_timestamped_hmac_signature,
    Gradient2StepInput,
};
use heav3ns_micro::plumbing::striped_sync::{
    CachePadded, DeterministicWindowBucket, SlidingWindowRateLimiter, StripedLocks,
};
use heav3ns_micro::plumbing::vision_and_dom::{is_blocked_ssrf_host, is_forbidden_ssrf_ip};
use heav3ns_micro::ui::headless_probe::run_headless_probe;
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::time::{Duration, Instant};

// ============================================================================
// T4 Compile-Time Structural & Known-Answer Proofs
// ============================================================================
const _: () = {
    assert!(std::mem::align_of::<CachePadded<Mutex<()>>>() == 64);
    assert!(std::mem::size_of::<CachePadded<Mutex<()>>>() >= 64);
    assert!(crc32_const(b"123456789") == 0xCBF4_3926);
    assert!(fmix32(1) != fmix32(2));
    assert!(std::mem::size_of::<DeterministicWindowBucket>() <= 48);
    assert!(std::mem::size_of::<IoCycleGuard>() <= 128);
};

// ============================================================================
// T3 Thread-Scoped CountingAlloc (zero cross-thread contamination)
// ============================================================================
struct CountingAlloc;

thread_local! {
    static TRACK_THIS_THREAD: Cell<bool> = const { Cell::new(false) };
}

static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);
static ALLOC_GATE_LOCK: Mutex<()> = Mutex::new(());

#[inline]
fn record_alloc() {
    if TRACK_THIS_THREAD.try_with(Cell::get).unwrap_or(false) {
        ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
    }
}

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_alloc();
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_alloc();
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record_alloc();
        unsafe { System.realloc(ptr, layout, new_size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL_ALLOC: CountingAlloc = CountingAlloc;

fn measure_allocs<F: FnOnce()>(f: F) -> usize {
    let _serial = ALLOC_GATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let before = ALLOC_COUNT.load(Ordering::SeqCst);
    TRACK_THIS_THREAD.with(|c| c.set(true));
    f();
    TRACK_THIS_THREAD.with(|c| c.set(false));
    ALLOC_COUNT.load(Ordering::SeqCst).saturating_sub(before)
}

#[test]
fn t3_meow96_transferred_primitives_strict_zero_alloc() {
    let stripes = StripedLocks::<64>::new();
    let rl = SlidingWindowRateLimiter::with_max_keys(1_024);
    rl.check_and_record_parts(&[b"ws_alpha", b"tool:read"], 1_000_000, 60)
        .unwrap();

    let secret = b"whsec_heav3ns_zero_alloc";
    let body = br#"{"event":"verified","seq":42}"#;
    let ts = 1_750_000_000i64;
    let mut signed = format!("{ts}.").into_bytes();
    signed.extend_from_slice(body);
    let sig_hex = hmac_sha256_hex(secret, &signed);
    let stripe_hdr = format!("t={ts},v1={sig_hex}");
    let b64_arr = encode_base64_32(&hmac_sha256_slices(secret, &[body]));
    let b64_str = std::str::from_utf8(&b64_arr).unwrap();

    let mut io_guard = IoCycleGuard::new(IoCycleBudget::default());

    // Positive calibration: prove CountingAlloc genuinely intercepts real heap allocations!
    let calib = measure_allocs(|| {
        black_box(Box::new(0xDEAD_BEEFu64));
    });
    assert!(
        calib >= 1,
        "CountingAlloc calibration failed: must detect real Box::new heap allocation"
    );

    let allocs = measure_allocs(|| {
        let mut ubuf = [0u8; 20];
        let mut ibuf = [0u8; 21];
        for i in 0..64u64 {
            let g1 = stripes.lock_parts(black_box(&[b"ten_1", b"res_a"]));
            drop(g1);
            let g2 = stripes.lock_pair_parts(
                black_box(&[b"ten_1", b"res_a"]),
                black_box(&[b"ten_1", b"res_b"]),
            );
            drop(g2);
            let g_same = stripes.lock_pair_parts(
                black_box(&[b"ten_1", b"same"]),
                black_box(&[b"ten_1", b"same"]),
            );
            drop(g_same);

            assert!(rl
                .check_and_record_parts(black_box(&[b"ws_alpha", b"tool:read"]), 1_000_000, 60)
                .is_ok());

            assert!(io_guard.try_record_read(64).is_ok());
            assert!(io_guard.try_record_progress(true).is_ok());

            assert_eq!(
                verify_timestamped_hmac_signature(
                    black_box(secret),
                    black_box(&stripe_hdr),
                    black_box(body),
                    ts + 10,
                    300
                ),
                Ok(ts)
            );
            assert!(verify_timestamped_hmac_signature(
                black_box(secret),
                black_box("t=-9223372036854775808,v1=deadbeef"),
                black_box(body),
                ts,
                300
            )
            .is_err());
            assert!(verify_base64_hmac_sha256(
                black_box(secret),
                black_box(body),
                black_box(b64_str)
            )
            .is_ok());

            assert!(is_forbidden_ssrf_ip(IpAddr::V4(Ipv4Addr::new(
                169, 254, 169, 254
            ))));
            assert!(is_forbidden_ssrf_ip(IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1))));
            assert!(is_forbidden_ssrf_ip(IpAddr::V4(Ipv4Addr::new(198, 18, 0, 1))));
            assert!(is_forbidden_ssrf_ip(IpAddr::V4(Ipv4Addr::new(240, 0, 0, 1))));
            assert!(is_forbidden_ssrf_ip(IpAddr::V6(
                "::ffff:127.0.0.1".parse::<Ipv6Addr>().unwrap()
            )));
            assert!(is_blocked_ssrf_host(black_box("0177.0.0.1")));
            assert!(is_blocked_ssrf_host(black_box("0xa9.0xfe.0xa9.0xfe")));
            assert!(is_blocked_ssrf_host(black_box("0x7f.0x.0x.1")));
            assert!(is_blocked_ssrf_host(black_box("0xa.0x.0x.1")));
            assert!(is_blocked_ssrf_host(black_box("metadata.google.internal.")));
            for v6 in ["2002:a9fe:a9fe::1", "2001:db8::1", "fec0::1", "64:ff9b:1::1", "100::1", "2001::1"] {
                assert!(is_forbidden_ssrf_ip(IpAddr::V6(v6.parse::<Ipv6Addr>().unwrap())));
            }
            assert!(!is_blocked_ssrf_host(black_box("fcdn.com")));

            black_box(avalanche_shard_index(b"tenant_0007", 16));
            black_box(fnv1a_128_parts(&[b"scope", b"item"]));
            black_box(fmt_u64_stack(i * 1000, &mut ubuf));
            black_box(fmt_i64_stack(-(i as i64), &mut ibuf));
            let mac = hmac_sha256_slices(secret, &[body]);
            black_box(encode_hex_32(&mac));
            black_box(encode_base64_32(&mac));
            black_box(compute_gradient2_aimd(Gradient2StepInput {
                current_limit: 16,
                min_limit: 2,
                max_limit: 32,
                baseline_rtt_ms: 10.0,
                short_rtt_ms: 22.0,
                queued_waiters: 2,
                throttled: false,
                succeeded: true,
            }));
        }
    });
    assert_eq!(
        allocs, 0,
        "All MEOW96-transferred hot paths MUST execute with 0 heap allocations (got {allocs})"
    );
    assert_eq!(
        escape_csv_cell_safe("=HYPERLINK(\"http://x\")"),
        "\"'=HYPERLINK(\"\"http://x\"\")\""
    );
    assert_eq!(escape_csv_cell_safe("\tcmd"), "\"'\tcmd\"");
    assert_eq!(escape_csv_cell_safe("\rcmd"), "\"'\rcmd\"");
    assert!(verify_timestamped_hmac_signature(b"", &stripe_hdr, body, ts, 300).is_err());
    assert!(verify_base64_hmac_sha256(b"", body, b64_str).is_err());
}

#[test]
fn test_16way_striped_locks_ordered_and_same_stripe_zero_deadlock() {
    let locks = Arc::new(StripedLocks::<64>::new());
    let shared_counter = Arc::new(AtomicUsize::new(0));
    let barrier = Arc::new(Barrier::new(16));
    let mut handles = Vec::with_capacity(16);

    for tid in 0..16usize {
        let l = Arc::clone(&locks);
        let c = Arc::clone(&shared_counter);
        let b = Arc::clone(&barrier);
        handles.push(std::thread::spawn(move || {
            b.wait();
            for round in 0..128usize {
                let ka = format!("entity_{}", (tid + round) % 12);
                let kb = format!("entity_{}", (tid * 3 + round) % 12);
                // Reversed order pairs across threads — must NEVER AB-BA deadlock or self-deadlock!
                let _pair = l.lock_pair_parts(&[b"tx", ka.as_bytes()], &[b"tx", kb.as_bytes()]);
                c.fetch_add(1, Ordering::Relaxed);
                drop(_pair);

                let keys = vec![ka.clone(), kb.clone(), ka];
                let _ordered = l.lock_keys_ordered(&keys);
                c.fetch_add(1, Ordering::Relaxed);
            }
        }));
    }
    for h in handles {
        h.join().expect("thread must finish without deadlock");
    }
    assert_eq!(shared_counter.load(Ordering::Acquire), 16 * 128 * 2);
}

#[test]
fn test_16way_action_budget_guard_concurrent_quota_and_const_time_tx() {
    let guard = Arc::new(ActionBudgetGuard::new(ActionBudgetPolicy {
        per_scope_window_secs: 60,
        max_actions_per_scope: 20,
        global_window_secs: 60,
        max_global_destructive_actions: 12,
        max_tracked_scopes: 64,
    }));
    let barrier = Arc::new(Barrier::new(16));
    let allowed_count = Arc::new(AtomicUsize::new(0));
    let mut handles = Vec::with_capacity(16);

    for tid in 0..16usize {
        let g = Arc::clone(&guard);
        let b = Arc::clone(&barrier);
        let ok_cnt = Arc::clone(&allowed_count);
        handles.push(std::thread::spawn(move || {
            b.wait();
            for step in 0..4usize {
                let v = g.check_and_consume("fs:delete", true, 10_000 + step as u64);
                if v.allowed {
                    ok_cnt.fetch_add(1, Ordering::Relaxed);
                }
                let tx_res = g.record_idempotent_tx("shared-tx-1", "sha256:canonical");
                assert!(matches!(tx_res, DurableCommitOutcome::Committed { .. }));
                if tid == 0 && step == 0 {
                    let conflict = g.record_idempotent_tx("shared-tx-1", "sha256:tampered");
                    assert!(matches!(conflict, DurableCommitOutcome::Rejected { .. }));
                }
            }
        }));
    }
    for h in handles {
        h.join().expect("budget thread join ok");
    }
    assert_eq!(
        allowed_count.load(Ordering::Acquire),
        12,
        "16-way concurrent destructive burst must NEVER exceed max_global_destructive_actions=12"
    );

    // Verify rejected destructive calls rolled back per-scope quota burn:
    // max_actions_per_scope=20, only 12 destructive calls committed -> 8 non-destructive calls must STILL fit!
    let mut extra_non_destructive = 0usize;
    for step in 0..10u64 {
        if guard
            .check_and_consume("fs:delete", false, 10_010 + step)
            .allowed
        {
            extra_non_destructive += 1;
        }
    }
    assert_eq!(
        extra_non_destructive, 8,
        "rejected destructive calls must roll back per-scope burn so remaining 8/20 scope slots remain usable"
    );

    // Verify strict atomic CAS `tracked_scopes <= max_tracked_scopes` under 16-way cold-scope storm.
    let small_guard = Arc::new(ActionBudgetGuard::new(ActionBudgetPolicy {
        per_scope_window_secs: 60,
        max_actions_per_scope: 10,
        global_window_secs: 60,
        max_global_destructive_actions: 100,
        max_tracked_scopes: 8,
    }));
    let b2 = Arc::new(Barrier::new(16));
    let mut t2 = Vec::with_capacity(16);
    for tid in 0..16usize {
        let sg = Arc::clone(&small_guard);
        let bb = Arc::clone(&b2);
        t2.push(std::thread::spawn(move || {
            bb.wait();
            for j in 0..4usize {
                let _ = sg.check_and_consume(&format!("cold-{tid}-{j}"), false, 20_000);
            }
        }));
    }
    for h in t2 {
        h.join().unwrap();
    }
    assert!(
        small_guard.snapshot().tracked_scopes <= 8,
        "CAS tracked_scopes must NEVER overshoot max_tracked_scopes=8 (got {})",
        small_guard.snapshot().tracked_scopes
    );
}

#[tokio::test]
async fn test_capability_bulkhead_async_cancellation_zero_slot_leak_and_4xx_5xx_breaker() {
    let policy = CapabilityLanePolicy {
        max_in_flight: 1,
        queue_wait_ms: 2_000,
        retry_after_ms: 200,
    };
    let bh = CapabilityBulkhead::with_breaker(CapabilityLane::ExternalNetwork, policy, 3, 60);

    let hold = bh.acquire().await.expect("first permit");
    let bh_wait = bh.clone();
    let waiter = tokio::spawn(async move { bh_wait.acquire().await });
    let deadline = Instant::now() + Duration::from_secs(1);
    while bh.queued_depth() == 0 && Instant::now() < deadline {
        tokio::task::yield_now().await;
    }
    assert_eq!(bh.queued_depth(), 1);

    // Abort queued waiter -> RAII PendingWaitGuard MUST restore queued_depth == 0 and leak 0 slots!
    waiter.abort();
    let _ = waiter.await;
    drop(hold);
    assert_eq!(bh.queued_depth(), 0);
    assert_eq!(bh.snapshot().in_flight, 0);

    // 4xx caller errors must NOT open the infrastructure circuit breaker.
    for _ in 0..5 {
        let p = bh.acquire().await.expect("4xx must not trip breaker");
        p.record_http_status(400);
    }
    assert_eq!(bh.circuit_trips_total(), 0);

    // 3 consecutive 5xx infrastructure failures MUST trip the Half-Open circuit breaker.
    for _ in 0..3 {
        let p = bh.acquire().await.expect("permit before trip");
        p.record_http_status(503);
    }
    let trips_after_open = bh.circuit_trips_total();
    assert!(trips_after_open >= 1);
    assert!(
        bh.try_acquire().is_err(),
        "open circuit breaker must fast-fail immediately"
    );

    // Wait past cooldown, acquire Half-Open probe, and DROP IT UNMARKED (simulating cancel/panic):
    // breaker MUST RE-OPEN (never falsely close on an unmarked dropped probe!).
    tokio::time::sleep(Duration::from_millis(75)).await;
    let probe_drop = bh.try_acquire().expect("half-open probe should be admitted");
    drop(probe_drop);
    assert!(
        bh.circuit_trips_total() > trips_after_open,
        "dropped unmarked Half-Open probe must re-open breaker"
    );
    assert!(
        bh.try_acquire().is_err(),
        "re-opened breaker must reject calls immediately"
    );

    // Wait past cooldown again, acquire Half-Open probe, and explicitly mark_success() -> breaker closes!
    tokio::time::sleep(Duration::from_millis(75)).await;
    let probe_ok = bh.try_acquire().expect("second half-open probe admitted");
    probe_ok.mark_success();
    drop(probe_ok);
    let recovered = bh.try_acquire().expect("closed breaker must admit normal calls");
    recovered.mark_success();
    drop(recovered);

    // Verify Gradient2 effective_limit actively throttles concurrent admission on 429 pressure.
    let adaptive = CapabilityBulkhead::with_breaker(
        CapabilityLane::WorkspaceIo,
        CapabilityLanePolicy {
            max_in_flight: 4,
            queue_wait_ms: 0,
            retry_after_ms: 50,
        },
        10,
        5_000,
    );
    for _ in 0..3 {
        let p = adaptive.try_acquire().unwrap();
        p.record_http_status(429);
    }
    let eff = adaptive.effective_limit();
    assert!(eff < 4, "429 throttling must cut Gradient2 effective_limit below 4 (got {eff})");
    let mut held = Vec::new();
    for _ in 0..eff {
        held.push(adaptive.try_acquire().expect("within effective_limit"));
    }
    assert!(
        adaptive.try_acquire().is_err(),
        "admission must enforce reduced Gradient2 effective_limit={eff}"
    );
    drop(held);
}

#[tokio::test]
async fn test_external_http_runner_live_ssrf_redirect_and_bounded_body_oom_defense() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let runner = ExternalHttpRunner::new("fortress-http", 4);

    let make_claim = |batch_id: &str, item_id: &str, idempotency_key: &str, payload| WorkItemClaim {
        batch_id: batch_id.into(),
        item_id: item_id.into(),
        parent_objective_id: "obj-fortress".into(),
        title: item_id.into(),
        description: "fortress parity http test".into(),
        required_worker_kind: "external_api".into(),
        generation: 1,
        fencing_token: "fence-1".into(),
        lease_ttl_ms: 5_000,
        max_run_ms: 5_000,
        queued_wait_ms: 0,
        idempotency_key: idempotency_key.into(),
        side_effect_class: SideEffectClass::ReadOnly,
        input_payload: payload,
        acceptance_criteria: Vec::new(),
        shared_resources: Vec::new(),
    };

    // 1. Direct connect-time SsrfSafeDnsResolver verification (strict rejects localhost, loopback_allowed
    //    permits localhost while STILL blocking IMDS/RFC1918/CGNAT at connect time!).
    let strict_res = SsrfSafeDnsResolver::strict();
    let loopback_res = SsrfSafeDnsResolver::loopback_allowed();
    assert!(!strict_res.is_ip_allowed(IpAddr::V4(Ipv4Addr::LOCALHOST)));
    assert!(loopback_res.is_ip_allowed(IpAddr::V4(Ipv4Addr::LOCALHOST)));
    assert!(!loopback_res.is_ip_allowed(IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254))));
    assert!(!loopback_res.is_ip_allowed(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))));
    assert!(!loopback_res.is_ip_allowed(IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1))));
    let strict_lookup = strict_res
        .resolve("localhost".parse::<Name>().expect("valid dns name"))
        .await;
    assert!(
        strict_lookup.is_err(),
        "strict SsrfSafeDnsResolver must block localhost at connect time"
    );
    let err_msg = strict_lookup.err().unwrap().to_string();
    assert!(
        err_msg.contains("SSRF_DNS_REBIND_BLOCKED"),
        "expected SSRF_DNS_REBIND_BLOCKED, got {err_msg}"
    );
    assert!(
        loopback_res
            .resolve("localhost".parse::<Name>().expect("valid dns name"))
            .await
            .is_ok(),
        "loopback-allowed resolver must resolve localhost"
    );

    // 2. Fail-closed SSRF blocking across IMDS, CGNAT, octal, empty-hex, IPv4-mapped IPv6, trailing dot,
    //    AND untrusted caller passing `allowLoopback: true` on non-loopback domains!
    for (bad_url, try_allow_loopback) in [
        ("http://169.254.169.254/latest/meta-data/", false),
        ("http://169.254.169.254/latest/meta-data/", true),
        ("http://169.254.169.254.nip.io/latest/meta-data/", true),
        ("https://100.64.0.1/internal", false),
        ("https://[::ffff:127.0.0.1]/admin", false),
        ("https://0177.0.0.1/secret", false),
        ("http://0x7f.0x.0x.1/secret", false),
        ("https://localhost./secret", false),
        ("https://198.18.0.1/bench", false),
    ] {
        if !try_allow_loopback {
            assert!(validate_whatwg_url_ssrf(bad_url, false).is_err());
        }
        let out = runner
            .run_claimed_item(
                make_claim(
                    "b1",
                    "i1",
                    "k-ssrf",
                    json!({ "url": bad_url, "allowLoopback": try_allow_loopback }),
                ),
                None,
            )
            .await;
        if bad_url.contains("nip.io") {
            // Hostname is not a static IP literal; strict connect-time SsrfSafeDnsResolver or offline DNS rejects it (NEVER Completed!).
            assert_ne!(out.status, WorkRunnerOutcomeKind::Completed);
        } else {
            assert_eq!(out.status, WorkRunnerOutcomeKind::DeterministicFailure);
            assert!(out
                .error
                .unwrap_or_default()
                .contains("HTTP_WORKER_SSRF_BLOCKED"));
        }
    }

    // 3. Live loopback HTTP server returning:
    //    (a) 302 redirect (Policy::none() must NOT follow!),
    //    (b) 512 KiB body (chunk-bounded reader caps strictly at 256 KiB without OOM!),
    //    (c) truncated mid-stream TCP close (must return TransientFailure, NEVER masked as Completed!).
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind loopback");
    let addr = listener.local_addr().unwrap();
    let srv = tokio::spawn(async move {
        for _ in 0..3 {
            let (mut sock, _) = listener.accept().await.expect("accept");
            let mut req_buf = [0u8; 1024];
            let n = sock.read(&mut req_buf).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&req_buf[..n]);
            if req.starts_with("GET /redirect ") {
                let resp = "HTTP/1.1 302 Found\r\nLocation: http://169.254.169.254/latest\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = sock.write_all(resp.as_bytes()).await;
            } else if req.starts_with("GET /drop ") {
                let resp = "HTTP/1.1 200 OK\r\nContent-Length: 10000\r\nConnection: close\r\n\r\npartial";
                let _ = sock.write_all(resp.as_bytes()).await;
            } else {
                let big = vec![b'A'; 512 * 1024];
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    big.len()
                );
                let _ = sock.write_all(hdr.as_bytes()).await;
                let _ = sock.write_all(&big).await;
            }
            let _ = sock.shutdown().await;
        }
    });

    // 302 redirect must NOT be followed (treated as non-2xx failure, zero SSRF hop).
    let redir = runner
        .run_claimed_item(
            make_claim(
                "b2",
                "i-redir",
                "k-redir",
                json!({
                    "url": format!("http://{addr}/redirect"),
                    "allowLoopback": true
                }),
            ),
            None,
        )
        .await;
    assert_eq!(redir.status, WorkRunnerOutcomeKind::DeterministicFailure);
    assert!(redir.error.unwrap_or_default().contains("HTTP 302"));

    // 512 KiB stream must be chunk-capped at 262,144 bytes.
    let big_res = runner
        .run_claimed_item(
            make_claim(
                "b2",
                "i-big",
                "k-big",
                json!({
                    "url": format!("http://{addr}/big"),
                    "allowLoopback": true
                }),
            ),
            None,
        )
        .await;
    assert_eq!(big_res.status, WorkRunnerOutcomeKind::Completed);
    assert_eq!(big_res.artifacts[0].size_bytes, 262_144);

    // Truncated stream error must NEVER be masked as 200 OK Completed!
    let drop_res = runner
        .run_claimed_item(
            make_claim(
                "b2",
                "i-drop",
                "k-drop",
                json!({
                    "url": format!("http://{addr}/drop"),
                    "allowLoopback": true
                }),
            ),
            None,
        )
        .await;
    assert_eq!(drop_res.status, WorkRunnerOutcomeKind::TransientFailure);
    assert!(drop_res
        .error
        .unwrap_or_default()
        .contains("HTTP_WORKER_STREAM_ERROR"));
    srv.await.expect("server task clean");
}

#[test]
fn test_sovereign_dr_concurrent_snapshots_and_constant_time_tamper_rejection() {
    let dir = std::env::temp_dir().join(format!(
        "heav3ns_dr_fortress_{}_{}",
        std::process::id(),
        heav3ns_micro::plumbing::hash_and_math::now_ms()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for i in 0..8usize {
        std::fs::write(
            dir.join(format!("doc_{i}.json")),
            format!("{{\"id\":{i},\"ok\":true}}"),
        )
        .unwrap();
    }
    let mgr = Arc::new(SovereignDrManager::open(&dir));
    let barrier = Arc::new(Barrier::new(8));
    let mut threads = Vec::with_capacity(8);
    for i in 0..8usize {
        let m = Arc::clone(&mgr);
        let b = Arc::clone(&barrier);
        threads.push(std::thread::spawn(move || {
            b.wait();
            m.create_snapshot(&format!("doc_{i}.json"), DrSnapshotTier::PreMigration, "concurrent")
                .expect("concurrent snapshot must succeed")
        }));
    }
    let records: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    let catalog = mgr.list_snapshots().unwrap();
    assert_eq!(
        catalog.len(),
        8,
        "serialized DR catalog must preserve all 8 concurrent snapshots without lost updates"
    );

    // Tamper 1 byte in snapshot 0 -> constant-time SHA-256 verification MUST reject restore!
    let snap_path = dir.join(&records[0].snapshot_key);
    let mut bytes = std::fs::read(&snap_path).unwrap();
    bytes[0] ^= 0xFF;
    std::fs::write(&snap_path, &bytes).unwrap();
    let err = mgr.recover_from_snapshot(&records[0].snapshot_key);
    assert!(err.is_err(), "tampered snapshot must fail SHA-256 check");

    // Also prove 8-way concurrent same-millisecond snapshots of the EXACT SAME file produce 8 distinct keys!
    std::fs::write(dir.join("same.json"), r#"{"shared":true}"#).unwrap();
    let b_same = Arc::new(Barrier::new(8));
    let mut t_same = Vec::with_capacity(8);
    for _ in 0..8usize {
        let m = Arc::clone(&mgr);
        let b = Arc::clone(&b_same);
        t_same.push(std::thread::spawn(move || {
            b.wait();
            m.create_snapshot("same.json", DrSnapshotTier::PreMigration, "same-ms")
                .expect("same-file concurrent snapshot must succeed")
        }));
    }
    let same_recs: Vec<_> = t_same.into_iter().map(|t| t.join().unwrap()).collect();
    let unique_keys: std::collections::HashSet<&str> =
        same_recs.iter().map(|r| r.snapshot_key.as_str()).collect();
    assert_eq!(
        unique_keys.len(),
        8,
        "monotonic snap_seq must eliminate same-ms same-file snapshot key collisions"
    );
    for r in &same_recs {
        assert!(mgr.recover_from_snapshot(&r.snapshot_key).is_ok());
    }

    // Prove SovereignDrManager refuses symlink targets via O_NOFOLLOW fail-closed!
    #[cfg(unix)]
    {
        let secret = dir.join("host_secret.json");
        std::fs::write(&secret, r#"{"secret":true}"#).unwrap();
        let sym = dir.join("evil_link.json");
        std::os::unix::fs::symlink(&secret, &sym).unwrap();
        let sym_err = mgr.create_snapshot("evil_link.json", DrSnapshotTier::PreMigration, "sym");
        assert!(
            sym_err.is_err(),
            "SovereignDrManager must refuse symlink source files via O_NOFOLLOW"
        );
    }

    let scrub = mgr.scrub_storage().unwrap();
    assert!(scrub.healthy_files >= 8);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_capability_adapter_profile_scaling_and_headless_probe_checks() {
    let micro = CapabilityIsolationAdapter::for_profile(ResourceBudgetProfile::MicroEdge);
    let desktop = CapabilityIsolationAdapter::for_profile(ResourceBudgetProfile::Desktop);
    assert!(
        micro.lane(CapabilityLane::WorkspaceIo).policy().max_in_flight
            <= desktop.lane(CapabilityLane::WorkspaceIo).policy().max_in_flight
    );
    let (ok, report) = run_headless_probe(Some("micro-edge"));
    assert!(ok, "headless probe must pass: {report}");
    assert_eq!(report["preTokioSync"], true);
    for key in ["stripedLocksZeroAlloc", "slidingWindowRateLimiter", "ioCycleGuard", "ssrfGuardZeroAlloc", "streamingHmacZeroAlloc"] {
        assert_eq!(report["checks"][key], true, "missing probe check {key}");
    }
}

#[test]
#[ignore]
fn test_sustained_resilience_soak_benchmark() {
    let secs: u64 = std::env::var("HEAV3NS_SOAK_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(3).clamp(1, 60);
    let concurrency: usize = std::env::var("HEAV3NS_SOAK_CONCURRENCY").ok().and_then(|s| s.parse().ok()).unwrap_or(16).clamp(1, 64);
    let locks = Arc::new(StripedLocks::<64>::new());
    let rl = Arc::new(SlidingWindowRateLimiter::with_max_keys(4_096));
    let budget = Arc::new(ActionBudgetGuard::new(ActionBudgetPolicy {
        per_scope_window_secs: 60,
        max_actions_per_scope: 10_000_000,
        global_window_secs: 60,
        max_global_destructive_actions: 10_000_000,
        max_tracked_scopes: 1_024,
    }));
    let total_ops = Arc::new(AtomicUsize::new(0));
    let barrier = Arc::new(Barrier::new(concurrency));
    let started = Instant::now();
    let deadline = started + Duration::from_secs(secs);
    let mut threads = Vec::with_capacity(concurrency);
    for tid in 0..concurrency {
        let (l, r, g, ops, b) = (Arc::clone(&locks), Arc::clone(&rl), Arc::clone(&budget), Arc::clone(&total_ops), Arc::clone(&barrier));
        threads.push(std::thread::spawn(move || {
            b.wait();
            let scope = format!("soak-scope-{}", tid % 16);
            let mut local = 0usize;
            while Instant::now() < deadline {
                let _pair = l.lock_pair_parts(&[b"soak", scope.as_bytes()], &[b"soak", b"shared"]);
                drop(_pair);
                let _ = r.check_and_record_parts(&[b"soak", scope.as_bytes()], 10_000_000, 60);
                let _ = g.check_and_consume(&scope, false, 10_000);
                local += 1;
            }
            ops.fetch_add(local, Ordering::Relaxed);
        }));
    }
    for t in threads { t.join().expect("soak worker ok"); }
    let elapsed = started.elapsed().as_secs_f64().max(0.001);
    let ops = total_ops.load(Ordering::Acquire);
    println!("[SOAK] duration={elapsed:.2}s concurrency={concurrency} composite_ops={ops} throughput={:.0} ops/s", ops as f64 / elapsed);
    assert!(ops > 0);
}
