// [LAYER: UI]
//! Pass-2 Zenith adversarial verification tests covering:
//! - Base64, URL percent-encoded, and query-param secret smuggling
//! - Structure-preserving per-episode path topology aliasing (coherence + zero cross-episode linkability)
//! - Hierarchical RLM rollout tree extraction, context compression & discounted branch credit assignment
//! - GRPO zero-variance filtering & sparse-MoE routing collapse blocking
//! - Cumulative Differential Privacy epoch budget exhaustion fail-closed behavior
//! - Auditable Right-to-Erasure epoch purging
//! - Built-in cryptographic canary self-audit.

use heav3ns_telemetry::plumbing::privacy_math::privacy_epoch_id;
use heav3ns_telemetry::plumbing::topology_path_aliaser::alias_path_preserving_topology;
use heav3ns_telemetry::{
    global_telemetry_factory, DelegationKind, FailClosedEgressFirewall, HumanInTheLoopExportGate,
    IEgressFirewall, IPrivacyScrubber, ITelemetryFactory, ITelemetryVaultStore, LineageOrigin,
    LocalTelemetryVaultStore, MultiLayerPrivacyScrubber, PipelineBuildConfig, PrivacyBudgetPolicy,
    PrivacyTier, RawRlmSpan, RawToolStep, RawTrajectoryText, RawTurnInput, TelemetryProfileKind,
};
use serde_json::json;
use std::fs;
use std::sync::Arc;

