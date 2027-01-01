// [LAYER: CORE]
//! Deterministic verification suite for Per-Bot Bounded, Swept, Compressed `GLXB` v2 JSONB
//! Sharded Context Pools operationalized from `dreambees-alpha` (`G119`–`G126`):
//! - `G119`: `GLXB` v2 winner-take-all zlib shard framing, bounded decode, bomb/corruption rejection, FNV-1a sharding
//! - `G120`: Per-bot pool isolation (`CONTEXT_POOL_ISOLATION_DENIED` across specialists; Arbiter/CEO/PM read-all)
//! - `G121`–`G122`: `AgentEngine::tick` 40k prompt persists compressed shards on disk, survives crash-restart, queryable via `pool_query`/`pool_retrieve`
//! - `G123`–`G124`: Bounded TTL/LRU/byte-cap sweeper protects pinned batches, prunes orphan shards, respects DR Safe-Mode (`GLXB` v1)
//! - `G125`–`G126`: Tamper detection (`CONTEXT_POOL_SHARD_CORRUPT`) surfaced in Arbiter `ledger_audit` + RPC classes.

use crate::core::bot_runtime_pool::BotRuntimePool;
use crate::core::engine::AgentEngine;
use crate::core::equilibrium_controller::classify_rpc_method;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::runtime_port::{core_runtime, ScriptedStepSpec};
use crate::domain::memory::MemoryStore;
use crate::domain::types::autopilot_types::DEFAULT_ARBITER_BOT_ID;
use crate::domain::types::context_pool_types::ContextPoolBatchRecord;
use crate::domain::types::equilibrium_types::WorkloadClass;
use crate::domain::types::runtime::{AgentConfig, EngineTickInput};
use crate::domain::types::tool_schedule::ScheduledToolCall;
use crate::plumbing::jsonb_shard::{
    decode_jsonb_shard, encode_compressed_jsonb_shard, shard_index_for_batch_id,
};
use crate::ExecutionAuthorityLevel;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

fn temp_pool_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "heav3ns_ctxpool_{tag}_{}_{}",
        std::process::id(),
        crate::plumbing::hash_and_math::now_ms()
    ));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).expect("create temp dir");
    p
}

fn make_pool_engine(ws: PathBuf, steps: Vec<ScriptedStepSpec>) -> Arc<AgentEngine> {
    crate::ensure_core_runtime();
    let rt = core_runtime();
    let provider = rt.create_scripted_provider(steps).as_llm_provider();
    let memory = Arc::new(Mutex::new(MemoryStore::new()));
    let tools = Arc::new(ToolRegistry::with_runtime(Arc::clone(&memory), rt.as_ref()));
    let cfg = AgentConfig {
        context_window_tokens: 16_384,
        max_output_tokens: 2_048,
        ..Default::default()
    };
    Arc::new(AgentEngine::with_shared_substrate(ws, cfg, provider, memory, tools))
}

