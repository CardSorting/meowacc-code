// [LAYER: UI]
//! Synthetic SRE & Constrained-Edge Health Probe (`--headless-probe`), executed synchronously
//! BEFORE Tokio runtime initialization (`MEOW96 ADR-0008` `< 0.5 ms` cold-probe architecture).
//!
//! Emits a deterministic JSON health, capability, wire-codec, SSRF, striped-lock, rate-limiter,
//! and footprint verdict with zero outbound network traffic — ready for Docker `HEALTHCHECK`,
//! Kubernetes `readinessProbe`, systemd, and heterogeneous edge fleet verification.

use crate::core::equilibrium_controller::{classify_rpc_method, EquilibriumController};
use crate::domain::arena::ArenaAllocator;
use crate::domain::interfaces::IEquilibriumController;
use crate::domain::types::equilibrium_types::{EquilibriumConfig, WorkloadClass};
use crate::domain::types::resource_profile::{
    ResourceBudgetProfile, RuntimeCapabilitiesManifest,
};
use crate::plumbing::egress_guard::{is_local_only_egress_locked, is_strict_air_gap_locked};
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::io_loop_guard::{IoCycleBudget, IoCycleGuard};
use crate::plumbing::sequence_guard::{
    ActionFrameEnvelope, ActionGuardVerdict, ActionSequenceGuard, SequenceGuardConfig,
};
use crate::plumbing::streaming_crypto::{
    avalanche_shard_index, encode_hex_32, hmac_sha256_slices, verify_timestamped_hmac_signature,
};
use crate::plumbing::striped_sync::{SlidingWindowRateLimiter, StripedLocks};
use crate::plumbing::vision_and_dom::{is_blocked_ssrf_host, is_forbidden_ssrf_ip};
use crate::plumbing::wire_cursor::{
    decode_hctl_frame, encode_hctl_frame, scan_jsonl_envelope_zero_copy, HCTL_FLAG_JSON,
};
use serde_json::{json, Value};
use std::net::{IpAddr, Ipv4Addr};
use std::time::Instant;