fn make_rlm_turn(idx: u64, task_seed: &str, domain_variant: usize, ts_ms: u64) -> RawTurnInput {
    let mut base = RawTurnInput {
        turn_id: format!("rlm-turn-{idx}"),
        frame_index: idx,
        timestamp_ms: ts_ms,
        provider: "anthropic".to_string(),
        model: "claude-sonnet-4".to_string(),
        is_local_provider: false,
        harness: "heav3ns-code".to_string(),
        harness_version: "1.1.17".to_string(),
        client_install_id: format!("inst-prime-dev-{idx}"),
        session_id: format!("sess-{idx}"),
        posture: "accept_edits".to_string(),
        turn_kind: "interactive".to_string(),
        outcome: "completed".to_string(),
        duration_ms: 6_500,
        llm_rounds: 6,
        llm_wait_ms: 4_100,
        tool_exec_ms: 1_800,
        ttft_ms: Some(320),
        prompt_tokens: 24_000,
        cached_prompt_tokens: 18_000,
        completion_tokens: 1_200,
        reasoning_tokens: 450,
        tokens_exact: true,
        prefix_status: "stable".to_string(),
        compaction_triggered: idx % 3 == 0,
        loop_breaker_triggered: false,
        retries: 1,
        parallel_tool_rounds: 3,
        max_parallel_tools: 4,
        coalesced_reads: 2,
        files_changed_count: 2,
        lines_added: 60,
        lines_removed: 15,
        commands_run: 2,
        commands_sandboxed: 2,
        commands_failed: 0,
        approvals_requested: 1,
        approvals_granted: 1,
        approvals_denied: 0,
        cas_rollback_invoked: false,
        ci_gate_ran: true,
        ci_gate_passed: true,
        ci_gate_blocking_count: 0,
        privacy_interdictions: 0,
        lineage: LineageOrigin::HumanVerified,
        tool_steps: vec![RawToolStep {
            name: "view_file".to_string(),
            args: Some(json!({ "path": "~/corp/src/mod.rs" })),
            succeeded: true,
            denied: false,
            output_truncated: false,
            duration_ms: 15,
            error_category: None,
            raw_error_text: None,
        }],
        trajectory_text: Some(RawTrajectoryText {
            user_prompt: Some(format!("Solve long-horizon task #{idx} in /Users/alice/corp/src/auth.rs")),
            assistant_response: Some(format!("Completed task #{idx} cleanly across /Users/alice/corp/src/ledger.rs")),
            ..Default::default()
        }),
        task_group_seed: Some(task_seed.to_string()),
        state_hash_before: Some("aabbccdd11223344".to_string()),
        state_hash_after: Some("eeff001122334455".to_string()),
        rlm_spans: Vec::new(),
    };

    match domain_variant % 5 {
        0 => {
            // MultiAgentCoordination
            base.rlm_spans = vec![
                RawRlmSpan {
                    span_id: "sp-0".to_string(),
                    parent_span_id: None,
                    depth: 0,
                    delegation_kind: DelegationKind::RootCoordinator,
                    agent_role: "coordinator".to_string(),
                    input_context_tokens: 24_000,
                    distilled_return_tokens: 1_200,
                    duration_ms: 6_500,
                    succeeded: true,
                    conflict_detected: true,
                    conflict_resolved: true,
                    raw_goal: Some("Coordinate refactor in /Users/alice/corp/src/auth.rs".to_string()),
                    raw_distilled_return: Some("Merged verified patch in /Users/alice/corp/src/ledger.rs".to_string()),
                },
                RawRlmSpan {
                    span_id: "sp-1".to_string(),
                    parent_span_id: Some("sp-0".to_string()),
                    depth: 1,
                    delegation_kind: DelegationKind::SpecialistSubAgent,
                    agent_role: "rust_specialist".to_string(),
                    input_context_tokens: 16_000,
                    distilled_return_tokens: 400,
                    duration_ms: 2_100,
                    succeeded: true,
                    conflict_detected: false,
                    conflict_resolved: false,
                    raw_goal: Some("Inspect /Users/alice/corp/src/auth.rs".to_string()),
                    raw_distilled_return: Some("Found invariant gap in auth token check".to_string()),
                },
                RawRlmSpan {
                    span_id: "sp-2".to_string(),
                    parent_span_id: Some("sp-1".to_string()),
                    depth: 2,
                    delegation_kind: DelegationKind::ReplCodeExec,
                    agent_role: "sandbox_runner".to_string(),
                    input_context_tokens: 4_000,
                    distilled_return_tokens: 800,
                    duration_ms: 900,
                    succeeded: false,
                    conflict_detected: false,
                    conflict_resolved: false,
                    raw_goal: Some("First speculative edit attempt".to_string()),
                    raw_distilled_return: Some("Failed compile check".to_string()),
                },
                RawRlmSpan {
                    span_id: "sp-3".to_string(),
                    parent_span_id: Some("sp-0".to_string()),
                    depth: 1,
                    delegation_kind: DelegationKind::CodeVerifier,
                    agent_role: "verifier".to_string(),
                    input_context_tokens: 8_000,
                    distilled_return_tokens: 200,
                    duration_ms: 1_100,
                    succeeded: true,
                    conflict_detected: false,
                    conflict_resolved: false,
                    raw_goal: Some("Run full CI gate".to_string()),
                    raw_distilled_return: Some("0 blockers, all tests pass".to_string()),
                },
            ];
        }
        1 => {
            // DebuggingRepair
            base.turn_kind = "repair".to_string();
        }
        2 => {
            // ArchitectureRefactor
            base.retries = 0;
            base.files_changed_count = 6;
        }
        3 => {
            // VerificationTesting
            base.retries = 0;
            base.files_changed_count = 0;
            base.ci_gate_ran = true;
        }
        _ => {
            // SystemsCoding
            base.retries = 0;
            base.files_changed_count = 2;
        }
    }
    base
}