async fn coord_call(eng: &AgentEngine, ws: &std::path::Path, id: &str, args: Value) -> (bool, Value, Option<String>) {
    let rec = eng
        .tools
        .execute_single(
            &ScheduledToolCall {
                id: id.into(),
                name: "bot_coordinate".into(),
                args,
            },
            ws,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    (rec.success, rec.output, rec.error)
}

fn sample_batch(id: &str, bot: &str, pinned: bool, created_ms: u64, ttl_ms: u64, body: &str) -> ContextPoolBatchRecord {
    ContextPoolBatchRecord {
        batch_id: id.to_string(),
        bot_id: bot.to_string(),
        mission_id: Some("mission-pool".to_string()),
        kind: "prompt_batch".to_string(),
        heading: format!("Heading for {id}"),
        start_line: 1,
        end_line: 20,
        content: body.to_string(),
        anchors: vec!["src/core/ledger.rs".to_string(), "ADR-042".to_string()],
        sha256: "deadbeef".to_string(),
        token_estimate: 120,
        pinned,
        created_at_ms: created_ms,
        last_accessed_ms: created_ms,
        ttl_ms,
    }
}

#[test]
fn g119_glxb_v2_compressed_jsonb_shard_codec_and_fnv1a_partitioning() {
    let recs: Vec<ContextPoolBatchRecord> = (0..12)
        .map(|i| {
            sample_batch(
                &format!("batch-{i}"),
                "code-architect",
                i == 0,
                1000 + i as u64,
                60_000,
                &"Repetitive structured engineering log payload for zlib compression ratio verification. ".repeat(12),
            )
        })
        .collect();
    let (encoded, raw_len, compressed) =
        encode_compressed_jsonb_shard(&recs).expect("encode GLXB v2 shard");
    assert_eq!(&encoded[0..4], b"GLXB");
    assert!(compressed, "repetitive records must compress with winner-take-all zlib");
    assert!(encoded.len() < raw_len / 2, "expected >50% compression; {} vs {}", encoded.len(), raw_len);

    let decoded: Vec<ContextPoolBatchRecord> = decode_jsonb_shard(&encoded).expect("decode GLXB v2");
    assert_eq!(decoded, recs);

    // Fail-closed rejection of bad magic & zip-bomb declared length
    assert!(decode_jsonb_shard::<ContextPoolBatchRecord>(b"BAD!0123456789").is_err());
    let mut bomb = encoded.clone();
    bomb[7..11].copy_from_slice(&(u32::MAX).to_le_bytes());
    assert!(decode_jsonb_shard::<ContextPoolBatchRecord>(&bomb).unwrap_err().contains("BOMB"));

    // Deterministic FNV-1a sharding
    let s1 = shard_index_for_batch_id("batch-alpha-42", 8);
    let s2 = shard_index_for_batch_id("batch-alpha-42", 8);
    assert_eq!(s1, s2);
    assert!(s1 < 8);
}

#[tokio::test]
async fn g120_g121_g122_per_bot_sharded_pool_isolation_persistence_and_restart_recovery() {
    let ws = temp_pool_dir("g120_122");
    let mut mega = String::from("# Primacy Goal\nImplement src/core/sharded_ledger.rs under ADR-120.\n");
    for i in 1..=360 {
        if i == 150 {
            mega.push_str("UNIQUE_SHARD_NEEDLE_778899: critical SPI-206 finding in src/domain/vault_types.rs\n");
        } else {
            mega.push_str(&format!(
                "Line {i:03}: detailed engineering context batching stress payload for compressed GLXB v2 sharding.\n"
            ));
        }
    }
    mega.push_str("## Closing Directive\nVerify compressed shard recovery.\n");

    let batch_id_captured: String;
    {
        let engine = make_pool_engine(
            ws.clone(),
            vec![ScriptedStepSpec::Text("Ingested 40k prompt into compressed shards.".to_string())],
        );
        let pool = BotRuntimePool::new(Arc::clone(&engine));
        let arch = pool.engine_for_bot(&engine.bot_roster().get_bot("code-architect").unwrap());
        let ops = pool.engine_for_bot(&engine.bot_roster().get_bot("ops-watchdog").unwrap());

        // G121: Bot executes 40k prompt -> automatically persists compressed GLXB v2 batches in its OWN unique pool!
        let tick = arch
            .tick(EngineTickInput {
                prompt: mega.clone(),
                ..Default::default()
            })
            .await;
        assert_eq!(tick.response, "Ingested 40k prompt into compressed shards.");

        let arch_manifest = engine.context_pool().pool_status("code-architect");
        assert!(arch_manifest.total_batches >= 5, "expected multi-batch sharding; got {}", arch_manifest.total_batches);
        assert!(arch_manifest.total_compressed_bytes < arch_manifest.total_raw_bytes);
        assert_eq!(engine.context_pool().pool_status("ops-watchdog").total_batches, 0);

        // G120: Strict per-bot isolation — ops-watchdog CANNOT query code-architect's unique pool!
        let (ok_iso, _, err_iso) = coord_call(
            &ops,
            &ws,
            "iso-deny",
            json!({ "action": "pool_query", "targetBotId": "code-architect", "query": "SPI-206" }),
        )
        .await;
        assert!(!ok_iso);
        assert!(err_iso.as_deref().unwrap_or("").contains("CONTEXT_POOL_ISOLATION_DENIED"));

        // Code Architect queries its OWN compressed shards and finds exact middle needle!
        let (ok_q, q_out, err_q) = coord_call(
            &arch,
            &ws,
            "arch-q",
            json!({ "action": "pool_query", "query": "UNIQUE_SHARD_NEEDLE_778899" }),
        )
        .await;
        assert!(ok_q, "pool_query failed: {err_q:?}");
        let batches = q_out["batches"].as_array().unwrap();
        assert!(!batches.is_empty(), "must locate needle batch inside compressed shards");
        assert!(batches[0]["content"].as_str().unwrap().contains("UNIQUE_SHARD_NEEDLE_778899"));
        batch_id_captured = batches[0]["batchId"].as_str().unwrap().to_string();
    }

    // G122: Crash-restart reopen recovers exact compressed shard batch with SHA-256 verification!
    {
        let reopened = make_pool_engine(ws.clone(), vec![]);
        let rec = reopened
            .context_pool()
            .retrieve_batch("code-architect", &batch_id_captured)
            .expect("verified shard read after restart")
            .expect("batch present after restart");
        assert!(rec.content.contains("UNIQUE_SHARD_NEEDLE_778899"));
    }
    let _ = fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn g123_g124_g125_g126_bounded_sweeper_dr_safe_mode_tamper_audit_and_rpc_classes() {
    let ws = temp_pool_dir("g123_126");
    let engine = make_pool_engine(ws.clone(), vec![]);
    let pool = BotRuntimePool::new(Arc::clone(&engine));
    let arbiter = pool.engine_for_bot(&engine.bot_roster().get_bot(DEFAULT_ARBITER_BOT_ID).unwrap());

    let now = crate::plumbing::hash_and_math::now_ms();
    let old_ts = now.saturating_sub(100_000);
    // Ingest 1 pinned old batch + 8 expired unpinned batches + 3 fresh unpinned batches
    let mut items = vec![sample_batch("pinned-root", "code-architect", true, old_ts, 5_000, "PINNED PRIMARY LAW")];
    for i in 0..8 {
        items.push(sample_batch(&format!("exp-{i}"), "code-architect", false, old_ts, 5_000, "expired chatter"));
    }
    for i in 0..3 {
        items.push(sample_batch(&format!("fresh-{i}"), "code-architect", false, now, 600_000, "fresh context"));
    }
    let m1 = engine.context_pool().ingest_batches("code-architect", items).expect("ingest");
    assert_eq!(m1.total_batches, 12);

    // G123: Arbiter runs bounded sweep -> evicts all 8 expired unpinned, KEEPS pinned-root + fresh!
    let (ok_sw, sw_out, err_sw) = coord_call(
        &arbiter,
        &ws,
        "sw-1",
        json!({ "action": "pool_sweep", "targetBotId": "code-architect", "maxAgeMs": 50_000, "maxBatches": 10 }),
    )
    .await;
    assert!(ok_sw, "pool_sweep failed: {err_sw:?}");
    assert_eq!(sw_out["sweep"]["expiredEvicted"], json!(8));
    assert_eq!(sw_out["sweep"]["remainingBatches"], json!(4));
    assert!(engine.context_pool().retrieve_batch("code-architect", "pinned-root").unwrap().is_some());

    // G124: DR Safe-Mode containment forces uncompressed GLXB v1 shards cleanly
    engine.storage_dr().set_containment_overrides(true, true, false);
    let m_safe = engine
        .context_pool()
        .ingest_batches("ops-watchdog", vec![sample_batch("safe-1", "ops-watchdog", false, now, 60_000, &"x".repeat(400))])
        .expect("safe-mode ingest");
    assert!(m_safe.shards.iter().all(|s| !s.compressed), "DR safe-mode must emit uncompressed GLXB v1 shards");
    engine.storage_dr().set_containment_overrides(false, false, false);

    // G125: Tamper detection — flip a byte in a shard file -> Arbiter ledger_audit catches CONTEXT_POOL_SHARD_CORRUPTION!
    let shard_name = m_safe.shards[0].filename.clone();
    let runtime_dir = crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir(&ws);
    let shard_path = runtime_dir.join("context_pools/ops-watchdog").join(&shard_name);
    let mut raw = fs::read(&shard_path).unwrap();
    let last = raw.len() - 1;
    raw[last] ^= 0xFF;
    fs::write(&shard_path, raw).unwrap();
    assert!(
        !ws.join(".heav3ns").exists(),
        "internal .jsonb context shards must NEVER be written inside the user repo"
    );

    let err_tamper = engine
        .context_pool()
        .retrieve_batch("ops-watchdog", "safe-1")
        .expect_err("corrupted shard must fail SHA-256 check");
    assert!(err_tamper.contains("CONTEXT_POOL_SHARD_CORRUPT"));

    let (ok_aud, aud_out, _) = coord_call(&arbiter, &ws, "aud-corrupt", json!({ "action": "ledger_audit" })).await;
    assert!(ok_aud);
    assert_eq!(aud_out["healthy"], json!(false));
    assert!(aud_out["discrepancies"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d.as_str().unwrap_or("").contains("CONTEXT_POOL_SHARD_CORRUPTION")));

    // G126: RPC workload classification
    assert_eq!(classify_rpc_method("context.pools"), WorkloadClass::ClassBNonCritical);
    assert_eq!(classify_rpc_method("context.sweepPools"), WorkloadClass::ClassACritical);
    let _ = fs::remove_dir_all(&ws);
}
