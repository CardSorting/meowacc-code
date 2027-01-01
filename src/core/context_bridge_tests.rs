// [LAYER: CORE]
//! Adversarial tests for the Sovereign Session-Context Bridge, ContextScope isolation,
//! anti-duplicate / anti-triple work gating, warm fingerprint-checked engine reuse, and
//! orphaned bridge / context-pool sweeping.

use crate::core::bot_runtime_pool::BotRuntimePool;
use crate::core::engine::AgentEngine;
use crate::core::studio_project_service::{complete_project_for_mission, launch_project_team, prepare_project_job_bridge, reconcile_project_knowledge, settle_project_job_bridge, settle_project_job_bridge_verified, sweep_touchless_storage};
use crate::domain::interfaces::runtime_port::{core_runtime, ScriptedStepSpec};
use crate::domain::interfaces::IBotJobDispatcher;
use crate::domain::types::context_bridge_ledger_types::{verify_settlement_chain_strict, verify_settlement_receipt_chain, KnowledgeStatus, SettlementReceiptKind, WorkFinality};
use crate::domain::types::context_bridge_types::{BridgeWorkStatus, ContextScope};
use crate::domain::types::context_pool_types::ContextPoolBatchRecord;
use crate::domain::types::messages::SessionMessage;
use crate::domain::types::runtime::{AgentConfig, EngineTickInput, EngineTickOutcome, ExecutionPosture};
use crate::domain::types::studio_project_types::{direct_conversational_majo_profile_for_session, StudioProjectPhase};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use std::path::PathBuf;
use std::sync::Arc;

fn session_messages(engine: &AgentEngine) -> Vec<SessionMessage> {
    lock_unpoison(engine.session()).messages().to_vec()
}

fn make_pool_batch(bot_id: &str, id: &str, content: &str) -> ContextPoolBatchRecord {
    let now = now_ms();
    ContextPoolBatchRecord {
        batch_id: id.to_string(),
        bot_id: bot_id.to_string(),
        mission_id: None,
        kind: "note".to_string(),
        heading: "test".to_string(),
        start_line: 1,
        end_line: 1,
        content: content.to_string(),
        anchors: Vec::new(),
        sha256: format!("sha-{id}"),
        token_estimate: 10,
        pinned: false,
        created_at_ms: now,
        last_accessed_ms: now,
        ttl_ms: 3_600_000,
    }
}

fn make_bridge_engine(label: &str, steps: Vec<ScriptedStepSpec>) -> (PathBuf, Arc<AgentEngine>) {
    let tmp = std::env::temp_dir().join(format!("heav3ns-ctx-bridge-{label}-{}", now_ms()));
    std::fs::create_dir_all(&tmp).expect("temp dir");
    crate::ensure_core_runtime();
    let provider = core_runtime().create_scripted_provider(steps).as_llm_provider();
    let engine = Arc::new(AgentEngine::new(tmp.clone(), AgentConfig::default(), provider));
    (tmp, engine)
}

