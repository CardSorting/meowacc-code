// [LAYER: UI]
//! Deterministic verification suite for Dynamic Prompt Compression & Infinite Auto-Rolling
//! Context Windows (`G111`–`G118`, distilled & hardened from `PromptCompressor-main`):
//! - `G111`: Zero hard static 16,000-char cliff (`hello` advertises 1 MiB dynamic ceiling + `prompt-compression-v1`)
//! - `G112`: KV-cache volatile prefix restructuring (timestamps, UUIDs, trace IDs relocated to tail)
//! - `G113`–`G114`: 60k-char mega-prompt batched/stitched U-shaped pyramid, boilerplate dedup, fidelity & anchor carve-outs
//! - `G115`–`G116`: 5-generation nested auto-rolling `SessionCompactor` preserves Turn-1 objective & early anchors
//! - `G117`–`G118`: `AgentEngine::tick` accepts 45k-char prompt with lossless `prompt_spill_*` retrieval + `bot_coordinate(compress_context)`.

use crate::core::engine::AgentEngine;
use crate::core::session_store::SessionCompactor;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::compaction::{CompactionPolicy, CONTEXT_CHECKPOINT_PREFIX};
use crate::domain::interfaces::runtime_port::{core_runtime, ScriptedStepSpec};
use crate::domain::memory::MemoryStore;
use crate::domain::types::messages::{Role, SessionMessage};
use crate::domain::types::runtime::{AgentConfig, EngineTickInput};
use crate::domain::types::tool_schedule::ScheduledToolCall;
use crate::plumbing::prompt_compressor::{
    compress_and_stitch_prompt, restructure_volatile_prefix, PromptCompressionOptions,
};
use crate::plumbing::text_tokens::estimate_text_tokens;
use crate::ui::rpc_dispatch::build_hello_response;
use crate::ExecutionAuthorityLevel;
use serde_json::json;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

fn temp_pc_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "heav3ns_pc_{tag}_{}_{}",
        std::process::id(),
        crate::plumbing::hash_and_math::now_ms()
    ));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).expect("create temp dir");
    p
}

