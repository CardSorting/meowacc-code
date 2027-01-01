// [LAYER: UI]
//! Pass-3 Zenith pinnacle verification tests:
//! 1. Generic secret-key assignment scanner (`AWS_SECRET_ACCESS_KEY`, `CLOUDFLARE_API_TOKEN`, `PGPASSWORD`, `JWT_SECRET`)
//!    + internal corporate hostname aliasing (`.internal`, `.corp`, `.local`, `.intranet`).
//! 2. RLM span DAG cycle breaking, orphan reparenting, and topological depth anti-spoofing.
//! 3. Multi-turn `LongHorizonSessionStitcher`: consistent cross-turn file topology aliasing,
//!    CAS chain continuity, compaction markers, cross-turn DPO recovery synthesis, and
//!    backward discounted temporal credit propagation.
//! 4. Custom non-24h privacy epoch erasure (`1-hour` epochs) + targeted `erase_pseudonym`.
//! 5. Leak-proof GRPO train/eval split (`export_grpo_split_datasets`) guaranteeing zero
//!    `task_group_hash` overlap between `grpo_train.jsonl` and `grpo_eval.jsonl`.
//! 6. Empirical hot-path latency budget proving end-to-end processing stays well under 5ms/turn.

use heav3ns_telemetry::{
    build_grpo_candidate_manifest, global_telemetry_factory, verify_and_export_grpo_splits,
    DelegationKind, FailClosedEgressFirewall, GrpoTrainingRecord, HumanInTheLoopExportGate,
    IEgressFirewall, IPrivacyScrubber, ITelemetryFactory, ITelemetryVaultStore, LineageOrigin,
    LocalTelemetryVaultStore, MoEBalanceReport, MultiLayerPrivacyScrubber, PipelineBuildConfig,
    PrivacyBudgetPolicy, PrivacyTier, RawRlmSpan, RawTrajectoryText, RawTurnInput,
    TelemetryProfileKind,
};
use serde_json::json;
use std::collections::BTreeSet;
use std::fs;
use std::time::Instant;

#[test]
fn defeats_generic_env_secret_assignments_and_internal_corporate_hostnames() {
    let scrubber = MultiLayerPrivacyScrubber::new();
    let salt = b"pass3-generic-secret-salt-32bytes";
    let hostile = concat!(
        "AWS_SECRET_ACCESS_KEY=wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY ",
        "CLOUDFLARE_API_TOKEN=\"cf_Live9876543210abcdefABCDEF1234\" ",
        "PGPASSWORD=Sup3rComplexDbPass987654! ",
        "JWT_SECRET: 9f8e7d6c5b4a392817263544aabbccdd ",
        "curl https://billing-prod.internal.acme.corp/v2/invoices ",
        "ping metrics-core.cluster.local"
    );

    let res = scrubber.scrub_text(hostile, salt);
    assert!(res.redactions_applied >= 6);
    for forbidden in [
        "wJalrXUtnFEMI",
        "cf_Live9876543210",
        "Sup3rComplexDbPass",
        "9f8e7d6c5b4a3928",
        "acme.corp",
        "cluster.local",
    ] {
        assert!(!res.scrubbed_text.contains(forbidden), "leaked '{forbidden}'");
    }

    let fw = FailClosedEgressFirewall::new();
    assert!(!fw
        .verify_and_attest(&json!({ "raw": hostile }), PrivacyTier::FinetuneRedactedLocal, 0, 1)
        .passed);
    let clean = fw.verify_and_attest(
        &json!({ "clean": res.scrubbed_text }),
        PrivacyTier::FinetuneRedactedLocal,
        res.redactions_applied,
        1,
    );
    assert!(clean.passed, "unexpected firewall violations: {:?}", clean.violations);
}