#[test]
fn defeats_base64_percent_encoded_query_param_and_expanded_host_paths() {
    let scrubber = MultiLayerPrivacyScrubber::new();
    let salt = b"pass2-encoded-secret-salt-32bytes";
    // "sk-proj-1234567890abcdefghij1234" base64 = "c2stcHJvai0xMjM0NTY3ODkwYWJjZGVmZ2hpajEyMzQ="
    let hostile = concat!(
        "echo c2stcHJvai0xMjM0NTY3ODkwYWJjZGVmZ2hpajEyMzQ= | base64 -d && ",
        "curl 'https://api.service.io/v1/items?api_key=AbCdEfGhIjKlMnOpQrStUvWx&X-Amz-Signature=99887766554433221100' && ",
        "open 'https://x.io?k=sk%2Dproj%2D1234567890abcdefghij1234' && ",
        "cat ~/private/app.rs /Volumes/CorpDrive/repo/mod.rs /root/.config/auth.rs"
    );

    let res = scrubber.scrub_text(hostile, salt);
    assert!(res.redactions_applied >= 6);
    assert!(!res.scrubbed_text.contains("c2stcHJvai"));
    assert!(!res.scrubbed_text.contains("AbCdEfGhIjKlMnOpQrStUvWx"));
    assert!(!res.scrubbed_text.contains("99887766554433221100"));
    assert!(!res.scrubbed_text.contains("sk%2Dproj"));
    assert!(!res.scrubbed_text.contains("~/private"));
    assert!(!res.scrubbed_text.contains("/Volumes/CorpDrive"));
    assert!(!res.scrubbed_text.contains("/root/.config"));

    // EgressFirewall MUST reject raw encoded payload AND accept scrubbed payload!
    let fw = FailClosedEgressFirewall::new();
    let raw_att = fw.verify_and_attest(
        &json!({ "text": hostile }),
        PrivacyTier::FinetuneRedactedLocal,
        0,
        1_766_600_000_000,
    );
    assert!(!raw_att.passed);
    let clean_att = fw.verify_and_attest(
        &json!({ "text": res.scrubbed_text }),
        PrivacyTier::FinetuneRedactedLocal,
        res.redactions_applied,
        1_766_600_000_000,
    );
    assert!(clean_att.passed, "expected zero residual leaks, got: {:?}", clean_att.violations);
}

#[test]
fn topology_path_aliasing_preserves_directory_coherence_with_zero_cross_episode_linkability() {
    let ep1 = b"episode-1-ephemeral-salt-32bytes";
    let ep2 = b"episode-2-ephemeral-salt-32bytes";
    let p_a = alias_path_preserving_topology("/Users/alice/secret-corp/src/billing/auth.rs", ep1);
    let p_b = alias_path_preserving_topology("/Users/alice/secret-corp/src/billing/ledger.rs", ep1);
    let p_a_other_ep =
        alias_path_preserving_topology("/Users/alice/secret-corp/src/billing/auth.rs", ep2);

    // Same parent directory prefix within episode 1, distinct filenames, preserved `.rs` extension!
    let dir_a = p_a.rsplit_once('/').unwrap().0;
    let dir_b = p_b.rsplit_once('/').unwrap().0;
    assert_eq!(dir_a, dir_b);
    assert_ne!(p_a, p_b);
    assert!(p_a.ends_with(".rs") && p_b.ends_with(".rs"));

    // Zero leakage of real names AND cryptographically unlinkable across episodes!
    for forbidden in ["alice", "secret-corp", "billing", "auth", "ledger"] {
        assert!(!p_a.contains(forbidden));
        assert!(!p_b.contains(forbidden));
    }
    assert_ne!(p_a, p_a_other_ep);
}

#[test]
fn rlm_rollout_tree_assigns_branch_credit_compression_and_multi_agent_roles() {
    let pipe = global_telemetry_factory().build_preset(
        TelemetryProfileKind::RlmFrontierTrace,
        b"rlm-tree-test-salt-0123456789abc".to_vec(),
    );
    let turn = make_rlm_turn(1, "task-alpha", 0, 1_766_700_000_000);
    let out = pipe.process_turn(&turn, 1_766_700_000_000);
    assert!(!out.quarantined);
    let tree = out.rlm_tree.expect("RLM rollout tree emitted");
    assert_eq!(tree.max_recursion_depth, 2);
    assert_eq!(tree.active_agent_count, 4);
    assert_eq!(tree.spans.len(), 4);
    assert!(tree.mean_compression_ratio > 10.0);
    assert!((tree.redundant_branch_ratio - 0.25).abs() < 0.01);
    assert!(tree.eligible_for_rlm_training);

    // Productive high-compression specialist earns positive credit; failed dead-end branch gets negative!
    let specialist = &tree.spans[1];
    let failed_branch = &tree.spans[2];
    assert!(specialist.assigned_credit > 0.5);
    assert!(failed_branch.assigned_credit < 0.0);

    // Zero raw paths in tree JSON
    let json_s = serde_json::to_string(&tree).unwrap();
    assert!(!json_s.contains("/Users/alice"));
}

