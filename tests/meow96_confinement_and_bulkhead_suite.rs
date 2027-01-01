// [LAYER: UI]
//! MEOW96 Ceiling-Closure Proof Suite:
//! 1. Kernel `openat(O_DIRECTORY|O_NOFOLLOW)` intermediate-parent symlink confinement across
//!    `confined_fs_openat` and `SovereignDrManager` (`create_snapshot` / `recover_from_snapshot`).
//! 2. Connect-time `SsrfSafeDnsResolver` 3-mode policy (`Strict`, `AllowLoopback`, `BlockCloudImdsOnly`)
//!    proving local/LAN LLM gateways work while all IPv4/IPv6/IPv4-mapped/NAT64 cloud IMDS are blocked.
//! 3. Two-barrier lockstep 16-way burst proof for CAS-linearizable Gradient2 `CapabilityBulkhead`
//!    proving EXACT admission (`admitted == effective_limit`, 0 transient overshoot, 0 slot leaks).

use heav3ns_micro::core::capability_adapter::bulkhead::CapabilityBulkhead;
use heav3ns_micro::domain::interfaces::{ILlmProvider, IStorageDrManager};
use heav3ns_micro::domain::types::capability_lane::{CapabilityLane, CapabilityLanePolicy};
use heav3ns_micro::domain::types::messages::{Role, SessionMessage};
use heav3ns_micro::provider::ProviderRequest;
use heav3ns_micro::domain::types::storage_dr_types::DrSnapshotTier;
use heav3ns_micro::domain::types::account_types::ChatGptAccountStoreData;
use heav3ns_micro::domain::types::xai_account_types::XaiAccountStoreData;
use heav3ns_micro::infrastructure::action_event_journal::FileActionEventJournal;
use heav3ns_micro::infrastructure::codex_oauth::CodexAccountStore;
use heav3ns_micro::infrastructure::confined_fs_openat::{
    normalize_confined_rel_path, open_regular_file_confined_nofollow, read_file_confined_nofollow,
    unlink_file_confined_nofollow, write_atomic_confined_nofollow,
};
use heav3ns_micro::infrastructure::http_provider::{probe_ollama_tags_url_cached, HttpProvider};
use heav3ns_micro::infrastructure::ssrf_http::{
    validate_whatwg_url_ssrf, validate_whatwg_url_ssrf_imds_only, SsrfSafeDnsResolver,
};
use heav3ns_micro::infrastructure::storage_dr::SovereignDrManager;
use heav3ns_micro::infrastructure::workspace_state_dir::{
    ensure_private_runtime_dir, migrate_legacy_dir_if_missing, migrate_legacy_file_if_missing,
    read_file_private_confined, remove_file_private_confined, write_atomic_private,
};
use heav3ns_micro::infrastructure::xai_oauth::XaiAccountStore;
use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};

