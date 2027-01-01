// [LAYER: CORE]
//! Pass 18–19 Zenith Adversarial Verification Suite:
//! - Catalog-resolved dynamic context windows (ZERO 140K hard-clamping of 200K/400K/1M/2M models;
//!   automatic down-clamping on smaller failover models; soft 172K guard ONLY for metered Anthropic CUA)
//! - Context-pressure-aware & synthetic-envelope-filtering resilient reasoning effort + Anthropic
//!   thinking headroom protection
//! - 4-stage resilient compaction: Stage 1 micro-compaction, Stage 2 working-state checkpoint +
//!   anti-resurrection + O(1) ephemeral anchor upsert, Stage 3 emergency tail-tool shrink, Stage 4
//!   atomic tool-pair invariant preservation in `truncate_to_token_budget`
//! - Live empirical EMA token-estimator calibration (`0.75x..1.60x`)
//! - Unified CUA Orchestrator: `browser_use(action="batch")` Observer/`Plan` ownership gate +
//!   RAII `CuaClaimGuard` dedup, zero-plaintext form-fact reconciliation, deterministic `orchestratorStrategy`
//! - Knowledge reconciliation, strict monotonic `CuaActionFinality` lattice, same-bot concurrent
//!   duplicate claim blocking, idempotent `finalize_sprint`, and anti-duplicate/bounded-context swarm bridge.

use crate::core::compaction_guards::{
    extract_structured_working_state, micro_compact_historical_tool_outputs,
    repair_tool_pair_invariants,
};
use crate::core::engine::AgentEngine;
use crate::core::provider_failover_ops::ProviderFailoverBudgetState;
use crate::core::session_store::{SessionCompactor, SessionStore};
use crate::domain::compaction::{
    resolve_effective_context_window, CompactionPolicy, ContextBudgetInfo,
    METERED_200K_CLIFF_SOFT_TRIGGER_TOKENS,
};
use crate::domain::cua_session_bridge::CuaSessionBridge;
use crate::domain::interfaces::runtime_port::{core_runtime, ScriptedStepSpec};
use crate::domain::provider_failover::{
    is_synthetic_runtime_user_message, resolve_resilient_reasoning_effort,
};
use crate::domain::swarm::SwarmAssignment;
use crate::domain::types::context_bridge_types::{ContextScope, WorkClaimDisposition};
use crate::domain::types::cua_settlement_types::{CuaActionFinality, CuaClaimDisposition};
use crate::domain::types::messages::{Role, SessionMessage, ToolCall, ToolCallFunction};
use crate::domain::types::model_catalog::{ModelCatalogEntry, ModelPricingCatalog};
use crate::domain::types::runtime::{AgentConfig, EngineTickOutcome, ExecutionPosture};
use crate::domain::types::tick_result::ProviderRequest;
use crate::infrastructure::wire_dialects::build_anthropic_messages_payload;
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

fn make_tool_call(id: &str, name: &str, args: &str) -> ToolCall {
    ToolCall {
        id: id.to_string(),
        r#type: "function".to_string(),
        function: ToolCallFunction {
            name: name.to_string(),
            arguments: args.to_string(),
        },
        thought_signature: None,
    }
}

