// [LAYER: CORE]
//! Deterministic proofs for the Sovereign Trinity Constitution & Native Vault (`G103`–`G110`):
//! - `G103`: Separation of Powers (`ARBITER_TRUTH_ROLE_REQUIRED`, `PM_LAW_ROLE_REQUIRED`) + role-pinned native toolsets
//! - `G104`: Arbiter Disaster Recovery Chief (`dr_snapshot`, `dr_status`, `dr_scrub`, `dr_recover`, `dr_containment`)
//! - `G105`: Arbiter Rewind Chief & Undo Dungeon Master across specialist mutations (shared `TransactionJournal` + `WorkspaceSnapshotCas`)
//! - `G106`: Arbiter Ledger Guardian (`ledger_audit` cross-checking Handoff Ledger + Phases + Blackboard + TITAN-FIREWALL + ActionJournal)
//! - `G107`: Arbiter emergency rogue bot freeze (`firewall_freeze_bot`, self-freeze denied)
//! - `G108`: PM Creator of Laws through Documentation (`pm_codify_law`).

use crate::core::bot_runtime_pool::BotRuntimePool;
use crate::core::engine::AgentEngine;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::memory::MemoryStore;
use crate::domain::types::autopilot_types::{
    AutopilotMissionStatus, DEFAULT_ARBITER_BOT_ID, DEFAULT_CEO_BOT_ID, DEFAULT_PM_BOT_ID,
};
use crate::domain::types::runtime::AgentConfig;
use crate::domain::types::tool_schedule::ScheduledToolCall;
use crate::ExecutionAuthorityLevel;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

fn temp_vault_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "heav3ns_vault_{tag}_{}_{}",
        std::process::id(),
        crate::plumbing::hash_and_math::now_ms()
    ));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).expect("create temp dir");
    p
}

fn make_vault_engine(ws: PathBuf) -> Arc<AgentEngine> {
    crate::ensure_core_runtime();
    let rt = core_runtime();
    let provider = rt.create_scripted_provider(vec![]).as_llm_provider();
    let memory = Arc::new(Mutex::new(MemoryStore::new()));
    let tools = Arc::new(ToolRegistry::with_runtime(Arc::clone(&memory), rt.as_ref()));
    Arc::new(AgentEngine::with_shared_substrate(
        ws,
        AgentConfig::default(),
        provider,
        memory,
        tools,
    ))
}

