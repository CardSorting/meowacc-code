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

pub(crate) struct TempWorkspace {
    pub(crate) path: PathBuf,
}

impl TempWorkspace {
    pub(crate) fn new(prefix: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "heav3ns_meow_{prefix}_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub(crate) fn new_registry() -> ToolRegistry {
    ToolRegistry::new(Arc::new(Mutex::new(MemoryStore::new())))
}

pub(crate) fn call(id: &str, name: &str, args: serde_json::Value) -> ScheduledToolCall {
    ScheduledToolCall {
        id: id.to_string(),
        name: name.to_string(),
        args,
    }
}

#[tokio::test]
async fn test_meow_four_independent_reads_and_in_order_assembly() {
    let ws = TempWorkspace::new("4reads");
    for i in 1..=4 {
        fs::write(ws.path.join(format!("f{i}.txt")), format!("content-{i}")).unwrap();
    }
    let reg = new_registry();
    let calls = vec![
        call("c1", "view_file", json!({"path": "f1.txt"})),
        call("c2", "view_file", json!({"path": "f2.txt"})),
        call("c3", "view_file", json!({"path": "f3.txt"})),
        call("c4", "view_file", json!({"path": "f4.txt"})),
    ];
    let (records, summary) = reg
        .execute_batch_meow(&calls, &ws.path, ExecutionAuthorityLevel::Autonomous, None)
        .await;
    assert_eq!(summary.plan.serialized_edges, 0);
    assert_eq!(summary.max_concurrent_observed, 4);
    assert_eq!(records.len(), 4);
    for (i, rec) in records.iter().enumerate() {
        assert!(rec.success, "read #{} must succeed", i + 1);
        assert_eq!(rec.call_id.as_deref(), Some(format!("c{}", i + 1).as_str()));
        let text = rec.output.to_string();
        assert!(text.contains(&format!("content-{}", i + 1)));
    }
}

#[tokio::test]
async fn test_meow_two_reads_plus_two_searches_concurrent() {
    let ws = TempWorkspace::new("2r2s");
    fs::write(ws.path.join("alpha.rs"), "pub fn alpha_meow() {}").unwrap();
    fs::write(ws.path.join("beta.rs"), "pub fn beta_meow() {}").unwrap();
    let reg = new_registry();
    let calls = vec![
        call("r1", "view_file", json!({"path": "alpha.rs"})),
        call("r2", "view_file", json!({"path": "beta.rs"})),
        call("s1", "grep_search", json!({"query": "alpha_meow"})),
        call("s2", "grep_search", json!({"query": "beta_meow"})),
    ];
    let (records, summary) = reg
        .execute_batch_meow(&calls, &ws.path, ExecutionAuthorityLevel::Autonomous, None)
        .await;
    assert_eq!(summary.plan.serialized_edges, 0);
    assert_eq!(summary.max_concurrent_observed, 4);
    assert!(records.iter().all(|r| r.success));
    assert_eq!(records[0].call_id.as_deref(), Some("r1"));
    assert_eq!(records[1].call_id.as_deref(), Some("r2"));
    assert_eq!(records[2].call_id.as_deref(), Some("s1"));
    assert_eq!(records[3].call_id.as_deref(), Some("s2"));
}

#[tokio::test]
async fn test_meow_diagnostic_plus_readonly_shell_command_concurrent() {
    assert!(is_provably_readonly_shell_command("pwd"));
    assert!(is_provably_readonly_shell_command("ls -la"));
    assert!(is_provably_readonly_shell_command("git status"));
    assert!(is_provably_readonly_shell_command("git diff --stat"));
    assert!(is_provably_readonly_shell_command("rg -i pattern src/"));
    assert!(is_provably_readonly_shell_command("rustc --version"));

    assert!(!is_provably_readonly_shell_command("echo hi > out.txt"));
    assert!(!is_provably_readonly_shell_command("ls && touch evil"));
    assert!(!is_provably_readonly_shell_command("rm -rf /tmp/foo"));
    assert!(!is_provably_readonly_shell_command("git commit -m test"));
    assert!(!is_provably_readonly_shell_command("cat $(pwd)/a"));

    let ws = TempWorkspace::new("diag_ro");
    fs::write(ws.path.join("info.txt"), "diagnostic-ok").unwrap();
    let reg = new_registry();
    let calls = vec![
        call("d1", "view_file", json!({"path": "info.txt"})),
        call("cmd1", "run_command", json!({"command": "pwd"})),
    ];
    let plan = reg.build_meow_plan(&calls, &ws.path);
    assert_eq!(plan.nodes[0].effect, ExecutionEffect::ReadOnly);
    assert_eq!(plan.nodes[1].effect, ExecutionEffect::ReadOnly);
    assert_eq!(plan.serialized_edges, 0);

    let (records, summary) = reg
        .execute_batch_meow(&calls, &ws.path, ExecutionAuthorityLevel::Autonomous, None)
        .await;
    assert_eq!(summary.max_concurrent_observed, 2);
    assert!(records[0].success);
    assert!(records[1].success);
}

#[tokio::test]
async fn test_meow_mutation_plus_two_disjoint_reads_concurrent() {
    let ws = TempWorkspace::new("mut_disjoint");
    fs::write(ws.path.join("b.txt"), "read-b").unwrap();
    fs::write(ws.path.join("c.txt"), "read-c").unwrap();
    let reg = new_registry();
    let calls = vec![
        call(
            "m1",
            "write_file",
            json!({"path": "a.txt", "content": "written-a"}),
        ),
        call("r1", "view_file", json!({"path": "b.txt"})),
        call("r2", "view_file", json!({"path": "c.txt"})),
    ];
    let (records, summary) = reg
        .execute_batch_meow(&calls, &ws.path, ExecutionAuthorityLevel::Autonomous, None)
        .await;
    assert_eq!(summary.plan.serialized_edges, 0);
    assert_eq!(summary.max_concurrent_observed, 3);
    assert!(records.iter().all(|r| r.success));
    assert_eq!(
        fs::read_to_string(ws.path.join("a.txt")).unwrap(),
        "written-a"
    );
    assert_eq!(records[0].call_id.as_deref(), Some("m1"));
    assert_eq!(records[1].call_id.as_deref(), Some("r1"));
    assert_eq!(records[2].call_id.as_deref(), Some("r2"));
}

#[tokio::test]
async fn test_meow_overlapping_mutations_strictly_serialized_and_ordered() {
    let ws = TempWorkspace::new("overlap_mut");
    let reg = new_registry();
    let calls = vec![
        call(
            "w1",
            "write_file",
            json!({"path": "shared.txt", "content": "version-1"}),
        ),
        call(
            "w2",
            "replace_file_content",
            json!({"path": "shared.txt", "target": "version-1", "replacement": "version-2"}),
        ),
        call("r3", "view_file", json!({"path": "shared.txt"})),
    ];
    let (records, summary) = reg
        .execute_batch_meow(&calls, &ws.path, ExecutionAuthorityLevel::Autonomous, None)
        .await;
    assert!(summary.plan.serialized_edges >= 2);
    assert_eq!(summary.max_concurrent_observed, 1);
    assert!(records.iter().all(|r| r.success));
    assert!(records[2].output.to_string().contains("version-2"));
}

#[tokio::test]
async fn test_meow_one_failed_plus_two_successes_in_order() {
    let ws = TempWorkspace::new("fail_and_ok");
    fs::write(ws.path.join("ok1.txt"), "ok-one").unwrap();
    fs::write(ws.path.join("ok2.txt"), "ok-two").unwrap();
    let reg = new_registry();
    let calls = vec![
        call("f0", "view_file", json!({"path": "does_not_exist.txt"})),
        call("s1", "view_file", json!({"path": "ok1.txt"})),
        call("s2", "view_file", json!({"path": "ok2.txt"})),
    ];
    let (records, summary) = reg
        .execute_batch_meow(&calls, &ws.path, ExecutionAuthorityLevel::Autonomous, None)
        .await;
    assert_eq!(summary.max_concurrent_observed, 3);
    assert!(!records[0].success);
    assert!(records[1].success);
    assert!(records[2].success);
    assert_eq!(records[0].call_id.as_deref(), Some("f0"));
    assert_eq!(records[1].call_id.as_deref(), Some("s1"));
    assert_eq!(records[2].call_id.as_deref(), Some("s2"));
}

#[tokio::test]
async fn test_meow_intra_batch_coalescing_16_reads_and_8_searches() {
    let ws = TempWorkspace::new("coalesce_16_8");
    fs::write(
        ws.path.join("shared.rs"),
        "pub const MEOW_MAGIC: u32 = 42;\n",
    )
    .unwrap();
    let reg = new_registry();

    // 16 identical reads -> 15/16 coalesced
    let read_calls: Vec<ScheduledToolCall> = (0..16)
        .map(|i| {
            call(
                &format!("rd_{i}"),
                "view_file",
                json!({"path": "shared.rs"}),
            )
        })
        .collect();
    let (read_recs, read_summary) = reg
        .execute_batch_meow(
            &read_calls,
            &ws.path,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert_eq!(read_summary.intra_batch_coalesced, 15);
    assert_eq!(read_recs.len(), 16);
    assert!(read_recs.iter().all(|r| r.success));
    for (i, rec) in read_recs.iter().enumerate() {
        assert_eq!(rec.call_id.as_deref(), Some(format!("rd_{i}").as_str()));
        assert!(rec.output.to_string().contains("MEOW_MAGIC"));
    }

    // 8 identical searches -> 7/8 coalesced, followed by warm cache hit
    reg.coalescer.reset_stats();
    let search_calls: Vec<ScheduledToolCall> = (0..8)
        .map(|i| {
            call(
                &format!("gs_{i}"),
                "grep_search",
                json!({"query": "MEOW_MAGIC"}),
            )
        })
        .collect();
    let (search_recs, search_summary) = reg
        .execute_batch_meow(
            &search_calls,
            &ws.path,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert_eq!(search_summary.intra_batch_coalesced, 7);
    assert_eq!(search_recs.len(), 8);
    assert!(search_recs.iter().all(|r| r.success));
    assert_eq!(
        reg.coalescer.stats().0,
        1,
        "exactly 1 leader search must execute"
    );

    // Warm follow-up hits ToolExecutionCache with zero FS search executions
    let (warm_recs, warm_summary) = reg
        .execute_batch_meow(
            &search_calls,
            &ws.path,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert_eq!(warm_summary.intra_batch_coalesced, 7);
    assert!(warm_recs.iter().all(|r| r.success));
    assert!(reg.cache.lock().unwrap().hits >= 1);
    assert_eq!(
        reg.coalescer.stats().0,
        1,
        "warm hit must not re-run leader search"
    );
}

#[tokio::test]
async fn test_meow_fast_search_cancellation_and_event_loop_responsiveness() {
    let ws = TempWorkspace::new("cancel_search");
    for d in 0..25 {
        let dir = ws.path.join(format!("dir_{d:02}"));
        fs::create_dir_all(&dir).unwrap();
        for f in 0..20 {
            fs::write(
                dir.join(format!("file_{f:02}.txt")),
                "line 1\nline 2\nline 3\nneedle_candidate\n".repeat(40),
            )
            .unwrap();
        }
    }

    let reg = Arc::new(new_registry());
    let cancel = CancellationToken::new();
    let cancel_trigger = cancel.clone();

    // Schedule cancellation shortly after search starts
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(2)).await;
        cancel_trigger.cancel();
    });

    let started = Instant::now();
    let calls = vec![
        call("s1", "grep_search", json!({"query": "no_match_zzz_1"})),
        call("s2", "grep_search", json!({"query": "no_match_zzz_2"})),
        call("s3", "grep_search", json!({"query": "no_match_zzz_3"})),
        call("s4", "grep_search", json!({"query": "no_match_zzz_4"})),
    ];
    let (records, _summary) = reg
        .execute_batch_meow(
            &calls,
            &ws.path,
            ExecutionAuthorityLevel::Autonomous,
            Some(&cancel),
        )
        .await;
    let elapsed = started.elapsed();
    assert_eq!(records.len(), 4);
    assert!(
        elapsed < Duration::from_millis(250),
        "cancellation must settle rapidly (took {elapsed:?})"
    );
}

#[test]
fn test_meow_epoch_cache_coherence_rejects_stale_write_after_mutation() {
    use crate::core::tool_governor::{FlightSlot, SingleFlightCoalescer, ToolExecutionCache};
    let mut cache = ToolExecutionCache::default();
    let p = PathBuf::from("/tmp/meow_epoch_test.rs");
    let start_epoch = cache.current_epoch();

    // Concurrent mutation invalidates path and bumps epoch while read is in flight
    cache.invalidate_paths(std::slice::from_ref(&p));
    assert_ne!(cache.current_epoch(), start_epoch);

    // Stale in-flight read attempts to populate cache -> MUST be rejected!
    let inserted = cache.store_if_epoch(
        start_epoch,
        "key_v1".to_string(),
        vec![p.clone()],
        json!({"content": "stale-v1"}),
    );
    assert!(!inserted, "stale read must not poison cache after mutation");
    assert_eq!(cache.stale_writes_rejected, 1);
    assert!(cache.lookup("key_v1").is_none());

    // Fresh read at new epoch succeeds
    let fresh_epoch = cache.current_epoch();
    assert!(cache.store_if_epoch(
        fresh_epoch,
        "key_v2".to_string(),
        vec![p],
        json!({"content": "fresh-v2"}),
    ));
    assert!(cache.lookup("key_v2").is_some());

    // SingleFlightCoalescer::invalidate_all detaches pre-mutation leader so post-mutation caller becomes new leader
    let coalescer = SingleFlightCoalescer::default();
    let _old_leader = match coalescer.acquire("search_k") {
        FlightSlot::Leader(g) => g,
        FlightSlot::Follower(_) => panic!("first caller must be leader"),
    };
    coalescer.invalidate_all();
    match coalescer.acquire("search_k") {
        FlightSlot::Leader(_new_guard) => {}
        FlightSlot::Follower(_) => {
            panic!("post-invalidation caller must NOT coalesce onto pre-mutation leader")
        }
    }
}

#[test]
fn test_meow_readonly_shell_adversarial_flags_and_subdir_cwd_serialization() {
    assert!(!is_provably_readonly_shell_command("rg --pre sh foo"));
    assert!(!is_provably_readonly_shell_command(
        "rg --pre-glob=*.pdf foo"
    ));
    assert!(!is_provably_readonly_shell_command("git diff --ext-diff"));
    assert!(!is_provably_readonly_shell_command(
        "git show --textconv HEAD"
    ));
    assert!(!is_provably_readonly_shell_command("git log --exec=evil"));
    assert!(!is_provably_readonly_shell_command(
        "git -c core.pager=evil status"
    ));

    let ws = TempWorkspace::new("subdir_cwd");
    fs::create_dir_all(ws.path.join("sub")).unwrap();
    fs::write(ws.path.join("a.txt"), "old").unwrap();
    let reg = new_registry();
    let calls = vec![
        call(
            "w1",
            "write_file",
            json!({"path": "a.txt", "content": "new"}),
        ),
        call(
            "ro1",
            "run_command",
            json!({"cwd": "sub", "command": "cat ../a.txt"}),
        ),
    ];
    let plan = reg.build_meow_plan(&calls, &ws.path);
    assert_eq!(plan.nodes[0].effect, ExecutionEffect::TargetedMutation);
    assert_eq!(plan.nodes[1].effect, ExecutionEffect::ReadOnly);
    assert!(
        plan.nodes[1].resources.is_empty(),
        "read-only shell command must carry empty resources to serialize with any workspace mutation"
    );
    assert_eq!(
        plan.serialized_edges, 1,
        "mutation + subdir read-only shell command must be strictly serialized"
    );
}

#[tokio::test]
async fn test_meow_approval_gate_strictly_serialized_under_concurrent_batch() {
    use crate::domain::types::posture_types::{ExecutionPosture, UserApprovalChoice};
    use std::sync::atomic::{AtomicUsize, Ordering};

    let ws = TempWorkspace::new("approval_serial");
    let reg = new_registry();
    *reg.active_posture.lock().unwrap() = Some(ExecutionPosture::Ask);

    let active = Arc::new(AtomicUsize::new(0));
    let max_active = Arc::new(AtomicUsize::new(0));
    let total_prompts = Arc::new(AtomicUsize::new(0));
    let active_c = Arc::clone(&active);
    let max_c = Arc::clone(&max_active);
    let total_c = Arc::clone(&total_prompts);

    *reg.approval_gate.lock().unwrap() = Some(Arc::new(move |_tool, _reason, _key| {
        let cur = active_c.fetch_add(1, Ordering::SeqCst) + 1;
        max_c.fetch_max(cur, Ordering::SeqCst);
        total_c.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(8));
        active_c.fetch_sub(1, Ordering::SeqCst);
        UserApprovalChoice::AllowOnce
    }));

    let calls = vec![
        call("w1", "write_file", json!({"path": "a.txt", "content": "1"})),
        call("w2", "write_file", json!({"path": "b.txt", "content": "2"})),
        call("w3", "write_file", json!({"path": "c.txt", "content": "3"})),
        call("w4", "write_file", json!({"path": "d.txt", "content": "4"})),
    ];
    let (records, _summary) = reg
        .execute_batch_meow(&calls, &ws.path, ExecutionAuthorityLevel::Autonomous, None)
        .await;
    assert_eq!(records.len(), 4);
    assert!(records.iter().all(|r| r.success));
    assert_eq!(total_prompts.load(Ordering::SeqCst), 4);
    assert_eq!(
        max_active.load(Ordering::SeqCst),
        1,
        "interactive approval prompts must never overlap concurrently"
    );
}

