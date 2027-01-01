// [LAYER: UI]
//! Adversarial verification suite proving native `PRESSURE-COOKER` (`MAJO: DOWNWARD PRESSURE`)
//! integration, `RuntimeRequestQueue` reserved control lane, 16-shard bounded `SingleFlightCoalescer`,
//! O(1) `IntrusiveLru` `ToolExecutionCache`, bounded-deadline `ProbeCacheHub`, and `GLXB` v3
//! compressed session persistence with `.bak` shadow recovery and legacy `.jsonl` compatibility.

use crate::core::joy_tools::{
    dispatch_meow_joy_tool, handle_joy_pressure_slash, resolve_joy_protocol_method,
};
use crate::core::request_queue::{discover_skills_cached, RuntimeRequestQueue};
use crate::core::tool_governor::{FlightSlot, SingleFlightCoalescer, ToolExecutionCache};
use crate::domain::interfaces::ISessionPersistence;
use crate::infrastructure::joy_engine_adapter::{flush_joy_persistence_queue, NativeJoyEngine};
use crate::infrastructure::probe_cache::ProbeCacheHub;
use crate::infrastructure::vfs_store::{
    workspace_revision, FileSessionPersistence, WorkspacePromptProbe,
};
use crate::ui::rpc_dispatch::build_hello_response;
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Notify;

fn make_temp_dir(label: &str) -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "heav3ns-pressure-zenith-{label}-{}-{nanos}-{seq}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("mkdir temp workspace");
    dir
}

fn json_obj(val: Value) -> Map<String, Value> {
    val.as_object().cloned().unwrap_or_default()
}

