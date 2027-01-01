// [LAYER: CORE]
//! Adversarial & unit tests for seamless in-chat Studio Projects, double-locked Team Builder
//! deliberation posture, JSON-repaired proposal extraction, deterministic specialist staffing,
//! cross-project containment, and mission closeout persistence.

use crate::core::engine::AgentEngine;
use crate::core::studio_project_service::{
    abort_project_for_mission, apply_team_builder_reply, archive_project_with_cleanup,
    complete_project_for_mission, launch_project_team, project_specialist_bot_id,
    reconcile_projects_with_autopilot, record_project_escalation_for_mission,
    set_project_workspace,
};
use crate::domain::types::posture_eval::evaluate_tool_posture;
use crate::domain::types::posture_types::AuthorizationVerdict;
use crate::domain::types::runtime::{AgentConfig, ExecutionPosture};
use crate::domain::types::studio_project_types::StudioProjectPhase;
use crate::plumbing::project_classifier::{
    derive_project_title, extract_project_proposal, is_user_launch_approval,
    should_auto_promote_to_project, strip_project_proposal_tags,
};
use serde_json::json;
use std::path::Path;
use std::sync::Arc;

fn extract_openai_tool_names(schemas: &[serde_json::Value]) -> Vec<String> {
    schemas
        .iter()
        .filter_map(|s| {
            s.pointer("/function/name")
                .or_else(|| s.get("name"))
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
        .collect()
}

fn make_test_engine(label: &str) -> (std::path::PathBuf, Arc<AgentEngine>) {
    let tmp = std::env::temp_dir().join(format!(
        "heav3ns-studio-proj-{label}-{}",
        crate::plumbing::hash_and_math::now_ms()
    ));
    std::fs::create_dir_all(&tmp).expect("temp dir");
    crate::ensure_core_runtime();
    let rt = crate::domain::interfaces::runtime_port::core_runtime();
    let provider = rt.create_scripted_provider(vec![]).as_llm_provider();
    let engine = Arc::new(AgentEngine::new(tmp.clone(), AgentConfig::default(), provider));
    (tmp, engine)
}

#[test]
fn auto_promotion_classifier_distinguishes_agency_scope_from_direct_chat() {
    assert!(should_auto_promote_to_project(
        "Help me launch a new specialty coffee brand with a website and marketing campaign"
    ));
    assert!(should_auto_promote_to_project(
        "Start a project for our Q3 product launch pitch deck"
    ));
    assert!(should_auto_promote_to_project(
        "Build a complete B2B onboarding platform and strategy roadmap from scratch"
    ));
    assert!(!should_auto_promote_to_project("What is the capital of France?"));
    assert!(!should_auto_promote_to_project("Run tests"));
    assert!(!should_auto_promote_to_project("Explain how Tokio channels work"));
    assert!(!should_auto_promote_to_project("hello"));
}

#[test]
fn project_title_derivation_and_launch_approval_guards() {
    assert_eq!(
        derive_project_title("Help me launch a specialty coffee brand and storefront"),
        "Launch a specialty coffee brand"
    );
    assert_eq!(
        derive_project_title("Please build a pitch deck for investors."),
        "Build a pitch deck for"
    );

    assert!(is_user_launch_approval("looks good, go"));
    assert!(is_user_launch_approval("Launch team"));
    assert!(is_user_launch_approval("yes, proceed"));
    assert!(!is_user_launch_approval("looks good, but drop the newsletter"));
    assert!(!is_user_launch_approval("wait can we add a designer?"));
    assert!(!is_user_launch_approval("change the tone to minimalist instead"));
}

#[test]
fn plan_posture_hard_denies_mutating_bot_coordinate_and_queue_control_actions() {
    for action in [
        "pm_handoff",
        "hire_bot",
        "handoff_job",
        "issue_mandate",
        "claim_files",
        "post_contract",
        "move_card",
    ] {
        let eval = evaluate_tool_posture(
            ExecutionPosture::Plan,
            "bot_coordinate",
            &json!({ "action": action }),
            false,
            None,
            &[],
        );
        assert_eq!(
            eval.verdict,
            AuthorizationVerdict::Deny,
            "ExecutionPosture::Plan MUST hard-deny bot_coordinate({action})"
        );
    }
    let readonly_coord = evaluate_tool_posture(
        ExecutionPosture::Plan,
        "bot_coordinate",
        &json!({ "action": "read_blackboard" }),
        false,
        None,
        &[],
    );
    assert_eq!(readonly_coord.verdict, AuthorizationVerdict::Allow);

    for q_action in ["add", "add_bulk", "cancel", "delete", "prune", "claim"] {
        let eval = evaluate_tool_posture(
            ExecutionPosture::Plan,
            "queue_control",
            &json!({ "action": q_action }),
            false,
            None,
            &[],
        );
        assert_eq!(
            eval.verdict,
            AuthorizationVerdict::Deny,
            "ExecutionPosture::Plan MUST hard-deny queue_control({q_action})"
        );
    }
    let readonly_q = evaluate_tool_posture(
        ExecutionPosture::Plan,
        "queue_control",
        &json!({ "action": "overview" }),
        false,
        None,
        &[],
    );
    assert_eq!(readonly_q.verdict, AuthorizationVerdict::Allow);
}

#[test]
fn proposal_extraction_handles_fenced_and_repaired_json_and_strips_malformed_tags() {
    let fenced_with_trailing_comma = "Scope locked.\n<project_proposal>\n```json\n{\"title\":\"Roast Club\",\"brief\":\"Launch brand & site.\",\"team\":[{\"name\":\"Copywriter\",\"role\":\"Brand voice\",\"skills\":[\"copy\",],}],}\n```\n</project_proposal>";
    let parsed = extract_project_proposal(fenced_with_trailing_comma).expect("repaired proposal");
    assert_eq!(parsed.title.as_deref(), Some("Roast Club"));
    assert_eq!(parsed.team.len(), 1);
    assert_eq!(parsed.cleaned_reply, "Scope locked.");

    let malformed = "Let's refine one thing.\n<project_proposal>{not valid json at all";
    assert!(extract_project_proposal(malformed).is_none());
    assert_eq!(strip_project_proposal_tags(malformed), "Let's refine one thing.");
}

#[test]
fn studio_project_double_lock_staffing_containment_and_mission_settlement() {
    let (tmp, engine) = make_test_engine("full");

    let created = engine
        .studio_projects()
        .create_project("Coffee Brand Launch", true, None)
        .expect("create project");
    assert_eq!(created.phase, StudioProjectPhase::Deliberating);
    assert!(Path::new(&created.workspace_path).is_dir());

    // Defense-in-depth proof: forked deliberation engine forbids swarm delegation AND does NOT
    // pin bot_coordinate/queue_control onto Round-0 schemas!
    let tb_profile = created.team_builder_bot_profile();
    assert_eq!(tb_profile.default_posture, ExecutionPosture::Plan);
    let forked = engine.fork_for_bot(&tb_profile, std::path::PathBuf::from(&created.workspace_path));
    assert!(forked.forbid_swarm_delegation);
    let active_tool_names =
        extract_openai_tool_names(&forked.tools.current_active_tool_schemas(false));
    assert!(
        active_tool_names.len() >= 17,
        "Non-vacuous schema check: expected >=17 core tools, got {}",
        active_tool_names.len()
    );
    assert!(
        !active_tool_names.contains(&"bot_coordinate".to_string()),
        "Deliberation-locked Team Builder must NOT expose bot_coordinate"
    );
    assert!(
        !active_tool_names.contains(&"queue_control".to_string()),
        "Deliberation-locked Team Builder must NOT expose queue_control"
    );
    assert!(
        !active_tool_names.contains(&"engage_swarm".to_string()),
        "Deliberation-locked Team Builder must NOT expose engage_swarm"
    );

    // Emit proposal -> Proposed (still read-only locked).
    let raw_reply = "Scope looks crisp. Ready when you are!\n<project_proposal>{\"title\":\"Roast Club Launch\",\"brief\":\"Positioning, copy, and storefront for Roast Club.\",\"team\":[{\"name\":\"Brand Strategist\",\"role\":\"Positioning\",\"skills\":[\"brand\"]},{\"name\":\"Storefront Builder\",\"role\":\"Web storefront\",\"skills\":[\"web\"]}]}</project_proposal>";
    let (proposed, cleaned, updated) =
        apply_team_builder_reply(&engine, &created.id, created.clone(), raw_reply);
    assert!(updated);
    assert_eq!(proposed.title, "Roast Club Launch");
    assert_eq!(proposed.phase, StudioProjectPhase::Proposed);
    assert_eq!(cleaned, "Scope looks crisp. Ready when you are!");

    // Launch -> deterministically staffs approved bespoke specialists scoped to this project
    // AND embeds their exact botIds in the Round-0 mission objective!
    let expected_brand_id = project_specialist_bot_id("Brand Strategist", &proposed.id);
    let expected_web_id = project_specialist_bot_id("Storefront Builder", &proposed.id);
    let (launched, mission, _job, summary) =
        launch_project_team(&engine, &proposed.id, None).expect("launch project");
    assert_eq!(launched.phase, StudioProjectPhase::Executing);
    assert_eq!(launched.mission_id.as_deref(), Some(mission.id.as_str()));
    assert!(mission.objective.contains(&expected_brand_id));
    assert!(mission.objective.contains(&expected_web_id));
    assert!(summary.contains("Brand Strategist"));
    assert!(summary.contains("Storefront Builder"));

    let hired_for_mission: Vec<_> = engine
        .bot_roster()
        .list_bots()
        .into_iter()
        .filter(|b| b.mission_id.as_deref() == Some(mission.id.as_str()))
        .collect();
    assert_eq!(hired_for_mission.len(), 2, "Both approved specialists must be staffed deterministically");
    assert!(hired_for_mission
        .iter()
        .all(|b| b.workspace_path.as_deref() == Some(launched.workspace_path.as_str())));
    assert!(hired_for_mission
        .iter()
        .all(|b| b.reports_to.as_deref() == Some("project-manager")));

    // Duplicate launch guard!
    let dup_err = launch_project_team(&engine, &launched.id, None).expect_err("duplicate launch rejected");
    assert!(dup_err.contains("PROJECT_ALREADY_EXECUTING"));

    // Late deliberation reply must NEVER regress Executing back to Proposed!
    let (after_late, _, late_updated) =
        apply_team_builder_reply(&engine, &launched.id, proposed.clone(), raw_reply);
    assert!(!late_updated);
    assert_eq!(after_late.phase, StudioProjectPhase::Executing);

    // Launching a second project while Project 1 is active yields a friendly error naming Project 1!
    let proj2 = engine
        .studio_projects()
        .create_project("Second Venture", false, None)
        .expect("proj2");
    let busy_err = launch_project_team(&engine, &proj2.id, None).expect_err("busy mission error");
    assert!(busy_err.contains("Roast Club Launch"), "Expected friendly active project title in error: {busy_err}");

    // Escalations & mission completion persist strictly inside the project's isolated thread!
    let (_, esc_msg) = record_project_escalation_for_mission(
        &engine,
        &mission.id,
        "auth",
        "Connect domain registrar",
        "Need registrar API token",
    )
    .expect("project escalation recorded");
    assert!(esc_msg.contains("Connect domain registrar"));

    let _ = engine.autopilot().set_mission_status(
        &mission.id,
        crate::domain::types::autopilot_types::AutopilotMissionStatus::Completed,
    );
    let (completed, closeout) =
        complete_project_for_mission(&engine, &mission.id, Some("Delivered full brand kit & site."))
            .expect("project completed");
    assert_eq!(completed.phase, StudioProjectPhase::Completed);
    assert_eq!(closeout, "Delivered full brand kit & site.");
    assert_eq!(
        engine.studio_projects().get_project(&launched.id).unwrap().phase,
        StudioProjectPhase::Completed
    );
    // Ephemeral specialists for the completed mission are cleanly reaped (zero roster sediment!).
    let remaining_after_complete = engine
        .bot_roster()
        .list_bots()
        .into_iter()
        .filter(|b| !b.built_in && b.mission_id.as_deref() == Some(mission.id.as_str()))
        .count();
    assert_eq!(remaining_after_complete, 0, "Completed mission specialists must be reaped");

    // Completed project stays read-only locked and supports clean Sprint 2 re-deliberation!
    assert_eq!(
        completed.team_builder_bot_profile().default_posture,
        ExecutionPosture::Plan
    );
    let sprint2_reply = "Let's plan Sprint 2!\n<project_proposal>{\"title\":\"Roast Club Sprint 2\",\"brief\":\"Add wholesale portal.\",\"team\":[{\"name\":\"B2B Strategist\",\"role\":\"Wholesale pricing\",\"skills\":[\"sales\"]}]}</project_proposal>";
    let (re_proposed, _, re_updated) =
        apply_team_builder_reply(&engine, &completed.id, completed.clone(), sprint2_reply);
    assert!(re_updated);
    assert_eq!(re_proposed.phase, StudioProjectPhase::Proposed);
    assert_eq!(re_proposed.mission_id, None);
    assert_eq!(re_proposed.title, "Roast Club Sprint 2");

    // create_project refuses sensitive credential paths (no bypass vs set_project_workspace!).
    let create_cred_err = engine
        .studio_projects()
        .create_project("Bad Path", false, Some("/Users/test/.ssh".to_string()))
        .expect_err("create_project must refuse sensitive credential dirs");
    assert!(create_cred_err.contains("WORKSPACE_PATH_DENIED"));

    // Abort sync: aborting an executing project cleanly returns it to Proposed, reaps specialists,
    // and allows re-launch; archiving an executing project aborts its mission (zero zombie lock!).
    let (p2_exec, p2_mission, _, _) =
        launch_project_team(&engine, &re_proposed.id, None).expect("launch sprint 2");
    assert_eq!(p2_exec.phase, StudioProjectPhase::Executing);
    let _ = engine
        .autopilot()
        .set_mission_status(&p2_mission.id, crate::domain::types::autopilot_types::AutopilotMissionStatus::Aborted);
    let (p2_aborted, _) =
        abort_project_for_mission(&engine, &p2_mission.id, None).expect("abort sync");
    assert_eq!(p2_aborted.phase, StudioProjectPhase::Proposed);
    assert_eq!(p2_aborted.mission_id, None);

    // Re-launch then archive while executing -> aborts mission cleanly so Project 3 can launch!
    let (p2_relaunch, p2_re_mission, _, _) =
        launch_project_team(&engine, &p2_aborted.id, None).expect("relaunch after abort");
    let (was_archived, aborted_mid) =
        archive_project_with_cleanup(&engine, &p2_relaunch.id).expect("archive with cleanup");
    assert!(was_archived);
    assert_eq!(aborted_mid.as_deref(), Some(p2_re_mission.id.as_str()));
    let (p3_launched, _, _, _) =
        launch_project_team(&engine, &proj2.id, None).expect("archive must clear zombie mission lock");
    assert_eq!(p3_launched.phase, StudioProjectPhase::Executing);

    let proj_thread = engine.bot_roster().load_thread(&launched.thread_key);
    assert!(proj_thread.len() >= 3, "Launch + escalation + closeout persisted in project thread");
    assert!(
        engine.bot_roster().load_thread("ceo-parent").is_empty(),
        "Direct Chat thread must remain 100% isolated from project lifecycle events"
    );

    // Workspace attachment rejects sensitive credential paths and accepts clean folders.
    let cred_err = set_project_workspace(&engine, &proj2.id, "/Users/test/.ssh")
        .expect_err("sensitive dir refused");
    assert!(cred_err.contains("WORKSPACE_PATH_DENIED"));
    let custom_dir = tmp.join("attached-folder");
    let attached = set_project_workspace(&engine, &proj2.id, &custom_dir.to_string_lossy())
        .expect("attach clean folder");
    assert!(custom_dir.is_dir());
    assert_eq!(
        Path::new(&attached.workspace_path),
        std::fs::canonicalize(&custom_dir).expect("canonical attached dir")
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn pass4_symlink_escape_crash_reconciliation_and_concurrent_launch_serialization() {
    let (tmp, engine) = make_test_engine("pass4");

    // 1. Symlink escape & parent traversal proof: symlink pointing at a `.ssh` directory MUST be refused!
    let fake_ssh = tmp.join(".ssh");
    std::fs::create_dir_all(&fake_ssh).expect("fake .ssh");
    let innocent_link = tmp.join("innocent-project-link");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&fake_ssh, &innocent_link).expect("symlink");
        let create_sym_err = engine
            .studio_projects()
            .create_project("Symlink Escape", false, Some(innocent_link.to_string_lossy().to_string()))
            .expect_err("symlink pointing to .ssh must be denied on create_project");
        assert!(create_sym_err.contains("WORKSPACE_PATH_DENIED"), "got: {create_sym_err}");

        let safe_proj = engine
            .studio_projects()
            .create_project("Safe Project", false, None)
            .expect("safe project");
        let set_sym_err = set_project_workspace(&engine, &safe_proj.id, &innocent_link.to_string_lossy())
            .expect_err("symlink pointing to .ssh must be denied on set_workspace");
        assert!(set_sym_err.contains("WORKSPACE_PATH_DENIED"), "got: {set_sym_err}");

        let trav_err = set_project_workspace(&engine, &safe_proj.id, &format!("{}/sub/../.ssh", tmp.display()))
            .expect_err("parent traversal must be denied");
        assert!(trav_err.contains("WORKSPACE_PATH_DENIED"), "got: {trav_err}");
    }

    // 2. Crash/restart self-healing reconciliation proof: wedged Executing project with dead mission recovers!
    let mut wedged = engine
        .studio_projects()
        .create_project("Wedged After Crash", false, None)
        .expect("wedged project");
    wedged.brief = "Recovered brief".to_string();
    wedged.phase = StudioProjectPhase::Executing;
    wedged.mission_id = Some("mission-dead-after-crash-999".to_string());
    engine.studio_projects().update_project(wedged.clone()).expect("save wedged");

    let reconciled = reconcile_projects_with_autopilot(&engine);
    let healed = reconciled
        .iter()
        .find(|p| p.id == wedged.id)
        .expect("healed project in list");
    assert_eq!(healed.phase, StudioProjectPhase::Proposed);
    assert_eq!(healed.mission_id, None);

    // 3. Concurrent launch serialization proof: 2 simultaneous threads launching the same project ->
    // EXACTLY 1 succeeds and 1 deterministically fails with PROJECT_ALREADY_EXECUTING!
    let results: Vec<Result<_, String>> = std::thread::scope(|s| {
        let e1 = Arc::clone(&engine);
        let e2 = Arc::clone(&engine);
        let id1 = wedged.id.clone();
        let id2 = wedged.id.clone();
        let h1 = s.spawn(move || launch_project_team(&e1, &id1, None));
        let h2 = s.spawn(move || launch_project_team(&e2, &id2, None));
        vec![h1.join().unwrap(), h2.join().unwrap()]
    });
    let successes = results.iter().filter(|r| r.is_ok()).count();
    let failures: Vec<&String> = results.iter().filter_map(|r| r.as_ref().err()).collect();
    assert_eq!(successes, 1, "Exactly one concurrent launch must succeed");
    assert_eq!(failures.len(), 1);
    assert!(
        failures[0].contains("PROJECT_ALREADY_EXECUTING"),
        "Second concurrent launch must fail cleanly with PROJECT_ALREADY_EXECUTING, got: {}",
        failures[0]
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn direct_conversational_majo_pins_native_tools_and_hard_bans_orchestration() {
    let (tmp, engine) = make_test_engine("direct-chat");
    let ceo = engine.bot_roster().get_bot("ceo-parent").expect("ceo-parent");
    let conv = crate::domain::types::studio_project_types::direct_conversational_majo_profile(&ceo);
    assert_eq!(conv.profile_id, "direct-conversational");
    assert_eq!(conv.default_posture, ExecutionPosture::AutoReview);
    assert!(conv.allow_gui_control, "Direct Chat MAJO must have Computer Use enabled");

    let forked = engine.fork_for_bot(&conv, tmp.clone());
    assert!(
        forked.forbid_swarm_delegation,
        "Direct Chat MAJO must forbid swarm delegation"
    );

    let active_tools = extract_openai_tool_names(&forked.tools.current_active_tool_schemas(false));
    assert_eq!(
        active_tools.len(),
        33,
        "Expected all 33 non-orchestration built-in tools (17 core + 16 specialized native), got {}",
        active_tools.len()
    );
    for required_native in [
        "computer_use",
        "browser_use",
        "vision_inspect",
        "spatial_interact",
        "list_skills",
        "use_skill",
        "skill_forge",
        "search_symbols",
        "directory_tree",
        "file_info",
        "edit_file_anchored",
        "batch_replace_regex",
        "get_workspace_diff",
        "rollback_last_mutation",
        "workspace_hygiene",
        "spider_check",
        "meow_joy",
    ] {
        assert!(
            active_tools.contains(&required_native.to_string()),
            "Direct Chat MAJO must pin specialized native tool '{required_native}' on Round 0"
        );
    }

    // Orchestration / task-formation / swarming tools MUST be absent from Round-0 schemas,
    // undiscoverable via tool_search, AND hard-denied at execute_single dispatch!
    for banned in ["bot_coordinate", "queue_control", "engage_swarm"] {
        assert!(
            !active_tools.contains(&banned.to_string()),
            "Direct Chat MAJO must NOT expose orchestration tool '{banned}'"
        );
        let search_res = forked.tools.search_and_unlock_tools(banned, 8, true);
        let found = search_res
            .get("tools")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        assert!(
            found.is_empty(),
            "tool_search must NOT discover banned orchestration tool '{banned}': {search_res}"
        );
        let call = crate::domain::types::tool_schedule::ScheduledToolCall {
            id: format!("ban-{banned}"),
            name: banned.to_string(),
            args: json!({ "action": "overview" }),
        };
        let rec = forked
            .tools
            .execute_single(
                &call,
                &tmp,
                crate::domain::types::runtime::ExecutionAuthorityLevel::Autonomous,
                None,
            )
            .await;
        assert!(!rec.success, "Direct execute of '{banned}' must fail");
        assert_eq!(rec.denied, Some(true));
        assert!(
            rec.error
                .as_deref()
                .unwrap_or("")
                .contains("ORCHESTRATION_TOOL_FORBIDDEN"),
            "Expected ORCHESTRATION_TOOL_FORBIDDEN for '{banned}', got {:?}",
            rec.error
        );
    }

    // Native single-agent workspace tool executes cleanly in Direct Chat!
    let tree_call = crate::domain::types::tool_schedule::ScheduledToolCall {
        id: "direct-tree".to_string(),
        name: "directory_tree".to_string(),
        args: json!({ "path": "." }),
    };
    let tree_rec = forked
        .tools
        .execute_single(
            &tree_call,
            &tmp,
            crate::domain::types::runtime::ExecutionAuthorityLevel::Autonomous,
            None,
        )
        .await;
    assert!(
        tree_rec.success,
        "Native workspace tool directory_tree must execute cleanly in Direct Chat: {:?}",
        tree_rec.error
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn test_touchless_two_plane_project_storage_auto_rename_and_non_destructive_archive() {
    let (tmp, engine) = make_test_engine("touchless-proj");
    let store = engine.studio_projects();

    // 1. Auto-created human-readable folders with automatic collision deduplication (` 2`),
    //    and ZERO `.git` / `.heav3ns` / `project.json` inside the user-visible folder!
    let p1 = store.create_project("Coffee Brand", false, None).unwrap();
    let p2 = store.create_project("Coffee Brand", false, None).unwrap();
    let p1_path = std::path::PathBuf::from(&p1.workspace_path);
    let p2_path = std::path::PathBuf::from(&p2.workspace_path);
    assert!(p1_path.is_dir(), "Project 1 folder must be auto-created");
    assert!(p2_path.is_dir(), "Project 2 folder must be auto-created");
    assert_eq!(p1_path.file_name().and_then(|n| n.to_str()), Some("Coffee Brand"));
    assert_eq!(p2_path.file_name().and_then(|n| n.to_str()), Some("Coffee Brand 2"));
    assert!(!p1_path.join(".git").exists(), "User folder must NEVER contain .git");
    assert!(!p1_path.join(".heav3ns").exists(), "User folder must NEVER contain .heav3ns");
    assert!(
        !p1_path.join("project.json").exists(),
        "Internal metadata must live strictly in the invisible engine plane"
    );

    // 2. When Team Builder refines the project title during deliberation, the managed folder
    //    renames automatically on disk so Finder stays in sync without user intervention.
    let reply = "Great direction! Here is the brief.\n\
        <project_proposal>{\"title\":\"Velvet Roast Launch\",\"brief\":\"Launch brand.\",\"team\":[{\"name\":\"Brand Strategist\",\"role\":\"Positioning\",\"skills\":[\"brand\"]}]}</project_proposal>";
    let (updated, _cleaned, changed) = apply_team_builder_reply(&engine, &p1.id, p1.clone(), reply);
    assert!(changed);
    assert_eq!(updated.title, "Velvet Roast Launch");
    let renamed_path = std::path::PathBuf::from(&updated.workspace_path);
    assert_eq!(
        renamed_path.file_name().and_then(|n| n.to_str()),
        Some("Velvet Roast Launch")
    );
    assert!(renamed_path.is_dir(), "Renamed folder must exist on disk");
    assert!(!p1_path.exists(), "Old placeholder folder must have been moved cleanly");

    // 3. Case-only title refinement on macOS APFS must NOT spuriously create a ` 2` suffix.
    let case_reply = "Updated.\n<project_proposal>{\"title\":\"velvet roast launch\",\"brief\":\"Launch brand v2.\",\"team\":[{\"name\":\"Brand Strategist\",\"role\":\"Positioning\",\"skills\":[\"brand\"]}]}</project_proposal>";
    let (case_updated, _, _) =
        apply_team_builder_reply(&engine, &updated.id, updated.clone(), case_reply);
    assert_eq!(
        case_updated.workspace_path, updated.workspace_path,
        "Case-only rename must keep the same folder path without appending ' 2'"
    );

    // 4. Non-destructive archive hygiene:
    //    - Archiving an EMPTY managed folder cleans up the empty placeholder automatically.
    //    - Archiving a managed folder with user deliverables PRESERVES the folder & files!
    assert!(store.archive_project(&p2.id).unwrap());
    assert!(
        !p2_path.exists(),
        "Empty archived placeholder project folder should be auto-pruned"
    );

    let deliverable = renamed_path.join("brand-guide.md");
    std::fs::write(&deliverable, "# Velvet Roast Brand Guide\n").unwrap();
    assert!(store.archive_project(&updated.id).unwrap());
    assert!(
        deliverable.is_file(),
        "Non-empty archived project folder and its user deliverables MUST be preserved untouched"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn test_touchless_direct_chat_sessions_and_shared_visible_folder() {
    let (tmp, engine) = make_test_engine("touchless-direct");
    let store = engine.studio_projects();

    let direct_dir = store.direct_chat_workspace_dir();
    let direct_path = std::path::PathBuf::from(&direct_dir);
    assert!(direct_path.is_dir());
    assert_eq!(
        direct_path.file_name().and_then(|n| n.to_str()),
        Some("Direct Chat")
    );
    assert!(!direct_path.join(".git").exists());

    let s1 = store.create_direct_session("Summarize Q4 notes").unwrap();
    let s2 = store.create_direct_session("Draft launch email").unwrap();
    assert_ne!(s1.id, s2.id);
    assert_ne!(s1.thread_key, s2.thread_key);
    assert!(s1.thread_key.starts_with("direct-"));
    assert_eq!(s1.workspace_path, direct_dir);
    assert_eq!(store.list_direct_sessions().len(), 2);

    // Session-scoped Direct Chat profile pins all 33/33 native tools, binds workspace to
    // `Direct Chat/`, and hard-bans orchestration & swarming.
    let base_ceo = engine.bot_roster().get_bot("ceo-parent").unwrap();
    let profile = crate::domain::types::studio_project_types::direct_conversational_majo_profile_for_session(
        &base_ceo,
        &s1.thread_key,
        &direct_dir,
    );
    assert_eq!(profile.workspace_path.as_deref(), Some(direct_dir.as_str()));
    let forked = engine.fork_for_bot(&profile, direct_path.clone());
    assert!(forked.forbid_swarm_delegation);
    assert!(forked.tools.is_tool_forbidden("bot_coordinate", forked.forbid_swarm_delegation));
    assert!(forked.tools.is_tool_forbidden("engage_swarm", forked.forbid_swarm_delegation));
    assert_eq!(
        forked
            .tools
            .current_active_tool_schemas(forked.forbid_swarm_delegation)
            .len(),
        33
    );

    // Archiving a Direct Chat session hides it from list while keeping Direct Chat/ folder intact.
    assert!(store.archive_direct_session(&s1.id).unwrap());
    assert_eq!(store.list_direct_sessions().len(), 1);
    assert!(direct_path.is_dir());

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn test_live_executing_project_rename_defers_disk_move_until_mission_settlement() {
    let (tmp, engine) = make_test_engine("live-rename-safe");
    let store = engine.studio_projects();

    let created = store.create_project("Alpha Campaign", false, None).unwrap();
    let proposal_reply = "Ready.\n<project_proposal>{\"title\":\"Alpha Campaign\",\"brief\":\"Run campaign.\",\"team\":[{\"name\":\"Copywriter\",\"role\":\"Write copy\",\"skills\":[\"writing\"]}]}</project_proposal>";
    let (proposed, _, _) =
        apply_team_builder_reply(&engine, &created.id, created.clone(), proposal_reply);
    let (launched, mission, _job, _summary) =
        launch_project_team(&engine, &proposed.id, None).unwrap();
    assert_eq!(launched.phase, StudioProjectPhase::Executing);
    let live_dir = std::path::PathBuf::from(&launched.workspace_path);
    assert!(live_dir.is_dir());
    std::fs::write(live_dir.join("copy.md"), b"# Launch Copy\n").unwrap();
    std::fs::write(live_dir.join(".DS_Store"), b"finder").unwrap();

    // Renaming while Executing MUST update UI title immediately WITHOUT moving the live folder
    // out from under running specialist jobs!
    let mid_renamed = store
        .rename_project_folder_if_managed(&launched.id, "Omega Launch")
        .unwrap();
    assert_eq!(mid_renamed.title, "Omega Launch");
    assert_eq!(
        mid_renamed.workspace_path, launched.workspace_path,
        "Executing project folder MUST NOT move out from under active specialists"
    );
    assert!(live_dir.join("copy.md").is_file());

    // Once the mission settles, the Finder folder automatically catches up to "Omega Launch"!
    let (settled, _summary) =
        complete_project_for_mission(&engine, &mission.id, Some("Campaign complete.")).unwrap();
    assert_eq!(settled.phase, StudioProjectPhase::Completed);
    let settled_dir = std::path::PathBuf::from(&settled.workspace_path);
    assert_eq!(
        settled_dir.file_name().and_then(|n| n.to_str()),
        Some("Omega Launch")
    );
    assert!(settled_dir.join("copy.md").is_file());
    assert!(!live_dir.exists());

    // Recent visible deliverables summary ignores `.DS_Store` and lists `copy.md`.
    let (count, files) = store.visible_deliverables_summary(&settled.workspace_path, 12);
    assert_eq!(count, 1);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].get("name").and_then(|v| v.as_str()), Some("copy.md"));

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn test_bot_pool_invalidate_preserves_live_turn_lock_and_bounds_flood_and_sweeper() {
    use crate::core::bot_runtime_pool::{BotRuntimePool, MAX_QUEUED_TURNS_PER_SESSION};
    use crate::core::studio_project_service::sweep_touchless_storage;

    let (tmp, engine) = make_test_engine("pool-race-sweeper");
    let pool = BotRuntimePool::new(Arc::clone(&engine));

    // 1. Admit Turn 1, hold its mutex, then call `pool.invalidate(...)` (exact Pass-4 race!).
    let (lock1, permit1) = pool
        .try_admit_interactive_turn("direct-chat-race")
        .expect("Turn 1 admitted");
    let _guard1 = lock1.try_lock().expect("Turn 1 acquires lock");
    pool.invalidate("direct-chat-race");

    // 2. Admit Turn 2 -> MUST receive the EXACT SAME Arc<Mutex> (ZERO split-brain!).
    let (lock2, permit2) = pool
        .try_admit_interactive_turn("direct-chat-race")
        .expect("Turn 2 admitted");
    assert!(
        Arc::ptr_eq(&lock1, &lock2),
        "pool.invalidate() MUST NEVER evict an active/referenced turn lock and split-brain concurrent turns!"
    );
    assert!(lock2.try_lock().is_err(), "Turn 2 MUST block behind Turn 1's held lock");

    // 3. Fill remaining queue slots up to MAX_QUEUED_TURNS_PER_SESSION (4), then prove Turn 5 is rejected!
    let mut extra_permits = Vec::new();
    for _ in 2..MAX_QUEUED_TURNS_PER_SESSION {
        extra_permits.push(pool.try_admit_interactive_turn("direct-chat-race").unwrap());
    }
    let overflow = pool.try_admit_interactive_turn("direct-chat-race");
    assert!(
        overflow
            .err()
            .unwrap_or_default()
            .contains("TURN_QUEUE_SATURATED"),
        "Per-session turn queue MUST reject unbounded floods above MAX_QUEUED_TURNS_PER_SESSION"
    );

    // 4. Release all turns, seed 150 idle session locks, and run the unified sweeper -> MUST bound & clear!
    drop(_guard1);
    drop(extra_permits);
    drop((lock2, permit2));
    drop((lock1, permit1));
    for i in 0..150 {
        let _ = pool.interactive_turn_lock(&format!("direct-idle-{i}"));
    }
    assert!(
        pool.tracked_lock_count() <= 128,
        "interactive_locks must stay bounded under MAX_INTERACTIVE_LOCKS during churn, got {}",
        pool.tracked_lock_count()
    );
    let report = sweep_touchless_storage(&engine, Some(&pool));
    assert_eq!(pool.tracked_lock_count(), 0, "Sweeper must reclaim all idle locks");
    assert!(report.get("idleLocksSwept").and_then(|v| v.as_u64()).unwrap_or(0) > 0);

    let _ = std::fs::remove_dir_all(&tmp);
}