async fn run_coord(eng: &AgentEngine, ws: &std::path::Path, id: &str, args: Value) -> (bool, Value, Option<String>) {
    let rec = eng
        .tools
        .execute_single(
            &ScheduledToolCall {
                id: id.to_string(),
                name: "bot_coordinate".to_string(),
                args,
            },
            ws,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    (rec.success, rec.output, rec.error)
}

#[tokio::test]
async fn g103_g108_separation_of_powers_pinned_toolsets_and_pm_codify_law() {
    let ws = temp_vault_dir("g103_108");
    let engine = make_vault_engine(ws.clone());
    let pool = BotRuntimePool::new(Arc::clone(&engine));

    let ceo = pool.engine_for_bot(&engine.bot_roster().get_bot(DEFAULT_CEO_BOT_ID).unwrap());
    let pm = pool.engine_for_bot(&engine.bot_roster().get_bot(DEFAULT_PM_BOT_ID).unwrap());
    let arbiter = pool.engine_for_bot(&engine.bot_roster().get_bot(DEFAULT_ARBITER_BOT_ID).unwrap());
    let spec = pool.engine_for_bot(&engine.bot_roster().get_bot("code-architect").unwrap());

    // G103a: Each branch of the Sovereign Trinity gets its tailored pinned native toolset; solo chat stays 17!
    assert_eq!(engine.tools.select_tool_schemas_for("hi", false).len(), 17);
    let ceo_tools: Vec<String> = ceo
        .tools
        .select_tool_schemas_for("status", false)
        .iter()
        .filter_map(|v| v["function"]["name"].as_str().map(str::to_string))
        .collect();
    assert!(ceo_tools.iter().any(|t| t == "engage_swarm"));
    assert!(ceo_tools.iter().any(|t| t == "computer_use"));
    assert!(ceo_tools.iter().any(|t| t == "bot_coordinate"));

    // G103b: CEO & PM CANNOT invoke Arbiter Truth/DR/Rewind/Freeze mutating controls!
    let (ok_ceo_dr, _, err_ceo_dr) = run_coord(
        &ceo,
        &ws,
        "ceo-dr",
        json!({ "action": "dr_scrub" }),
    )
    .await;
    assert!(!ok_ceo_dr);
    assert!(err_ceo_dr.as_deref().unwrap_or("").contains("ARBITER_TRUTH_ROLE_REQUIRED"));

    let (ok_pm_undo, _, err_pm_undo) = run_coord(
        &pm,
        &ws,
        "pm-undo",
        json!({ "action": "rewind_undo" }),
    )
    .await;
    assert!(!ok_pm_undo);
    assert!(err_pm_undo.as_deref().unwrap_or("").contains("ARBITER_TRUTH_ROLE_REQUIRED"));

    // G103c: Arbiter & Specialists CANNOT codify PM documentation laws!
    let (ok_arb_law, _, err_arb_law) = run_coord(
        &arbiter,
        &ws,
        "arb-law",
        json!({ "action": "pm_codify_law", "lawId": "LAW-X", "lawText": "Arbiter tries legislating" }),
    )
    .await;
    assert!(!ok_arb_law);
    assert!(err_arb_law.as_deref().unwrap_or("").contains("PM_LAW_ROLE_REQUIRED"));

    let (ok_spec_law, _, err_spec_law) = run_coord(
        &spec,
        &ws,
        "spec-law",
        json!({ "action": "pm_codify_law", "lawId": "LAW-Y", "lawText": "Specialist tries legislating" }),
    )
    .await;
    assert!(!ok_spec_law);
    assert!(err_spec_law.as_deref().unwrap_or("").contains("PM_LAW_ROLE_REQUIRED"));

    // G108: Project Manager (Creator of Laws) codifies binding documentation law onto Blackboard!
    let (ok_pm_law, out_pm_law, err_pm_law) = run_coord(
        &pm,
        &ws,
        "pm-law",
        json!({
            "action": "pm_codify_law",
            "lawId": "ADR-099",
            "lawText": "All domain adapters must implement an I<Name> trait with zero I/O in src/domain/.",
            "files": ["docs/CONSTITUTION.md"]
        }),
    )
    .await;
    assert!(ok_pm_law, "pm_codify_law failed: {err_pm_law:?}");
    assert_eq!(out_pm_law["lawId"], json!("ADR-099"));
    assert!(out_pm_law["lawDigest"].as_str().unwrap_or("").len() == 64);
    assert!(engine
        .blackboard()
        .snapshot()
        .contracts
        .iter()
        .any(|c| c.title.contains("ADR-099")));
    let _ = fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn g104_g105_g106_g107_arbiter_dr_cross_bot_rewind_cas_ledger_guardian_and_freeze() {
    let ws = temp_vault_dir("g104_107");
    let state_file = crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir(&ws)
        .join("critical_state.json");
    fs::create_dir_all(state_file.parent().unwrap()).unwrap();
    fs::write(&state_file, "{\"ledger\":\"v1-clean\"}\n").unwrap();

    let engine = make_vault_engine(ws.clone());
    let (mission, _) = engine
        .autopilot()
        .start_mission("Verify Arbiter DR, Rewind Chief & Ledger Guardian", None, Some(4))
        .expect("start mission");

    let pool = BotRuntimePool::new(Arc::clone(&engine));
    let arbiter = pool.engine_for_bot(&engine.bot_roster().get_bot(DEFAULT_ARBITER_BOT_ID).unwrap());
    let spec = pool.engine_for_bot(&engine.bot_roster().get_bot("code-architect").unwrap());

    // G104: Arbiter Disaster Recovery Chief -> snapshot, scrub, corrupt, recover, containment!
    let (ok_snap, snap_out, err_snap) = run_coord(
        &arbiter,
        &ws,
        "dr-snap",
        json!({
            "action": "dr_snapshot",
            "sourcePath": ".heav3ns/critical_state.json",
            "tier": "pre_migration",
            "reason": "Pre-mission baseline DR snapshot"
        }),
    )
    .await;
    assert!(ok_snap, "dr_snapshot failed: {err_snap:?}");
    let snap_key = snap_out["snapshot"]["snapshotKey"].as_str().unwrap().to_string();

    let (ok_scrub, _, err_scrub) = run_coord(&arbiter, &ws, "dr-scrub", json!({ "action": "dr_scrub" })).await;
    assert!(ok_scrub, "dr_scrub failed: {err_scrub:?}");

    // Simulate corruption on disk -> Arbiter recovers exact verified bytes!
    fs::write(&state_file, "CORRUPTED_GARBAGE").unwrap();
    let (ok_rec, _, err_rec) = run_coord(
        &arbiter,
        &ws,
        "dr-rec",
        json!({ "action": "dr_recover", "snapshotKey": snap_key }),
    )
    .await;
    assert!(ok_rec, "dr_recover failed: {err_rec:?}");
    assert_eq!(fs::read_to_string(&state_file).unwrap(), "{\"ledger\":\"v1-clean\"}\n");

    let (ok_cont, cont_out, _) = run_coord(
        &arbiter,
        &ws,
        "dr-cont",
        json!({ "action": "dr_containment", "safeMode": true }),
    )
    .await;
    assert!(ok_cont);
    assert_eq!(cont_out["containmentPosture"]["safeModeActive"], json!(true));
    let _ = run_coord(&arbiter, &ws, "dr-cont-off", json!({ "action": "dr_containment", "safeMode": false })).await;

    // G105: Arbiter Rewind Chief & Undo Dungeon Master across SPECIALIST mutations + CAS time-travel!
    let (ok_cas1, cas1_out, err_cas1) = run_coord(
        &arbiter,
        &ws,
        "cas-1",
        json!({ "action": "cas_snapshot", "label": "pre_specialist" }),
    )
    .await;
    assert!(ok_cas1, "cas_snapshot failed: {err_cas1:?}");
    let base_cas_id = cas1_out["snapshotId"].as_str().unwrap().to_string();

    // Specialist writes v1 then v2 through its OWN forked engine!
    let w1 = spec
        .tools
        .execute_single(
            &ScheduledToolCall {
                id: "spec-w1".into(),
                name: "write_file".into(),
                args: json!({ "path": "feature.txt", "content": "version-1\n" }),
            },
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(w1.success);

    let (ok_cp, cp_out, _) = run_coord(
        &arbiter,
        &ws,
        "rw-cp",
        json!({ "action": "rewind_checkpoint", "label": "after_v1" }),
    )
    .await;
    assert!(ok_cp);
    let cp_id = cp_out["checkpointId"].as_str().unwrap().to_string();

    let w2 = spec
        .tools
        .execute_single(
            &ScheduledToolCall {
                id: "spec-w2".into(),
                name: "write_file".into(),
                args: json!({ "path": "feature.txt", "content": "version-2-rogue\n" }),
            },
            &ws,
            ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(w2.success);
    assert_eq!(fs::read_to_string(ws.join("feature.txt")).unwrap(), "version-2-rogue\n");

    // Arbiter undoes Specialist's rogue v2 edit -> restores version-1!
    let (ok_undo, _, err_undo) = run_coord(&arbiter, &ws, "rw-undo", json!({ "action": "rewind_undo" })).await;
    assert!(ok_undo, "rewind_undo failed: {err_undo:?}");
    assert_eq!(fs::read_to_string(ws.join("feature.txt")).unwrap(), "version-1\n");

    // Arbiter redoes -> version-2-rogue, then restores named checkpoint `after_v1` -> version-1!
    let (ok_redo, _, _) = run_coord(&arbiter, &ws, "rw-redo", json!({ "action": "rewind_redo" })).await;
    assert!(ok_redo);
    assert_eq!(fs::read_to_string(ws.join("feature.txt")).unwrap(), "version-2-rogue\n");

    let (ok_rest, _, err_rest) = run_coord(
        &arbiter,
        &ws,
        "rw-rest",
        json!({ "action": "rewind_restore", "checkpointId": cp_id }),
    )
    .await;
    assert!(ok_rest, "rewind_restore failed: {err_rest:?}");
    assert_eq!(fs::read_to_string(ws.join("feature.txt")).unwrap(), "version-1\n");

    // Full-workspace CAS diff & time-travel restore back to pre_specialist (removes feature.txt!)
    let (ok_diff, diff_out, _) = run_coord(
        &arbiter,
        &ws,
        "cas-diff",
        json!({ "action": "cas_diff", "baseSnapshotId": base_cas_id }),
    )
    .await;
    assert!(ok_diff);
    assert!(!diff_out["changes"].as_array().unwrap().is_empty());

    let (ok_cas_rest, _, err_cas_rest) = run_coord(
        &arbiter,
        &ws,
        "cas-rest",
        json!({ "action": "cas_restore", "snapshotId": base_cas_id }),
    )
    .await;
    assert!(ok_cas_rest, "cas_restore failed: {err_cas_rest:?}");
    assert!(!ws.join("feature.txt").exists(), "CAS time-travel must remove post-snapshot file");

    let (ok_prune_rw, _, _) = run_coord(&arbiter, &ws, "rw-prune", json!({ "action": "rewind_prune" })).await;
    let (ok_prune_cas, _, _) = run_coord(&arbiter, &ws, "cas-prune", json!({ "action": "cas_prune" })).await;
    assert!(ok_prune_rw && ok_prune_cas);

    // G106 + G107: Arbiter Ledger Guardian catches doc-drift & freezes rogue specialist (cannot freeze self!)
    let (ok_self_frz, _, err_self_frz) = run_coord(
        &arbiter,
        &ws,
        "frz-self",
        json!({ "action": "firewall_freeze_bot", "targetBotId": "arbiter", "reason": "test" }),
    )
    .await;
    assert!(!ok_self_frz);
    assert!(err_self_frz.as_deref().unwrap_or("").contains("ARBITER_SELF_FREEZE_DENIED"));

    let (ok_frz, _, err_frz) = run_coord(
        &arbiter,
        &ws,
        "frz-spec",
        json!({
            "action": "firewall_freeze_bot",
            "targetBotId": "code-architect",
            "reason": "Rogue out-of-scope edits detected by Ledger Guardian"
        }),
    )
    .await;
    assert!(ok_frz, "firewall_freeze_bot failed: {err_frz:?}");
    assert!(engine.tools.titan_firewall.is_bot_frozen("code-architect").is_some());

    let (ok_audit, audit_out, _) = run_coord(
        &arbiter,
        &ws,
        "ledger-audit",
        json!({ "action": "ledger_audit", "missionId": mission.id }),
    )
    .await;
    assert!(ok_audit);
    assert_eq!(audit_out["healthy"], json!(false));
    assert!(audit_out["truthDigest"].as_str().unwrap_or("").len() == 64);
    assert!(audit_out["discrepancies"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d.as_str().unwrap_or("").contains("FROZEN_BOTS_ACTIVE")));
    assert_eq!(
        engine.autopilot().snapshot().missions[0].status,
        AutopilotMissionStatus::AwaitingUserGate
    );
    let _ = fs::remove_dir_all(&ws);
}