#[test]
fn g111_g112_g113_g114_dynamic_limits_prefix_stabilizer_and_60k_batched_stitched_pyramid() {
    let ws = temp_pc_dir("g111_114");
    // G111: `hello` advertises dynamic 1 MiB instruction ceiling & prompt-compression-v1 capability
    let hello = build_hello_response("ws-1", "sess-1", &ws);
    assert_eq!(hello["limits"]["instructionLength"], json!(1_048_576));
    assert_eq!(hello["limits"]["dynamicPromptCompression"], json!(true));
    assert!(hello["capabilities"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c == "prompt-compression-v1"));

    // G112: Volatile head timestamps/UUIDs/trace IDs relocated to tail for KV prompt-cache reuse
    let volatile_prompt = format!(
        "Timestamp: 2026-12-18T11:50:00Z\n\
         Request: 550e8400-e29b-41d4-a716-446655440000\n\
         trace_abcdef1234567890\n\
         # Sovereign Architecture Prompt\n{}",
        "Stable constitutional instructions for the workspace.\n".repeat(10)
    );
    let (restructured, relocated) = restructure_volatile_prefix(&volatile_prompt);
    assert_eq!(relocated.len(), 3);
    assert!(restructured.starts_with("# Sovereign Architecture Prompt"));
    assert!(restructured.contains("[Dynamic Execution Context]"));

    // G113 + G114: 60,000-character multi-section prompt batched, deduplicated, U-shape stitched, fidelity-verified!
    let mut mega = String::with_capacity(64_000);
    mega.push_str("Timestamp: 2026-12-18T12:00:00Z\n");
    mega.push_str("# Primacy Objective\nRefactor src/core/payment_engine.rs to satisfy ADR-099 with $42,500 cap.\n\n");
    for sec in 1..=14 {
        mega.push_str(&format!("## SECTION {sec}: Telemetry Partition {sec}\n"));
        mega.push_str("Page 1 of 14\nConfidential - Subject to NDA\n");
        for _ in 0..8 {
            mega.push_str("INFO heartbeat ok status=200 latency=1ms\n");
        }
        if sec == 7 {
            mega.push_str("CRITICAL: SPI-206 zone violation detected in src/domain/ledger_guard.rs on 2026-12-18!\n");
        }
        mega.push_str(&"Background diagnostic detail filler text for segment stress testing. ".repeat(45));
        mega.push_str("\n\n");
    }
    mega.push_str("## Final User Directive\nDeliver exact surgical diff and run cargo test + meow-joy check.\n");
    assert!(mega.len() > 45_000, "mega prompt len={}", mega.len());

    let res = compress_and_stitch_prompt(
        &mega,
        &PromptCompressionOptions {
            token_budget: 2_200,
            batch_target_chars: 3_200,
            restructure_prefix: true,
            spill_id: Some("prompt_spill_42".to_string()),
        },
    );
    assert!(res.was_compressed);
    assert!(res.output_tokens <= 2_200, "output_tokens={} exceeded budget", res.output_tokens);
    assert!(res.batch_count >= 5, "expected multi-batch pyramid; got {}", res.batch_count);
    assert!(res.deduped_boilerplate_lines >= 50, "expected boilerplate dedup; got {}", res.deduped_boilerplate_lines);
    assert_eq!(res.volatile_headers_relocated, 1);
    assert!(res.fidelity_verified);
    assert!(res.output.contains("prompt_spill_42"), "lossless spill pointer must be embedded");
    assert!(res.output.contains("src/core/payment_engine.rs"), "primacy anchor preserved");
    assert!(res.output.contains("ADR-099"), "law anchor preserved");
    assert!(res.output.contains("SPI-206"), "middle critical error code preserved");
    assert!(res.output.contains("src/domain/ledger_guard.rs"), "middle file path preserved");
    assert!(res.output.contains("Final User Directive"), "recency directive preserved");
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn g115_g116_infinite_auto_rolling_context_preserves_early_objective_and_anchors_across_5_rolls() {
    let compactor = SessionCompactor {
        max_turn_history: 10,
        preserve_recent_turns: 2,
        summary_max_tokens: 900,
    };
    let mut history: Vec<SessionMessage> = vec![
        SessionMessage::new(Role::System, "You are MAJO sovereign engineer."),
        SessionMessage::new(
            Role::User,
            "PRIMARY GOAL: Migrate src/domain/sovereign_ledger.rs under ADR-007 and eliminate SPI-201 cycles.",
        ),
        SessionMessage::new(Role::Assistant, "Acknowledged ADR-007 and src/domain/sovereign_ledger.rs."),
    ];

    // Simulate 5 successive auto-rolling context window generations (~50 turns!)
    for roll in 1..=5 {
        for turn in 1..=6 {
            history.push(SessionMessage::new(
                Role::User,
                format!(
                    "Roll {roll} Turn {turn}: Inspect module_{roll}_{turn} and verify src/core/worker_{roll}.rs {}",
                    "verbose logs and stack trace padding ".repeat(40)
                ),
            ));
            history.push(SessionMessage::new(
                Role::Assistant,
                format!("Roll {roll} Turn {turn} completed cleanly."),
            ));
        }
        let policy = CompactionPolicy {
            max_messages: Some(10),
            trigger_input_tokens: Some(1_000),
            target_input_tokens: Some(1_400),
            preserve_recent_turns: 2,
            summary_max_tokens: 900,
            force: true,
            ..Default::default()
        };
        let (compacted, report) = compactor.compact(&history, &policy, &history);
        assert!(report.compacted, "roll {roll} must compact");
        history = compacted;
    }

    let ckpt = history
        .iter()
        .find(|m| SessionCompactor::is_checkpoint(m))
        .expect("rolling checkpoint must exist after 5 rolls");
    let (_, raw_json) = ckpt
        .content
        .split_once(&format!("{CONTEXT_CHECKPOINT_PREFIX}\n"))
        .expect("checkpoint prefix");
    let parsed: serde_json::Value = serde_json::from_str(raw_json).expect("valid checkpoint JSON");
    assert_eq!(parsed["roll_generation"], json!(5), "must track generation 5 across nested rolls");
    assert!(
        parsed["total_covered_messages"].as_u64().unwrap_or(0) >= 40,
        "cumulative covered messages must never reset; got {}",
        parsed["total_covered_messages"]
    );
    assert_eq!(parsed["prior_checkpoints"].as_array().unwrap().len(), 4);
    assert!(parsed["primary_objective"]
        .as_str()
        .unwrap_or("")
        .contains("src/domain/sovereign_ledger.rs"));
    let anchors: Vec<&str> = parsed["pinned_anchors"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert!(anchors.contains(&"ADR-007"), "Turn-1 ADR-007 must survive 5 auto-rolls: {anchors:?}");
    assert!(anchors.contains(&"SPI-201"), "Turn-1 SPI-201 must survive 5 auto-rolls: {anchors:?}");
    assert!(
        anchors.contains(&"src/domain/sovereign_ledger.rs"),
        "Turn-1 path must survive 5 auto-rolls: {anchors:?}"
    );
}

#[tokio::test]
async fn g117_g118_engine_ingests_45k_prompt_losslessly_with_spill_retrieval_and_bot_tool() {
    crate::ensure_core_runtime();
    let ws = temp_pc_dir("g117_118");
    let rt = core_runtime();
    let provider = rt
        .create_scripted_provider(vec![ScriptedStepSpec::Text(
            "Processed 45k batched prompt cleanly.".to_string(),
        )])
        .as_llm_provider();
    let memory = Arc::new(Mutex::new(MemoryStore::new()));
    let tools = Arc::new(ToolRegistry::with_runtime(Arc::clone(&memory), rt.as_ref()));
    let cfg = AgentConfig {
        context_window_tokens: 16_384,
        max_output_tokens: 2_048,
        ..Default::default()
    };
    let engine = Arc::new(AgentEngine::with_shared_substrate(
        ws.clone(),
        cfg,
        provider,
        memory,
        tools,
    ));

    // Build a 45,000+ character prompt (>2.8x the old 16k hard wall!) with a unique middle needle
    let mut big_prompt = String::from("# Big Spec\nAudit src/core/engine.rs.\n");
    for i in 1..=360 {
        if i == 125 {
            big_prompt.push_str("NEEDLE_LINE_125: exact_verbatim_secret_marker_991122 in src/core/needle.rs\n");
        } else {
            big_prompt.push_str(&format!(
                "Line {i:03}: detailed specification paragraph covering subsystem invariants and edge cases for batching stress test.\n"
            ));
        }
    }
    big_prompt.push_str("## Closing Question\nSummarize all risks in src/core/engine.rs.\n");
    assert!(big_prompt.chars().count() > 35_000);

    let res = engine
        .tick(EngineTickInput {
            prompt: big_prompt.clone(),
            ..Default::default()
        })
        .await;
    assert_eq!(res.response, "Processed 45k batched prompt cleanly.");

    // Verify stored user message was dynamically compressed under budget & embeds lossless spillId!
    let stored_user = {
        let sess = engine.session.lock().unwrap();
        sess.messages()
            .iter()
            .rev()
            .find(|m| m.role == Role::User)
            .map(|m| m.content.clone())
            .expect("user message stored")
    };
    assert!(stored_user.contains("[DYNAMIC BATCHED & STITCHED PROMPT"));
    assert!(stored_user.contains("prompt_spill_1"));
    assert!(estimate_text_tokens(&stored_user) < estimate_text_tokens(&big_prompt));

    // Verify 100% lossless retrieval of exact middle line 125 via `retrieve_spill_content`!
    let spill_rec = engine
        .tools
        .execute_single(
            &ScheduledToolCall {
                id: "sp-1".into(),
                name: "retrieve_spill_content".into(),
                args: json!({ "spillId": "prompt_spill_1", "startLine": 120, "endLine": 135 }),
            },
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(spill_rec.success, "retrieve_spill_content failed: {:?}", spill_rec.error);
    assert!(
        spill_rec.output.to_string().contains("NEEDLE_LINE_125"),
        "Lossless archive must retrieve exact middle line 125 verbatim; got {}",
        spill_rec.output
    );

    // G118: Native `bot_coordinate(action="compress_context")` works for bots on demand!
    let comp_rec = engine
        .tools
        .execute_single(
            &ScheduledToolCall {
                id: "cc-1".into(),
                name: "bot_coordinate".into(),
                args: json!({ "action": "compress_context", "text": big_prompt, "tokenBudget": 1800 }),
            },
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(comp_rec.success, "compress_context failed: {:?}", comp_rec.error);
    assert_eq!(comp_rec.output["wasCompressed"], json!(true));
    assert!(comp_rec.output["spillId"].as_str().unwrap_or("").starts_with("prompt_spill_"));
    let _ = fs::remove_dir_all(&ws);
}
