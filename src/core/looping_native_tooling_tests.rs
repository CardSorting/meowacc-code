// [LAYER: CORE]
//! Native Bot Tooling Acceptance Tests for the GEN-3 `looping-engineer` bot (`G140`–`G144`):
//! verifies Round-0 pinned toolset (31 total tools while normal chat stays at 17 / 36 specs),
//! zero-shell diagnostics, full 8-stage native `bot_coordinate` cycle execution, non-circular
//! independent verification handoff to `arbiter`, Knowledge Base search, and Arbiter `ledger_audit`.

use crate::core::arbiter_tooling::LOOPING_ENGINEER_PINNED_TOOLS;
use crate::core::engine::AgentEngine;
use crate::domain::interfaces::runtime_port::{core_runtime, ScriptedStepSpec};
use crate::domain::types::runtime::AgentConfig;
use crate::plumbing::hash_and_math::now_ms;
use serde_json::{json, Map};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static NATIVE_TOOL_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_ws(label: &str) -> PathBuf {
    let n = NATIVE_TOOL_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "heav3ns_looping_tools_{label}_{}_{}",
        std::process::id(),
        n
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src/core")).expect("mkdir src/core");
    dir
}

fn build_engine(ws: &std::path::Path) -> AgentEngine {
    crate::ensure_core_runtime();
    let provider = core_runtime()
        .create_scripted_provider(vec![ScriptedStepSpec::Text("ok".to_string())])
        .as_llm_provider();
    AgentEngine::new(ws.to_path_buf(), AgentConfig::default(), provider)
}