#[cfg(unix)]
#[test]
fn test_openat_confinement_blocks_intermediate_parent_symlink_escape_across_dr() {
    use std::os::unix::fs::PermissionsExt;

    let base = std::env::temp_dir().join(format!(
        "heav3ns_confinement_suite_{}_{}",
        std::process::id(),
        heav3ns_micro::plumbing::hash_and_math::now_ms()
    ));
    let anchor = base.join("storage");
    let outside = base.join("outside_secret");
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&anchor).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("vault.json"), b"{\"secret\":\"NEVER_READ\"}").unwrap();

    // 1. Direct traversal/NUL/absolute rejection in normalize_confined_rel_path
    assert!(normalize_confined_rel_path(Path::new("/etc/passwd")).is_err());
    assert!(normalize_confined_rel_path(Path::new("../outside_secret/vault.json")).is_err());
    assert!(normalize_confined_rel_path(Path::new("sub/../../escape")).is_err());
    assert!(normalize_confined_rel_path(Path::new("")).is_err());

    // 2. Plant an intermediate symlinked directory INSIDE the anchored storage root
    std::os::unix::fs::symlink(&outside, anchor.join("linked_parent")).unwrap();

    // Direct openat read & write through intermediate symlink MUST fail closed
    let r_err = read_file_confined_nofollow(&anchor, Path::new("linked_parent/vault.json"), 65_536)
        .expect_err("openat read through intermediate symlink must fail closed");
    assert!(
        r_err.contains("CONFINED_PARENT_SYMLINK_REFUSED"),
        "unexpected openat read error: {r_err}"
    );
    let w_err = write_atomic_confined_nofollow(
        &anchor,
        Path::new("linked_parent/injected.json"),
        b"pwned",
    )
    .expect_err("openat write through intermediate symlink must fail closed");
    assert!(
        w_err.contains("CONFINED_PARENT_SYMLINK_REFUSED"),
        "unexpected openat write error: {w_err}"
    );
    assert!(
        !outside.join("injected.json").exists(),
        "outside directory must remain completely untouched"
    );

    // 3. SovereignDrManager::create_snapshot through intermediate symlink MUST fail closed
    let dr = SovereignDrManager::open(&anchor);
    let snap_err = dr
        .create_snapshot(
            "linked_parent/vault.json",
            DrSnapshotTier::Manual,
            "symlink-escape-attempt",
        )
        .expect_err("DR snapshot of symlinked parent must fail closed");
    assert!(
        snap_err.contains("CONFINED_PARENT_SYMLINK_REFUSED"),
        "unexpected DR snapshot error: {snap_err}"
    );

    // 4. Legitimate nested DR snapshot + atomic restore succeeds with owner-only 0o600 permissions
    write_atomic_confined_nofollow(
        &anchor,
        Path::new("state/nested/config.json"),
        br#"{"mode":"sovereign"}"#,
    )
    .expect("legitimate confined write succeeds");
    let mode = fs::metadata(anchor.join("state/nested/config.json"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600, "confined atomic write must enforce 0o600");

    let snap = dr
        .create_snapshot(
            "state/nested/config.json",
            DrSnapshotTier::Manual,
            "legitimate-nested",
        )
        .expect("legitimate DR snapshot succeeds");
    write_atomic_confined_nofollow(
        &anchor,
        Path::new("state/nested/config.json"),
        br#"{"mode":"corrupted"}"#,
    )
    .unwrap();
    let rec = dr
        .recover_from_snapshot(&snap.snapshot_key)
        .expect("legitimate DR restore succeeds");
    assert_eq!(rec.source_key, "state/nested/config.json");
    let restored =
        read_file_confined_nofollow(&anchor, Path::new("state/nested/config.json"), 4096)
            .unwrap()
            .unwrap();
    assert_eq!(restored, br#"{"mode":"sovereign"}"#);

    // 5. Replacing nested parent with symlink before restore MUST fail closed on recover!
    fs::remove_dir_all(anchor.join("state/nested")).unwrap();
    std::os::unix::fs::symlink(&outside, anchor.join("state/nested")).unwrap();
    let rec_err = dr
        .recover_from_snapshot(&snap.snapshot_key)
        .expect_err("DR restore into symlinked intermediate parent must fail closed");
    assert!(
        rec_err.contains("CONFINED_PARENT_SYMLINK_REFUSED"),
        "unexpected DR restore symlink error: {rec_err}"
    );
    assert!(!outside.join("config.json").exists());

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_ssrf_three_mode_policy_imds_blocked_permits_local_lan_and_blocks_all_cloud_imds() {
    let imds_only = SsrfSafeDnsResolver::imds_blocked();
    let loopback_ok = SsrfSafeDnsResolver::loopback_allowed();
    let strict = SsrfSafeDnsResolver::strict();

    // User-configured local & LAN LLM gateways MUST be permitted in BlockCloudImdsOnly
    for allowed_ip in [
        IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)),
        IpAddr::V6(Ipv6Addr::LOCALHOST),
        IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50)),
        IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5)),
        IpAddr::V4(Ipv4Addr::new(172, 16, 4, 12)),
        IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)),
    ] {
        assert!(
            imds_only.is_ip_allowed(allowed_ip),
            "BlockCloudImdsOnly must permit local/LAN/public LLM gateway {allowed_ip}"
        );
    }

    // All cloud IMDS & link-local endpoints MUST be blocked in ALL 3 modes
    let cloud_imds_ips: &[IpAddr] = &[
        IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254)), // AWS/GCP/Azure/DO IMDS
        IpAddr::V4(Ipv4Addr::new(169, 254, 0, 1)),     // Link-local
        IpAddr::V4(Ipv4Addr::new(100, 100, 100, 200)), // Alibaba Cloud IMDS
        IpAddr::V4(Ipv4Addr::new(0, 0, 0, 0)),         // Unspecified
        IpAddr::V6(Ipv6Addr::UNSPECIFIED),             // ::
        IpAddr::V6("fe80::1".parse().unwrap()),        // IPv6 link-local
        IpAddr::V6("fd00:ec2::254".parse().unwrap()),  // AWS EC2 IPv6 IMDS
        IpAddr::V6("::ffff:169.254.169.254".parse().unwrap()), // IPv4-mapped IMDS
        IpAddr::V6("::ffff:100.100.100.200".parse().unwrap()), // IPv4-mapped Alibaba IMDS
        IpAddr::V6("64:ff9b::169.254.169.254".parse().unwrap()), // NAT64 RFC6052 IMDS
    ];
    for &ip in cloud_imds_ips {
        assert!(!imds_only.is_ip_allowed(ip), "imds_blocked must deny {ip}");
        assert!(!loopback_ok.is_ip_allowed(ip), "loopback_allowed must deny {ip}");
        assert!(!strict.is_ip_allowed(ip), "strict must deny {ip}");
    }

    // AllowLoopback permits 127.0.0.1 / ::1 for OAuth local mock/callback while denying RFC1918
    assert!(loopback_ok.is_ip_allowed(IpAddr::V4(Ipv4Addr::LOCALHOST)));
    assert!(loopback_ok.is_ip_allowed(IpAddr::V6(Ipv6Addr::LOCALHOST)));
    assert!(!loopback_ok.is_ip_allowed(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))));
    assert!(!loopback_ok.is_ip_allowed(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 1))));

    // Strict blocks loopback too
    assert!(!strict.is_ip_allowed(IpAddr::V4(Ipv4Addr::LOCALHOST)));
    assert!(!strict.is_ip_allowed(IpAddr::V6(Ipv6Addr::LOCALHOST)));
}

