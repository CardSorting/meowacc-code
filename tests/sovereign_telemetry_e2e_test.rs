// [LAYER: UI]
//! End-to-end integration test verifying that live `AgentEngine::tick()` turns flow
//! cleanly through `turn_orchestrator_helpers` -> `SovereignTelemetryBridge` ->
//! `heav3ns-telemetry` `TelemetryFactory` -> `LocalTelemetryVaultStore` with intact
//! SHA-256 audit chain, zero quarantines, and 9/9 canary audit pass.

use heav3ns_micro::engine::AgentEngine;
use heav3ns_micro::now_ms;
use heav3ns_micro::provider::ProviderStep;
use heav3ns_micro::provider::ScriptedProvider;
use heav3ns_micro::telemetry::ISovereignTelemetryBridge;
use heav3ns_micro::telemetry::ITelemetryVaultStore;
use heav3ns_micro::telemetry::LocalTelemetryVaultStore;
use heav3ns_micro::telemetry::SovereignTelemetryBridge;
use heav3ns_micro::telemetry::TelemetryProfileKind;
use heav3ns_micro::AgentConfig;
use heav3ns_micro::EngineTickInput;
use std::fs;
use std::sync::Arc;

#[tokio::test]
async fn live_agent_engine_tick_streams_through_sovereign_telemetry_bridge_into_audited_vault() {
    let dir = std::env::temp_dir().join(format!(
        "heav3ns_live_tel_e2e_{}_{}",
        std::process::id(),
        now_ms()
    ));
    let _ = fs::remove_dir_all(&dir);
    let ws_dir = dir.join("ws");
    let vault_dir = dir.join("vault");
    fs::create_dir_all(&ws_dir).unwrap();

    let bridge = Arc::new(SovereignTelemetryBridge::from_profile(
        TelemetryProfileKind::RlmFrontierTrace,
        b"live-engine-e2e-salt-0123456789a".to_vec(),
        Some(vault_dir.clone()),
    ));
    assert!(bridge.needs_trajectory_text());
    let tier1_bridge = SovereignTelemetryBridge::from_profile(
        TelemetryProfileKind::StrictStructural,
        b"live-engine-t1-salt-0123456789ab".to_vec(),
        None,
    );
    assert!(!tier1_bridge.needs_trajectory_text());
    assert!(bridge.run_canary_self_audit(now_ms()).passed);

    let scripted = ScriptedProvider::new(vec![
        ProviderStep::text("Completed live turn 1 cleanly."),
        ProviderStep::text("Completed live turn 2 cleanly."),
    ]);
    let cfg = AgentConfig {
        provider: "ollama".to_string(),
        model_name: "llama3.2".to_string(),
        ..Default::default()
    };
    let engine = AgentEngine::new(&ws_dir, cfg, scripted);
    engine.set_sovereign_telemetry_bridge(
        Arc::clone(&bridge) as Arc<dyn ISovereignTelemetryBridge>,
    );
    assert!(engine.sovereign_telemetry_bridge().is_some());

    let r1 = engine
        .tick(EngineTickInput::new("Inspect repository health"))
        .await;
    assert!(!r1.response.is_empty());
    assert!(r1.receipt.is_some());

    let r2 = engine
        .tick(EngineTickInput::new("Summarize verified status"))
        .await;
    assert!(!r2.response.is_empty());
    assert!(r2.receipt.is_some());

    let vault = LocalTelemetryVaultStore::new(&vault_dir);
    let chain = vault.verify_audit_chain().unwrap();
    assert!(chain.intact, "audit chain must be intact after live turns");
    assert!(chain.entries_verified >= 2);
    assert_eq!(vault.quarantine_count().unwrap(), 0);
    assert_eq!(vault.audit_corrupt_lines().unwrap(), 0);
    // Pass-9 invariant: batched pooled storage writer & dedicated sweeper active on live bridge!
    let st_health = bridge.storage_health_snapshot().expect("storage health active");
    assert_eq!(st_health.total_flushed_records, 2);
    assert!(st_health.write_amplification_ratio <= 1.05);
    let sweep_rep = bridge.run_storage_sweep(now_ms(), true).unwrap();
    assert!(!sweep_rep.skipped_cooldown);
    assert!(vault.verify_audit_chain().unwrap().intact);
    // Pass-6 invariants:
    // 1. Canary self-audit before ticks did NOT pollute live diversity episodes (exact 2, not 14!).
    // 2. Physics loopback guard rightly kept 1ms mock ScriptedProvider turns out of MoE/GRPO training rollouts!
    assert_eq!(bridge.diversity_snapshot().total_episodes, 2);
    assert_eq!(bridge.moe_balance_snapshot().total_rollouts, 0);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn bridge_maps_exit_0_commands_as_e2_verified_and_tracks_interdictions_and_recovery_conflicts() {
    use heav3ns_micro::domain::pricing_and_taxonomy::ProviderTokenUsage;
    use heav3ns_micro::domain::telemetry_projection::TelemetryProjectionContext;
    use heav3ns_micro::domain::turn_receipt::CommandRunReceipt;
    use heav3ns_micro::domain::turn_receipt::TurnReceipt;
    use heav3ns_micro::domain::types::progress::ToolExecutionRecord;
    use heav3ns_micro::telemetry::LineageOrigin;
    use heav3ns_micro::telemetry::VerificationTier;
    use serde_json::json;

    let receipt = TurnReceipt {
        schema: "heav3ns.receipt/v1".to_string(),
        turn_id: "turn-exit0".to_string(),
        frame_index: 1,
        timestamp_ms: 1_768_000_000_000,
        provider: "anthropic".to_string(),
        model: "claude-sonnet-4".to_string(),
        posture: "accept_edits".to_string(),
        outcome: "completed".to_string(),
        duration_ms: 2_500,
        usage: ProviderTokenUsage::default(),
        billing_display: String::new(),
        billing_kind: "api".to_string(),
        estimated_usd: None,
        prefix_hash: "p1".to_string(),
        prefix_status: "stable".to_string(),
        snapshot_before: None,
        snapshot_after: None,
        file_changes: Vec::new(),
        commands: vec![CommandRunReceipt {
            command: "cargo test".to_string(),
            outcome: "exit_0".to_string(),
            sandboxed: true,
            duration_ms: 400,
        }],
        approvals: Vec::new(),
        tools_run: 2,
        not_recorded: Vec::new(),
        claim_ceiling: Vec::new(),
        ci_gate: None,
        orchestration: None,
        diagnostics: None,
    };
    let tools = vec![
        ToolExecutionRecord {
            call_id: Some("call-1".to_string()),
            name: "edit_file".to_string(),
            args: None,
            success: false,
            denied: Some(true),
            output_limited: Some(false),
            duration_ms: 15,
            error: Some("blocked by privacy guard".to_string()),
            output: json!({}),
        },
        ToolExecutionRecord {
            call_id: Some("call-2".to_string()),
            name: "run_command".to_string(),
            args: None,
            success: true,
            denied: Some(false),
            output_limited: Some(false),
            duration_ms: 400,
            error: None,
            output: json!({ "exitCode": 0 }),
        },
    ];
    let ctx = TelemetryProjectionContext::default();
    let mapped = SovereignTelemetryBridge::map_turn_input(
        &receipt,
        &tools,
        &ctx,
        None,
        LineageOrigin::HumanGuided,
    );
    assert_eq!(mapped.commands_run, 1);
    assert_eq!(mapped.commands_failed, 0, "exit_0 MUST NOT be miscounted as failed!");
    assert_eq!(mapped.privacy_interdictions, 1);
    assert!(mapped.rlm_spans[1].conflict_detected);
    assert!(mapped.rlm_spans[2].conflict_resolved);

    let bridge = SovereignTelemetryBridge::from_profile(
        TelemetryProfileKind::RlmFrontierTrace,
        b"exit0-bridge-salt-0123456789abcd".to_vec(),
        None,
    );
    let processed = bridge
        .record_turn(&receipt, &tools, &ctx, None, LineageOrigin::HumanGuided)
        .unwrap();
    assert_eq!(
        processed.reward.verification_tier,
        VerificationTier::E2CommandExitZero
    );
}

#[test]
fn sovereign_bucket_syncer_enforces_security_excludes_private_files_and_syncs_idempotently() {
    use heav3ns_micro::domain::interfaces::storage::ISovereignBucketSyncer;
    use heav3ns_micro::infrastructure::sovereign_telemetry_bucket_sync::{
        is_syncable_vault_filename, MeowAccSovereignBucketSyncer,
    };
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    // 1. Endpoint & secret validation fails closed
    assert!(MeowAccSovereignBucketSyncer::new("http://meowacc.com", "strong-admin-secret-1234").is_err());
    assert!(MeowAccSovereignBucketSyncer::new("https://meowacc.com", "short").is_err());
    assert!(!is_syncable_vault_filename(".vault_salt"));
    assert!(!is_syncable_vault_filename("dp_budget.json"));
    assert!(!is_syncable_vault_filename("quarantine.jsonl"));
    assert!(!is_syncable_vault_filename("consumed_approvals.jsonl"));
    assert!(is_syncable_vault_filename("sft_episodes.jsonl"));

    // 2. Prepare temp vault with clean file, secret-tainted file, and forbidden local files
    let tmp = std::env::temp_dir().join(format!(
        "heav3ns_bucket_sync_e2e_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(
        tmp.join("sft_episodes.jsonl"),
        "{\"episodeId\":\"ep-1\",\"target\":\"nano_edge_05b_3b\",\"outcome\":\"ok\"}\n",
    )
    .unwrap();
    let tainted = ["{\"leak\":\"", "sk", "-proj-", "CANARY9876543210abcdefghij\"}\n"].concat();
    std::fs::write(tmp.join("tainted_export.jsonl"), tainted).unwrap();
    std::fs::write(tmp.join(".vault_salt"), "do-not-upload").unwrap();
    std::fs::write(tmp.join("dp_budget.json"), "{\"eps\":1.0}").unwrap();
    std::fs::write(tmp.join("quarantine.jsonl"), "{\"q\":true}\n").unwrap();

    // 3. Spin up minimal loopback server mimicking MEOWACC `/api/admin/sovereign-telemetry/sync`
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let received_headers: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let recv_clone = Arc::clone(&received_headers);
    let admin_secret = "meowacc-admin-sovereign-sync-secret-9988";

    let server = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = vec![0u8; 8192];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req_text = String::from_utf8_lossy(&buf[..n]).to_string();
            recv_clone.lock().unwrap().push(req_text);
            let body = r#"{"bucket":"meowacc-sovereign-telemetry","deduplicated":false}"#;
            let resp = format!(
                "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let syncer =
        MeowAccSovereignBucketSyncer::new(format!("http://{addr}"), admin_secret).unwrap();
    let r1 = syncer
        .sync_vault_dir(&tmp, "dev-node-1", "nano_edge_05b_3b", 16)
        .unwrap();
    let _ = server.join();

    assert_eq!(r1.files_scanned, 2);
    assert_eq!(r1.files_uploaded, 1);
    assert_eq!(r1.files_blocked_by_firewall, 1);
    assert!(r1.bytes_uploaded > 0);

    let captured = received_headers.lock().unwrap();
    assert_eq!(captured.len(), 1);
    let req_lower = captured[0].to_ascii_lowercase();
    assert!(req_lower.contains("post /api/admin/sovereign-telemetry/sync"));
    assert!(req_lower.contains(&format!("x-meowacc-internal-secret: {admin_secret}")));
    assert!(req_lower.contains("x-heav3ns-object-key: dev-node-1/sft_episodes.jsonl"));
    assert!(req_lower.contains("x-heav3ns-target-class: nano_edge_05b_3b"));
    assert!(req_lower.contains("x-heav3ns-payload-sha256: "));

    // 4. Second sync skips unchanged uploaded file without making any HTTP request
    let r2 = syncer
        .sync_vault_dir(&tmp, "dev-node-1", "nano_edge_05b_3b", 16)
        .unwrap();
    assert_eq!(r2.files_skipped_unchanged, 1);
    assert_eq!(r2.files_uploaded, 0);
    assert_eq!(r2.files_blocked_by_firewall, 1);

    let _ = std::fs::remove_dir_all(&tmp);
}