#[tokio::test]
async fn looping_g140_to_g144_native_bot_toolset_diagnostics_and_arbiter_handoff() {
    let ws = temp_ws("native_bot_tools");
    fs::write(ws.join("src/core/sample.rs"), "// [LAYER: CORE]\npub fn hi() {}\n").unwrap();
    let parent = build_engine(&ws);

    // Normal studio-main chat remains untouched at exact 17 core tools / all canonical specs.
    assert_eq!(
        parent.tools.list_specs().len(),
        crate::core::tool_specs::builtin_tool_specs().len()
    );
    assert_eq!(parent.tools.current_active_tool_schemas(false).len(), 17);

    // Fork engine for built-in `looping-engineer` bot: all 14 pinned non-core tools active on Round 0!
    let looping_bot = parent
        .bot_roster()
        .get_bot("looping-engineer")
        .expect("built-in looping-engineer bot");
    let looping_engine = parent.fork_for_bot(&looping_bot, ws.clone());
    let active_names: Vec<String> = looping_engine
        .tools
        .current_active_tool_schemas(false)
        .into_iter()
        .filter_map(|t| t["function"]["name"].as_str().map(String::from))
        .collect();
    for &tool_name in LOOPING_ENGINEER_PINNED_TOOLS {
        assert!(
            active_names.iter().any(|n| n == tool_name),
            "Expected '{tool_name}' pinned on Round 0 for looping-engineer; got {active_names:?}"
        );
    }
    let expected_unique_pinned = 17
        + LOOPING_ENGINEER_PINNED_TOOLS
            .iter()
            .filter(|name| parent.tools.get_spec(name).is_some_and(|s| !s.is_core))
            .count();
    assert_eq!(active_names.len(), expected_unique_pinned);

    let run_coord = |eng: &AgentEngine, payload: serde_json::Value| {
        let mut map = Map::new();
        for (k, v) in payload.as_object().unwrap() {
            map.insert(k.clone(), v.clone());
        }
        eng.tools.dispatch_bot_coordinate(&map, &ws)
    };

    // 1. Compound zero-shell diagnostics (`looping_run_diagnostics`)
    let (diag, is_err) = run_coord(
        &looping_engine,
        json!({ "action": "looping_run_diagnostics" }),
    )
    .expect("diagnostics");
    assert!(!is_err);
    assert_eq!(diag["evidenceLevel"], "E3");
    assert_eq!(diag["loopingStoreIntegrity"]["healthy"], true);

    // 2. Create workstream + record finding + propose cycle via bot_coordinate
    let (ws_res, _) = run_coord(
        &looping_engine,
        json!({
            "action": "looping_create_workstream",
            "workstreamId": "ws-native-1",
            "title": "Native Bot Tooling Proof",
            "objective": "Run full 8-stage cycle via native bot_coordinate",
            "files": ["src/core"],
            "acceptanceCriteria": ["Verified by Arbiter"]
        }),
    )
    .expect("create workstream");
    assert_eq!(ws_res["id"], "ws-native-1");

    let (fnd_res, _) = run_coord(
        &looping_engine,
        json!({
            "action": "looping_record_finding",
            "workstreamId": "ws-native-1",
            "title": "Missing invariant check",
            "category": "correctness",
            "severity": "high",
            "evidenceLevel": "E2",
            "files": ["src/core/sample.rs"]
        }),
    )
    .expect("record finding");
    let fid = fnd_res["id"].as_str().unwrap().to_string();

    let (prop_res, _) = run_coord(
        &looping_engine,
        json!({
            "action": "looping_propose_cycle",
            "workstreamId": "ws-native-1",
            "findingId": fid,
            "summary": "Add strict invariant check in sample.rs",
            "files": ["src/core/sample.rs"],
            "netLinesAdded": 6
        }),
    )
    .expect("propose cycle");
    assert_eq!(prop_res["governance"]["approved"], true);

    // 3. Self-dispatch for independent verification must fail; dispatching to `arbiter` succeeds!
    let self_verify = run_coord(
        &looping_engine,
        json!({
            "action": "looping_request_independent_verification",
            "workstreamId": "ws-native-1",
            "targetBotId": "looping-engineer",
            "summary": "Attempt circular verification"
        }),
    );
    assert!(
        self_verify.is_err()
            && self_verify
                .unwrap_err()
                .contains("LOOPING_CIRCULAR_VERIFICATION_BLOCKED")
    );

    let (req_ver, _) = run_coord(
        &looping_engine,
        json!({
            "action": "looping_request_independent_verification",
            "workstreamId": "ws-native-1",
            "summary": "Verify sample.rs invariant fix",
            "files": ["src/core/sample.rs"]
        }),
    )
    .expect("request independent verification");
    assert_eq!(req_ver["ok"], true);
    assert_eq!(req_ver["verifierBotId"], "arbiter");
    assert_eq!(req_ver["queueName"], "bot.arbiter.headless");

    // 4. Submit independent E4 verification + KB record + KB search
    let (ver_res, _) = run_coord(
        &looping_engine,
        json!({
            "action": "looping_verify_cycle",
            "workstreamId": "ws-native-1",
            "evidenceLevel": "E4",
            "measuredImprovement": 0.85,
            "acceptanceCriteria": ["Verified by Arbiter"],
            "residualRisks": ["None observed in unit scope"],
            "receipts": [{
                "id": "rcpt-native-1",
                "verifierId": "arbiter",
                "implementerId": "looping-engineer",
                "commandOrSuite": "cargo test --lib sample",
                "exitCode": 0,
                "passed": true,
                "regressionDetected": false,
                "observedOutputSummary": "4 passed, 0 failed",
                "workspaceEpoch": 1,
                "executedAtMs": now_ms()
            }]
        }),
    )
    .expect("verify cycle");
    assert_eq!(ver_res["governance"]["approved"], true);
    assert_eq!(ver_res["cycle"]["certifiedEvidenceLevel"], "E4");

    let (kb_rec, _) = run_coord(
        &looping_engine,
        json!({
            "action": "looping_kb_record",
            "kind": "verified_pattern",
            "title": "Boundary invariant guard",
            "summary": "Always enforce domain invariant before persistence",
            "evidenceLevel": "E4",
            "workstreamId": "ws-native-1"
        }),
    )
    .expect("kb record");
    assert_eq!(kb_rec["ok"], true);

    let (kb_search, _) = run_coord(
        &looping_engine,
        json!({
            "action": "looping_kb_search",
            "query": "invariant",
            "kind": "verified_pattern"
        }),
    )
    .expect("kb search");
    assert!(kb_search["matchCount"].as_u64().unwrap_or(0) >= 1);

    // 5. Arbiter's ledger_audit verifies Looping Engineer GLXB v2 SHA-256 manifest too!
    let arbiter_bot = parent.bot_roster().get_bot("arbiter").expect("arbiter");
    let arbiter_engine = parent.fork_for_bot(&arbiter_bot, ws.clone());
    let (ledger, _) = run_coord(&arbiter_engine, json!({ "action": "ledger_audit" }))
        .expect("arbiter ledger_audit");
    assert_eq!(ledger["loopingEngineerIntegrity"]["healthy"], true);

    let _ = fs::remove_dir_all(&ws);
}
