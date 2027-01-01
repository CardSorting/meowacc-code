// [LAYER: UI]
//! Zenith Pass 7 adversarial verification tests:
//! 1. Live ToolRegistry -> ActionBudgetGuard failure-streak auto-trip + IEEE CRC32 WAL +
//!    ObservabilityHub + StripedSessionBus zero-clone fanout.
//! 2. 4-heap `BroccoliJobQueue` priority ordering, 128-bit fencing rejection, distributed locks,
//!    O(1) `GLXB` v3 delta WAL crash recovery, live DR `disable_compression` raw fallback,
//!    and `queue_control` built-in tool dispatch.
//! 3. `vault.set` / `vault.delete` / `migrate_config_keys_to_vault` + `queue-bench` CLI parser.
//! 4. `ComputerUseOrchestrator` `IntrusiveLru` smooth eviction (no thundering-herd `clear()` cliff).

use crate::core::computer_use_orchestrator::ComputerUseOrchestrator;
use crate::core::engine::AgentEngine;
use crate::core::spatial_engine::SpatialInteractionEngine;
use crate::domain::computer_use::VirtualDisplayState;
use crate::domain::interfaces::{
    IActionBudgetGuard, IJobQueue, IObservabilityHub, ISecretVault, IStorageDrManager,
};
use crate::domain::types::queue_types::{QueueJobOptions, QueuePolicy};
use crate::domain::types::runtime::{AgentConfig, ExecutionAuthorityLevel};
use crate::domain::types::swarm_intelligence_types::{
    ConsultationRiskLevel, SwarmConsultationResponse,
};
use crate::domain::types::tool_schedule::ScheduledToolCall;
use crate::infrastructure::behavioral_store::BehavioralKnowledgeStore;
use crate::infrastructure::broccoli_queue::BroccoliJobQueue;
use crate::infrastructure::core_runtime_adapter::shared_core_runtime;
use crate::infrastructure::scripted_provider::{ProviderStep, ScriptedProvider};
use crate::infrastructure::storage_dr::SovereignDrManager;
use crate::ui::cli_presenter::{parse_args_from, Heav3nsUserConfig, RunMode};
use crate::ui::rpc_resilience::{evaluate_resilience_rpc, migrate_config_keys_to_vault};
use serde_json::json;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

static P7_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_ws(label: &str) -> PathBuf {
    let id = P7_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "heav3ns_micro_p7_{label}_{}_{id}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir temp ws");
    dir
}

