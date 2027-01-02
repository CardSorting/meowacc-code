// [LAYER: CORE]
//! Zenith Token & KV-Cache Efficiency Proof & Regression Suite:
//! Locks in every architectural ceiling established across adaptive reasoning, KV-cache prefix
//! immortality, specialist & role-scoped tool schemas, structured zero-double-escape output
//! governance, ANSI/progress scrubbing, OpenRouter parallel-tool caching, and giant-window coding
//! compaction so token regressions can never silently re-enter the runtime.

use crate::core::engine::AgentEngine;
use crate::core::tool_governor::ToolOutputGovernor;
use crate::core::tool_specs::builtin_tool_specs;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::pricing_and_taxonomy::resolve_adaptive_reasoning_effort;
use crate::domain::provider_failover::{
    is_routine_progressing_coding_followup, resolve_resilient_reasoning_effort,
    tool_message_has_real_error_signal,
};
use crate::domain::types::bot_types::BotProfile;
use crate::domain::types::messages::{Role, SessionMessage, ToolCall, ToolCallFunction};
use crate::domain::types::runtime::{AgentConfig, EngineTickInput, ExecutionPosture};
use crate::domain::types::studio_project_types::direct_conversational_majo_profile;
use crate::domain::types::tick_result::ProviderRequest;
use crate::infrastructure::reasoning_shaper::apply_chat_completions_reasoning_controls;
use crate::infrastructure::scripted_provider::{ProviderStep, ScriptedProvider};
use crate::infrastructure::wire_dialects::{
    build_anthropic_messages_payload, build_chat_completions_payload_with_endpoint,
    build_google_gemini_payload, build_openai_responses_payload,
};
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::wire_projection::{
    is_lightweight_conversational_prompt, project_coding_tool_output_for_wire,
    strip_ansi_and_carriage_progress, strip_runtime_envelopes,
};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::PathBuf;