#[test]
fn test_capability_bulkhead_cas_gradient2_zero_overshoot_under_16way_barrier_burst() {
    const THREADS: usize = 16;
    const ROUNDS: usize = 40;

    let bh = Arc::new(CapabilityBulkhead::with_breaker(
        CapabilityLane::ExternalNetwork,
        CapabilityLanePolicy {
            max_in_flight: THREADS,
            queue_wait_ms: 0,
            retry_after_ms: 50,
        },
        10_000, // Keep circuit breaker closed while testing Gradient2 concurrency ceiling
        5_000,
    ));

    // Shrink Gradient2 effective_limit well below semaphore max_in_flight (16 -> <= 4)
    for _ in 0..4 {
        let permit = bh.try_acquire().expect("seed permit");
        permit.mark_failure(true);
    }
    let shrunk_cap = bh.effective_limit();
    assert!(
        (1..=4).contains(&shrunk_cap),
        "expected Gradient2 effective_limit in 1..=4 after 4 throttles, got {shrunk_cap}"
    );

    let b_start = Arc::new(Barrier::new(THREADS));
    let b_check = Arc::new(Barrier::new(THREADS));
    let b_end = Arc::new(Barrier::new(THREADS));
    let round_admitted = Arc::new(AtomicUsize::new(0));
    let round_shed = Arc::new(AtomicUsize::new(0));
    let observed_overshoots = Arc::new(AtomicUsize::new(0));

    let mut handles = Vec::with_capacity(THREADS);
    for tid in 0..THREADS {
        let bh = Arc::clone(&bh);
        let b_start = Arc::clone(&b_start);
        let b_check = Arc::clone(&b_check);
        let b_end = Arc::clone(&b_end);
        let round_admitted = Arc::clone(&round_admitted);
        let round_shed = Arc::clone(&round_shed);
        let observed_overshoots = Arc::clone(&observed_overshoots);
        handles.push(std::thread::spawn(move || {
            for _ in 0..ROUNDS {
                if tid == 0 {
                    round_admitted.store(0, Ordering::Release);
                    round_shed.store(0, Ordering::Release);
                }
                let target_cap = bh.effective_limit();
                b_start.wait();

                // All 16 threads hammer try_acquire simultaneously; winners HOLD permits across b_check
                let held_permit = match bh.try_acquire() {
                    Ok(p) => {
                        let live = round_admitted.fetch_add(1, Ordering::AcqRel) + 1;
                        if live > target_cap {
                            observed_overshoots.fetch_add(1, Ordering::Relaxed);
                        }
                        Some(p)
                    }
                    Err(_) => {
                        round_shed.fetch_add(1, Ordering::AcqRel);
                        None
                    }
                };

                b_check.wait();
                if tid == 0 {
                    let admitted = round_admitted.load(Ordering::Acquire);
                    let shed = round_shed.load(Ordering::Acquire);
                    let snap = bh.snapshot();
                    assert_eq!(
                        admitted, target_cap,
                        "CAS bulkhead must admit EXACTLY effective_limit ({target_cap}), got {admitted}"
                    );
                    assert_eq!(admitted + shed, THREADS);
                    assert_eq!(snap.in_flight, target_cap);
                }
                b_end.wait();
                // Release held permit cleanly with throttled=true so effective_limit stays tight
                if let Some(p) = held_permit {
                    p.mark_failure(true);
                    drop(p);
                }
                b_end.wait();
            }
        }));
    }

    for h in handles {
        h.join().expect("bulkhead CAS burst thread panicked");
    }
    assert_eq!(
        observed_overshoots.load(Ordering::Acquire),
        0,
        "CAS Gradient2 bulkhead must have ZERO transient overshoots across all 16-way bursts"
    );
    let final_snap = bh.snapshot();
    assert_eq!(final_snap.in_flight, 0, "0 leaked in-flight permits");
    assert_eq!(bh.queued_depth(), 0, "0 leaked queued counters");
}