#[test]
fn test_pressure_cooker_end_to_end_tool_lifecycle_and_no_self_cert() {
    let dir = make_temp_dir("pressure-e2e");
    fs::create_dir_all(dir.join("src/domain")).expect("mkdir src/domain");
    fs::write(
        dir.join("src/domain/sample.rs"),
        "// [LAYER: DOMAIN]\npub struct Sample { pub id: u64 }\n",
    )
    .expect("seed rs");
    let joy = NativeJoyEngine;

    // 1. Invoke MAJO: DOWNWARD PRESSURE natively via meow_joy tool
    let (invoked, _) = dispatch_meow_joy_tool(
        &json_obj(json!({
            "action": "pressure_invoke",
            "invocation": "MAJO: DOWNWARD PRESSURE",
            "level": 4
        })),
        &dir,
        &joy,
    )
    .expect("pressure_invoke must succeed");
    let session_id = invoked["session"]["sessionId"]
        .as_str()
        .expect("sessionId returned")
        .to_string();
    assert!(!session_id.is_empty());

    // 2. Status & List
    let (status, _) = dispatch_meow_joy_tool(
        &json_obj(json!({ "action": "pressure_status", "sessionId": session_id })),
        &dir,
        &joy,
    )
    .expect("pressure_status");
    assert_eq!(status["session"]["sessionId"], session_id);

    let (list, _) = dispatch_meow_joy_tool(&json_obj(json!({ "action": "pressure_list" })), &dir, &joy)
        .expect("pressure_list");
    assert!(
        list["sessions"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|s| s["sessionId"] == session_id)),
        "pressure_list must include active session"
    );

    // 3. Principle 2 & 5 guard: cannot create a finding directly at E4 without independent verification!
    let direct_e4 = dispatch_meow_joy_tool(
        &json_obj(json!({
            "action": "pressure_finding",
            "sessionId": session_id,
            "severity": "critical",
            "evidenceLevel": "E4",
            "component": "src/domain/sample.rs:1",
            "mechanism": "Unbounded follower wait under leader stall",
            "rootCause": "Follower waited without deadline when leader hung on I/O.",
            "remediation": "Bound follower wait with timeout and fail-soft direct fallback."
        })),
        &dir,
        &joy,
    );
    assert!(
        direct_e4.is_err(),
        "Principle 2 & 5 must reject direct E4 finding creation before Stage 6 verification"
    );

    // Record CRITICAL finding at E3 (reproduced) + mandatory disposition
    let (finding_res, _) = dispatch_meow_joy_tool(
        &json_obj(json!({
            "action": "pressure_finding",
            "sessionId": session_id,
            "severity": "critical",
            "evidenceLevel": "E3",
            "component": "src/domain/sample.rs:1",
            "mechanism": "Unbounded follower wait under leader stall",
            "rootCause": "Follower waited without deadline when leader hung on I/O.",
            "remediation": "Bound follower wait with timeout and fail-soft direct fallback.",
            "counterargument": "Tight timeout could cause duplicate work under slow disks.",
            "sideEffects": "Bounded extra probe under extreme slow I/O.",
            "verifyProc": "Run deterministic Notify-blocked leader stall test."
        })),
        &dir,
        &joy,
    )
    .expect("pressure_finding");
    let finding_id = finding_res["finding"]["findingId"]
        .as_str()
        .expect("findingId")
        .to_string();

    let _disposed = dispatch_meow_joy_tool(
        &json_obj(json!({
            "action": "pressure_dispose",
            "sessionId": session_id,
            "findingId": finding_id,
            "disposition": "remediate",
            "implementer": "agent-alpha",
            "justification": "Bounded timeout added with fail-soft direct fallback"
        })),
        &dir,
        &joy,
    )
    .expect("pressure_dispose");

    // 4. Principle 5 (No Self-Certification): same agent cannot verify its own fix!
    let self_cert = dispatch_meow_joy_tool(
        &json_obj(json!({
            "action": "pressure_verify",
            "sessionId": session_id,
            "findingId": finding_id,
            "verifier": "agent-alpha",
            "defectAddressed": true,
            "existingBehaviorIntact": true,
            "noNewRegressions": true,
            "noWorseFailureMode": true,
            "testsExerciseFix": true,
            "reproducible": true,
            "evidence": "Self-verification attempt must be blocked"
        })),
        &dir,
        &joy,
    );
    assert!(
        self_cert.is_err(),
        "Principle 5 must reject self-certification (implementer == verifier)"
    );

    // Independent verifier succeeds
    let (verified, _) = dispatch_meow_joy_tool(
        &json_obj(json!({
            "action": "pressure_verify",
            "sessionId": session_id,
            "findingId": finding_id,
            "verifier": "agent-beta-independent",
            "defectAddressed": true,
            "existingBehaviorIntact": true,
            "noNewRegressions": true,
            "noWorseFailureMode": true,
            "testsExerciseFix": true,
            "reproducible": true,
            "evidence": "Re-ran deterministic stall test with 60ms timeout; follower returned cleanly."
        })),
        &dir,
        &joy,
    )
    .expect("independent verifier must succeed");
    assert!(verified.is_object());

    // 5. Recursive scrutiny, ceiling determination, gate, termination, and 14-section dossier
    let _recursive = dispatch_meow_joy_tool(
        &json_obj(json!({
            "action": "pressure_recursive",
            "sessionId": session_id,
            "metaReviewer": "tribunal-meta",
            "targetAgent": "agent-beta-independent",
            "challenge": "Confirm leader drop cleans active_inflight to 0",
            "evidenceLevel": "E4"
        })),
        &dir,
        &joy,
    )
    .expect("pressure_recursive");

    let _ceiling = dispatch_meow_joy_tool(
        &json_obj(json!({
            "action": "pressure_ceiling",
            "sessionId": session_id,
            "demonstrablyStrong": ["Bounded timeouts", "16-shard lock striping"],
            "remainsWeak": ["Cold disk metadata latency on huge monorepos"],
            "unknowns": ["Network filesystem mtime granularity"],
            "preventsFurtherImprovement": ["OS kernel stat syscall latency"],
            "fundamentalLimitations": ["Filesystem syscall overhead"],
            "implementationChoiceLimitations": ["In-memory LRU sizing"],
            "highestLeverageImprovements": ["Async fs watcher invalidation"],
            "evidenceToRaiseAssessment": ["Sustained multi-host soak benchmarks"]
        })),
        &dir,
        &joy,
    )
    .expect("pressure_ceiling");

    let (gate, _) = dispatch_meow_joy_tool(
        &json_obj(json!({ "action": "pressure_gate", "sessionId": session_id })),
        &dir,
        &joy,
    )
    .expect("pressure_gate");
    assert!(gate.is_object());

    let _terminated = dispatch_meow_joy_tool(
        &json_obj(json!({
            "action": "pressure_terminate",
            "sessionId": session_id,
            "reason": "critical-remediated-and-verified",
            "explanation": "All high/critical findings resolved and independently verified.",
            "discloseUnresolved": true
        })),
        &dir,
        &joy,
    )
    .expect("pressure_terminate");

    let (dossier, _) = dispatch_meow_joy_tool(
        &json_obj(json!({ "action": "pressure_dossier", "sessionId": session_id })),
        &dir,
        &joy,
    )
    .expect("pressure_dossier");
    let dossier_text = dossier["text"].as_str().unwrap_or("");
    assert!(
        dossier_text.contains("PRESSURE-COOKER") || dossier_text.contains("Section 14"),
        "dossier must render structured 14-section report"
    );

    // 6. Deploy pressure-cooker skill directly via meow_joy tool & verify cache controls + flush
    let _deployed = dispatch_meow_joy_tool(
        &json_obj(json!({ "action": "pressure_deploy", "force": true })),
        &dir,
        &joy,
    )
    .expect("pressure_deploy");
    assert!(
        dir.join(".agents/skills/pressure-cooker/SKILL.md").is_file(),
        "pressure_deploy must install .agents/skills/pressure-cooker/SKILL.md"
    );

    let (cache_stats, _) =
        dispatch_meow_joy_tool(&json_obj(json!({ "action": "cache_stats" })), &dir, &joy)
            .expect("cache_stats");
    assert!(cache_stats.is_object());
    let (cache_clear, _) =
        dispatch_meow_joy_tool(&json_obj(json!({ "action": "cache_clear" })), &dir, &joy)
            .expect("cache_clear");
    assert!(cache_clear.is_object());
    assert!(flush_joy_persistence_queue());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_pressure_slash_commands_protocol_mapping_and_rpc_capabilities() {
    let dir = make_temp_dir("pressure-slash");
    let joy = NativeJoyEngine;

    // Verify all 14 pressure_* actions + cache_clear resolve cleanly
    let expected_pairs = [
        ("pressure_invoke", "pressure.invoke"),
        ("pressure_status", "pressure.status"),
        ("pressure_list", "pressure.list"),
        ("pressure_scenario", "pressure.scenario"),
        ("pressure_finding", "pressure.finding"),
        ("pressure_dispose", "pressure.dispose"),
        ("pressure_verify", "pressure.verify"),
        ("pressure_tribunal", "pressure.tribunal"),
        ("pressure_recursive", "pressure.recursive"),
        ("pressure_ceiling", "pressure.ceiling"),
        ("pressure_gate", "pressure.gate"),
        ("pressure_terminate", "pressure.terminate"),
        ("pressure_dossier", "pressure.dossier"),
        ("pressure_deploy", "pressure.deploy"),
        ("cache_clear", "cache.clear"),
    ];
    for (action, method) in expected_pairs {
        assert_eq!(
            resolve_joy_protocol_method(action),
            Ok(method),
            "action '{action}' must map to '{method}'"
        );
    }

    // Verify hello response advertises new sovereign capabilities
    let hello = build_hello_response("ws-test", "sess-test", &dir);
    let caps = hello["capabilities"].as_array().expect("capabilities array");
    for cap in [
        "meow-joy-native-v1",
        "pressure-cooker-v1",
        "joy-cache-v1",
        "glxb-session-store-v3",
    ] {
        assert!(
            caps.iter().any(|c| c == cap),
            "hello must advertise capability '{cap}'"
        );
    }

    // Verify slash handler for `/pressure invoke` and `/pressure list`
    let root_str = dir.to_string_lossy().into_owned();
    let invoked = handle_joy_pressure_slash(&root_str, &["invoke", "MAJO:", "DOWNWARD", "PRESSURE"], &joy);
    assert!(
        !invoked.contains("error:"),
        "slash pressure invoke must succeed: {invoked}"
    );
    let listed = handle_joy_pressure_slash(&root_str, &["list"], &joy);
    assert!(
        !listed.contains("error:"),
        "slash pressure list must succeed: {listed}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_runtime_request_queue_reserved_control_lane_under_100pct_saturation() {
    let q = Arc::new(RuntimeRequestQueue::new(2, 128, 128));
    let p1 = q.try_acquire(64).expect("slot 1");
    let p2 = q.try_acquire(64).expect("slot 2");

    // Data lane is now 100% saturated (2/2 slots AND 128/128 bytes)
    let rejected = q.try_acquire(1);
    assert!(rejected.is_err(), "data lane must reject when saturated");

    // Control lane STILL enforces single-message DoS cap (`max_prompt_bytes = 128`)
    assert!(
        q.try_acquire_control(4096).is_err(),
        "control lane must still enforce single-message DoS cap"
    );
    // Reserved Control Lane MUST succeed even at 100% data saturation (`pending=2/2`, `bytes=128/128`)!
    let ctrl = q
        .try_acquire_control(64)
        .expect("reserved control lane must bypass data pending and total_bytes saturation");

    let snap = q.snapshot();
    assert_eq!(snap.pending_count, 2);
    assert_eq!(snap.pending_bytes, 128);
    assert_eq!(snap.control_pending_count, 1);
    assert_eq!(snap.peak_pending, 2);
    assert_eq!(snap.peak_bytes, 128);
    assert_eq!(snap.acquired_total, 2);
    assert_eq!(snap.control_acquired_total, 1);
    assert_eq!(snap.rejected_total, 2);

    drop(ctrl);
    assert_eq!(q.snapshot().control_pending_count, 0);
    drop(p1);
    drop(p2);
    let final_snap = q.snapshot();
    assert_eq!(final_snap.pending_count, 0);
    assert_eq!(final_snap.pending_bytes, 0);
}

#[test]
fn test_single_flight_coalescer_16_shard_saturation_and_aba_cleanup() {
    let coalescer = SingleFlightCoalescer::with_max_inflight(4);
    let p_a = PathBuf::from("src/a.rs");
    let p_b = PathBuf::from("src/b.rs");

    let g1 = match coalescer.acquire_with_paths("k1", vec![p_a.clone()]) {
        FlightSlot::Leader(g) => g,
        FlightSlot::Follower(_) => panic!("k1 must be leader"),
    };
    let g2 = match coalescer.acquire_with_paths("k2", vec![p_b.clone()]) {
        FlightSlot::Leader(g) => g,
        FlightSlot::Follower(_) => panic!("k2 must be leader"),
    };
    let g3 = match coalescer.acquire_with_paths("k3", vec![p_a.clone()]) {
        FlightSlot::Leader(g) => g,
        FlightSlot::Follower(_) => panic!("k3 must be leader"),
    };
    let g4 = match coalescer.acquire_with_paths("k4", vec![p_b.clone()]) {
        FlightSlot::Leader(g) => g,
        FlightSlot::Follower(_) => panic!("k4 must be leader"),
    };
    assert_eq!(coalescer.active_inflight(), 4);

    // Existing key still coalesces cleanly even at ceiling
    match coalescer.acquire("k1") {
        FlightSlot::Follower(_) => {}
        FlightSlot::Leader(_) => panic!("k1 must coalesce as follower"),
    }

    // 5th distinct key hits saturation ceiling -> fail-soft untracked Leader bypass (no leak!)
    let g5_bypass = match coalescer.acquire("k5-overflow") {
        FlightSlot::Leader(g) => g,
        FlightSlot::Follower(_) => panic!("overflow key must execute via fail-soft leader bypass"),
    };
    assert_eq!(coalescer.saturation_bypasses(), 1);
    assert_eq!(coalescer.active_inflight(), 4);
    drop(g5_bypass);
    assert_eq!(
        coalescer.active_inflight(),
        4,
        "dropping untracked saturation bypass must not underflow active_inflight"
    );

    // Path-scoped invalidation detaches only `src/a.rs` keys (k1, k3) and decrements accurately
    coalescer.invalidate_paths(&[p_a]);
    assert_eq!(coalescer.active_inflight(), 2);
    // Dropping detached guards must NOT double-decrement!
    drop(g1);
    drop(g3);
    assert_eq!(coalescer.active_inflight(), 2);
    // Dropping remaining live guards returns active_inflight to exact 0
    g2.complete(Ok((json!({"ok": true}), false)));
    drop(g4);
    assert_eq!(coalescer.active_inflight(), 0);
}

#[test]
fn test_tool_execution_cache_intrusive_lru_eviction_and_epoch_coherence() {
    let mut cache = ToolExecutionCache::default();
    cache.max_bytes = 240;

    let k1 = "k1".to_string();
    let k2 = "k2".to_string();
    let k3 = "k3".to_string();
    let payload_100 = json!({ "data": "x".repeat(85) }); // ~100 bytes estimated

    let e0 = cache.current_epoch();
    assert!(cache.store_if_epoch(e0, k1.clone(), vec![PathBuf::from("a.rs")], payload_100.clone()));
    assert!(cache.store_if_epoch(e0, k2.clone(), vec![PathBuf::from("b.rs")], payload_100.clone()));
    // Promote k1 so k2 becomes the LRU tail
    assert!(cache.lookup(&k1).is_some());
    // Inserting k3 exceeds 240B -> evicts k2 (LRU tail), retains hot k1!
    cache.store(k3.clone(), vec![PathBuf::from("c.rs")], payload_100.clone());
    assert!(cache.evictions() >= 1);
    assert!(cache.total_bytes() <= 240);
    assert!(cache.lookup(&k1).is_some(), "hot k1 must survive LRU eviction");
    assert!(cache.lookup(&k2).is_none(), "cold k2 must be evicted first");
    assert!(cache.lookup(&k3).is_some(), "newly stored k3 must be present");

    // Epoch bump rejects stale in-flight writes
    cache.bump_epoch();
    assert!(!cache.store_if_epoch(e0, "stale".into(), vec![PathBuf::from("d.rs")], payload_100));
    assert_eq!(cache.stale_writes_rejected, 1);

    // Path-scoped invalidation removes only c.rs, leaving a.rs intact
    cache.invalidate_paths(&[PathBuf::from("c.rs")]);
    assert!(cache.lookup(&k3).is_none());
    assert!(cache.lookup(&k1).is_some());
}

#[tokio::test]
async fn test_probe_cache_hub_bounded_follower_timeout_prevents_hang() {
    let hub = Arc::new(ProbeCacheHub::with_timeout(Duration::from_millis(60)));
    let leader_entered = Arc::new(Notify::new());
    let release_leader = Arc::new(Notify::new());

    let hub_l = Arc::clone(&hub);
    let entered_l = Arc::clone(&leader_entered);
    let release_l = Arc::clone(&release_leader);
    let leader = tokio::spawn(async move {
        hub_l
            .get_or_probe("ollama:wedged".to_string(), 60_000, 5_000, false, || async move {
                entered_l.notify_one();
                release_l.notified().await;
                vec!["llama3:latest".to_string()]
            })
            .await
    });

    // Wait deterministically until leader is actively holding the in-flight slot
    leader_entered.notified().await;
    assert_eq!(hub.active_inflight(), 1);

    // Follower joins the wedged flight and MUST return cleanly after 60ms timeout (never hang!)
    let follower_res = hub
        .get_or_probe("ollama:wedged".to_string(), 60_000, 5_000, false, || async {
            panic!("follower should subscribe to leader, not invoke probe directly");
        })
        .await;
    assert!(
        follower_res.is_empty(),
        "timed-out follower must fail-soft with empty vec instead of hanging"
    );

    // Release leader and verify clean teardown to 0 active flights
    release_leader.notify_one();
    let leader_res = leader.await.expect("leader join");
    assert_eq!(leader_res, vec!["llama3:latest".to_string()]);
    assert_eq!(hub.active_inflight(), 0);
}

#[test]
fn test_glxb_v3_session_persistence_compression_shadow_recovery_and_legacy_jsonl() {
    let dir = make_temp_dir("glxb-session");
    let store = FileSessionPersistence;
    let sess_path = dir.join("session.jsonl");

    // Build repetitive 200-line JSONL session payload to verify GLXB v3 compression ratio
    let mut payload_v1 = String::new();
    for i in 0..200 {
        payload_v1.push_str(&format!(
            "{{\"role\":\"assistant\",\"content\":\"Deterministic zenith verification record #{i} for GLXB compression proof\"}}\n"
        ));
    }
    store.save_jsonl(&sess_path, &payload_v1).expect("save v1");

    let disk_v1 = fs::read(&sess_path).expect("read raw disk v1");
    assert!(
        disk_v1.starts_with(b"GLXB"),
        "session file must be persisted in GLXB v3 binary envelope"
    );
    assert!(
        disk_v1.len() * 3 < payload_v1.len(),
        "GLXB v3 zlib compression must achieve >= 3x reduction (raw={}B, glxb={}B)",
        payload_v1.len(),
        disk_v1.len()
    );
    assert_eq!(store.load_jsonl(&sess_path).expect("load v1"), payload_v1);

    // Save v2 so `.bak` shadow holds verified v1
    let payload_v2 = format!("{payload_v1}{{\"role\":\"user\",\"content\":\"turn-2-final\"}}\n");
    store.save_jsonl(&sess_path, &payload_v2).expect("save v2");
    assert_eq!(store.load_jsonl(&sess_path).expect("load v2"), payload_v2);

    // Bit-flip payload byte inside primary file -> FNV-32 fails -> transparent `.bak` shadow recovery!
    let mut corrupted = fs::read(&sess_path).expect("read v2");
    let flip_idx = corrupted.len().saturating_sub(3);
    corrupted[flip_idx] ^= 0xFF;
    fs::write(&sess_path, &corrupted).expect("write corrupted payload");
    let recovered = store
        .load_jsonl(&sess_path)
        .expect("must recover valid v1 from .bak shadow on payload corruption");
    assert_eq!(recovered, payload_v1);

    // Corrupt magic header too -> still recovers cleanly from `.bak`!
    let mut header_corrupt = corrupted;
    header_corrupt[0] = b'X';
    fs::write(&sess_path, &header_corrupt).expect("write header-corrupt");
    let recovered_hdr = store
        .load_jsonl(&sess_path)
        .expect("must recover valid v1 from .bak shadow on header corruption");
    assert_eq!(recovered_hdr, payload_v1);

    // Legacy plain UTF-8 `.jsonl` backward compatibility
    let legacy_path = dir.join("legacy.jsonl");
    let legacy_raw = "{\"role\":\"user\",\"content\":\"hello legacy\"}\n";
    fs::write(&legacy_path, legacy_raw).expect("write legacy jsonl");
    assert_eq!(
        store.load_jsonl(&legacy_path).expect("load legacy jsonl"),
        legacy_raw
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_sharded_workspace_revision_prompt_probe_and_skills_cache_multithread_stress() {
    let dir = make_temp_dir("sharded-stress");
    fs::create_dir_all(dir.join("src")).expect("mkdir src");
    fs::create_dir_all(dir.join(".agents/skills/demo-skill")).expect("mkdir skill");
    fs::write(dir.join("Cargo.toml"), "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n")
        .expect("write Cargo.toml");
    fs::write(dir.join("src/lib.rs"), "pub fn answer() -> u32 { 42 }\n").expect("write lib.rs");
    fs::write(
        dir.join(".agents/skills/demo-skill/SKILL.md"),
        "---\nname: demo-skill\ndescription: Demo skill\n---\nInstructions.\n",
    )
    .expect("write skill");

    crate::domain::interfaces::runtime_port::register_core_runtime(
        crate::infrastructure::core_runtime_adapter::shared_core_runtime(),
    );
    let threads = 8usize;
    let barrier = Arc::new(Barrier::new(threads));
    let expected_rev = workspace_revision(&dir);
    let mut handles = Vec::with_capacity(threads);

    for _ in 0..threads {
        let b = Arc::clone(&barrier);
        let root = dir.clone();
        let exp = expected_rev.clone();
        handles.push(std::thread::spawn(move || {
            b.wait();
            let rev = workspace_revision(Path::new(&root));
            assert_eq!(rev, exp);
            let facts = WorkspacePromptProbe::probe_cached(&root);
            assert!(facts.manifests.iter().any(|m| m == "Cargo.toml"));
            let skills = discover_skills_cached(&root);
            assert!(skills.iter().any(|s| s.name == "demo-skill"));
        }));
    }
    for h in handles {
        h.join().expect("stress worker thread must not panic");
    }

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_pass2_sharded_rpc_lru_single_flight_and_roundtrip_caches() {
    use crate::core::capability_adapter::read_cache::{AsyncRpcSingleFlight, EpochBoundedLru};
    use crate::core::roundtrip_adapter::freshness_cache::{NegativeMissingCache, TimedEpochCache};

    // 1. Adaptive sharding: small 8-entry index cache keeps 1 shard (no per-shard byte fragmentation),
    // while hot 256-entry query cache gets full 16-way FNV-1a striping.
    let small_idx = EpochBoundedLru::<u32>::new(8, 8 * 1024 * 1024);
    assert_eq!(small_idx.shard_count(), 1);
    small_idx.insert("ws".into(), 99, 5 * 1024 * 1024, 1);
    assert_eq!(small_idx.get("ws", 1), Some(99));

    let hot_rpc = EpochBoundedLru::<u32>::new(256, 8 * 1024 * 1024);
    assert_eq!(hot_rpc.shard_count(), 16);
    for i in 0..64u32 {
        hot_rpc.insert(format!("rpc:{i}"), i, 256, 7);
    }
    assert_eq!(hot_rpc.get("rpc:42", 7), Some(42));
    assert_eq!(hot_rpc.get("rpc:42", 8), None, "stale epoch must be evicted");

    // 2. 16-shard AsyncRpcSingleFlight enforces cross-shard max_inflight and cleans up on leader drop
    let sf = Arc::new(AsyncRpcSingleFlight::<u32>::new());
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let sf_l = Arc::clone(&sf);
    let entered_l = Arc::clone(&entered);
    let release_l = Arc::clone(&release);
    let leader = tokio::spawn(async move {
        sf_l.execute_bounded("k1".into(), Duration::from_secs(2), 1, || async move {
            entered_l.notify_one();
            release_l.notified().await;
            777u32
        })
        .await
    });
    entered.notified().await;
    assert_eq!(sf.active_inflight(), 1);
    // Distinct key k2 exceeds max_inflight=1 -> fail-soft bypass!
    let (bypass_val, coalesced) = sf
        .execute_bounded("k2".into(), Duration::from_millis(50), 1, || async { 888u32 })
        .await;
    assert_eq!(bypass_val, 888);
    assert!(!coalesced);
    assert_eq!(sf.saturated_bypass_total(), 1);
    release.notify_one();
    assert_eq!(leader.await.expect("leader join"), (777, false));
    assert_eq!(sf.active_inflight(), 0);

    // 3. 16-shard TimedEpochCache + NegativeMissingCache TTL, epoch, and prefix invalidation
    let timed = TimedEpochCache::<String>::new(256, 1024 * 1024);
    assert_eq!(timed.shard_count(), 16);
    timed.insert("git:status".into(), "clean".into(), "W/\"1\"".into(), 128, 3, 5_000, 1_000);
    timed.insert("files:list".into(), "a.rs".into(), "W/\"2\"".into(), 128, 3, 5_000, 1_000);
    assert!(timed.get("git:status", 3, 2_000).is_some());
    assert!(timed.get("git:status", 3, 7_000).is_none(), "expired TTL must miss");
    timed.remove_prefix("files:");
    assert!(timed.get("files:list", 3, 2_000).is_none());

    let neg = NegativeMissingCache::new(64);
    neg.mark_missing("missing.rs".into(), 5, 10_000, 1_000);
    assert!(neg.is_known_missing("missing.rs", 5, 2_000));
    assert!(!neg.is_known_missing("missing.rs", 6, 2_000));
}

#[test]
fn test_pass2_bounded_file_read_tracker_and_byte_bounded_tool_output_governor() {
    use crate::core::tool_governor::{FileReadTracker, ToolOutputGovernor};

    // 1. FileReadTracker enforces strict IntrusiveLru entry cap (no unbounded long-horizon growth)
    let dir = make_temp_dir("bounded-tracker");
    let mut tracker = FileReadTracker::with_capacity(3);
    let mut paths = Vec::new();
    for i in 0..5 {
        let p = dir.join(format!("f{i}.rs"));
        fs::write(&p, format!("pub const V{i}: u32 = {i};\n")).expect("write file");
        tracker.record_disk_file(&p, true);
        paths.push(p);
    }
    assert_eq!(tracker.len(), 3, "FileReadTracker must cap retained stamps at capacity");
    assert!(tracker.recorded_hash(&paths[0]).is_none(), "oldest stamp evicted");
    assert!(tracker.recorded_hash(&paths[4]).is_some(), "newest stamp retained");

    // 2. ToolOutputGovernor enforces BOTH entry cap AND byte budget (prevents giant-stdout OOM!)
    let mut gov = ToolOutputGovernor::with_spill_budget(64, 40_000);
    gov.max_chars = 500;
    gov.max_lines = 10;
    let big_line = "A".repeat(12_000);
    let g1 = gov.govern(&Value::String(format!("{big_line}\nline2\n")));
    let g2 = gov.govern(&Value::String(format!("{big_line}\nline2\n")));
    let g3 = gov.govern(&Value::String(format!("{big_line}\nline2\n")));
    let g4 = gov.govern(&Value::String(format!("{big_line}\nline2\n")));
    assert!(g1.was_truncated && g4.was_truncated);
    assert!(
        gov.spill_bytes() <= 40_000,
        "spill vault must enforce hard byte ceiling (got {}B)",
        gov.spill_bytes()
    );
    let id1 = g1.spill_id.expect("spill 1 id");
    let id4 = g4.spill_id.expect("spill 4 id");
    assert!(gov.retrieve_spill(&id1, 1, Some(5)).is_none(), "oldest giant spill evicted by byte cap");
    assert!(gov.retrieve_spill(&id4, 1, Some(5)).is_some(), "latest spill retrievable");
    assert!(g2.spill_id.is_some() && g3.spill_id.is_some());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_pass2_cli_pressure_mode_ci_gate_and_config_shadow_recovery() {
    use crate::infrastructure::joy_ci_gate::JoyCiGateRunner;
    use crate::ui::cli_presenter::{parse_args_from, Heav3nsUserConfig, RunMode};

    // 1. CLI parses `pressure` and `majo` subcommands + `--cwd`
    let parsed = parse_args_from(vec![
        "pressure".into(),
        "list".into(),
        "--cwd".into(),
        "/tmp/ws".into(),
    ]);
    assert_eq!(parsed.mode, RunMode::Pressure { args: vec!["list".into()] });
    assert_eq!(parsed.cwd, PathBuf::from("/tmp/ws"));

    let parsed_majo = parse_args_from(vec!["majo".into(), "invoke".into()]);
    assert_eq!(
        parsed_majo.mode,
        RunMode::Pressure { args: vec!["invoke".into()] }
    );

    // 2. Heav3nsUserConfig crash-safe `.bak` shadow recovery on primary corruption
    let dir = make_temp_dir("cfg-bak");
    let cfg_path = dir.join("config.json");
    let cfg_v1 = Heav3nsUserConfig {
        provider: Some("openai".into()),
        model: Some("gpt-5".into()),
        api_key: Some("test-key-v1".into()),
        ..Default::default()
    };
    cfg_v1.save_to_path(&cfg_path).expect("save v1");
    let cfg_v2 = Heav3nsUserConfig {
        provider: Some("anthropic".into()),
        model: Some("claude-sonnet".into()),
        api_key: Some("test-key-v2".into()),
        ..Default::default()
    };
    cfg_v2.save_to_path(&cfg_path).expect("save v2 (creates .bak of v1)");
    assert_eq!(Heav3nsUserConfig::load_from_path(&cfg_path), Some(cfg_v2));
    // Corrupt primary config.json -> must transparently recover valid v1 from config.json.bak!
    fs::write(&cfg_path, "{ truncated-corrupt-json").expect("corrupt primary");
    let recovered = Heav3nsUserConfig::load_from_path(&cfg_path)
        .expect("must recover v1 from .bak shadow on primary corruption");
    assert_eq!(recovered, cfg_v1);

    // 3. JoyCiGateRunner::evaluate_pressure_gate evaluates real PRESSURE-COOKER session gate
    let runner = JoyCiGateRunner;
    let missing_gate = runner.evaluate_pressure_gate("nonexistent-session-xyz");
    assert!(!missing_gate.passed);
    assert_eq!(missing_gate.gate, "pressure-cooker");

    let _ = fs::remove_dir_all(&dir);
}