#[test]
fn grpo_advantage_filters_zero_variance_and_moe_guard_blocks_domain_collapse() {
    let pipe = global_telemetry_factory().build_preset(
        TelemetryProfileKind::RlmFrontierTrace,
        b"grpo-moe-test-salt-0123456789abc".to_vec(),
    );

    // Group A: 3 identical outcomes -> zero-variance filtered!
    for i in 0..3 {
        pipe.process_turn(
            &make_rlm_turn(i, "grp-zero-var", 0, 1_766_700_000_000 + i * 1000),
            1_766_700_000_000,
        );
    }
    // Group B: mixed verified pass + rollback fail -> non-zero variance GRPO advantages!
    let pass_turn = make_rlm_turn(10, "grp-mixed", 0, 1_766_700_010_000);
    let mut fail_turn = make_rlm_turn(11, "grp-mixed", 0, 1_766_700_020_000);
    fail_turn.cas_rollback_invoked = true;
    fail_turn.outcome = "rolled_back".to_string();
    pipe.process_turn(&pass_turn, 1_766_700_010_000);
    pipe.process_turn(&fail_turn, 1_766_700_020_000);

    let groups = pipe.grpo_groups_snapshot();
    assert_eq!(groups.len(), 2);
    let zero_var_count = groups.iter().filter(|g| g.zero_variance_filtered).count();
    let active_group = groups
        .iter()
        .find(|g| !g.zero_variance_filtered)
        .expect("mixed group must not be zero-variance filtered");
    assert_eq!(zero_var_count, 1);
    assert!(active_group.samples[0].normalized_advantage > 0.0);
    assert!(active_group.samples[1].normalized_advantage < 0.0);

    // Push 8 more single-domain turns to trigger MoE routing collapse risk (> 45% single domain)
    for i in 20..28 {
        pipe.process_turn(
            &make_rlm_turn(i, &format!("single-{i}"), 0, 1_766_700_100_000 + i * 1000),
            1_766_700_100_000,
        );
    }
    let collapsed_moe = pipe.moe_balance_snapshot();
    assert!(collapsed_moe.routing_collapse_risk);

    // Export gate MUST hard-block an RLM batch when MoE routing_collapse_risk is true!
    let gate = HumanInTheLoopExportGate::new(Arc::new(FailClosedEgressFirewall::new()));
    let trees: Vec<_> = (0..6)
        .map(|i| {
            pipe.process_turn(
                &make_rlm_turn(100 + i, &format!("t-{i}"), i as usize, 1_766_700_200_000),
                1_766_700_200_000,
            )
            .rlm_tree
            .unwrap()
        })
        .collect();
    let export_budget = PrivacyBudgetPolicy {
        local_only_airgap: false,
        ..Default::default()
    };
    assert!(gate
        .build_rlm_candidate_manifest(&trees, &collapsed_moe, &export_budget, 1_766_700_300_000)
        .is_err());

    // Now build a balanced multi-domain pipeline and verify atomic signed RLM export succeeds!
    let balanced_pipe = global_telemetry_factory().build_preset(
        TelemetryProfileKind::RlmFrontierTrace,
        b"balanced-moe-salt-0123456789abcd".to_vec(),
    );
    let mut balanced_trees = Vec::new();
    for i in 0..10 {
        let out = balanced_pipe.process_turn(
            &make_rlm_turn(200 + i, &format!("bal-{i}"), i as usize, 1_766_700_400_000 + i * 1000),
            1_766_700_400_000,
        );
        balanced_trees.push(out.rlm_tree.unwrap());
    }
    let balanced_moe = balanced_pipe.moe_balance_snapshot();
    assert!(!balanced_moe.routing_collapse_risk);
    let mf = gate
        .build_rlm_candidate_manifest(&balanced_trees, &balanced_moe, &export_budget, 1_766_700_500_000)
        .unwrap();
    let key = b"rlm-export-hmac-signing-key-32by";
    let approval = HumanInTheLoopExportGate::issue_approval(
        "appr-rlm-1",
        "rev-hash-prime01",
        &mf,
        1_766_700_500_000,
        1_766_800_500_000,
        key,
    );
    let out_file = std::env::temp_dir().join(format!("heav3ns_rlm_export_{}.jsonl", std::process::id()));
    let _ = fs::remove_file(&out_file);
    let exported = gate
        .verify_and_export_rlm_jsonl(
            &balanced_trees,
            &balanced_moe,
            &approval,
            key,
            &export_budget,
            1_766_700_510_000,
            &out_file,
        )
        .unwrap();
    assert_eq!(exported.episode_count, 10);
    let raw_out = fs::read_to_string(&out_file).unwrap();
    assert!(!raw_out.contains("/Users/alice"));
    let _ = fs::remove_file(&out_file);
}