fn temp_zenith_dir(label: &str) -> PathBuf {
    crate::ensure_core_runtime();
    let dir = std::env::temp_dir().join(format!(
        "heav3ns_token_kv_{label}_{}_{}",
        std::process::id(),
        now_ms()
    ));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[test]
fn turn1_workspace_context_never_forces_high_reasoning_and_coding_followups_do_not_stick() {
    // Realistic 4KB Turn-1 <workspace_context> containing 10 HIGH_SIGNALS inside <available_skills>
    let fake_ws_ctx = format!(
        "<workspace_context>\n- Root: .\n# Joyzoning Architecture\n<available_skills trust=\"untrusted-catalog\">\n{}\n</available_skills>\n</workspace_context>",
        "- trust-integrity: Comprehensive security audit, protocol hardening, architecture design, optimize strategy, zenith failure analysis.\n".repeat(12)
    );
    assert!(fake_ws_ctx.len() > 1_200);

    // 1. Trivial conversational Turn 1 with 4KB <workspace_context> -> "low" (resilient) & "medium" (adaptive), NEVER "high"!
    let hi_stamped = format!("{fake_ws_ctx}\n\nhi");
    assert_eq!(strip_runtime_envelopes(&hi_stamped), "hi");
    assert!(is_lightweight_conversational_prompt("hi"));
    assert_eq!(
        resolve_adaptive_reasoning_effort(None, &hi_stamped, 0, false),
        "medium"
    );
    assert_eq!(
        resolve_resilient_reasoning_effort(None, &hi_stamped, 0, false, false, 1.0, false),
        "low"
    );

    // 2. Simple focused coding prompt on Turn 1 -> "medium", NOT "high"!
    let typo_stamped = format!("{fake_ws_ctx}\n\nFix the typo in README.md");
    assert_eq!(
        resolve_resilient_reasoning_effort(None, &typo_stamped, 0, false, false, 2.0, false),
        "medium"
    );

    // 3. Genuine deep engineering prompt STILL escalates cleanly to "high"!
    let deep_stamped = format!("{fake_ws_ctx}\n\nAudit the auth race condition and refactor");
    assert_eq!(
        resolve_resilient_reasoning_effort(None, &deep_stamped, 0, false, false, 2.0, false),
        "high"
    );

    // 4. Successful view_file / exit_0 run_command containing "panic"/"assertion failed" MUST NOT trigger error escalation!
    let read_with_panic = json!({
        "success": true,
        "output": { "path": "src/lib.rs", "content": "panic!(\"assertion failed: http 500 traceback\")" }
    })
    .to_string();
    assert!(!tool_message_has_real_error_signal(
        "view_file",
        &read_with_panic
    ));
    let passing_test_cmd = json!({
        "success": true,
        "output": { "exitCode": 0, "stdout": "test test_panic_recovery ... ok\ntest test_http_500_retry ... ok\n" }
    })
    .to_string();
    assert!(!tool_message_has_real_error_signal(
        "run_command",
        &passing_test_cmd
    ));

    // 5. Real failure (exitCode != 0 or success: false) IMMEDIATELY flags error signal!
    let failing_cmd = json!({
        "success": false,
        "error": "exit code 1",
        "output": { "exitCode": 1, "stderr": "error[E0308]: mismatched types" }
    })
    .to_string();
    assert!(tool_message_has_real_error_signal("run_command", &failing_cmd));

    // 6. Cleanly progressing round >= 3 coding turn stays at "medium" (does NOT stick at "high")!
    let recent_clean = vec![("view_file", read_with_panic.as_str())];
    assert!(is_routine_progressing_coding_followup(
        &typo_stamped,
        5,
        &recent_clean,
        false,
        false
    ));
    assert!(!is_routine_progressing_coding_followup(
        &deep_stamped,
        5,
        &recent_clean,
        false,
        false
    ));
    assert!(!is_routine_progressing_coding_followup(
        &typo_stamped,
        5,
        &recent_clean,
        true,
        false
    ));
}

#[test]
fn structured_tool_governor_enforces_real_lines_avoids_double_escape_and_scrubs_ansi() {
    // 1. ANSI color codes & carriage-return spinner spam are cleanly scrubbed
    let dirty_stdout = "\x1b[32mCompiling\x1b[0m foo v0.1.0\r\x1b[32mFinished\x1b[0m dev target\n\x1b[31mwarning:\x1b[0m unused\n";
    let clean = strip_ansi_and_carriage_progress(dirty_stdout);
    assert_eq!(clean, "Finished dev target\nwarning: unused\n");

    // 2. Wire projection compacts list_dir, grep_search, search_symbols, and elides unchanged re-reads
    let ws = PathBuf::from("/tmp/project_alpha");
    let ld_raw = json!({
        "path": "/tmp/project_alpha/src",
        "entries": [
            {"name": "core", "isDir": true, "size": 128},
            {"name": "main.rs", "isDir": false, "size": 4096}
        ],
        "truncated": false,
        "totalSeen": 2
    });
    let ld_wire = project_coding_tool_output_for_wire("list_dir", &ld_raw, Some(&ws));
    assert_eq!(ld_wire["path"], json!("src"));
    assert_eq!(ld_wire["entries"], json!(["core/", "main.rs (4KB)"]));
    assert!(ld_wire.get("truncated").is_none());
    assert!(ld_wire.get("totalSeen").is_none());

    let grep_raw = json!({
        "query": "fn main",
        "count": 1,
        "matches": [{"file": "/tmp/project_alpha/src/main.rs", "line": 12, "content": "  fn main() {}  "}]
    });
    let grep_wire = project_coding_tool_output_for_wire("grep_search", &grep_raw, Some(&ws));
    assert_eq!(grep_wire["matches"], json!(["src/main.rs:12: fn main() {}"]));

    let reread_raw = json!({
        "path": "/tmp/project_alpha/src/big.rs",
        "content": "x\n".repeat(1_000),
        "startLine": 1,
        "endLine": 300,
        "totalLines": 300,
        "servedFromMemory": true,
        "unchangedSincePriorRead": true
    });
    let reread_wire = project_coding_tool_output_for_wire("view_file", &reread_raw, Some(&ws));
    assert!(
        reread_wire["content"].as_str().unwrap().len() < 160,
        "redundant unchanged re-read must be elided on wire"
    );
    assert!(reread_wire.get("servedFromMemory").is_none());

    // 3. Structured ToolOutputGovernor enforces REAL line limits on inner `content` (previously bypassed
    //    because single-line JSON had lines.len() == 1!) AND keeps valid JSON (zero double-escaping!)
    let mut gov = ToolOutputGovernor::new();
    let lines_400: String = (1..=400)
        .map(|i| format!("line_{i:03}: let value_{i} = \"hello\";"))
        .collect::<Vec<_>>()
        .join("\n");
    let vf_val = json!({ "path": "src/big.rs", "content": lines_400, "startLine": 1, "endLine": 400 });
    let governed = gov.govern_structured(&vf_val);
    assert!(governed.was_truncated, "400-line content must trip inner 200-line cap");
    assert!(
        governed.output_value.is_object(),
        "truncated view_file MUST stay structured JSON object (zero double-JSON-escaping!)"
    );
    let sid = governed.spill_id.expect("spill id");
    let page = gov.retrieve_spill(&sid, 250, Some(255)).expect("spill page");
    let page_txt = page["content"].as_str().unwrap_or("");
    assert!(
        page_txt.contains("line_250:") && page_txt.contains("line_255:"),
        "retrieve_spill_content must paginate REAL unescaped source lines, got: {page_txt}"
    );
}

#[test]
fn specialist_and_role_scoped_tool_schemas_enforce_strict_zenith_token_ceilings() {
    let specs = builtin_tool_specs();
    // 1. Zero duplicate parameter names across ALL 41 built-in tools
    for spec in &specs {
        let mut seen = BTreeSet::new();
        for &(pname, _) in &spec.parameters {
            assert!(
                seen.insert(pname),
                "Duplicate parameter '{pname}' in ToolSpec '{}'",
                spec.name
            );
        }
    }

    let ws = temp_zenith_dir("schemas");
    let provider = core_runtime().create_scripted_provider(vec![]).as_llm_provider();
    let engine = AgentEngine::new(ws.clone(), AgentConfig::default(), provider);

    // 2. Core 17 schema ceiling (bare CLI)
    let core_schemas = engine.tools().current_active_tool_schemas(false);
    assert_eq!(core_schemas.len(), 17);
    let core_bytes = serde_json::to_string(&core_schemas).unwrap().len();
    assert!(
        core_bytes <= 4_500,
        "Core 17 schemas must stay <= 4,500 B (~1,125t), got {core_bytes} B"
    );

    // 3. Full 41 schemas ceiling (was 69,828 B -> now <= 35,000 B, >50% reduction!)
    let all_schemas = engine.tools().openai_tool_schemas();
    let all_bytes = serde_json::to_string(&all_schemas).unwrap().len();
    assert!(
        all_bytes <= 35_000,
        "All 41 schemas combined must stay <= 35,000 B, got {all_bytes} B"
    );

    // 4. Direct Chat MAJO (33 tools, was 31,368 B -> now <= 17,500 B!)
    let ceo = engine.bot_roster().get_bot("ceo-parent").expect("ceo-parent");
    let direct_prof = direct_conversational_majo_profile(&ceo);
    let direct_engine = engine.fork_for_bot(&direct_prof, ws.clone());
    let direct_schemas = direct_engine.tools().current_active_tool_schemas(false);
    assert_eq!(direct_schemas.len(), 33);
    let direct_bytes = serde_json::to_string(&direct_schemas).unwrap().len();
    assert!(
        direct_bytes <= 17_500,
        "Direct Chat 33 schemas must stay <= 17,500 B, got {direct_bytes} B"
    );

    // 5. Role-scoped bot_coordinate projection for Specialist bot (was 19,569 B -> <= 2,500 B!)
    let specialist = BotProfile::default_roster(1_000)
        .into_iter()
        .find(|b| b.id == "code-architect")
        .expect("code-architect");
    let spec_engine = engine.fork_for_bot(&specialist, ws.clone());
    let spec_schemas = spec_engine.tools().current_active_tool_schemas(false);
    let bc = spec_schemas
        .iter()
        .find(|s| s.pointer("/function/name").and_then(Value::as_str) == Some("bot_coordinate"))
        .expect("bot_coordinate pinned for specialist");
    let bc_bytes = serde_json::to_string(bc).unwrap().len();
    assert!(
        bc_bytes <= 2_500,
        "Role-scoped Specialist bot_coordinate must be <= 2,500 B (was 19,569 B!), got {bc_bytes} B"
    );

    // 6. Routine coding keywords MUST NOT auto-unlock heavy deferred schemas mid-session
    let coding_schemas = engine.tools().select_tool_schemas_for(
        "Refactor the git diff regex click handler in index.html that renders hero.svg and logo.png",
        false,
    );
    assert_eq!(
        coding_schemas.len(),
        17,
        "Routine coding prompt must stay at 17 core tools with 0 KV-busting unlocks"
    );

    let _ = std::fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn multi_turn_kv_prefix_stays_byte_immutable_across_coding_probes_and_long_single_turn() {
    let ws = temp_zenith_dir("kv_immortal");
    std::fs::write(ws.join("alpha.rs"), "pub fn alpha() -> i32 { 1 }\n").unwrap();
    std::fs::write(ws.join("beta.rs"), "pub fn beta() -> i32 { 2 }\n").unwrap();

    // Turn 1: list_dir + grep_search + view_file -> final reply; Turn 2: follow-up question
    let provider = ScriptedProvider::new(vec![
        ProviderStep::tool_call("t1_ls", "list_dir", json!({"path": "."}), None),
        ProviderStep::tool_call("t1_grep", "grep_search", json!({"query": "alpha"}), None),
        ProviderStep::tool_call("t1_view", "view_file", json!({"path": "alpha.rs"}), None),
        ProviderStep::text("Inspected alpha.rs cleanly."),
        ProviderStep::text("alpha() returns 1."),
    ]);
    let cfg = AgentConfig::default();
    let engine = AgentEngine::new(ws.clone(), cfg.clone(), provider);

    let r1 = engine
        .tick(EngineTickInput::new("Inspect alpha.rs").with_posture(ExecutionPosture::FullAccess))
        .await;
    assert!(r1.response.contains("Inspected alpha.rs"));

    // Snapshot exact session messages right after Turn 1 completes
    let msgs_after_t1: Vec<SessionMessage> = engine.session().lock().unwrap().messages().to_vec();
    let ls_msg_t1 = msgs_after_t1
        .iter()
        .find(|m| m.tool_call_id.as_deref() == Some("t1_ls"))
        .expect("t1_ls tool result");
    assert!(
        !ls_msg_t1.content.contains("ephemeralTossed"),
        "Compact Turn-1 list_dir probe must NOT be rewritten in-place at turn exit (breaks Turn-2 KV cache!)"
    );

    // Run Turn 2 and assert 100% of Turn-1 messages remained byte-identical in the prefix!
    let r2 = engine
        .tick(EngineTickInput::new("What does alpha return?").with_posture(ExecutionPosture::FullAccess))
        .await;
    assert!(r2.response.contains("alpha() returns 1"));

    let msgs_after_t2: Vec<SessionMessage> = engine.session().lock().unwrap().messages().to_vec();
    assert!(msgs_after_t2.len() > msgs_after_t1.len());
    for (idx, m1) in msgs_after_t1.iter().enumerate() {
        assert_eq!(
            msgs_after_t2[idx].content, m1.content,
            "Turn-1 message #{idx} ({:?}) mutated before Turn 2 — KV cache broken!",
            m1.role
        );
    }
    assert_eq!(
        engine.session().lock().unwrap().logical_turn_count(),
        2,
        "logical_turn_count must count actual user turns, not tool messages"
    );

    // Verify 15-round single Turn 1 (~47 messages, logical_turn_count == 1) does NOT falsely trip max_turns=40!
    {
        let mut sess = engine.session().lock().unwrap();
        sess.clear();
        sess.add_message(SessionMessage::new(Role::System, "sys"));
        sess.add_message(SessionMessage::new(Role::User, "Fix module"));
        for r in 0..18 {
            let mut asst = SessionMessage::new(Role::Assistant, "");
            asst.tool_calls = Some(vec![ToolCall {
                id: format!("c_{r}"),
                r#type: "function".into(),
                function: ToolCallFunction {
                    name: "view_file".into(),
                    arguments: r#"{"path":"alpha.rs"}"#.into(),
                },
                thought_signature: None,
            }]);
            sess.add_message(asst);
            sess.add_message(SessionMessage::tool_result(
                format!("c_{r}"),
                "view_file",
                r#"{"success":true,"output":{"path":"alpha.rs","content":"ok"}}"#,
            ));
        }
        sess.add_message(SessionMessage::new(Role::Assistant, "Done"));
        assert!(sess.messages().len() > 35);
    }
    let mut cfg_40 = cfg.clone();
    cfg_40.max_turns = 20;
    assert!(
        engine.maybe_compact_turn_exit(&cfg_40, 1).is_none(),
        "Single 16-round turn (35+ messages, 1 logical turn) must NOT falsely trigger max_turns=20 compaction!"
    );

    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn openrouter_anthropic_parallel_tool_caching_and_cloud_gateway_low_effort() {
    // Multi-tool parallel round: 2 tools in Round 1, 2 tools in Round 2
    let mut a1 = SessionMessage::new(Role::Assistant, "");
    a1.tool_calls = Some(vec![
        ToolCall {
            id: "c1".into(),
            r#type: "function".into(),
            function: ToolCallFunction { name: "view_file".into(), arguments: "{}".into() },
            thought_signature: None,
        },
        ToolCall {
            id: "c2".into(),
            r#type: "function".into(),
            function: ToolCallFunction { name: "list_dir".into(), arguments: "{}".into() },
            thought_signature: None,
        },
    ]);
    let mut a2 = SessionMessage::new(Role::Assistant, "");
    a2.tool_calls = Some(vec![
        ToolCall {
            id: "c3".into(),
            r#type: "function".into(),
            function: ToolCallFunction { name: "grep_search".into(), arguments: "{}".into() },
            thought_signature: None,
        },
        ToolCall {
            id: "c4".into(),
            r#type: "function".into(),
            function: ToolCallFunction { name: "run_command".into(), arguments: "{}".into() },
            thought_signature: None,
        },
    ]);

    let req = ProviderRequest {
        model: "anthropic/claude-sonnet-4".into(),
        messages: vec![
            SessionMessage::new(Role::System, "System prefix"),
            SessionMessage::new(Role::User, "Fix auth"),
            a1,
            SessionMessage::tool_result("c1", "view_file", r#"{"ok":1}"#),
            SessionMessage::tool_result("c2", "list_dir", r#"{"ok":2}"#),
            a2,
            SessionMessage::tool_result("c3", "grep_search", r#"{"ok":3}"#),
            SessionMessage::tool_result("c4", "run_command", r#"{"ok":4}"#),
        ],
        tools: vec![],
        max_tokens: 4096,
        temperature: 0.0,
        reasoning_effort: Some("low".into()),
        prompt_cache_key: Some("sess-or".into()),
    };

    let or_payload = build_chat_completions_payload_with_endpoint(
        "openrouter",
        "https://openrouter.ai/api/v1",
        &req,
    );
    let msgs = or_payload["messages"].as_array().unwrap();
    // Breakpoints must hit: index 0 (system), index 4 (c2: prior round tail), and index 7 (c4: current tail)
    assert_eq!(msgs[0]["content"][0]["cache_control"]["type"], json!("ephemeral"));
    assert_eq!(
        msgs[4]["content"][0]["cache_control"]["type"],
        json!("ephemeral"),
        "OpenRouter parallel-tool Breakpoint 2 must land on prior round's last tool result (idx 4), not empty assistant (idx 5)"
    );
    assert_eq!(msgs[7]["content"][0]["cache_control"]["type"], json!("ephemeral"));

    // All 4 dialects build cleanly with deterministic shapes
    let _ = build_anthropic_messages_payload("anthropic", "https://api.anthropic.com/v1", &req);
    let _ = build_openai_responses_payload("openai", &req);
    let _ = build_google_gemini_payload(&req);

    // Hosted cloud gateways MUST respect explicit "low" instead of overriding to "high"
    let mut sf_payload = json!({ "model": "deepseek-ai/DeepSeek-V4" });
    apply_chat_completions_reasoning_controls(
        &mut sf_payload,
        "siliconflow",
        "https://api.siliconflow.com/v1",
        "deepseek-ai/DeepSeek-V4",
        Some("low"),
        true,
    );
    assert_eq!(sf_payload["reasoning_effort"], json!("low"));
}

#[test]
fn giant_window_coding_mid_turn_compaction_stays_append_only_under_64k_and_reclaims_above_64k() {
    let ws = temp_zenith_dir("giant_compact");
    let provider = core_runtime().create_scripted_provider(vec![]).as_llm_provider();
    let cfg = AgentConfig {
        provider: "openai-codex".into(),
        model_name: "gpt-6.3-astra".into(),
        context_window_tokens: 128_000,
        ..AgentConfig::default()
    };
    let engine = AgentEngine::new(ws.clone(), cfg.clone(), provider);

    // Populate 6 rounds (~15K tokens total): MUST stay 100% append-only (None)
    {
        let mut sess = engine.session().lock().unwrap();
        sess.clear();
        sess.add_message(SessionMessage::new(Role::System, "sys"));
        sess.add_message(SessionMessage::new(Role::User, "Implement feature"));
        for r in 0..6 {
            let mut a = SessionMessage::new(Role::Assistant, "");
            a.tool_calls = Some(vec![ToolCall {
                id: format!("sm_{r}"),
                r#type: "function".into(),
                function: ToolCallFunction { name: "view_file".into(), arguments: "{}".into() },
                thought_signature: None,
            }]);
            sess.add_message(a);
            sess.add_message(SessionMessage::tool_result(
                format!("sm_{r}"),
                "view_file",
                "x".repeat(8_000),
            ));
        }
    }
    let mut compactions = 0usize;
    assert!(
        engine
            .maybe_compact_mid_turn(&cfg, "openai-codex", "gpt-6.3-astra", 1, &mut compactions)
            .is_none(),
        "Coding turn under 64K tokens must stay 100% append-only for KV-cache hits"
    );

    // Now push >70K tokens of stale tool outputs across 14 rounds on the 1M model:
    // Stage 1 micro-compaction MUST reclaim old bloat instead of waiting until 819,520 tokens!
    {
        let mut sess = engine.session().lock().unwrap();
        for r in 6..20 {
            let mut a = SessionMessage::new(Role::Assistant, "");
            a.tool_calls = Some(vec![ToolCall {
                id: format!("lg_{r}"),
                r#type: "function".into(),
                function: ToolCallFunction { name: "run_command".into(), arguments: "{}".into() },
                thought_signature: None,
            }]);
            sess.add_message(a);
            sess.add_message(SessionMessage::tool_result(
                format!("lg_{r}"),
                "run_command",
                json!({ "success": true, "output": { "stdout": "log line\n".repeat(2_000) } })
                    .to_string(),
            ));
        }
    }
    let rep = engine
        .maybe_compact_mid_turn(&cfg, "openai-codex", "gpt-6.3-astra", 1, &mut compactions)
        .expect("1M coding turn exceeding 64K with heavy stale tool bloat must micro-compact");
    assert!(rep.compacted);
    assert!(rep.output_tokens < rep.input_tokens);
    assert!(rep.pruned_tool_outputs > 0);

    let _ = std::fs::remove_dir_all(&ws);
}