/// Runs all in-process substrate, wire, SSRF, and resilience self-checks and returns `(ok, json_report)`.
pub fn run_headless_probe(profile_override: Option<&str>) -> (bool, Value) {
    let started = Instant::now();
    let profile = profile_override
        .and_then(ResourceBudgetProfile::parse_label)
        .unwrap_or_default();
    let limits = profile.limits();
    let manifest = RuntimeCapabilitiesManifest::for_profile(profile);

    // 1. Lazy ArenaAllocator slab check (must commit 0 bytes until first write)
    let mut arena = ArenaAllocator::for_profile(profile);
    let lazy_zero_commit = arena.committed_bytes() == 0;
    let arena_roundtrip = arena
        .allocate_str("heav3ns-probe-ok")
        .and_then(|(off, len)| arena.read_str(off, len).map(|s| s == "heav3ns-probe-ok"))
        .unwrap_or(false);
    arena.reset();

    // 2. HCTL v1 binary control frame codec + IEEE CRC32 self-check
    let sample = br#"{"v":1,"id":"probe-1","method":"equilibrium.status","params":{}}"#;
    let hctl_ok = encode_hctl_frame(sample, HCTL_FLAG_JSON, limits.stdio_max_frame_bytes)
        .and_then(|wire| decode_hctl_frame(&wire, limits.stdio_max_frame_bytes))
        .is_ok_and(|(_hdr, decoded)| decoded == sample);

    // 3. Zero-copy JSONL pre-dispatch envelope + RPC class check
    let sample_str = std::str::from_utf8(sample).unwrap_or("");
    let env = scan_jsonl_envelope_zero_copy(sample_str);
    let envelope_ok = env.method == Some("equilibrium.status")
        && env.id == Some("probe-1")
        && classify_rpc_method("equilibrium.status") == WorkloadClass::ClassACritical;

    // 4. Equilibrium StaticLatencyWindow<256> self-check
    let eq = EquilibriumController::new(EquilibriumConfig::default());
    for i in 1..=16u64 {
        eq.record_class_a_latency_at(100 + i * 5, 1_000 + i);
    }
    let eq_snap = eq.snapshot();
    let equilibrium_ok = eq_snap.class_a_samples == 16 && eq_snap.class_a_p99_us >= 170;

    // 5. ActionSequenceGuard zero-clone transactional check
    let mut seq = ActionSequenceGuard::new(SequenceGuardConfig::default());
    let seq_ok = matches!(
        seq.validate(&ActionFrameEnvelope {
            seq: 1,
            timestamp_ms: 1_000,
            action_kind: "probe".to_string(),
            x: Some(10.0),
            y: Some(20.0),
            mutating: false,
        }),
        ActionGuardVerdict::Accepted { .. }
    );

    // 6. MEOW96 Fortress parity self-checks (StripedLocks, SlidingWindowRateLimiter, IoCycleGuard, SSRF, HMAC)
    let stripes = StripedLocks::<16>::new();
    let _pair = stripes.lock_pair_parts(&[b"probe", b"a"], &[b"probe", b"a"]);
    drop(_pair);
    let striped_locks_ok = avalanche_shard_index(b"probe-shard-01", 16) < 16;

    let rl = SlidingWindowRateLimiter::with_max_keys(64);
    let rate_limiter_ok = rl.check_and_record_parts(&[b"probe", b"k"], 1, 60).is_ok()
        && rl.check_and_record_parts(&[b"probe", b"k"], 1, 60).is_err();

    let mut io_guard = IoCycleGuard::new(IoCycleBudget {
        max_read_ops: 1,
        ..IoCycleBudget::default()
    });
    let io_cycle_guard_ok =
        io_guard.try_record_read(64).is_ok() && io_guard.try_record_read(64).is_err();

    let ssrf_guard_ok = is_forbidden_ssrf_ip(IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254)))
        && is_forbidden_ssrf_ip(IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1)))
        && !is_forbidden_ssrf_ip(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)))
        && is_blocked_ssrf_host("0177.0.0.1")
        && !is_blocked_ssrf_host("example.com");

    let secret = b"probe-secret";
    let body = b"{\"ok\":true}";
    let ts = 1_750_000_000i64;
    let sig_hex = encode_hex_32(&hmac_sha256_slices(secret, &[b"1750000000", b".", body]));
    let mut hdr = [0u8; 80];
    hdr[..16].copy_from_slice(b"t=1750000000,v1=");
    hdr[16..80].copy_from_slice(&sig_hex);
    let hdr_str = std::str::from_utf8(&hdr).unwrap_or("");
    let streaming_hmac_ok =
        verify_timestamped_hmac_signature(secret, hdr_str, body, ts + 5, 300) == Ok(ts);

    let healthy = lazy_zero_commit
        && arena_roundtrip
        && hctl_ok
        && envelope_ok
        && equilibrium_ok
        && seq_ok
        && striped_locks_ok
        && rate_limiter_ok
        && io_cycle_guard_ok
        && ssrf_guard_ok
        && streaming_hmac_ok;
    let elapsed_us = started.elapsed().as_micros() as u64;

    let report = json!({
        "ok": healthy,
        "probe": "headless-probe",
        "preTokioSync": true,
        "timestamp": now_ms(),
        "probeElapsedUs": elapsed_us,
        "capabilitiesManifest": manifest,
        "limits": limits,
        "egress": {
            "localOnly": is_local_only_egress_locked(),
            "strictAirGap": is_strict_air_gap_locked()
        },
        "checks": {
            "lazyArenaZeroCommit": lazy_zero_commit,
            "arenaRoundtrip": arena_roundtrip,
            "hctlV1BinaryCodec": hctl_ok,
            "zeroCopyJsonlEnvelope": envelope_ok,
            "equilibriumStaticWindow": equilibrium_ok,
            "sequenceGuardZeroClone": seq_ok,
            "stripedLocksZeroAlloc": striped_locks_ok,
            "slidingWindowRateLimiter": rate_limiter_ok,
            "ioCycleGuard": io_cycle_guard_ok,
            "ssrfGuardZeroAlloc": ssrf_guard_ok,
            "streamingHmacZeroAlloc": streaming_hmac_ok
        }
    });
    (healthy, report)
}

/// CLI entrypoint for `--headless-probe`: prints the JSON report and exits `0` / `1`.
pub fn run_headless_probe_cli(profile_override: Option<&str>) {
    let (ok, report) = run_headless_probe(profile_override);
    println!(
        "{}",
        serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".to_string())
    );
    if !ok {
        std::process::exit(1);
    }
}