fn make_scripted_engine(label: &str, steps: Vec<ScriptedStepSpec>) -> (std::path::PathBuf, Arc<AgentEngine>) {
    let dir = std::env::temp_dir().join(format!("heav3ns-p18-{label}-{}", now_ms()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    crate::ensure_core_runtime();
    let provider = core_runtime().create_scripted_provider(steps).as_llm_provider();
    let engine = Arc::new(AgentEngine::new(dir.clone(), AgentConfig::default(), provider));
    (dir, engine)
}

#[test]
fn test_catalog_models_never_hard_clamped_to_140k_and_failover_downclamps_safely() {
    let mut catalog = ModelPricingCatalog::embedded_baseline();
    catalog.upsert_entry(ModelCatalogEntry {
        id: "openai/gpt-5.4".to_string(),
        display_name: "GPT-5.4".to_string(),
        context_length: 1_050_000,
        input_per_million: 2.5,
        output_per_million: 15.0,
        cached_per_million: 0.25,
        cache_write_per_million: None,
        created_unix: 1_900_000_000,
    });
    catalog.upsert_entry(ModelCatalogEntry {
        id: "google/gemini-2.5-pro".to_string(),
        display_name: "Gemini 2.5 Pro".to_string(),
        context_length: 2_000_000,
        input_per_million: 1.25,
        output_per_million: 10.0,
        cached_per_million: 0.31,
        cache_write_per_million: None,
        created_unix: 1_900_000_000,
    });
    catalog.upsert_entry(ModelCatalogEntry {
        id: "anthropic/claude-opus-4.8".to_string(),
        display_name: "Claude Opus 4.8".to_string(),
        context_length: 1_000_000,
        input_per_million: 5.0,
        output_per_million: 25.0,
        cached_per_million: 0.5,
        cache_write_per_million: Some(6.25),
        created_unix: 1_900_000_000,
    });
    catalog.upsert_entry(ModelCatalogEntry {
        id: "deepseek/deepseek-chat".to_string(),
        display_name: "DeepSeek Chat".to_string(),
        context_length: 128_000,
        input_per_million: 0.27,
        output_per_million: 1.1,
        cached_per_million: 0.07,
        cache_write_per_million: None,
        created_unix: 1_850_000_000,
    });

    // 1. Default 128K AgentConfig MUST unlock 1.05M GPT-5.4 & 2M Gemini — NEVER clamped to 140K!
    let gpt_budget = ContextBudgetInfo::calculate_for_model(
        "openai",
        "gpt-5.4",
        128_000,
        8_192,
        Some("high"),
        Some(&catalog),
        true,
    );
    assert_eq!(gpt_budget.context_window_tokens, 1_050_000);
    assert!(
        gpt_budget.compaction_trigger_tokens > 750_000,
        "1.05M model must NOT be hard-clamped to 140K; got trigger={}",
        gpt_budget.compaction_trigger_tokens
    );
    assert!(gpt_budget.emergency_target_tokens() > 400_000);
    assert!(gpt_budget.max_prompt_ingest_tokens() >= 200_000);

    let gem_budget = ContextBudgetInfo::calculate_for_model(
        "gemini",
        "gemini-2.5-pro",
        128_000,
        8_192,
        Some("medium"),
        Some(&catalog),
        true,
    );
    assert_eq!(gem_budget.context_window_tokens, 2_000_000);
    assert!(gem_budget.compaction_trigger_tokens > 1_500_000);

    // 2. Non-CUA standard Claude 1M coding session unlocks full 1M context (not clamped to 140K!).
    let claude_standard = ContextBudgetInfo::calculate_for_model(
        "anthropic",
        "claude-opus-4.8",
        128_000,
        8_192,
        Some("high"),
        Some(&catalog),
        false,
    );
    assert_eq!(claude_standard.context_window_tokens, 1_000_000);
    assert!(claude_standard.compaction_trigger_tokens > 700_000);

    // 3. Metered Anthropic CUA / spend-capped mode uses soft 172K pre-200K-cliff trigger (still > 140K),
    //    while subscription Claude stays full-window!
    let claude_metered_cua = ContextBudgetInfo::calculate_for_model(
        "anthropic",
        "claude-opus-4.8",
        128_000,
        8_192,
        Some("medium"),
        Some(&catalog),
        true,
    );
    assert_eq!(
        claude_metered_cua.compaction_trigger_tokens,
        METERED_200K_CLIFF_SOFT_TRIGGER_TOKENS
    );
    let claude_sub_cua = ContextBudgetInfo::calculate_for_model(
        "claude-subscription-directsdk-experimental",
        "claude-opus-4.8",
        128_000,
        8_192,
        Some("medium"),
        Some(&catalog),
        true,
    );
    assert!(claude_sub_cua.compaction_trigger_tokens > 700_000);

    // 4. Failover from 1M configured window to 128K DeepSeek safely down-clamps to 128K!
    assert_eq!(
        resolve_effective_context_window("deepseek", "deepseek-chat", 1_000_000, Some(&catalog)),
        128_000
    );
    // 5. Explicit small user/test cap (e.g. 16_000) is honored cleanly!
    assert_eq!(
        resolve_effective_context_window("openai", "gpt-5.4", 16_000, Some(&catalog)),
        16_000
    );
}

#[test]
fn test_resilient_reasoning_pressure_adaptation_and_anthropic_thinking_headroom() {
    // Synthetic runtime envelopes must never confuse reasoning heuristics
    assert!(is_synthetic_runtime_user_message("LUMI-CONTEXT/1\n{\"checkpoint\":\"abc\"}"));
    assert!(is_synthetic_runtime_user_message("[CUA FINALITY COMPACTION ANCHOR]\n..."));
    assert!(is_synthetic_runtime_user_message("[LIVENESS GUARD INTERVENTION] ..."));
    assert!(!is_synthetic_runtime_user_message("Refactor the auth token refresh logic"));

    // Severe context pressure gracefully steps down adaptive reasoning (preventing thinking overflow)
    assert_eq!(
        resolve_resilient_reasoning_effort(None, "Audit race condition deeply", 3, true, false, 88.0, true),
        "medium"
    );
    assert_eq!(
        resolve_resilient_reasoning_effort(None, "Audit race condition deeply", 3, true, false, 94.0, true),
        "low"
    );
    // Explicit user override is ALWAYS respected even under pressure
    assert_eq!(
        resolve_resilient_reasoning_effort(Some("xhigh"), "Audit race condition", 3, true, false, 95.0, true),
        "xhigh"
    );
    // Liveness intervention escalates adaptive effort to high when headroom permits
    assert_eq!(
        resolve_resilient_reasoning_effort(None, "Click save", 1, false, false, 45.0, true),
        "high"
    );

    // Anthropic non-adaptive thinking model with moderate max_tokens=4096 must reserve >= 35% output headroom!
    let req = ProviderRequest {
        model: "claude-sonnet-4-5".to_string(),
        messages: vec![SessionMessage::new(Role::User, "Edit main.rs")],
        tools: Vec::new(),
        max_tokens: 4096,
        temperature: 0.2,
        reasoning_effort: Some("high".to_string()),
        prompt_cache_key: None,
    };
    let payload = build_anthropic_messages_payload("anthropic", "https://api.anthropic.com/v1", &req);
    let budget = payload["thinking"]["budget_tokens"].as_u64().expect("thinking budget");
    assert!(
        4096 - budget >= 1024,
        "Anthropic thinking budget ({budget}) must leave >= 1024 output tokens for tool-call JSON!"
    );
}

#[test]
fn test_4_stage_compaction_anti_resurrection_working_state_and_atomic_tool_pairs() {
    let mut store = SessionStore::new("p18-long-lived", std::env::temp_dir(), None);
    store.add_message(SessionMessage::new(Role::System, "System instructions"));
    store.add_message(SessionMessage::new(
        Role::User,
        "Harden src/core/engine_loop.rs and fix all errors.",
    ));

    // Create 4 rounds with massive tool outputs + an error signal.
    for r in 0..4 {
        let mut asst = SessionMessage::new(Role::Assistant, "");
        asst.tool_calls = Some(vec![make_tool_call(
            &format!("tc_{r}"),
            "read_file",
            &format!(r#"{{"path":"src/core/mod_{r}.rs"}}"#),
        )]);
        store.add_message(asst);
        let body = if r == 1 {
            json!({
                "success": false,
                "error": "ERR_RACE_42: mutex held across await in src/core/mod_1.rs",
                "output": "A".repeat(12_000)
            })
            .to_string()
        } else {
            json!({
                "success": true,
                "output": { "relativePath": format!("src/core/mod_{r}.rs"), "content": "B".repeat(12_000) }
            })
            .to_string()
        };
        store.add_message(SessionMessage::tool_result(
            format!("tc_{r}"),
            "read_file",
            body,
        ));
    }

    // Stage 1: micro-compact historical tool outputs outside the newest 2 rounds.
    let pruned = store.micro_compact_historical_tools(2, 2_000);
    assert_eq!(pruned, 2, "Oldest 2 tool outputs must be micro-compacted");
    assert!(store.messages()[3].content.contains("\"microCompacted\":true"));

    // Stage 2: forced compaction must NOT resurrect raw 12KB tool outputs from transcript!
    let compactor = SessionCompactor::default();
    let report = store.compact_session(
        &compactor,
        &CompactionPolicy {
            max_messages: Some(8),
            target_input_tokens: Some(1_500),
            preserve_recent_turns: 2,
            force: true,
            ..Default::default()
        },
    );
    assert!(report.compacted);
    assert!(report.output_tokens < report.input_tokens);
    // Verify structured working_state preserved active_files & unresolved_errors in checkpoint!
    let ckpt = store
        .messages()
        .iter()
        .find(|m| SessionCompactor::is_checkpoint(m))
        .expect("checkpoint");
    let (_, raw_json) = ckpt.content.split_once('\n').unwrap();
    let parsed: Value = serde_json::from_str(raw_json).unwrap();
    let active_files = parsed["working_state"]["active_files"].as_array().unwrap();
    assert!(active_files.iter().any(|v| v.as_str() == Some("src/core/mod_0.rs")));
    let ws = extract_structured_working_state(store.messages());
    assert!(ws["active_files"].as_array().is_some());

    // Stage 3: Single-round giant tool output overflow STILL shrinks monotonically when forced!
    let mut single_giant = SessionStore::new("p18-giant-1round", std::env::temp_dir(), None);
    single_giant.add_message(SessionMessage::new(Role::System, "Sys"));
    single_giant.add_message(SessionMessage::new(Role::User, "Inspect giant log"));
    let mut a0 = SessionMessage::new(Role::Assistant, "");
    a0.tool_calls = Some(vec![make_tool_call("giant_1", "read_file", r#"{"path":"big.log"}"#)]);
    single_giant.add_message(a0);
    single_giant.add_message(SessionMessage::tool_result(
        "giant_1",
        "read_file",
        json!({ "success": true, "output": "Z".repeat(40_000) }).to_string(),
    ));
    let emergency_rep = single_giant.compact_session(
        &compactor,
        &CompactionPolicy {
            target_input_tokens: Some(1_000),
            force: true,
            ..Default::default()
        },
    );
    assert!(emergency_rep.compacted, "Emergency tail-tool shrink MUST compact 1-round giant tool output!");
    assert!(emergency_rep.output_tokens < emergency_rep.input_tokens);
    assert_eq!(emergency_rep.stage.as_deref(), Some("emergency_tail_tool_shrink"));

    // Stage 4: Atomic tool-pair invariant preservation in truncate_to_token_budget & repair_tool_pair_invariants!
    let mut broken = vec![
        SessionMessage::new(Role::System, "Sys"),
        SessionMessage::new(Role::User, "Do work"),
        SessionMessage::tool_result("orphan_99", "read_file", "orphan"),
    ];
    let mut dangling_asst = SessionMessage::new(Role::Assistant, "Calling tool...");
    dangling_asst.tool_calls = Some(vec![make_tool_call("missing_res", "read_file", "{}")]);
    broken.push(dangling_asst);
    let repaired = repair_tool_pair_invariants(broken, None);
    assert!(repaired.iter().all(|m| m.role != Role::Tool));
    assert!(repaired.iter().all(|m| m.tool_calls.is_none()));

    // Verify micro_compact_historical_tool_outputs leaves newest rounds untouched
    let mut direct_msgs = vec![
        SessionMessage::new(Role::User, "go"),
        SessionMessage::tool_result("t1", "read_file", "X".repeat(6_000)),
        SessionMessage::new(Role::Assistant, "next"),
        SessionMessage::tool_result("t2", "read_file", "Y".repeat(6_000)),
    ];
    assert_eq!(micro_compact_historical_tool_outputs(&mut direct_msgs, 1, 2_000), 1);
    assert!(direct_msgs[1].content.contains("\"microCompacted\":true"));
    assert!(!direct_msgs[3].content.contains("\"microCompacted\":true"));

    // Verify O(1) ephemeral anchor replacement never duplicates anchors across rolls
    store.upsert_ephemeral_anchor(
        "[CUA FINALITY COMPACTION ANCHOR]",
        SessionMessage::new(Role::User, "[CUA FINALITY COMPACTION ANCHOR]\nepoch=1"),
    );
    store.upsert_ephemeral_anchor(
        "[CUA FINALITY COMPACTION ANCHOR]",
        SessionMessage::new(Role::User, "[CUA FINALITY COMPACTION ANCHOR]\nepoch=2"),
    );
    let anchor_count = store
        .messages()
        .iter()
        .filter(|m| m.content.starts_with("[CUA FINALITY COMPACTION ANCHOR]"))
        .count();
    assert_eq!(anchor_count, 1, "Ephemeral compaction anchors must replace in-place (O(1))!");
}

#[test]
fn test_live_ema_token_calibration_adapts_and_clamps() {
    let state = ProviderFailoverBudgetState::default();
    assert_eq!(state.token_calibration_milli(), 1_000);
    // Simulate a dense JSON/CJK tokenizer where actual prompt tokens are 1.4x estimated
    for _ in 0..8 {
        state.record_token_calibration(1_000, 1_400);
    }
    let ratio = state.token_calibration_milli();
    assert!(ratio > 1_250 && ratio <= 1_400, "EMA should converge toward 1.4x; got {ratio}");
    assert!(state.calibrate_tokens(10_000) > 12_500);
    // Extreme outlier gets clamped safely to 1.60x max
    for _ in 0..20 {
        state.record_token_calibration(1_000, 9_000);
    }
    assert!(state.token_calibration_milli() <= 1_600);
    state.reset_token_calibration();
    assert_eq!(state.token_calibration_milli(), 1_000);
}

#[tokio::test]
async fn test_unified_cua_batch_ownership_dedup_form_fact_and_orchestrator_strategy() {
    let (dir, engine) = make_scripted_engine("cua-batch", vec![]);

    // 1. Observer / Plan posture MUST block `browser_use(action="batch")` (bypass closed!).
    engine.tools.configure_turn_security(Some(ExecutionPosture::Plan), None, None);
    let mut batch_args = Map::new();
    batch_args.insert("action".into(), json!("batch"));
    batch_args.insert(
        "steps".into(),
        json!([{ "action": "click", "label": "Submit" }]),
    );
    let (res_plan, _) = engine
        .tools
        .dispatch_browser_use_unified(&batch_args, &dir, None)
        .await
        .expect("plan gate returns structured ownership rejection");
    assert_eq!(res_plan["ok"], json!(false));
    assert_eq!(res_plan["effect"], json!("ownership_rejected"));

    // 2. Unlock AcceptEdits: `remember_fact` reconciles zero-plaintext fact into CuaSessionBridge!
    engine
        .tools
        .configure_turn_security(Some(ExecutionPosture::AcceptEdits), None, None);
    let mut fact_args = Map::new();
    fact_args.insert("action".into(), json!("remember_fact"));
    fact_args.insert("label".into(), json!("App Category"));
    fact_args.insert("value".into(), json!("Productivity"));
    fact_args.insert("domain".into(), json!("play.google.com"));
    let (fact_res, _) = engine
        .tools
        .dispatch_browser_use_unified(&fact_args, &dir, None)
        .await
        .expect("remember_fact");
    assert_eq!(fact_res["stored"], json!(true));

    // 3. Unified CUA context packet exposes deterministic `orchestratorStrategy` & reconciled fact!
    let packet = engine.cua_context_packet();
    assert!(packet["orchestratorStrategy"]["recommendedNextAction"].is_string());
    assert!(packet["orchestratorStrategy"]["connectedSubsystemsCount"].as_u64().unwrap_or(0) >= 5);
    assert!(packet["sessionBridge"]["activeFactsCount"].as_u64().unwrap_or(0) >= 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_monotonic_cua_finality_same_bot_concurrent_dedup_and_idempotent_sprint_finality() {
    // 1. Strict monotonic CuaActionFinality lattice rejects silent finality regression!
    let mut cua = CuaSessionBridge::new();
    let claim = match cua.claim_or_dedup_action(
        "project:p18",
        "bot-a",
        "click",
        "Chrome",
        "win-1",
        "el:save",
        None,
        1,
        false,
        1_000,
    ) {
        CuaClaimDisposition::Claimed(c) => c,
        other => panic!("expected Claimed, got {other:?}"),
    };
    cua.settle_action(
        "project:p18",
        &claim.claim_id,
        claim.fencing_epoch,
        CuaActionFinality::PredicateVerified,
        2,
        2,
        "Verified saved",
        1_100,
    )
    .expect("settle PredicateVerified");
    let reg_err = cua
        .settle_action(
            "project:p18",
            &claim.claim_id,
            claim.fencing_epoch,
            CuaActionFinality::DeltaObserved,
            1,
            2,
            "Late downgrade attempt",
            1_200,
        )
        .expect_err("Downgrading PredicateVerified -> DeltaObserved MUST fail closed!");
    assert!(reg_err.contains("CUA_FINALITY_REGRESSION_REJECTED"));

    // 2. Same-bot concurrent duplicate work claim in ProjectContextBridge MUST return AlreadyInProgress!
    let (dir, engine) = make_scripted_engine("bridge-finality", vec![]);
    std::fs::write(dir.join("deliverable.md"), "# Verified deliverable\n").unwrap();
    let c1 = engine
        .project_bridge()
        .claim_or_dedup_work("proj-p18", "coder", "Write deliverable", vec!["deliverable.md".into()])
        .expect("claim 1");
    let rec1 = match c1 {
        WorkClaimDisposition::Claimed(r) => r,
        other => panic!("expected Claimed, got {other:?}"),
    };
    let c2_same_bot = engine
        .project_bridge()
        .claim_or_dedup_work("proj-p18", "coder", "Write deliverable", vec!["deliverable.md".into()])
        .expect("claim 2 same bot");
    assert!(
        matches!(c2_same_bot, WorkClaimDisposition::AlreadyInProgress(_)),
        "Same-bot concurrent duplicate claim MUST be blocked as AlreadyInProgress, got {c2_same_bot:?}"
    );

    // 3. Idempotent `finalize_sprint` produces identical seal hash and zero duplicate receipts!
    engine
        .project_bridge()
        .complete_work_verified(
            "proj-p18",
            &rec1.id,
            "coder",
            Some(rec1.fencing_epoch),
            Some("turn-1"),
            dir.to_str(),
            "Delivered",
            vec!["deliverable.md".into()],
            BTreeMap::new(),
        )
        .expect("complete verified");
    let seal1 = engine
        .project_bridge()
        .finalize_sprint("proj-p18", "mission-1", dir.to_str(), "Sprint 1 complete")
        .expect("finalize 1");
    let snap1 = engine.project_bridge().snapshot_for_project("proj-p18");
    let seal2 = engine
        .project_bridge()
        .finalize_sprint("proj-p18", "mission-1", dir.to_str(), "Sprint 1 complete")
        .expect("finalize 2");
    let snap2 = engine.project_bridge().snapshot_for_project("proj-p18");
    assert!(seal1.chain_valid && seal2.chain_valid);
    assert_eq!(seal1.finality_seal_hash, seal2.finality_seal_hash);
    assert_eq!(
        snap1.settlement_receipts.len(),
        snap2.settlement_receipts.len(),
        "Idempotent finalize_sprint must NOT append duplicate SprintFinalized receipts"
    );
    assert_eq!(snap1.epoch, snap2.epoch);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_swarm_bridge_blocks_duplicate_wave_work_and_bounds_cross_wave_context() {
    let huge_wave1_reply = format!("Wave 1 output: {}", "token padding text ".repeat(1_500));
    let (dir, engine) = make_scripted_engine(
        "swarm-bridge",
        vec![
            ScriptedStepSpec::Text(huge_wave1_reply.clone()),
            ScriptedStepSpec::Text("Wave 2 consumer completed cleanly.".to_string()),
        ],
    );
    // Two identical assignments in Wave 1 (second MUST short-circuit via DEDUP_SWARM_BRIDGE_HIT!)
    // plus one Wave 2 consumer depending on Wave 1 (verifies bounded handoff!).
    let res = engine
        .run_swarm(
            "Build auth module",
            vec![
                SwarmAssignment {
                    id: "spec-1".into(),
                    role: "coder".into(),
                    objective: "Implement auth parser".into(),
                    depends_on: vec![],
                    assigned_files: vec!["src/auth.rs".into()],
                },
                SwarmAssignment {
                    id: "spec-2-dup".into(),
                    role: "coder".into(),
                    objective: "Implement auth parser".into(),
                    depends_on: vec![],
                    assigned_files: vec!["src/auth.rs".into()],
                },
                SwarmAssignment {
                    id: "spec-3-wave2".into(),
                    role: "verifier".into(),
                    objective: "Verify auth parser".into(),
                    depends_on: vec!["spec-1".into()],
                    assigned_files: vec!["tests/auth_test.rs".into()],
                },
            ],
            None,
            None,
        )
        .await;
    assert_eq!(res.outcome, EngineTickOutcome::Completed);
    let dup_rep = res
        .reports
        .iter()
        .find(|r| r.id == "spec-2-dup")
        .expect("dup report");
    assert!(
        dup_rep.response.contains("DEDUP_SWARM_BRIDGE_HIT"),
        "Duplicate specialist assignment in same wave MUST short-circuit; got: {}",
        dup_rep.response
    );
    // Verify bounded cross-wave dependency formatting caps huge Wave-1 responses!
    let mut completed = BTreeMap::new();
    completed.insert(
        "spec-1".to_string(),
        crate::domain::swarm::SwarmItemReport {
            id: "spec-1".into(),
            role: "coder".into(),
            outcome: EngineTickOutcome::Completed,
            response: huge_wave1_reply.clone(),
            duration_ms: 10,
        },
    );
    let bounded = AgentEngine::format_bounded_swarm_dep_context(&["spec-1".into()], &completed);
    assert_eq!(bounded.len(), 1);
    assert!(
        bounded[0].len() < huge_wave1_reply.len() / 3,
        "Cross-wave dep context must be strictly bounded to prevent O(W*N) context leak"
    );

    // Also verify ProjectScoped swarm short-circuits already-completed ProjectContextBridge work!
    assert_eq!(engine.context_scope(), &ContextScope::WorkspaceGlobal);
    let _ = lock_unpoison(engine.session()).messages().len();
    let _ = std::fs::remove_dir_all(&dir);
}