#[tokio::test]
async fn test_http_provider_and_discovery_probes_fail_closed_on_raw_ip_literal_cloud_imds() {
    // 1. Pre-send WHATWG IMDS validator blocks raw/obfuscated IPv4, IPv6, NAT64, RFC 8215, 6to4, Teredo, & IMDS hostnames
    for bad_url in [
        "http://169.254.169.254/latest/meta-data/",
        "https://169.254.169.254/latest/meta-data/",
        "http://100.100.100.200/latest/meta-data/",
        "http://[fd00:ec2::254]/latest/meta-data/",
        "http://[::ffff:169.254.169.254]/latest/meta-data/",
        "http://0xa9fea9fe/latest/meta-data/",
        "http://2852039166/latest/meta-data/",
        "http://[64:ff9b:1::169.254.169.254]/",
        "http://[2002:a9fe:a9fe::1]/",
        "http://[2001:0000::1]/",
        "http://metadata.google.internal/computeMetadata/v1/",
        "https://metadata.goog./computeMetadata/v1/",
        "https://user:pass@api.openai.com/v1",
    ] {
        assert!(
            validate_whatwg_url_ssrf_imds_only(bad_url).is_err(),
            "IMDS validator must reject {bad_url}"
        );
    }

    // Legitimate local, IPv6 loopback, LAN, and public LLM endpoints MUST pass IMDS validator
    for ok_url in [
        "http://127.0.0.1:11434/v1",
        "http://127.0.0.2:11434/v1",
        "http://[::1]:11434/v1",
        "http://192.168.1.50:8000/v1",
        "http://10.0.0.8:8000/v1",
        "https://api.openai.com/v1",
    ] {
        assert!(
            validate_whatwg_url_ssrf_imds_only(ok_url).is_ok(),
            "IMDS validator must permit legitimate LLM gateway {ok_url}"
        );
    }

    // AllowLoopback parity in validate_whatwg_url_ssrf covers 127.0.0.0/8, ::ffff:127.0.0.1, localhost. while denying RFC1918/IMDS
    assert!(validate_whatwg_url_ssrf("http://127.0.0.2:8080/callback", true).is_ok());
    assert!(validate_whatwg_url_ssrf("http://[::ffff:127.0.0.1]:8080/callback", true).is_ok());
    assert!(validate_whatwg_url_ssrf("http://localhost.:8080/callback", true).is_ok());
    assert!(validate_whatwg_url_ssrf("https://169.254.169.254/oauth/token", true).is_err());
    assert!(validate_whatwg_url_ssrf("https://10.0.0.1/oauth/token", true).is_err());

    // 2. Live HttpProvider fails closed BEFORE touching the network when configured with IMDS IP literal
    let prov = HttpProvider::new("ollama", "http://169.254.169.254/latest/meta-data", None, 2_000);
    let req = ProviderRequest {
        model: "llama3".to_string(),
        messages: vec![SessionMessage::new(Role::User, "hi")],
        tools: Vec::new(),
        max_tokens: 32,
        temperature: 0.0,
        reasoning_effort: None,
        prompt_cache_key: None,
    };
    let err = prov
        .complete(req, None)
        .await
        .expect_err("HttpProvider must fail closed on IMDS IP literal");
    let err_s = format!("{err:?}");
    assert!(
        err_s.contains("SSRF_IMDS_IP_LITERAL_BLOCKED"),
        "expected SSRF_IMDS_IP_LITERAL_BLOCKED, got {err_s}"
    );

    // 3. Discovery probe fails closed immediately on IMDS IP literal
    let models = probe_ollama_tags_url_cached("http://169.254.169.254/latest/meta-data", 200, true).await;
    assert!(models.is_empty());
}