#[tokio::test]
async fn direct_chat_is_hermetically_isolated_from_global_blackboard_and_project_missions() {
    let (tmp, engine) = make_bridge_engine(
        "direct-iso",
        vec![
            ScriptedStepSpec::Text("Direct reply without any project bleed.".to_string()),
            ScriptedStepSpec::Text("Second direct turn.".to_string()),
        ],
    );
    // Seed global blackboard AND an active Project A mission to simulate a busy workspace.
    let _ = engine.blackboard().post_contract(
        "coder-specialist",
        "contract",
        "Project Alpha Secret API Schema",
        "NEVER leak Project Alpha internal contracts into Direct Chat!",
        vec!["src/alpha_secret.rs".to_string()],
    );
    let proj_a = engine.studio_projects().create_project("Project Alpha", false, None).expect("proj A");
    let mut proposed_a = proj_a.clone();
    proposed_a.phase = StudioProjectPhase::Proposed;
    proposed_a.brief = "Build Alpha Secret SaaS".to_string();
    let _ = engine.studio_projects().update_project(proposed_a);
    let (_launched_a, mission_a, _job_a, _) = launch_project_team(&engine, &proj_a.id, None).expect("launch A");
    assert_eq!(engine.autopilot().snapshot().active_mission_id.as_deref(), Some(mission_a.id.as_str()));
    let pre_bb_epoch = engine.blackboard().current_epoch();

    let direct_sess = engine.studio_projects().create_direct_session("Quick Question").expect("direct sess");
    let base_ceo = engine.bot_roster().get_bot("ceo-parent").expect("ceo-parent");
    let direct_profile = direct_conversational_majo_profile_for_session(
        &base_ceo,
        &direct_sess.thread_key,
        &direct_sess.workspace_path,
    );
    let pool = BotRuntimePool::new(Arc::clone(&engine));
    let direct_engine = pool.engine_for_bot(&direct_profile);
    assert_eq!(
        direct_engine.context_scope(),
        &ContextScope::DirectPrivate { session_key: direct_sess.thread_key.clone() }
    );

    let tick1 = direct_engine
        .tick(EngineTickInput {
            prompt: "What is 2 + 2?".to_string(),
            posture: Some(ExecutionPosture::AcceptEdits),
            ..Default::default()
        })
        .await;
    assert_eq!(tick1.outcome, EngineTickOutcome::Completed);

    // Inspect every message in the Direct Chat session: ZERO blackboard delta, ZERO peer awareness,
    // ZERO Project Alpha bleed!
    let msgs = session_messages(&direct_engine);
    let combined: String = msgs.iter().map(|m| m.content.as_str()).collect::<Vec<_>>().join("\n");
    assert!(!combined.contains("BLACKBOARD DELTA"), "Direct Chat must NEVER receive global blackboard deltas");
    assert!(!combined.contains("Project Alpha Secret API Schema"), "Direct Chat must NEVER receive Project Alpha contracts");
    assert!(!combined.contains("PEER AWARENESS"), "Direct Chat must NEVER receive multi-bot peer awareness hints");

    // Direct Chat tool mutations MUST NOT mutate the global blackboard (blackboard detached).
    direct_engine.tools.record_bot_mutations("write_file", &["notes.txt".to_string()]);
    assert_eq!(
        engine.blackboard().current_epoch(),
        pre_bb_epoch,
        "Direct Chat mutations must NEVER bump global blackboard epoch"
    );

    // Direct Chat persisted context-pool shards MUST have mission_id == None (never tagged with Project A's mission!).
    let direct_batches = engine.context_pool().query_batches(&direct_sess.thread_key, "", 32).unwrap_or_default();
    assert!(
        direct_batches.iter().all(|b| b.mission_id.is_none()),
        "Direct Chat context-pool batches must NEVER be tagged with another project's active mission_id"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn project_context_bridge_isolates_sibling_projects_and_avoids_duplicate_delta_injection() {
    let (tmp, engine) = make_bridge_engine(
        "sibling-iso",
        vec![
            ScriptedStepSpec::Text("Acknowledged Coffee Brand scope.".to_string()),
            ScriptedStepSpec::Text("Coffee follow-up without duplicate bridge dump.".to_string()),
            ScriptedStepSpec::Text("Acknowledged Podcast Series scope.".to_string()),
        ],
    );
    let _ = engine.blackboard().post_contract(
        "ceo-parent",
        "contract",
        "Global Legacy Noise",
        "Unrelated workspace global contract",
        vec!["legacy.txt".to_string()],
    );

    let proj_a = engine.studio_projects().create_project("Coffee Brand", false, None).expect("proj A");
    let proj_b = engine.studio_projects().create_project("Podcast Series", false, None).expect("proj B");

    engine.project_bridge().record_deliberation_summary(
        &proj_a.id,
        "Minimalist specialty coffee brand with Shopify storefront",
        vec!["Use warm espresso palette #2B1B12".to_string()],
    ).expect("record A");
    let claim_a = engine.project_bridge().claim_or_dedup_work(
        &proj_a.id, "designer-1", "Design Coffee Logo", vec!["brand/logo.svg".to_string()],
    ).expect("claim A");
    if let crate::domain::types::context_bridge_types::WorkClaimDisposition::Claimed(rec) = claim_a {
        engine.project_bridge().complete_work(
            &proj_a.id, &rec.id, "designer-1", "Delivered vector coffee logo", vec!["brand/logo.svg".to_string()],
        ).expect("complete A");
    }

    engine.project_bridge().record_deliberation_summary(
        &proj_b.id,
        "Weekly engineering leadership podcast",
        vec!["Target 35-minute episodes on Tuesdays".to_string()],
    ).expect("record B");

    let pool = BotRuntimePool::new(Arc::clone(&engine));

    // Project A Turn 1: sees ONLY Project A's bridge decisions & completed work (ZERO Project B, ZERO global blackboard).
    let prof_a = proj_a.team_builder_bot_profile();
    let eng_a = pool.engine_for_bot(&prof_a);
    assert!(matches!(
        eng_a.context_scope(),
        ContextScope::ProjectScoped { ref project_id, .. } if project_id == &proj_a.id
    ));
    let t_a1 = eng_a.tick(EngineTickInput { prompt: "Let's refine the launch plan".to_string(), posture: Some(ExecutionPosture::Plan), ..Default::default() }).await;
    assert_eq!(t_a1.outcome, EngineTickOutcome::Completed);
    let msgs_a1: String = session_messages(&eng_a).iter().map(|m| m.content.as_str()).collect::<Vec<_>>().join("\n");
    assert!(msgs_a1.contains("PROJECT CONTEXT BRIDGE"), "Project A must receive its own bridge delta");
    assert!(msgs_a1.contains("warm espresso palette"), "Project A must receive its own decisions");
    assert!(msgs_a1.contains("Design Coffee Logo"), "Project A must see its completed work");
    assert!(!msgs_a1.contains("35-minute episodes"), "Project A must NEVER see Project B decisions");
    assert!(!msgs_a1.contains("Global Legacy Noise"), "Project A must NEVER see global blackboard noise");

    // Project A Turn 2 (unchanged bridge epoch): MUST NOT inject a duplicate PROJECT CONTEXT BRIDGE block!
    let bridge_mentions_before = session_messages(&eng_a).iter().filter(|m| m.content.contains("PROJECT CONTEXT BRIDGE")).count();
    let t_a2 = eng_a.tick(EngineTickInput { prompt: "Looks great, what next?".to_string(), posture: Some(ExecutionPosture::Plan), ..Default::default() }).await;
    assert_eq!(t_a2.outcome, EngineTickOutcome::Completed);
    let bridge_mentions_after = session_messages(&eng_a).iter().filter(|m| m.content.contains("PROJECT CONTEXT BRIDGE")).count();
    assert_eq!(bridge_mentions_before, bridge_mentions_after, "Unchanged bridge epoch must NOT duplicate bridge delta (KV-cache safety)");

    // Project B Turn 1: sees ONLY Project B's decisions (ZERO Project A, ZERO global blackboard).
    let prof_b = proj_b.team_builder_bot_profile();
    let eng_b = pool.engine_for_bot(&prof_b);
    let t_b1 = eng_b.tick(EngineTickInput { prompt: "Draft episode 1 outline".to_string(), posture: Some(ExecutionPosture::Plan), ..Default::default() }).await;
    assert_eq!(t_b1.outcome, EngineTickOutcome::Completed);
    let msgs_b1: String = session_messages(&eng_b).iter().map(|m| m.content.as_str()).collect::<Vec<_>>().join("\n");
    assert!(msgs_b1.contains("35-minute episodes"), "Project B must receive its own decisions");
    assert!(!msgs_b1.contains("warm espresso palette"), "Project B must NEVER see Project A decisions");
    assert!(!msgs_b1.contains("Design Coffee Logo"), "Project B must NEVER see Project A deliverables");
    assert!(!msgs_b1.contains("Global Legacy Noise"), "Project B must NEVER see global blackboard noise");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn anti_duplicate_and_anti_triple_work_bridge_gate_and_sprint_continuity() {
    let (tmp, engine) = make_bridge_engine("dedup-gate", vec![]);
    let proj = engine.studio_projects().create_project("Landing Site", false, None).expect("proj");
    let mut prop = proj.clone();
    prop.phase = StudioProjectPhase::Proposed;
    prop.brief = "Ship high-converting landing page".to_string();
    let _ = engine.studio_projects().update_project(prop);
    let (launched, mission, _job, _) = launch_project_team(&engine, &proj.id, None).expect("launch");
    let mid = Some(mission.id.as_str());

    // 1. Specialist 1 claims "Build Landing Page" targeting ["./index.html"].
    let (eff1, claim1) = prepare_project_job_bridge(
        &engine, mid, "coder-1", "Build Landing Page", &["./index.html".to_string()], "Create index.html",
    ).expect("specialist 1 should claim");
    assert_eq!(eff1, "Create index.html");
    let (pid1, rid1, _fence1) = claim1.expect("claim tuple");
    assert_eq!(pid1, launched.id);

    // 2. While Specialist 1 is InProgress, Specialist 2 targeting the same artifact gets a conflict-avoidance notice!
    let (eff2_in_prog, claim2_in_prog) = prepare_project_job_bridge(
        &engine, mid, "coder-2", "Write Homepage HTML", &["index.html".to_string()], "Write index.html",
    ).expect("in-progress overlap returns advisory notice");
    assert!(eff2_in_prog.contains("PROJECT CONTEXT BRIDGE DEDUP NOTICE"));
    assert!(claim2_in_prog.is_none());

    // 3. Specialist 1 writes real deliverables on disk and completes work!
    std::fs::create_dir_all(std::path::Path::new(&launched.workspace_path).join("assets")).expect("assets dir");
    std::fs::write(std::path::Path::new(&launched.workspace_path).join("index.html"), "<h1>Hero</h1>").expect("write index");
    std::fs::write(std::path::Path::new(&launched.workspace_path).join("assets/hero.png"), b"PNGDATA").expect("write hero");
    settle_project_job_bridge(
        &engine, &pid1, &rid1, "coder-1", true, "Shipped responsive hero section",
        vec!["./index.html".to_string(), "assets/hero.png".to_string()],
    );

    // 4. Duplicate work attempt #1 (unscoped normalized title match: "build landing page!" with empty files) -> SHORT-CIRCUITED!
    let dup1 = prepare_project_job_bridge(&engine, mid, "coder-2", "build landing page!", &[], "Redo landing page");
    assert!(dup1.is_err(), "Duplicate title attempt must be short-circuited");
    assert!(dup1.unwrap_err().contains("DEDUP_BRIDGE_HIT"));

    // 5. Triple work attempt #2 (different title, overlapping artifact "assets/hero.png") -> SHORT-CIRCUITED!
    let dup2 = prepare_project_job_bridge(
        &engine, mid, "designer-3", "Generate Hero Banner", &["./assets/hero.png".to_string()], "Make hero.png",
    );
    assert!(dup2.is_err(), "Overlapping artifact attempt must prevent triple work");
    assert!(dup2.unwrap_err().contains("DEDUP_BRIDGE_HIT"));

    // 6. Disjoint artifact ("styles.css") succeeds cleanly, and aborting releases the claim for retry!
    let (_eff4, claim4) = prepare_project_job_bridge(
        &engine, mid, "coder-4", "Build Stylesheet", &["styles.css".to_string()], "Create styles.css",
    ).expect("disjoint artifact must run freely");
    let (pid4, rid4, _fence4) = claim4.expect("claim 4");
    settle_project_job_bridge(&engine, &pid4, &rid4, "coder-4", false, "transient timeout", vec!["styles.css".to_string()]);
    let (_eff5, claim5) = prepare_project_job_bridge(
        &engine, mid, "coder-5", "Build Stylesheet", &["styles.css".to_string()], "Retry styles.css",
    ).expect("aborted claim must be cleanly released for retry");
    assert!(claim5.is_some());

    // 7. Verify dedup savings counter + Sprint 1 completion feeds into Sprint 2 deliberation bridge!
    let snap = engine.project_bridge().snapshot_for_project(&launched.id);
    assert_eq!(snap.dedup_hits_saved, 3, "Expected 1 in-progress + 2 completed dedup hits saved");
    let _ = complete_project_for_mission(&engine, &mission.id, Some("Delivered landing page and hero assets"));
    let post_snap = engine.project_bridge().snapshot_for_project(&launched.id);
    assert!(
        post_snap.deliberation_decisions.iter().any(|d| d.contains("Sprint completed: Delivered landing page")),
        "Sprint completion must persist into project bridge for Sprint 2 continuity"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn bot_runtime_pool_warm_reuses_engine_and_reforks_on_profile_drift() {
    let (tmp, engine) = make_bridge_engine("warm-pool", vec![]);
    let pool = BotRuntimePool::new(Arc::clone(&engine));
    let direct_sess = engine.studio_projects().create_direct_session("Warm Session").expect("sess");
    let base_ceo = engine.bot_roster().get_bot("ceo-parent").expect("ceo");
    let profile = direct_conversational_majo_profile_for_session(
        &base_ceo, &direct_sess.thread_key, &direct_sess.workspace_path,
    );

    let e1 = pool.engine_for_bot(&profile);
    let e2 = pool.engine_for_bot(&profile);
    assert!(Arc::ptr_eq(&e1, &e2), "Identical profile across turns must reuse warm Arc<AgentEngine>");

    // Mutate system_prompt (e.g. phase transition or workspace rename) -> automatic re-fork!
    let mut drifted = profile.clone();
    drifted.system_prompt.push_str("\nPhase updated.");
    let e3 = pool.engine_for_bot(&drifted);
    assert!(!Arc::ptr_eq(&e2, &e3), "Profile fingerprint drift must re-fork cleanly");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn touchless_sweeper_reaps_orphaned_project_bridges_and_context_pools() {
    let (tmp, engine) = make_bridge_engine("bridge-sweep", vec![]);
    let pool = BotRuntimePool::new(Arc::clone(&engine));

    let active_proj = engine.studio_projects().create_project("Active Project", false, None).expect("active proj");
    let active_direct = engine.studio_projects().create_direct_session("Active Chat").expect("active chat");

    // Populate active bridge + orphaned bridge
    engine.project_bridge().record_deliberation_summary(&active_proj.id, "Keep me", vec![]).expect("active bridge");
    engine.project_bridge().record_deliberation_summary("proj-ghost-evicted", "Sweep me", vec![]).expect("orphan bridge");

    // Populate active direct context pool + orphaned direct/project context pools
    let _ = engine.context_pool().ingest_batches(&active_direct.thread_key, vec![make_pool_batch(&active_direct.thread_key, "b1", "active hello")]);
    let _ = engine.context_pool().ingest_batches("direct-ghost-evicted", vec![make_pool_batch("direct-ghost-evicted", "b2", "orphan direct")]);
    let _ = engine.context_pool().ingest_batches("project-proj-ghost-evicted-lead", vec![make_pool_batch("project-proj-ghost-evicted-lead", "b3", "orphan project")]);

    let report = sweep_touchless_storage(&engine, Some(&pool));
    assert!(
        report.get("orphanBridgesRemoved").and_then(|v| v.as_u64()).unwrap_or(0) >= 1,
        "Sweeper must reap orphaned project bridge files: {report}"
    );
    assert!(
        report.get("orphanContextPoolsRemoved").and_then(|v| v.as_u64()).unwrap_or(0) >= 2,
        "Sweeper must reap orphaned direct-* and project-* context pool directories: {report}"
    );

    // Active project bridge and active direct chat shards must remain intact!
    assert_eq!(engine.project_bridge().snapshot_for_project(&active_proj.id).brief, "Keep me");
    assert_eq!(engine.context_pool().pool_status(&active_direct.thread_key).total_batches, 1);
    assert_eq!(engine.context_pool().pool_status("direct-ghost-evicted").total_batches, 0);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn fenced_settlement_rejects_zombie_settlers_and_prose_over_proof_lies() {
    let (tmp, engine) = make_bridge_engine("fenced-settlement", vec![]);
    let proj = engine.studio_projects().create_project("Verified App", false, None).expect("proj");
    let mut prop = proj.clone();
    prop.phase = StudioProjectPhase::Proposed;
    prop.brief = "Ship verified HTML".to_string();
    let _ = engine.studio_projects().update_project(prop);
    let (launched, mission, _job, _) = launch_project_team(&engine, &proj.id, None).expect("launch");
    let mid = Some(mission.id.as_str());

    // 1. Prose-over-proof guard: Specialist 1 claims "Build Index" for ["index.html"] and claims
    //    completion WITHOUT creating index.html on disk -> marked `UnverifiedProse`, MUST NOT block Specialist 2!
    let (_, c1) = prepare_project_job_bridge(&engine, mid, "coder-1", "Build Index", &["index.html".to_string()], "Build it").expect("c1");
    let (pid, rid1, fence1) = c1.expect("claim 1");
    settle_project_job_bridge_verified(
        &engine, &pid, &rid1, Some(fence1), "coder-1", true, Some("turn-prose-1"),
        Some(&launched.workspace_path), "All done!", vec!["index.html".to_string()], std::collections::BTreeMap::new(),
    );
    let after_prose = engine.project_bridge().snapshot_for_project(&pid);
    let rec1 = after_prose.work_records.iter().find(|r| r.id == rid1).expect("rec1");
    assert_eq!(rec1.finality, WorkFinality::UnverifiedProse, "Missing artifact on disk must NOT earn ReceiptVerified");

    // 2. Specialist 2 is NOT falsely blocked by Specialist 1's UnverifiedProse lie!
    let (_, c2) = prepare_project_job_bridge(&engine, mid, "coder-2", "Build Index", &["index.html".to_string()], "Actually build it")
        .expect("UnverifiedProse must NEVER trigger DEDUP_BRIDGE_HIT");
    let (_, rid2, fence2) = c2.expect("claim 2");
    assert!(fence2 > fence1, "Fencing epoch must increase monotonically");

    // 3. Stale fencing epoch rejection: wrong fence MUST fail closed!
    std::fs::write(std::path::Path::new(&launched.workspace_path).join("index.html"), "<h1>Real</h1>").expect("write real index");
    let stale_err = engine.project_bridge().complete_work_verified(
        &pid, &rid2, "coder-2", Some(9999), Some("turn-bad"), Some(&launched.workspace_path),
        "Stale settler", vec!["index.html".to_string()], std::collections::BTreeMap::new(),
    );
    assert!(stale_err.is_err() && stale_err.unwrap_err().contains("STALE_FENCING_EPOCH"));

    // 4. Correct fence settles to `ReceiptVerified` with live SHA-256 hash; zombie double-settle is rejected!
    let settled = engine.project_bridge().complete_work_verified(
        &pid, &rid2, "coder-2", Some(fence2), Some("turn-real-2"), Some(&launched.workspace_path),
        "Built real index.html", vec!["index.html".to_string()], std::collections::BTreeMap::new(),
    ).expect("valid fence succeeds");
    assert_eq!(settled.finality, WorkFinality::ReceiptVerified);
    assert!(settled.artifact_hashes.contains_key("index.html"));

    let zombie_err = engine.project_bridge().complete_work_verified(
        &pid, &rid2, "coder-2", Some(fence2), Some("turn-zombie"), Some(&launched.workspace_path),
        "Zombie overwrite", vec!["index.html".to_string()], std::collections::BTreeMap::new(),
    );
    assert!(zombie_err.is_err() && zombie_err.unwrap_err().contains("STALE_FENCING_EPOCH"));

    // 5. Specialist 3 duplicate attempt is short-circuited AND appends a hash-chained DedupShortCircuited receipt!
    let dup = prepare_project_job_bridge(&engine, mid, "coder-3", "Build Index", &["index.html".to_string()], "Duplicate");
    assert!(dup.is_err() && dup.unwrap_err().contains("DEDUP_BRIDGE_HIT"));
    let final_snap = engine.project_bridge().snapshot_for_project(&pid);
    assert!(engine.project_bridge().verify_settlement_chain(&pid));
    assert!(final_snap.settlement_receipts.iter().any(|r| r.kind == SettlementReceiptKind::DedupShortCircuited && r.canonical_record_id.as_deref() == Some(rid2.as_str())));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn knowledge_reconciliation_supersedes_contradictions_and_detects_disk_drift_and_user_overrides() {
    let (tmp, engine) = make_bridge_engine("knowledge-reconcile", vec![]);
    let proj = engine.studio_projects().create_project("Brand Studio", false, None).expect("proj");
    let ws = std::path::Path::new(&proj.workspace_path);

    // 1. Keyed decision supersession: palette changes from neon -> warm espresso -> old revision MUST be Superseded!
    engine.project_bridge().record_deliberation_summary(&proj.id, "Brand v1", vec!["palette: neon cyberpunk".to_string()]).expect("r1");
    engine.project_bridge().record_deliberation_summary(&proj.id, "Brand v2", vec!["palette: warm espresso minimalist".to_string()]).expect("r2");
    let snap = engine.project_bridge().snapshot_for_project(&proj.id);
    let palette_entries: Vec<_> = snap.knowledge_entries.iter().filter(|e| e.fact_key == "decision:palette").collect();
    assert_eq!(palette_entries.len(), 2);
    assert_eq!(palette_entries[0].status, KnowledgeStatus::Superseded);
    assert_eq!(palette_entries[0].superseded_by_revision, Some(2));
    assert_eq!(palette_entries[1].status, KnowledgeStatus::Active);
    assert_eq!(palette_entries[1].value, "warm espresso minimalist");

    // 2. Specialist writes index.html v1 and settles ReceiptVerified.
    let index_path = ws.join("index.html");
    std::fs::write(&index_path, "<h1>Agent v1</h1>").expect("write v1");
    let claim = engine.project_bridge().claim_or_dedup_work(&proj.id, "coder-1", "Create Landing Page", vec!["index.html".to_string()]).expect("claim");
    let rec = match claim {
        crate::domain::types::context_bridge_types::WorkClaimDisposition::Claimed(r) => r,
        other => panic!("expected Claimed, got {other:?}"),
    };
    engine.project_bridge().complete_work_verified(
        &proj.id, &rec.id, "coder-1", Some(rec.fencing_epoch), Some("turn-1"), Some(&proj.workspace_path),
        "Created index.html", vec!["index.html".to_string()], std::collections::BTreeMap::new(),
    ).expect("settle v1");

    // 3. User manually edits index.html on disk -> reconciler detects UserOverrideDetected & surfaces delta warning!
    std::fs::write(&index_path, "<h1>User Hand-Crafted v2</h1>").expect("user edit");
    let rep_edit = reconcile_project_knowledge(&engine, &proj.id).expect("reconcile edit");
    assert_eq!(rep_edit.user_overrides_detected, 1);
    assert!(rep_edit.chain_valid);
    let (_, delta_after_edit) = engine.project_bridge().format_bridge_delta(&proj.id, "coder-2", 0, 2000).expect("delta");
    assert!(delta_after_edit.contains("USER MODIFIED DELIVERABLES"), "Bridge delta must warn specialists not to overwrite user edits");

    // 4. User deletes index.html on disk -> reconciler transitions deliverable to Stale so specialists can regenerate it!
    std::fs::remove_file(&index_path).expect("delete index.html");
    let rep_del = reconcile_project_knowledge(&engine, &proj.id).expect("reconcile delete");
    assert_eq!(rep_del.stale_artifacts_reopened, 1);
    assert!(rep_del.chain_valid);
    let re_claim = engine.project_bridge().claim_or_dedup_work(&proj.id, "coder-3", "Create Landing Page", vec!["index.html".to_string()]).expect("reclaim");
    assert!(matches!(re_claim, crate::domain::types::context_bridge_types::WorkClaimDisposition::Claimed(_)), "Deleted artifact must re-open for clean regeneration");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn sprint_finality_seal_aborts_lingering_claims_and_detects_tampering() {
    let (tmp, engine) = make_bridge_engine("sprint-finality", vec![]);
    let proj = engine.studio_projects().create_project("Finality App", false, None).expect("proj");
    let mut prop = proj.clone();
    prop.phase = StudioProjectPhase::Proposed;
    prop.brief = "Ship sealed sprint".to_string();
    let _ = engine.studio_projects().update_project(prop);
    let (launched, mission, _job, _) = launch_project_team(&engine, &proj.id, None).expect("launch");
    let mid = Some(mission.id.as_str());

    // Specialist 1 delivers real app.js on disk; Specialist 2 leaves an orphaned InProgress claim.
    std::fs::write(std::path::Path::new(&launched.workspace_path).join("app.js"), "console.log('ok');").expect("write app.js");
    let (_, c1) = prepare_project_job_bridge(&engine, mid, "coder-1", "Build App", &["app.js".to_string()], "Build app.js").expect("c1");
    let (pid, rid1, fence1) = c1.expect("claim 1");
    settle_project_job_bridge_verified(
        &engine, &pid, &rid1, Some(fence1), "coder-1", true, Some("turn-app-1"),
        Some(&launched.workspace_path), "Shipped app.js", vec!["app.js".to_string()], std::collections::BTreeMap::new(),
    );
    let (_, c2) = prepare_project_job_bridge(&engine, mid, "writer-2", "Draft FAQ", &["faq.md".to_string()], "Draft FAQ").expect("c2");
    let (_, rid2, _) = c2.expect("claim 2");

    // Mission closeout seals Sprint finality!
    let _ = complete_project_for_mission(&engine, &mission.id, Some("Sprint 1 delivered app.js"));
    let snap = engine.project_bridge().snapshot_for_project(&pid);
    assert!(snap.finality_seal_hash.as_ref().is_some_and(|h| h.len() == 64), "Sprint finality seal must be a 64-char SHA-256 digest");
    assert!(engine.project_bridge().verify_settlement_chain(&pid), "Settlement receipt chain must verify");
    assert_eq!(snap.work_records.iter().find(|r| r.id == rid1).expect("r1").finality, WorkFinality::Finalized);
    assert_eq!(snap.work_records.iter().find(|r| r.id == rid2).expect("r2").status, BridgeWorkStatus::Superseded);
    assert_eq!(snap.settlement_receipts.last().map(|r| r.kind), Some(SettlementReceiptKind::SprintFinalized));

    // Tamper-evidence proof: mutating any receipt's summary invalidates the cryptographic chain!
    let mut tampered = snap.settlement_receipts.clone();
    tampered[0].summary = "FORGED SUMMARY".to_string();
    assert!(!verify_settlement_receipt_chain(&tampered, &snap.settlement_chain_head), "Tampered receipt chain must fail verification");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn interactive_lead_edit_supersedes_artifact_without_false_user_override_alert() {
    let (tmp, engine) = make_bridge_engine("canonical-latest", vec![]);
    let proj = engine.studio_projects().create_project("Canonical Site", false, None).expect("proj");
    let index_path = std::path::Path::new(&proj.workspace_path).join("index.html");

    // 1. Specialist 1 writes v1 and settles ReceiptVerified.
    std::fs::write(&index_path, "<h1>v1</h1>").expect("v1");
    let claim = engine.project_bridge().claim_or_dedup_work(&proj.id, "coder-1", "Build Index", vec!["index.html".to_string()]).expect("claim");
    let rec = match claim {
        crate::domain::types::context_bridge_types::WorkClaimDisposition::Claimed(r) => r,
        other => panic!("expected Claimed, got {other:?}"),
    };
    engine.project_bridge().complete_work_verified(
        &proj.id, &rec.id, "coder-1", Some(rec.fencing_epoch), Some("turn-1"), Some(&proj.workspace_path),
        "Created v1", vec!["index.html".to_string()], std::collections::BTreeMap::new(),
    ).expect("settle v1");

    // 2. Project Lead legitimately updates index.html to v2 via interactive receipt -> ZERO false user-override!
    let v2 = b"<h1>Lead Updated v2</h1>";
    std::fs::write(&index_path, v2).expect("v2");
    let mut hashes = std::collections::BTreeMap::new();
    hashes.insert("index.html".to_string(), crate::plumbing::titan_firewall::sha256_hex(v2));
    engine.project_bridge().record_interactive_receipt(&proj.id, &proj.thread_key, "turn-lead-2", "Updated heading", hashes).expect("lead receipt");

    let rep_clean = reconcile_project_knowledge(&engine, &proj.id).expect("reconcile clean");
    assert_eq!(rep_clean.user_overrides_detected, 0, "Legitimate Lead edit must NEVER trigger a false user override alert");
    assert!(rep_clean.chain_valid);

    // 3. External user edit to v3 MUST still trigger exactly 1 user override!
    std::fs::write(&index_path, "<h1>User Hand Edit v3</h1>").expect("v3");
    let rep_user = reconcile_project_knowledge(&engine, &proj.id).expect("reconcile user");
    assert_eq!(rep_user.user_overrides_detected, 1, "True external user edit must still be detected accurately");
    assert!(rep_user.chain_valid);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn strict_settlement_chain_rejects_wiped_receipts_tail_gaps_and_genesis_tampering() {
    let (tmp, engine) = make_bridge_engine("strict-chain", vec![]);
    let proj = engine.studio_projects().create_project("Chain Audit", false, None).expect("proj");
    let _ = engine.project_bridge().claim_or_dedup_work(&proj.id, "coder-1", "Task One", vec![]).expect("claim");
    let snap = engine.project_bridge().snapshot_for_project(&proj.id);

    assert!(verify_settlement_chain_strict(&snap.settlement_receipts, &snap.settlement_chain_head, snap.next_receipt_seq));
    // Wiped receipt window while next_receipt_seq > 0 MUST fail!
    assert!(!verify_settlement_chain_strict(&[], "", snap.next_receipt_seq));
    // Tail sequence mismatch MUST fail!
    assert!(!verify_settlement_chain_strict(&snap.settlement_receipts, &snap.settlement_chain_head, snap.next_receipt_seq + 1));
    // Forged genesis prev_hash MUST fail!
    let mut forged = snap.settlement_receipts.clone();
    forged[0].prev_hash = "deadbeef".to_string();
    assert!(!verify_settlement_chain_strict(&forged, &snap.settlement_chain_head, snap.next_receipt_seq));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn warm_engine_receives_incremental_knowledge_delta_on_epoch_advance() {
    let (tmp, engine) = make_bridge_engine("warm-delta", vec![]);
    let proj = engine.studio_projects().create_project("Warm Delta", false, None).expect("proj");

    let ep1 = engine.project_bridge().record_deliberation_summary(&proj.id, "Brief 1", vec!["palette: neon".to_string()]).expect("ep1");
    let (seen_ep1, delta1) = engine.project_bridge().format_bridge_delta(&proj.id, "lead", 0, 1800).expect("delta1");
    assert_eq!(seen_ep1, ep1);
    assert!(delta1.contains("decision:palette=neon"));

    // Supersede decision while engine is warm (since_epoch = ep1) -> incremental delta MUST surface new revision!
    let ep2 = engine.project_bridge().record_deliberation_summary(&proj.id, "Brief 1", vec!["palette: warm espresso".to_string()]).expect("ep2");
    assert!(ep2 > ep1);
    let (seen_ep2, delta2) = engine.project_bridge().format_bridge_delta(&proj.id, "lead", ep1, 1800).expect("warm delta2 must be emitted");
    assert_eq!(seen_ep2, ep2);
    assert!(delta2.contains("decision:palette=warm espresso"), "Warm engine must receive superseded decision delta");
    assert!(!delta2.contains("decision:palette=neon"), "Superseded old fact must not be re-emitted as active");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn pre_enqueue_handoff_gate_blocks_duplicate_and_in_progress_jobs_before_queue() {
    let (tmp, engine) = make_bridge_engine("pre-enqueue-gate", vec![]);
    let proj = engine.studio_projects().create_project("Zero Dup Queue", false, None).expect("proj");
    let mut prop = proj.clone();
    prop.phase = StudioProjectPhase::Proposed;
    prop.brief = "Ship clean API".to_string();
    let _ = engine.studio_projects().update_project(prop);
    let (launched, mission, _job, _) = launch_project_team(&engine, &proj.id, None).expect("launch");

    // 1. Specialist 1 claims "Build API" targeting ["api.rs"].
    let claim = engine.project_bridge().claim_or_dedup_work(&launched.id, "coder-1", "Build API", vec!["api.rs".to_string()]).expect("claim");
    let rec = match claim {
        crate::domain::types::context_bridge_types::WorkClaimDisposition::Claimed(r) => r,
        other => panic!("expected Claimed, got {other:?}"),
    };
    let jobs_before = engine.bot_dispatcher().kanban_snapshot(None, 0, 100, false).cards.len();

    // 2. PM attempts handoff_job while Specialist 1 is InProgress -> blocked BEFORE BroccoliJobQueue!
    let mut args = serde_json::Map::new();
    args.insert("action".to_string(), serde_json::json!("handoff_job"));
    args.insert("targetBotId".to_string(), serde_json::json!("coder-specialist"));
    args.insert("missionId".to_string(), serde_json::json!(mission.id));
    args.insert("title".to_string(), serde_json::json!("Build API"));
    args.insert("prompt".to_string(), serde_json::json!("Implement api.rs"));
    args.insert("files".to_string(), serde_json::json!(["api.rs"]));
    let (in_prog_val, _) = engine.tools.dispatch_bot_coordinate(&args, std::path::Path::new(&launched.workspace_path)).expect("in-prog dedup");
    assert_eq!(in_prog_val["deduplicated"], serde_json::json!(true));
    assert_eq!(in_prog_val["reason"], serde_json::json!("ALREADY_IN_PROGRESS"));
    assert_eq!(engine.bot_dispatcher().kanban_snapshot(None, 0, 100, false).cards.len(), jobs_before, "No duplicate Kanban job may be enqueued");

    // 3. Specialist 1 writes api.rs & settles ReceiptVerified -> PM retry is blocked as ALREADY_COMPLETED!
    std::fs::write(std::path::Path::new(&launched.workspace_path).join("api.rs"), "pub fn ok() {}").expect("write api.rs");
    engine.project_bridge().complete_work_verified(
        &launched.id, &rec.id, "coder-1", Some(rec.fencing_epoch), Some("turn-api-1"), Some(&launched.workspace_path),
        "Implemented api.rs", vec!["api.rs".to_string()], std::collections::BTreeMap::new(),
    ).expect("settle api.rs");

    let (done_val, _) = engine.tools.dispatch_bot_coordinate(&args, std::path::Path::new(&launched.workspace_path)).expect("completed dedup");
    assert_eq!(done_val["deduplicated"], serde_json::json!(true));
    assert_eq!(done_val["reason"], serde_json::json!("ALREADY_COMPLETED"));
    assert_eq!(done_val["canonicalRecordId"], serde_json::json!(rec.id));
    assert_eq!(engine.bot_dispatcher().kanban_snapshot(None, 0, 100, false).cards.len(), jobs_before, "No duplicate job may be enqueued after completion");
    assert!(engine.project_bridge().verify_settlement_chain(&launched.id));
    let _ = std::fs::remove_dir_all(&tmp);
}
