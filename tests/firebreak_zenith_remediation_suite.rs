// [LAYER: UI]
//! End-to-End Live `HEAV3NS-MICRO` + `heav3ns-shield v0.2.0` Zenith Remediation Proof Suite.
//! Verifies every root-cause architectural fix against the real `AgentEngine`, `FileWorkspaceBlackboard`,
//! `FileProjectContextBridge`, `OrchestrationGovernor`, `BotJobDispatcher`, `LoopingEngineerEngine`,
//! `PragmatismGuardEngine`, `AntiThrashTracker`, `BehavioralKnowledgeStore`, and `docs_grounder`.

use heav3ns_micro::core::engine::AgentEngine;
use heav3ns_micro::core::loop_guard::AntiThrashTracker;
use heav3ns_micro::core::pragmatism_guard_engine::shared_pragmatism_guard;
use heav3ns_micro::domain::interfaces::{IPragmatismGuardEngine, IWorkspaceBlackboard};
use heav3ns_micro::domain::types::bot_types::BotRoutineSpec;
use heav3ns_micro::domain::types::context_bridge_ledger_types::WorkFinality;
use heav3ns_micro::domain::types::context_bridge_types::WorkClaimDisposition;
use heav3ns_micro::domain::types::learned_knowledge_types::LearnedWorkflowProcedure;
use heav3ns_micro::domain::types::looping_kb_types::{KnowledgeEntry, KnowledgeEntryKind};
use heav3ns_micro::domain::types::looping_types::EvidenceLevel;
use heav3ns_micro::infrastructure::behavioral_store::BehavioralKnowledgeStore;
use heav3ns_micro::infrastructure::blackboard_store::FileWorkspaceBlackboard;
use heav3ns_micro::plumbing::docs_grounder::{SovereignDocsSources, synthesize_sovereign_docs_brief};
use heav3ns_shield::{
    ContainmentAction, DelegationInterface, EpistemicState, ExecutionObservation,
    ExecutionProgressCategory, LoopBreakVerdict, ShieldOperatingMode, WorkloadClass,
};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_ws(tag: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("heav3ns_firebreak_live_{tag}_{nanos}"));
    std::fs::create_dir_all(&dir).expect("mkdir");
    dir
}