#[tokio::test]
async fn test_capability_bulkhead_async_acquire_queues_and_wakes_under_gradient2_shrinkage() {
    let bh = Arc::new(CapabilityBulkhead::with_breaker(
        CapabilityLane::ExternalNetwork,
        CapabilityLanePolicy {
            max_in_flight: 8,
            queue_wait_ms: 2_000,
            retry_after_ms: 50,
        },
        10_000,
        5_000,
    ));

    // Shrink Gradient2 effective_limit well below semaphore max_in_flight (8 -> <= 2)
    for _ in 0..4 {
        let p = bh.try_acquire().expect("seed");
        p.mark_failure(true);
    }
    let shrunk = bh.effective_limit();
    assert!((1..=2).contains(&shrunk), "expected effective_limit in 1..=2, got {shrunk}");

    // Hold `shrunk` permits so effective_limit is saturated while semaphore still has (8 - shrunk) permits free
    let mut held = Vec::new();
    for _ in 0..shrunk {
        held.push(bh.try_acquire().expect("saturate effective_limit"));
    }

    // Next async acquire() MUST queue (NOT shed at 0ms!) and wake immediately upon permit release
    let bh_waiter = Arc::clone(&bh);
    let waiter = tokio::spawn(async move { bh_waiter.acquire().await });

    // Wait deterministically until queued_depth() == 1
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
    while bh.queued_depth() < 1 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "async acquire() under Gradient2 shrinkage must enter queue instead of shedding at 0ms"
        );
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert_eq!(bh.queued_depth(), 1);

    // Release one held permit -> waiter MUST wake and acquire immediately!
    let dropped = held.pop().unwrap();
    dropped.mark_success();
    drop(dropped);

    let acquired = tokio::time::timeout(std::time::Duration::from_secs(2), waiter)
        .await
        .expect("waiter should wake immediately on slot release")
        .expect("waiter task should not panic")
        .expect("waiter should acquire freed slot");
    acquired.mark_success();
    drop(acquired);
    for p in held {
        p.mark_success();
        drop(p);
    }
    assert_eq!(bh.snapshot().in_flight, 0);
    assert_eq!(bh.queued_depth(), 0);
}

