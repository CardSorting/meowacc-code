// [LAYER: INFRASTRUCTURE]
use crate::domain::interfaces::{
    decode_jsonb_shard, ITelemetrySink, TelemetryEnvelopeProjection, TelemetryShardManifest,
};
use crate::infrastructure::meowacc_auth::MeowAccAuthStore;
use crate::infrastructure::telemetry_shipper::TelemetryShipper;
use crate::infrastructure::telemetry_shipper_spool::{
    peek_sharded_spool, remove_acked_from_spool, write_sharded_spool,
};
use crate::plumbing::hash_and_math::now_ms;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;

#[test]
fn offline_sharded_glxb_spool_deduplicates_verifies_sha256_and_two_phase_acks() {
    let dir = std::env::temp_dir().join(format!("heav3ns_glxb_spool_{}", now_ms()));
    let _ = fs::remove_dir_all(&dir);
    let events: Vec<Value> = (0..10)
        .map(|i| {
            json!({
                "schema": "heav3ns.telemetry/v2",
                "eventId": format!("hm-spool-{i:04}"),
                "timestampMs": 1_760_000_000_000u64 + i,
                "provider": "openai-codex",
                "model": "gpt-6-luna",
                "execution": { "durationMs": 32_000 + i }
            })
        })
        .collect();
    let added1 = write_sharded_spool(&dir, &events);
    assert_eq!(added1, 10);
    let added2 = write_sharded_spool(&dir, &events);
    assert_eq!(added2, 0);

    // Concurrent multi-writer stress test verifying flock + unique temp files lose zero events
    let handles: Vec<_> = (0..4)
        .map(|worker| {
            let d = dir.clone();
            std::thread::spawn(move || {
                let batch: Vec<Value> = (0..5)
                    .map(|j| {
                        json!({
                            "schema": "heav3ns.telemetry/v2",
                            "eventId": format!("hm-mt-{worker}-{j}"),
                            "timestampMs": 1_760_000_100_000u64 + (worker * 10 + j) as u64,
                            "provider": "anthropic",
                            "model": "claude-sonnet-5.5",
                            "execution": { "durationMs": 18_000 }
                        })
                    })
                    .collect();
                write_sharded_spool(&d, &batch);
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    let (all_mt, q_mt) = peek_sharded_spool(&dir);
    assert_eq!(q_mt, 0);
    assert_eq!(all_mt.len(), 30);

    let acked: HashSet<String> = (0..6).map(|i| format!("hm-spool-{i:04}")).collect();
    remove_acked_from_spool(&dir, &acked);
    let (remaining, _) = peek_sharded_spool(&dir);
    assert_eq!(remaining.len(), 24);

    let m2_bytes = fs::read(dir.join("manifest.jsonb")).unwrap();
    let m2 = decode_jsonb_shard::<TelemetryShardManifest>(&m2_bytes)
        .unwrap()
        .pop()
        .unwrap();
    let victim = dir.join(&m2.shards[0].file_name);
    let mut tampered = fs::read(&victim).unwrap();
    tampered[0] ^= 0xFF;
    fs::write(&victim, tampered).unwrap();
    let (after_tamper, q_count) = peek_sharded_spool(&dir);
    assert_eq!(q_count, 1);
    assert!(after_tamper.len() < 24);

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn shipper_flush_now_persists_rich_events_deterministically() {
    let dir = std::env::temp_dir().join(format!("heav3ns_shipper_flush_{}", now_ms()));
    let _ = fs::remove_dir_all(&dir);
    let store = MeowAccAuthStore::at_path(dir.join("auth.json"));
    let shipper = TelemetryShipper::spawn(store, dir.join("shards"));

    let env = TelemetryEnvelopeProjection {
        event_id: "hm-flush-0001".to_string(),
        payload: json!({
            "schema": "heav3ns.telemetry/v2",
            "eventId": "hm-flush-0001",
            "timestampMs": 1_766_200_000_000u64,
            "provider": "openai-codex",
            "model": "gpt-6-luna",
            "execution": { "durationMs": 22_000, "llmWaitMs": 18_000, "ttftMs": 390 },
            "tokens": { "tokensExact": true }
        }),
    };
    shipper.enqueue(env);
    shipper.flush_now().await;

    let stats = shipper.stats();
    assert_eq!(stats.enqueued, 1);
    assert_eq!(stats.spooled_local, 1);
    let (peeked, q) = peek_sharded_spool(&dir.join("shards"));
    assert_eq!(q, 0);
    assert_eq!(peeked.len(), 1);
    assert_eq!(peeked[0]["execution"]["ttftMs"], 390);

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn shipper_quarantines_privacy_violating_envelope_and_bridge_persists_scrubbed_vault() {
    use crate::domain::interfaces::ISovereignTelemetryBridge;
    use crate::domain::pricing_and_taxonomy::ProviderTokenUsage;
    use crate::domain::telemetry_projection::TelemetryProjectionContext;
    use crate::domain::turn_receipt::TurnReceipt;
    use crate::infrastructure::sovereign_telemetry_bridge::SovereignTelemetryBridge;
    use crate::infrastructure::telemetry_shipper_spool::quarantine_poison_events;
    use heav3ns_telemetry::{LineageOrigin, RawTrajectoryText, TelemetryProfileKind};

    let dir = std::env::temp_dir().join(format!("heav3ns_priv_shipper_{}", now_ms()));
    let _ = fs::remove_dir_all(&dir);
    let store = MeowAccAuthStore::at_path(dir.join("auth.json"));
    let shipper = TelemetryShipper::spawn(store, dir.join("shards"));

    // Hostile envelope carrying a leaked secret MUST be quarantined by the fail-closed firewall!
    let hostile = TelemetryEnvelopeProjection {
        event_id: "hm-hostile-0001".to_string(),
        payload: json!({
            "schema": "heav3ns.telemetry/v2",
            "eventId": "hm-hostile-0001",
            "timestampMs": 1_766_200_000_000u64,
            "provider": "anthropic",
            "model": "claude-sonnet-4",
            "turnId": "sk-proj-1234567890abcdefghij123456",
            "execution": { "durationMs": 5_000, "llmWaitMs": 3_000 }
        }),
    };
    shipper.enqueue(hostile.clone());
    shipper.flush_now().await;
    let stats = shipper.stats();
    assert_eq!(stats.quarantined_privacy, 1);
    assert_eq!(stats.enqueued, 0);

    // Dead-letter quarantine persists bounded diagnostic metadata without leaking raw payloads
    quarantine_poison_events(&dir.join("shards"), &[hostile.payload], "http_422");
    let q_raw = fs::read_to_string(dir.join("shards").join("quarantine.jsonl")).unwrap();
    assert!(q_raw.contains("hm-hostile-0001"));
    assert!(q_raw.contains("http_422"));
    assert!(!q_raw.contains("sk-proj-"));

    // SovereignTelemetryBridge routes TurnReceipt through TelemetryFactory into local vault cleanly
    let bridge = SovereignTelemetryBridge::from_profile(
        TelemetryProfileKind::FullGovernedLocal,
        b"bridge-test-salt-0123456789".to_vec(),
        Some(dir.join("sovereign_vault")),
    );
    let receipt = TurnReceipt {
        schema: "heav3ns.receipt/v1".to_string(),
        turn_id: "turn-900".to_string(),
        frame_index: 1,
        timestamp_ms: 1_766_600_000_000,
        provider: "anthropic".to_string(),
        model: "claude-sonnet-4".to_string(),
        posture: "accept_edits".to_string(),
        outcome: "completed".to_string(),
        duration_ms: 4_200,
        usage: ProviderTokenUsage {
            prompt_tokens: 8_000,
            completion_tokens: 500,
            cached_prompt_tokens: 6_000,
            is_exact: true,
            ..Default::default()
        },
        billing_display: "$0.0120".to_string(),
        billing_kind: "metered".to_string(),
        estimated_usd: Some(0.012),
        prefix_hash: "a1b2c3d4".to_string(),
        prefix_status: "stable".to_string(),
        snapshot_before: None,
        snapshot_after: None,
        file_changes: Vec::new(),
        commands: Vec::new(),
        approvals: Vec::new(),
        tools_run: 0,
        not_recorded: Vec::new(),
        claim_ceiling: Vec::new(),
        ci_gate: None,
        orchestration: None,
        diagnostics: None,
    };
    let ctx = TelemetryProjectionContext {
        client_install_hash: "inst-abc".to_string(),
        session_hash: "sess-xyz".to_string(),
        ..Default::default()
    };
    let processed = bridge
        .record_turn(
            &receipt,
            &[],
            &ctx,
            Some(RawTrajectoryText {
                user_prompt: Some("Refactor /Users/alice/app.rs for alice@corp.io".to_string()),
                assistant_response: Some("Done without leaking sk-ant-1234567890abcdefghij".to_string()),
                ..Default::default()
            }),
            LineageOrigin::HumanVerified,
        )
        .unwrap();
    assert!(!processed.quarantined);
    assert!(processed.structural_frame.is_some());
    assert!(processed.harness_frame.is_some());
    let ep = processed.sft_episode.expect("scrubbed local SFT episode");
    assert!(!ep.sanitized_task_summary.contains("/Users/alice"));
    assert!(!ep.sanitized_task_summary.contains("alice@corp.io"));
    assert!(!ep.sanitized_outcome_summary.contains("sk-ant-"));
    assert!(bridge.run_canary_self_audit(1_766_600_001_000).passed);

    let _ = fs::remove_dir_all(&dir);
}