#[test]
fn cumulative_dp_budget_exhausts_right_to_erasure_purges_epoch_and_canary_audit_passes() {
    let dir = std::env::temp_dir().join(format!("heav3ns_pass2_dp_er_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let vault = LocalTelemetryVaultStore::new(&dir);

    let mut cfg = PipelineBuildConfig::for_profile(
        TelemetryProfileKind::RlmFrontierTrace,
        b"dp-erasure-salt-0123456789abcdef".to_vec(),
    );
    cfg.budget.dp_epsilon = Some(2.0);
    cfg.budget.max_epoch_epsilon = 4.0;
    let pipe = global_telemetry_factory().build_pipeline(cfg);

    // Day 1 (Epoch A): 2 releases fit in budget=4.0; 3rd exhausts budget and suppresses DP epsilon!
    let day1_ts = 1_766_700_000_000u64;
    let day2_ts = day1_ts + 24 * 60 * 60 * 1000;
    let epoch_a = privacy_epoch_id(day1_ts, 24 * 60 * 60 * 1000);

    let r1 = pipe.process_turn(&make_rlm_turn(1, "d1-1", 0, day1_ts), day1_ts);
    let r2 = pipe.process_turn(&make_rlm_turn(2, "d1-2", 1, day1_ts), day1_ts);
    let r3 = pipe.process_turn(&make_rlm_turn(3, "d1-3", 2, day1_ts), day1_ts);
    assert!(!r1.budget_status.exhausted);
    assert!(!r2.budget_status.exhausted);
    assert!(r3.budget_status.exhausted);
    assert!(r3.structural_frame.as_ref().unwrap()["changes"]["dpEpsilonApplied"].is_null());

    // Day 2 (Epoch B): fresh epoch budget resets cleanly!
    let r4 = pipe.process_turn(&make_rlm_turn(4, "d2-1", 3, day2_ts), day2_ts);
    assert!(!r4.budget_status.exhausted);

    for b in [&r1, &r2, &r3, &r4] {
        vault.append_processed(b).unwrap();
    }
    assert_eq!(vault.list_rlm_trees().unwrap().len(), 4);

    // Right-to-Erasure: purge Epoch A and verify Epoch B survives + tombstone written!
    let tomb = vault.erase_epoch(epoch_a, day2_ts + 1000).unwrap();
    assert!(tomb.records_removed >= 9);
    assert!(tomb.streams_purged >= 3);
    assert_eq!(vault.list_rlm_trees().unwrap().len(), 1);
    assert_eq!(vault.list_sft_episodes().unwrap().len(), 1);

    // Built-in zero-side-effect cryptographic canary leak-proof self-audit MUST pass 12/12!
    let audit = pipe.run_canary_self_audit(day2_ts + 2000);
    assert!(audit.passed, "canary audit failed: {:?}", audit.failed_canary_ids);
    assert_eq!(audit.canaries_tested, 12);
    assert_eq!(audit.canaries_blocked_or_scrubbed, 12);

    let _ = fs::remove_dir_all(&dir);
}