#[cfg(unix)]
#[test]
fn test_pass8_shared_persistence_oauth_stores_and_wal_enforce_openat_symlink_and_fifo_guards() {
    use std::os::unix::fs::PermissionsExt;

    let base = std::env::temp_dir().join(format!(
        "heav3ns_pass8_persist_{}_{}",
        std::process::id(),
        heav3ns_micro::plumbing::hash_and_math::now_ms()
    ));
    let outside = base.join("outside");
    let rt = base.join("runtime");
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&outside).unwrap();
    fs::create_dir_all(&rt).unwrap();
    fs::write(outside.join("victim.json"), b"UNTOUCHED").unwrap();

    // 1. write_atomic_private / read_file_private_confined / remove_file_private_confined
    let nested_file = rt.join("private_sub/state.jsonb");
    write_atomic_private(&nested_file, br#"{"ok":true}"#).expect("private atomic write succeeds");
    assert_eq!(
        fs::metadata(rt.join("private_sub")).unwrap().permissions().mode() & 0o777,
        0o700,
        "parent runtime dir must be 0o700"
    );
    assert_eq!(
        fs::metadata(&nested_file).unwrap().permissions().mode() & 0o777,
        0o600,
        "private file must be 0o600"
    );
    assert_eq!(
        read_file_private_confined(&nested_file, 4096).unwrap(),
        Some(br#"{"ok":true}"#.to_vec())
    );
    // Trailing-slash AND trailing `/.` symlinked directory + ANCESTOR symlink MUST fail closed!
    let linked_dir = rt.join("linked_dir");
    std::os::unix::fs::symlink(&outside, &linked_dir).unwrap();
    let dot_anchor = Path::new(&format!("{}/.", linked_dir.display())).to_path_buf();
    let dot_err = read_file_confined_nofollow(&dot_anchor, Path::new("victim.json"), 4096)
        .expect_err("trailing '/.' symlinked anchor must fail closed");
    assert!(dot_err.contains("SYMLINK_REFUSED"), "unexpected '/.' err: {dot_err}");
    let dir_dot_err = ensure_private_runtime_dir(&dot_anchor)
        .expect_err("ensure_private_runtime_dir('/.') symlink must fail closed");
    assert!(dir_dot_err.contains("RUNTIME_DIR_SYMLINK_REFUSED"), "unexpected ensure '/.' err: {dir_dot_err}");

    // Ancestor symlink (`rt/linked_dir/nested/pwned.json`) MUST fail closed on write, read, and remove!
    let ancestor_nested = linked_dir.join("nested/pwned.json");
    let anc_w_err = write_atomic_private(&ancestor_nested, b"pwned")
        .expect_err("ancestor symlink write must fail closed");
    assert!(anc_w_err.contains("SYMLINK_REFUSED"), "unexpected ancestor write err: {anc_w_err}");
    assert!(!outside.join("nested").exists(), "ancestor symlink must never create outside subdirs");
    fs::create_dir_all(outside.join("nested_real")).unwrap();
    fs::write(outside.join("nested_real/secret.json"), b"TOP_SECRET").unwrap();
    let anc_secret = linked_dir.join("nested_real/secret.json");
    let anc_r_err = read_file_private_confined(&anc_secret, 4096)
        .expect_err("ancestor symlink read must fail closed");
    assert!(anc_r_err.contains("SYMLINK_REFUSED"), "unexpected ancestor read err: {anc_r_err}");
    let anc_rm_err = remove_file_private_confined(&anc_secret)
        .expect_err("ancestor symlink remove must fail closed");
    assert!(anc_rm_err.contains("SYMLINK_REFUSED"), "unexpected ancestor remove err: {anc_rm_err}");
    assert!(outside.join("nested_real/secret.json").exists());

    // Trailing-slash regular file path (`existing_file/`) MUST fail closed (never coerce to regular file!)
    let trailing_slash_regular = Path::new(&format!("{}/", nested_file.display())).to_path_buf();
    assert!(read_file_private_confined(&trailing_slash_regular, 4096).is_err());
    assert!(write_atomic_private(&trailing_slash_regular, b"clobber").is_err());
    assert!(remove_file_private_confined(&trailing_slash_regular).is_err());
    assert_eq!(
        read_file_private_confined(&nested_file, 4096).unwrap(),
        Some(br#"{"ok":true}"#.to_vec())
    );

    // Symlinked leaf MUST fail closed on read, write, and remove
    let leaf_link = rt.join("leaf_link.json");
    std::os::unix::fs::symlink(outside.join("victim.json"), &leaf_link).unwrap();
    assert!(write_atomic_private(&leaf_link, b"pwned").is_err());
    assert!(read_file_private_confined(&leaf_link, 4096).is_err());
    assert!(remove_file_private_confined(&leaf_link).is_err());
    assert_eq!(fs::read(outside.join("victim.json")).unwrap(), b"UNTOUCHED");

    // 2. Planted FIFO fails fast (O_NONBLOCK + regular file check) on read & unlink without hanging!
    let fifo_path = rt.join("trap.fifo");
    let mkfifo_ok = std::process::Command::new("mkfifo")
        .arg(&fifo_path)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    assert!(mkfifo_ok, "mkfifo must succeed on Unix test host");

    let fifo_read_err = read_file_private_confined(&fifo_path, 4096)
        .expect_err("FIFO read must fail closed immediately");
    assert!(
        fifo_read_err.contains("CONFINED_NOT_REGULAR_FILE"),
        "expected CONFINED_NOT_REGULAR_FILE, got: {fifo_read_err}"
    );
    let fifo_unlink_err = unlink_file_confined_nofollow(&rt, Path::new("trap.fifo"))
        .expect_err("unlink_file_confined_nofollow must reject non-regular FIFO");
    assert!(
        fifo_unlink_err.contains("CONFINED_NOT_REGULAR_FILE"),
        "expected CONFINED_NOT_REGULAR_FILE on FIFO unlink, got: {fifo_unlink_err}"
    );

    // Verify O_NONBLOCK is cleared after opening a regular file via open_regular_file_confined_nofollow
    {
        use std::os::unix::io::AsRawFd;
        let reg_f = open_regular_file_confined_nofollow(&nested_file, false, false)
            .expect("open regular succeeds")
            .expect("regular file exists");
        // meow-trust-ignore: SEC-104 reason="Verify O_NONBLOCK flag cleared on regular fd via POSIX fcntl(F_GETFL)" owner="@platform-sec"
        let fl = unsafe { libc::fcntl(reg_f.as_raw_fd(), libc::F_GETFL) };
        assert!(fl >= 0 && (fl & libc::O_NONBLOCK) == 0, "O_NONBLOCK must be cleared on regular fd");
    }

    // 3. CodexAccountStore & XaiAccountStore enforce 0o700 dir, 0o600 file, OAUTH_SYMLINK_REFUSED (leaf & ancestor), and FIFO rejection
    let codex_dir = rt.join("codex_priv");
    let codex_store = CodexAccountStore::at_path(codex_dir.join("accounts.json"));
    codex_store
        .save_accounts_store(&ChatGptAccountStoreData::default())
        .expect("codex save succeeds");
    assert_eq!(fs::metadata(&codex_dir).unwrap().permissions().mode() & 0o777, 0o700);
    assert_eq!(
        fs::metadata(codex_dir.join("accounts.json")).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let codex_sym_err = CodexAccountStore::at_path(&leaf_link)
        .save_accounts_store(&ChatGptAccountStoreData::default())
        .expect_err("codex symlink write must fail closed");
    assert!(codex_sym_err.contains("OAUTH_SYMLINK_REFUSED"), "unexpected codex err: {codex_sym_err}");
    let codex_anc_err = CodexAccountStore::at_path(linked_dir.join("nested_oauth/accounts.json"))
        .save_accounts_store(&ChatGptAccountStoreData::default())
        .expect_err("codex ancestor symlink write must fail closed");
    assert!(codex_anc_err.contains("OAUTH_SYMLINK_REFUSED"), "unexpected codex anc err: {codex_anc_err}");
    let codex_sym_read_err = CodexAccountStore::at_path(&leaf_link)
        .try_load_accounts_store()
        .expect_err("codex symlink read must fail closed");
    assert!(codex_sym_read_err.contains("OAUTH_SYMLINK_REFUSED"));
    assert!(CodexAccountStore::at_path(&fifo_path).try_load_accounts_store().is_err());

    let xai_dir = rt.join("xai_priv");
    let xai_store = XaiAccountStore::at_path(xai_dir.join("xai-accounts.json"));
    xai_store
        .save_accounts_store(&XaiAccountStoreData::default())
        .expect("xai save succeeds");
    assert_eq!(fs::metadata(&xai_dir).unwrap().permissions().mode() & 0o777, 0o700);
    assert_eq!(
        fs::metadata(xai_dir.join("xai-accounts.json")).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let xai_sym_err = XaiAccountStore::at_path(&leaf_link)
        .save_accounts_store(&XaiAccountStoreData::default())
        .expect_err("xai symlink write must fail closed");
    assert!(xai_sym_err.contains("OAUTH_SYMLINK_REFUSED"), "unexpected xai err: {xai_sym_err}");
    let xai_anc_err = XaiAccountStore::at_path(linked_dir.join("nested_xai/xai-accounts.json"))
        .save_accounts_store(&XaiAccountStoreData::default())
        .expect_err("xai ancestor symlink write must fail closed");
    assert!(xai_anc_err.contains("OAUTH_SYMLINK_REFUSED"), "unexpected xai anc err: {xai_anc_err}");
    let xai_sym_read_err = XaiAccountStore::at_path(&leaf_link)
        .try_load_accounts_store()
        .expect_err("xai symlink read must fail closed");
    assert!(xai_sym_read_err.contains("OAUTH_SYMLINK_REFUSED"));
    assert!(XaiAccountStore::at_path(&fifo_path).try_load_accounts_store().is_err());

    // 4. FileActionEventJournal::open & audit_file reject leaf, dangling, trailing-slash, ancestor symlinks, and FIFOs
    let wal_link = rt.join("wal_link.wal");
    std::os::unix::fs::symlink(outside.join("victim.json"), &wal_link).unwrap();
    let wal_slash_link = Path::new(&format!("{}/", wal_link.display())).to_path_buf();
    let wal_dangling_link = rt.join("wal_dangling.wal");
    std::os::unix::fs::symlink(outside.join("does_not_exist.wal"), &wal_dangling_link).unwrap();

    assert!(FileActionEventJournal::open(&wal_link).is_err());
    assert!(FileActionEventJournal::open(&wal_slash_link).is_err());
    assert!(FileActionEventJournal::open(&wal_dangling_link).is_err());
    let wal_anc_err = FileActionEventJournal::open(linked_dir.join("nested_wal/action_events.wal"))
        .err()
        .expect("WAL open through ancestor symlink must fail closed");
    assert!(wal_anc_err.contains("SYMLINK_REFUSED"), "unexpected WAL ancestor err: {wal_anc_err}");
    assert!(!outside.join("nested_wal").exists());

    let audit_sym_err = FileActionEventJournal::audit_file(&wal_link)
        .expect_err("WAL audit on leaf symlink must fail closed");
    assert!(audit_sym_err.contains("SYMLINK_REFUSED"), "unexpected audit leaf err: {audit_sym_err}");
    let audit_slash_err = FileActionEventJournal::audit_file(&wal_slash_link)
        .expect_err("WAL audit on trailing-slash symlink must fail closed");
    assert!(audit_slash_err.contains("SYMLINK_REFUSED"), "unexpected audit slash err: {audit_slash_err}");
    let audit_dangling_err = FileActionEventJournal::audit_file(&wal_dangling_link)
        .expect_err("WAL audit on dangling symlink must fail closed");
    assert!(audit_dangling_err.contains("SYMLINK_REFUSED"), "unexpected audit dangling err: {audit_dangling_err}");
    let audit_anc_err = FileActionEventJournal::audit_file(&linked_dir.join("victim.json"))
        .expect_err("WAL audit through symlinked parent must fail closed");
    assert!(audit_anc_err.contains("SYMLINK_REFUSED"), "unexpected audit anc err: {audit_anc_err}");

    let wal_fifo_err = FileActionEventJournal::open(&fifo_path)
        .err()
        .expect("WAL open on FIFO must fail closed");
    assert!(wal_fifo_err.contains("CONFINED_NOT_REGULAR_FILE"), "unexpected WAL FIFO err: {wal_fifo_err}");
    let audit_fifo_err = FileActionEventJournal::audit_file(&fifo_path)
        .expect_err("WAL audit on FIFO must fail closed");
    assert!(audit_fifo_err.contains("CONFINED_NOT_REGULAR_FILE"), "unexpected audit FIFO err: {audit_fifo_err}");
    assert_eq!(fs::read(outside.join("victim.json")).unwrap(), b"UNTOUCHED");

    // 5. Legacy migration refuses hostile repo symlink `<workspace>/.heav3ns -> outside`
    let hostile_ws = base.join("hostile_ws");
    fs::create_dir_all(&hostile_ws).unwrap();
    std::os::unix::fs::symlink(&outside, hostile_ws.join(".heav3ns")).unwrap();
    let mig_rt = base.join("mig_rt");
    fs::create_dir_all(&mig_rt).unwrap();
    let mig_file_dest = mig_rt.join("victim.json");
    migrate_legacy_file_if_missing(&hostile_ws, &mig_file_dest, "victim.json");
    assert!(!mig_file_dest.exists(), "hostile .heav3ns symlink must never be exfiltrated");
    let mig_dir_dest = mig_rt.join("nested_real");
    migrate_legacy_dir_if_missing(&hostile_ws, &mig_dir_dest, "nested_real");
    assert!(!mig_dir_dest.join("secret.json").exists(), "hostile .heav3ns dir symlink must never be exfiltrated");

    // 6. macOS `/tmp` OS-root parity: write_atomic_private + read + remove work directly under `/tmp` without chmodding `/tmp`
    #[cfg(target_os = "macos")]
    {
        let tmp_probe = Path::new("/tmp").join(format!(
            "heav3ns_pass8_tmp_parity_{}_{}.json",
            std::process::id(),
            heav3ns_micro::plumbing::hash_and_math::now_ms()
        ));
        write_atomic_private(&tmp_probe, b"{\"parity\":true}")
            .expect("write_atomic_private must succeed directly under macOS /tmp");
        assert_eq!(
            read_file_private_confined(&tmp_probe, 4096).unwrap(),
            Some(b"{\"parity\":true}".to_vec())
        );
        assert!(remove_file_private_confined(&tmp_probe).unwrap());
    }

    let _ = fs::remove_dir_all(&base);
}