#[tokio::test]
async fn test_pass7_live_tool_telemetry_journal_bus_and_auto_circuit_breaker() {
    crate::domain::interfaces::runtime_port::register_core_runtime(shared_core_runtime());
    let dir = temp_ws("live-telemetry");
    let provider = ScriptedProvider::new(vec![ProviderStep::text("ok")]);
    let engine = AgentEngine::new(dir.clone(), AgentConfig::default(), provider);

    // Subscribe to the 64-shard StripedSessionBus before executing tools
    let (_conn_id, rx) = engine.session_bus().register(42);

    // 1. Real mutating write_file emits durable WAL frame, ObservabilityHub event, and bus broadcast
    let write_call = ScheduledToolCall {
        id: "p7-w1".into(),
        name: "write_file".into(),
        args: json!({ "path": "hello.txt", "content": "zenith-pass-7" }),
    };
    let rec = engine
        .tools()
        .execute_single(&write_call, &dir, ExecutionAuthorityLevel::Autonomous, None)
        .await;
    assert!(rec.success, "write_file should succeed: {:?}", rec.error);

    let flushed = engine.action_journal().flush_sync().expect("flush WAL");
    assert!(flushed >= 1, "expected at least 1 durable WAL frame flushed");
    let replayed = engine.action_journal().replay_stream("tool_exec");
    assert!(
        replayed.iter().any(|ev| ev.action == "write_file"),
        "expected durable tool_exec WAL entry for write_file"
    );

    let obs_events = engine.observability().recent(None, Some("tool_dispatch"), 10);
    assert!(
        obs_events.iter().any(|e| e.attrs.get("tool").map(String::as_str) == Some("write_file")),
        "expected ObservabilityHub event for write_file"
    );

    let bus_msg = rx.try_recv().expect("expected StripedSessionBus broadcast");
    assert_eq!(bus_msg["topic"], "tool.mutation");
    assert_eq!(bus_msg["tool"], "write_file");
    assert_eq!(bus_msg["success"], true);

    // 2. 8 consecutive real mutating tool failures automatically trip ActionBudgetGuard circuit breaker
    for idx in 0..8 {
        let fail_call = ScheduledToolCall {
            id: format!("p7-fail-{idx}"),
            name: "delete_file".into(),
            args: json!({ "path": format!("nonexistent_{idx}.txt") }),
        };
        let r = engine
            .tools()
            .execute_single(&fail_call, &dir, ExecutionAuthorityLevel::Autonomous, None)
            .await;
        assert!(!r.success, "missing delete_file must fail");
    }
    assert!(
        engine.action_budget().snapshot().manual_circuit_tripped,
        "8 consecutive mutating failures must auto-trip the live circuit breaker"
    );

    // 3. Subsequent mutating write_file is now blocked with ACTION_BUDGET_BLOCKED
    let blocked_call = ScheduledToolCall {
        id: "p7-blocked".into(),
        name: "write_file".into(),
        args: json!({ "path": "blocked.txt", "content": "should-not-write" }),
    };
    let blocked = engine
        .tools()
        .execute_single(&blocked_call, &dir, ExecutionAuthorityLevel::Autonomous, None)
        .await;
    assert!(!blocked.success && blocked.denied == Some(true));
    assert!(blocked
        .error
        .as_deref()
        .is_some_and(|e| e.contains("ACTION_BUDGET_BLOCKED")));
    assert!(!dir.join("blocked.txt").exists());

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_pass7_broccoli_job_queue_4heap_fencing_delta_wal_and_dr_fallback() {
    crate::domain::interfaces::runtime_port::register_core_runtime(shared_core_runtime());
    let dir = temp_ws("broccoli-queue");
    let dr: Arc<dyn IStorageDrManager> = Arc::new(SovereignDrManager::open_for_workspace(&dir));

    {
        let q = BroccoliJobQueue::open_for_workspace(
            QueuePolicy::default(),
            &dir,
            Some(Arc::clone(&dr)),
        );
        let _ = q.create_queue("alpha", false).expect("create queue");

        let low_opts = QueueJobOptions {
            priority: 1,
            ..QueueJobOptions::default()
        };
        let _low = q.add("alpha", json!({ "k": "low" }), low_opts).expect("add low");

        let high_opts = QueueJobOptions {
            priority: 100,
            ..QueueJobOptions::default()
        };
        let high = q.add("alpha", json!({ "k": "high" }), high_opts).expect("add high");

        // Verify 4-heap priority ordering: high (100) claimed before low (1)
        let claimed = q.claim_ready("alpha", "w1", 1, 30_000).expect("claim");
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].job.id, high.id);

        // Verify 128-bit fencing token rejection
        assert!(!q
            .complete_claim(&high.id, "bogus-stale-token", Some(json!({ "ok": true })))
            .expect("reject bogus token"));
        assert!(q
            .complete_claim(&high.id, &claimed[0].token, Some(json!({ "ok": true })))
            .expect("accept valid token"));

        // Verify fenced distributed resource lock
        let lock = q
            .acquire_lock("res:deploy", "worker-a", 30_000)
            .expect("acquire lock")
            .expect("lock granted");
        assert!(
            q.acquire_lock("res:deploy", "worker-b", 30_000)
                .expect("contended acquire")
                .is_none(),
            "second owner must not acquire active lock"
        );
        assert!(q
            .heartbeat_lock("res:deploy", "worker-a", &lock.token, 30_000)
            .expect("heartbeat lock"));
        assert!(q
            .release_lock("res:deploy", "worker-a", &lock.token)
            .expect("release lock"));

        q.flush().expect("flush GLXB delta");
    }

    // Verify compressed GLXB v3 delta file exists in external runtime dir (never inside user repo)
    let qdir = crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir(&dir)
        .join("broccoli_queue");
    assert!(!dir.join(".heav3ns").exists());
    let mut saw_glxb = false;
    for entry in fs::read_dir(&qdir).expect("read broccoli_queue dir").flatten() {
        let bytes = fs::read(entry.path()).expect("read delta");
        if bytes.starts_with(b"GLXB") {
            saw_glxb = true;
        }
    }
    assert!(saw_glxb, "expected GLXB v3 binary delta frame on disk");

    // Reopen from disk -> crash recovery preserves remaining low-priority job + completed job
    let reopened = BroccoliJobQueue::open_for_workspace(
        QueuePolicy::default(),
        &dir,
        Some(Arc::clone(&dr)),
    );
    let audit = reopened.audit_and_heal().expect("audit_and_heal");
    assert_eq!(audit.count_drifts_repaired, 0);
    assert_eq!(audit.orphaned_queues_repaired, 0);
    let remaining = reopened.claim_ready("alpha", "w2", 5, 30_000).expect("claim recovered");
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].job.data["k"], "low");

    // Live DR containment switch (`disable_compression = true`) writes uncompressed raw JSON delta & checkpoint
    let _ = dr.set_containment_overrides(false, true, false);
    let _raw_job = reopened
        .add("alpha", json!({ "k": "raw-containment" }), QueueJobOptions::default())
        .expect("add under raw containment");
    let mut saw_raw_delta = false;
    for entry in fs::read_dir(&qdir).expect("read dir").flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with("delta_") {
            let bytes = fs::read(entry.path()).expect("read raw delta");
            if bytes.starts_with(b"{") {
                saw_raw_delta = true;
            }
        }
    }
    assert!(
        saw_raw_delta,
        "disable_compression DR containment must persist raw uncompressed JSON delta"
    );
    reopened.flush().expect("flush raw checkpoint");
    let ckpt_bytes = fs::read(qdir.join("state.jsonb")).expect("read raw checkpoint");
    assert!(
        ckpt_bytes.starts_with(b"{"),
        "disable_compression DR containment must persist raw uncompressed JSON checkpoint"
    );

    // Reopen again -> decode_jsonb_or_json transparently loads mixed GLXB + raw JSON deltas
    let reopened2 = BroccoliJobQueue::open_for_workspace(QueuePolicy::default(), &dir, None);
    let ov = reopened2.overview();
    assert!(
        ov.totals.total() >= 3,
        "all 3 jobs must survive mixed GLXB+raw crash recovery"
    );

    // Exercise `queue_control` built-in tool end-to-end through AgentEngine
    let provider = ScriptedProvider::new(vec![ProviderStep::text("ok")]);
    let engine = AgentEngine::new(dir.clone(), AgentConfig::default(), provider);
    let q_call = ScheduledToolCall {
        id: "p7-q1".into(),
        name: "queue_control".into(),
        args: json!({ "action": "overview" }),
    };
    let q_rec = engine
        .tools()
        .execute_single(&q_call, &dir, ExecutionAuthorityLevel::Autonomous, None)
        .await;
    assert!(q_rec.success, "queue_control overview must succeed: {:?}", q_rec.error);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_pass7_vault_migration_rpc_validation_and_queue_bench_cli() {
    crate::domain::interfaces::runtime_port::register_core_runtime(shared_core_runtime());

    struct MemVault(Mutex<HashMap<String, String>>);
    impl ISecretVault for MemVault {
        fn backend_name(&self) -> &'static str {
            "mem-test"
        }
        fn store_secret(&self, account: &str, secret: &str) -> Result<(), String> {
            self.0
                .lock()
                .unwrap()
                .insert(account.to_string(), secret.to_string());
            Ok(())
        }
        fn get_secret(&self, account: &str) -> Result<Option<String>, String> {
            Ok(self.0.lock().unwrap().get(account).cloned())
        }
        fn delete_secret(&self, account: &str) -> Result<bool, String> {
            Ok(self.0.lock().unwrap().remove(account).is_some())
        }
    }

    let vault = MemVault(Mutex::new(HashMap::new()));
    let mut cfg = Heav3nsUserConfig::default();
    cfg.provider_keys
        .insert("openai".into(), "sk-plaintext-live-test".into());
    cfg.provider_keys
        .insert("anthropic".into(), "keychain:anthropic".into());

    let migrated = migrate_config_keys_to_vault(&mut cfg, &vault).expect("migrate");
    assert_eq!(migrated, vec!["openai".to_string()]);
    assert_eq!(
        cfg.provider_keys.get("openai").map(String::as_str),
        Some("keychain:openai")
    );
    let resolved = cfg.effective_provider_keys_with_vault(&vault);
    assert_eq!(
        resolved.get("openai").map(String::as_str),
        Some("sk-plaintext-live-test")
    );

    // Reject path-traversal account names and empty secrets in vault.set RPC
    let dir = temp_ws("vault-rpc");
    let provider = ScriptedProvider::new(vec![ProviderStep::text("ok")]);
    let engine = AgentEngine::new(dir.clone(), AgentConfig::default(), provider);
    assert!(
        evaluate_resilience_rpc(
            "vault.set",
            &json!({ "account": "../escape", "secret": "abc" }),
            &engine
        )
        .is_err()
    );
    assert!(
        evaluate_resilience_rpc(
            "vault.set",
            &json!({ "account": "openai", "secret": "   " }),
            &engine
        )
        .is_err()
    );

    // Verify `queue-bench` CLI parser
    let opts = parse_args_from(vec![
        "queue-bench".into(),
        "--iterations".into(),
        "1000".into(),
        "--disk".into(),
    ]);
    assert_eq!(
        opts.mode,
        RunMode::QueueBench {
            iterations: 1000,
            disk: true
        }
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_pass7_computer_use_orchestrator_intrusive_lru_no_cliff() {
    let display = Arc::new(Mutex::new(VirtualDisplayState::new()));
    let spatial = Arc::new(SpatialInteractionEngine::new(Arc::clone(&display)));
    let kstore: Arc<Mutex<Box<dyn crate::domain::interfaces::IBehavioralKnowledgeStore>>> =
        Arc::new(Mutex::new(Box::new(BehavioralKnowledgeStore::new(None))));
    let orch = ComputerUseOrchestrator::new(display, spatial, kstore);

    {
        let mut cache = orch.consultation_cache.lock().unwrap();
        for i in 0..160u32 {
            let resp = SwarmConsultationResponse {
                consultation_id: format!("c-{i}"),
                recommended_action: "click".into(),
                recommended_target_id: Some(format!("el-{i}")),
                recommended_payload: None,
                confidence: 0.9,
                risk_level: ConsultationRiskLevel::Low,
                specialist_insights: Vec::new(),
                recovery_recommendation: None,
                requires_human_confirmation: false,
            };
            cache.insert(format!("k-{i}"), resp, 256);
        }
        assert_eq!(
            cache.len(),
            128,
            "IntrusiveLru must stay smoothly capped at 128 without a thundering-herd clear() cliff"
        );
        assert!(cache.get("k-159").is_some());
        assert!(cache.get("k-0").is_none());
    }
}