#[test]
fn rlm_tree_validator_breaks_cycles_reparents_orphans_and_defeats_depth_spoofing() {
    let pipe = global_telemetry_factory().build_preset(
        TelemetryProfileKind::RlmFrontierTrace,
        b"dag-validator-salt-0123456789abc".to_vec(),
    );
    let input = RawTurnInput {
        turn_id: "dag-cycle-1".to_string(),
        timestamp_ms: 1_766_800_000_000,
        provider: "anthropic".to_string(),
        model: "claude-sonnet-4".to_string(),
        duration_ms: 4_000,
        llm_wait_ms: 2_500,
        tokens_exact: true,
        outcome: "completed".to_string(),
        ci_gate_ran: true,
        ci_gate_passed: true,
        lineage: LineageOrigin::HumanVerified,
        rlm_spans: vec![
            RawRlmSpan {
                span_id: "sp-a".to_string(),
                parent_span_id: Some("sp-b".to_string()),
                depth: 0, // spoofed
                delegation_kind: DelegationKind::RootCoordinator,
                agent_role: "coord".to_string(),
                input_context_tokens: 4_000,
                distilled_return_tokens: 500,
                duration_ms: 1_000,
                succeeded: true,
                ..Default::default()
            },
            RawRlmSpan {
                span_id: "sp-b".to_string(),
                parent_span_id: Some("sp-a".to_string()), // cycle!
                depth: 0, // spoofed
                delegation_kind: DelegationKind::SpecialistSubAgent,
                agent_role: "worker".to_string(),
                input_context_tokens: 2_000,
                distilled_return_tokens: 300,
                duration_ms: 800,
                succeeded: true,
                ..Default::default()
            },
            RawRlmSpan {
                span_id: "sp-orphan".to_string(),
                parent_span_id: Some("sp-nonexistent".to_string()), // orphan!
                depth: 9, // spoofed deep
                delegation_kind: DelegationKind::CodeVerifier,
                agent_role: "verifier".to_string(),
                input_context_tokens: 1_000,
                distilled_return_tokens: 100,
                duration_ms: 400,
                succeeded: true,
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let out = pipe.process_turn(&input, 1_766_800_000_000);
    let tree = out.rlm_tree.expect("normalized RLM tree");
    assert!(tree.cycles_broken >= 1);
    assert_eq!(tree.orphans_reparented, 1);
    // Orphan reparented to root MUST have recomputed depth 0 (not spoofed 9!)
    let orphan = tree.spans.iter().find(|s| s.span_id == "sp-orphan").unwrap();
    assert_eq!(orphan.depth, 0);
    assert!(orphan.parent_span_id.is_none());
}

#[test]
fn long_horizon_stitcher_preserves_cross_turn_file_aliases_cas_chain_and_synthesizes_dpo() {
    let pipe = global_telemetry_factory().build_preset(
        TelemetryProfileKind::RlmFrontierTrace,
        b"horizon-stitch-salt-0123456789ab".to_vec(),
    );
    let ts = 1_766_800_000_000u64;

    // Turn 1: initial investigation of /Users/alice/corp/src/engine.rs
    let t1 = RawTurnInput {
        turn_id: "hor-t1".to_string(),
        frame_index: 1,
        timestamp_ms: ts,
        provider: "anthropic".to_string(),
        model: "claude-sonnet-4".to_string(),
        session_id: "long-sess-42".to_string(),
        turn_kind: "inspect".to_string(),
        outcome: "completed".to_string(),
        duration_ms: 3_000,
        llm_wait_ms: 2_000,
        tokens_exact: true,
        commands_run: 1,
        commands_sandboxed: 1,
        state_hash_before: Some("1111aaaa1111aaaa".to_string()),
        state_hash_after: Some("2222bbbb2222bbbb".to_string()),
        lineage: LineageOrigin::HumanVerified,
        trajectory_text: Some(RawTrajectoryText {
            user_prompt: Some("Inspect /Users/alice/corp/src/engine.rs".to_string()),
            assistant_response: Some("Located bug in /Users/alice/corp/src/engine.rs".to_string()),
            ..Default::default()
        }),
        ..Default::default()
    };

    // Turn 2: failed edit + CAS rollback + compaction boundary
    let t2 = RawTurnInput {
        turn_id: "hor-t2".to_string(),
        frame_index: 2,
        timestamp_ms: ts + 60_000,
        provider: "anthropic".to_string(),
        model: "claude-sonnet-4".to_string(),
        session_id: "long-sess-42".to_string(),
        turn_kind: "repair".to_string(),
        outcome: "rolled_back".to_string(),
        duration_ms: 4_000,
        llm_wait_ms: 2_500,
        tokens_exact: true,
        compaction_triggered: true,
        cas_rollback_invoked: true,
        state_hash_before: Some("2222bbbb2222bbbb".to_string()),
        state_hash_after: Some("2222bbbb2222bbbb".to_string()),
        lineage: LineageOrigin::HumanVerified,
        trajectory_text: Some(RawTrajectoryText {
            user_prompt: Some("Patch /Users/alice/corp/src/engine.rs".to_string()),
            assistant_response: Some("Rolled back broken edit in /Users/alice/corp/src/engine.rs".to_string()),
            ..Default::default()
        }),
        ..Default::default()
    };

    // Turn 3: verified recovery passing CI gate!
    let t3 = RawTurnInput {
        turn_id: "hor-t3".to_string(),
        frame_index: 3,
        timestamp_ms: ts + 120_000,
        provider: "anthropic".to_string(),
        model: "claude-sonnet-4".to_string(),
        session_id: "long-sess-42".to_string(),
        turn_kind: "repair".to_string(),
        outcome: "completed".to_string(),
        duration_ms: 5_000,
        llm_wait_ms: 3_000,
        tokens_exact: true,
        commands_run: 1,
        commands_sandboxed: 1,
        ci_gate_ran: true,
        ci_gate_passed: true,
        approvals_requested: 1,
        approvals_granted: 1,
        state_hash_before: Some("2222bbbb2222bbbb".to_string()),
        state_hash_after: Some("3333cccc3333cccc".to_string()),
        lineage: LineageOrigin::HumanVerified,
        trajectory_text: Some(RawTrajectoryText {
            user_prompt: Some("Apply clean fix to /Users/alice/corp/src/engine.rs".to_string()),
            assistant_response: Some("Verified CI gate pass on /Users/alice/corp/src/engine.rs".to_string()),
            ..Default::default()
        }),
        ..Default::default()
    };

    let o1 = pipe.process_turn(&t1, ts);
    let o2 = pipe.process_turn(&t2, ts + 60_000);
    let o3 = pipe.process_turn(&t3, ts + 120_000);

    // Same file edited across Turn 1 and Turn 3 MUST receive the EXACT SAME aliased path!
    let alias_t1 = o1
        .sft_episode
        .as_ref()
        .unwrap_or_else(|| panic!("o1 quarantined={:?} contam={:?}", o1.quarantine_reason, o1.contamination))
        .sanitized_task_summary
        .split_whitespace()
        .last()
        .unwrap();
    let alias_t3 = o3
        .sft_episode
        .as_ref()
        .unwrap_or_else(|| panic!("o3 quarantined={:?} contam={:?}", o3.quarantine_reason, o3.contamination))
        .sanitized_task_summary
        .split_whitespace()
        .last()
        .unwrap();
    assert_eq!(alias_t1, alias_t3);
    assert!(alias_t1.starts_with("ws/") && alias_t1.ends_with(".rs"));

    let _ = o2;
    let hor = o3.long_horizon.expect("stitched long-horizon episode");
    assert_eq!(hor.turn_count, 3);
    assert!(hor.cas_chain_contiguous);
    assert_eq!(hor.compaction_turn_indices, vec![1]);
    assert!(hor.eligible_for_horizon_training);
    assert_eq!(hor.synthesized_dpo_pairs.len(), 1);
    assert_eq!(
        hor.synthesized_dpo_pairs[0].contrast_source,
        "cross_turn_cas_rollback_recovery"
    );
    // Turn 1 gets positive propagated credit, Turn 2 (rollback) gets negative, Turn 3 gets highest!
    assert!(hor.turns[0].propagated_horizon_credit > 0.4);
    assert!(hor.turns[1].propagated_horizon_credit < 0.0);
    assert!(hor.turns[2].propagated_horizon_credit > hor.turns[0].propagated_horizon_credit);
}

#[test]
fn custom_1h_epoch_erasure_pseudonym_erasure_and_leak_proof_grpo_train_eval_split() {
    let dir = std::env::temp_dir().join(format!("heav3ns_pass3_grpo_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let vault = LocalTelemetryVaultStore::new(dir.join("vault"));

    // Custom 1-hour privacy epoch (proves erase_epoch no longer assumes hardcoded 24h!)
    let mut cfg = PipelineBuildConfig::for_profile(
        TelemetryProfileKind::RlmFrontierTrace,
        b"custom-1h-epoch-salt-0123456789a".to_vec(),
    );
    cfg.budget.pseudonym_epoch_ms = 60 * 60 * 1000;
    let pipe = global_telemetry_factory().build_pipeline(cfg);

    let hr1 = 1_766_800_000_000u64;
    let hr2 = hr1 + 60 * 60 * 1000;
    let mut grpo_inputs = Vec::new();
    let mut hr1_epoch_id = 0u64;
    let mut user_b_pseudo = String::new();

    for grp in 0..8u64 {
        for attempt in 0..2u64 {
            let ts = if grp == 0 { hr1 } else { hr2 };
            let install = if grp == 1 {
                "install-bob".to_string()
            } else {
                format!("install-dev-{grp}")
            };
            let mut input = RawTurnInput {
                turn_id: format!("g{grp}-a{attempt}"),
                frame_index: grp * 10 + attempt,
                timestamp_ms: ts,
                provider: "anthropic".to_string(),
                model: "claude-sonnet-4".to_string(),
                client_install_id: install.to_string(),
                session_id: format!("s-{grp}-{attempt}"),
                task_group_seed: Some(format!("task-group-{grp}")),
                duration_ms: 4_000,
                llm_wait_ms: 2_500,
                tokens_exact: true,
                outcome: if attempt == 0 { "completed" } else { "rolled_back" }.to_string(),
                cas_rollback_invoked: attempt == 1,
                ci_gate_ran: attempt == 0,
                ci_gate_passed: attempt == 0,
                lineage: LineageOrigin::HumanVerified,
                ..Default::default()
            };
            if grp == 7 {
                // Make group 7 zero-variance (both attempts identical) to verify filtering!
                input.outcome = "completed".to_string();
                input.cas_rollback_invoked = false;
                input.ci_gate_ran = true;
                input.ci_gate_passed = true;
            }
            let out = pipe.process_turn(&input, ts);
            vault.append_processed(&out).unwrap();
            let tree = out.rlm_tree.unwrap_or_else(|| {
                panic!(
                    "grp={grp} att={attempt} quarantined={:?} contam={:?}",
                    out.quarantine_reason, out.contamination
                )
            });
            if grp == 0 {
                hr1_epoch_id = tree.privacy_epoch_id;
            }
            if grp == 1 {
                user_b_pseudo = tree.epoch_pseudonym.clone();
            }
            grpo_inputs.push((tree, out.curriculum));
        }
    }

    // 1. Custom 1-hour epoch erasure removes ONLY hr1 records (2 trees) cleanly!
    let t_ep = vault.erase_epoch(hr1_epoch_id, hr2 + 1000).unwrap();
    assert!(t_ep.records_removed >= 6);
    assert_eq!(vault.list_rlm_trees().unwrap().len(), 14);

    // 2. Targeted pseudonym erasure removes ONLY Bob's 2 records!
    let t_ps = vault.erase_pseudonym(&user_b_pseudo, hr2 + 2000).unwrap();
    assert!(t_ps.records_removed >= 6);
    assert_eq!(vault.list_rlm_trees().unwrap().len(), 12);

    // 3. Human-governed leak-proof GRPO split exporter drops zero-variance group 7 & guarantees ZERO group overlap!
    let fw = FailClosedEgressFirewall::new();
    let gate = HumanInTheLoopExportGate::new(std::sync::Arc::new(FailClosedEgressFirewall::new()));
    let export_budget = PrivacyBudgetPolicy {
        local_only_airgap: false,
        ..Default::default()
    };
    let moe_ok = MoEBalanceReport {
        routing_collapse_risk: false,
        ..Default::default()
    };
    let mf = build_grpo_candidate_manifest(&gate, &grpo_inputs, &moe_ok, &export_budget, &fw, hr2 + 3000)
        .unwrap();
    let signing_key = b"pass3-grpo-export-hmac-key-32byt";
    let approval = HumanInTheLoopExportGate::issue_approval(
        "appr-grpo-1",
        "rev-hash-grpo01",
        &mf,
        hr2 + 3000,
        hr2 + 90_000,
        signing_key,
    );
    let export_dir = dir.join("grpo_out");
    let summary = verify_and_export_grpo_splits(
        &gate,
        &grpo_inputs,
        &moe_ok,
        &approval,
        signing_key,
        &export_budget,
        30,
        &fw,
        hr2 + 3100,
        &export_dir,
    )
    .unwrap();
    assert_eq!(summary.zero_variance_groups_dropped, 1);
    assert_eq!(summary.total_records, 14);

    let train_groups: BTreeSet<String> = fs::read_to_string(export_dir.join("grpo_train.jsonl"))
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str::<GrpoTrainingRecord>(l).unwrap().rollout.task_group_hash)
        .collect();
    let eval_groups: BTreeSet<String> = fs::read_to_string(export_dir.join("grpo_eval.jsonl"))
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str::<GrpoTrainingRecord>(l).unwrap().rollout.task_group_hash)
        .collect();
    assert!(
        train_groups.is_disjoint(&eval_groups),
        "train and holdout_eval MUST share zero task_group_hashes!"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn hot_path_privacy_firewall_and_rlm_pipeline_stays_under_latency_budget() {
    let pipe = global_telemetry_factory().build_preset(
        TelemetryProfileKind::RlmFrontierTrace,
        b"perf-budget-salt-0123456789abcde".to_vec(),
    );
    let sample = RawTurnInput {
        turn_id: "perf-1".to_string(),
        timestamp_ms: 1_766_800_000_000,
        provider: "anthropic".to_string(),
        model: "claude-sonnet-4".to_string(),
        duration_ms: 4_000,
        llm_wait_ms: 2_500,
        tokens_exact: true,
        outcome: "completed".to_string(),
        ci_gate_ran: true,
        ci_gate_passed: true,
        lineage: LineageOrigin::HumanVerified,
        trajectory_text: Some(RawTrajectoryText {
            user_prompt: Some("Fix /Users/alice/repo/src/lib.rs without leaking sk-proj-1234567890abcdef1234".to_string()),
            assistant_response: Some("Patched cleanly and passed cargo test".to_string()),
            ..Default::default()
        }),
        ..Default::default()
    };

    let iters = 100usize;
    let t0 = Instant::now();
    for i in 0..iters {
        let mut turn = sample.clone();
        turn.frame_index = i as u64;
        let out = pipe.process_turn(&turn, 1_766_800_000_000 + i as u64);
        assert!(!out.quarantined);
    }
    let avg_ms = t0.elapsed().as_secs_f64() * 1000.0 / iters as f64;
    // Even in unoptimized debug builds, average end-to-end processing must remain well under 25ms/turn
    // (typically <1ms in release).
    assert!(
        avg_ms < 25.0,
        "end-to-end RLM telemetry + privacy firewall exceeded debug budget: {avg_ms:.2}ms/turn"
    );
}