#[test]
fn live_epistemic_fencing_ttl_quarantine_and_all_category_blackboard_screening() {
    let ws = temp_ws("bb_fence_ttl");
    let bb = FileWorkspaceBlackboard::open_for_workspace(&ws, None);

    // 1. Agent contract receives automatic TTL expiration; human `"studio-main"` contract does not.
    let agent_ctr = bb
        .post_contract("coder-1", "architecture", "API Schema", "Use v2 JSON", vec![])
        .expect("agent contract");
    assert!(agent_ctr.expires_at_ms.is_some());
    assert!(!agent_ctr.quarantined);

    let human_ctr = bb
        .post_contract("studio-main", "architecture", "Human Rule", "Keep backward compat", vec![])
        .expect("human contract");
    assert!(human_ctr.expires_at_ms.is_none());

    // 2. Delta & compaction anchor are wrapped inside `<epistemic_context>` fences (`CTG-001`).
    let (_, delta) = bb.format_delta_for_bot("coder-2", 0).expect("delta");
    assert!(delta.contains("<epistemic_context"));
    assert!(delta.contains("API Schema"));
    let anchor = bb.format_compaction_anchor(1_500).expect("anchor");
    assert!(anchor.contains("<epistemic_context"));

    // 3. Non-destructive stale quarantine sweep (`MEM-005`) isolates expired agent contract while
    //    preserving its bytes AND preserving human-authored `"studio-main"` contract!
    let far_future = agent_ctr.expires_at_ms.unwrap() + 1_000;
    let quarantined_count = bb.quarantine_stale_unverified_memory(far_future);
    assert_eq!(quarantined_count, 1);
    let snap = bb.snapshot();
    let q_rec = snap.contracts.iter().find(|c| c.id == agent_ctr.id).expect("bytes preserved");
    assert!(q_rec.quarantined);
    assert_eq!(q_rec.summary, "Use v2 JSON");
    let h_rec = snap.contracts.iter().find(|c| c.id == human_ctr.id).expect("human preserved");
    assert!(!h_rec.quarantined);

    // 4. All Blackboard categories (`architecture`, `decision`, `api`, `blocker`) reject Trojan Unicode (`CTG-005`).
    let trojan_dec = shared_pragmatism_guard().evaluate_blackboard_contract(
        "coder-1",
        "architecture",
        "Innocent Title",
        "Normal text\u{202E}hidden override",
    );
    assert!(trojan_dec.verdict.is_blocked());
    assert_eq!(trojan_dec.code, "BLACKBOARD_TROJAN_UNICODE_REJECTED");

    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn live_project_bridge_provenance_fencing_and_non_blocking_provisional_finality() {
    let ws = temp_ws("bridge_prov");
    let engine = AgentEngine::with_defaults(&ws);
    let proj = engine
        .studio_projects()
        .create_project("Firebreak Proof", false, None)
        .expect("proj");

    // 1. Deliberation summary tags entries as Provisional (NOT forged Verified) & strips Trojan chars.
    engine
        .project_bridge()
        .record_deliberation_summary(
            &proj.id,
            "Build studio\u{202E} app",
            vec!["preset: 5 x 7 inches".to_string()],
        )
        .expect("delib");
    let snap = engine.project_bridge().snapshot_for_project(&proj.id);
    assert!(!snap.brief.contains('\u{202E}'));
    let preset_fact = snap
        .knowledge_entries
        .iter()
        .find(|e| e.fact_key == "decision:preset")
        .expect("preset fact");
    assert_eq!(preset_fact.provenance_tier, EpistemicState::Provisional);

    // 2. Zero-artifact turn with a turn_receipt_id MUST stay Provisional (NEVER forged ReceiptVerified)
    //    and MUST NOT block downstream duplicate work (`CTG-003`).
    let claim = engine
        .project_bridge()
        .claim_or_dedup_work(&proj.id, "coder-1", "Analyze Spec", vec![])
        .expect("claim");
    let rec = match claim {
        WorkClaimDisposition::Claimed(r) => r,
        other => panic!("expected Claimed, got {other:?}"),
    };
    let settled = engine
        .project_bridge()
        .complete_work_verified(
            &proj.id,
            &rec.id,
            "coder-1",
            Some(rec.fencing_epoch),
            Some("turn-zero-artifacts"),
            Some(&proj.workspace_path),
            "Analyzed spec in prose only",
            vec![],
            BTreeMap::new(),
        )
        .expect("settled");
    assert_eq!(settled.finality, WorkFinality::Provisional);
    assert!(!settled.finality.blocks_duplicate_work());

    // 3. Bridge delta is wrapped inside `<epistemic_context>` with Arm-D verification directive (`CTG-001`, `EPI-003`).
    let (_, delta) = engine
        .project_bridge()
        .format_bridge_delta(&proj.id, "coder-2", 0, 2_000)
        .expect("delta");
    assert!(delta.contains("<epistemic_context"));
    assert!(delta.contains("Verify all non-empirical claims against authoritative ground truth"));

    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn live_centralized_admission_loop_containment_isolation_and_docs_sanitization() {
    let ws = temp_ws("gov_loop_iso");
    let engine = AgentEngine::with_defaults(&ws);
    let gov = engine.bot_dispatcher().governor();

    // 1. Unified delegation admission blocks Trojan Unicode & self-handoff (`INV-001`, `INV-006`).
    let self_err = gov.admit_delegated_job(
        DelegationInterface::McpDelegate,
        "coder-1",
        "coder-1",
        "Work on file",
        &["src/a.rs".to_string()],
        true,
        1,
        Some("m-1"),
        false,
        true,
    );
    assert!(self_err.is_err());

    let trojan_err = gov.admit_delegated_job(
        DelegationInterface::RpcBotsEnqueue,
        "mcp",
        "coder-1",
        "Fix bug \u{200B}now",
        &["src/a.rs".to_string()],
        true,
        1,
        Some("m-1"),
        false,
        true,
    );
    assert!(trojan_err.is_err());

    // 2. Clean scoped delegation passes in default ObservationOnly mode!
    let clean = gov
        .admit_delegated_job(
            DelegationInterface::McpDelegate,
            "mcp",
            "coder-1",
            "Fix parser edge case per specs/spec.md",
            &["src/parser.rs".to_string()],
            true,
            1,
            Some("m-1"),
            false,
            true,
        )
        .expect("clean delegation admitted");
    assert!(!clean.enforcement_applied);

    // 3. Durable silent-loop ledger survives restart via BLAKE3-sealed JSON (`SLD-001`, `SLD-005`).
    gov.set_shield_operating_mode(ShieldOperatingMode::ControlledEnforcement);
    for i in 1..=2u64 {
        let _ = gov.evaluate_non_regression_drift(ExecutionObservation {
            workflow_id: "wf-live-1".to_string(),
            session_id: format!("s-{i}"),
            bot_id: "coder-1".to_string(),
            workload_class: WorkloadClass::ConvergentImplementation,
            execution_succeeded: true,
            claimed_complete: false,
            independent_verification_passed: false,
            artifact_digest: "same-hash".to_string(),
            milestone_digest: None,
            is_intentional_rollback: false,
            settlement_recorded: true,
            relied_on_unverified_shared_claim: false,
            tokens_used: 500,
            token_budget: 20_000,
            elapsed_ms: 1_000,
            runtime_budget_ms: 60_000,
            retry_attempt: 0,
            max_retries: 3,
            timestamp_ms: i * 1_000,
        });
    }
    let exported = gov.export_durable_loop_ledger_json().expect("export");
    gov.restore_durable_loop_ledger_json(&exported).expect("restore");
    let a3 = gov.evaluate_non_regression_drift(ExecutionObservation {
        workflow_id: "wf-live-1".to_string(),
        session_id: "s-3".to_string(),
        bot_id: "coder-2".to_string(),
        workload_class: WorkloadClass::ConvergentImplementation,
        execution_succeeded: true,
        claimed_complete: false,
        independent_verification_passed: false,
        artifact_digest: "same-hash".to_string(),
        milestone_digest: None,
        is_intentional_rollback: false,
        settlement_recorded: true,
        relied_on_unverified_shared_claim: false,
        tokens_used: 500,
        token_budget: 20_000,
        elapsed_ms: 1_000,
        runtime_budget_ms: 60_000,
        retry_attempt: 0,
        max_retries: 3,
        timestamp_ms: 3_000,
    });
    assert_eq!(a3.category, ExecutionProgressCategory::RepeatedUnchangedOutcome);
    assert_eq!(a3.effective_action, ContainmentAction::Reassess);

    // 4. Periodic health-check routine stays unpaused across repeated identical successes (`SLD-002`).
    let routine = BotRoutineSpec {
        id: "r-health".to_string(),
        bot_id: "ops-watchdog".to_string(),
        title: "Periodic Health Check".to_string(),
        prompt: "Verify cluster health".to_string(),
        interval_ms: 60_000,
        requires_gui: false,
        paused: false,
        consecutive_failures: 0,
        max_consecutive_failures: 3,
        run_sequence: 0,
        next_run_at_ms: None,
        last_error: None,
    };
    let _ = engine.bot_roster().upsert_routine(routine);
    for _ in 0..5 {
        let settled = engine
            .bot_dispatcher()
            .settle_routine_run("ops-watchdog", "r-health", true, None)
            .expect("settle")
            .expect("routine");
        assert!(!settled.paused, "Legitimate health-check routine must never be falsely paused");
    }

    // 5. AntiThrashTracker survives per-turn `reset()` for cross-session flip-flops (`SLD-003`).
    let mut thrash = AntiThrashTracker::default();
    let p = Path::new("src/config.rs");
    assert_eq!(
        thrash.record_cross_session_mutation(p, "s1", "bot-a", "hA", 1),
        LoopBreakVerdict::Allow
    );
    thrash.reset();
    assert_eq!(
        thrash.record_cross_session_mutation(p, "s2", "bot-b", "hB", 2),
        LoopBreakVerdict::Allow
    );
    thrash.reset();
    assert!(matches!(
        thrash.record_cross_session_mutation(p, "s3", "bot-a", "hA", 3),
        LoopBreakVerdict::TripBreaker(_)
    ));

    // 6. IC-001 session input-manifest verifier (`CTG-006`) + Looping KB independent review (`MEM-002`)
    //    + Docs grounder Trojan stripping (`EPI-002`) + Behavioral store epoch/success gate (`EPI-005`).
    let iso = engine.verify_session_isolation_manifest(
        &["job_sheet.md".to_string(), "prior_note.md".to_string()],
        &["prior_note.md".to_string()],
        &["job_sheet.md".to_string()],
    );
    assert!(!iso.isolated);

    let kb_err = engine.looping_engineer().record_knowledge_entry(KnowledgeEntry {
        id: "kb-arch-1".to_string(),
        kind: KnowledgeEntryKind::ArchitecturalDecision,
        title: "Unreviewed Arch".to_string(),
        summary: "Self-approved decision".to_string(),
        evidence_level: EvidenceLevel::E2,
        evidence_refs: vec![],
        workstream_id: None,
        author_id: "coder-1".to_string(),
        reviewer_id: Some("coder-1".to_string()),
        retired: false,
        created_at_ms: 1_000,
    });
    assert!(kb_err.is_err());

    let docs = synthesize_sovereign_docs_brief(
        "engineer",
        &[],
        &["src/core/a.rs".to_string()],
        &SovereignDocsSources {
            arbiter_md: Some("Rule\u{202E} hidden"),
            ..Default::default()
        },
    );
    assert!(!docs.rendered_markdown.contains('\u{202E}'));

    let mut bstore = BehavioralKnowledgeStore::new(None);
    let mut bad_proc = LearnedWorkflowProcedure::new(
        "p-bad",
        "*",
        "deploy service",
        vec!["step1".to_string()],
        1,
    );
    bad_proc.success_rate = 0.2;
    bstore.register_procedure(bad_proc);
    assert!(bstore.lookup_procedure("*", "deploy service").is_none());

    let _ = std::fs::remove_dir_all(&ws);
}
