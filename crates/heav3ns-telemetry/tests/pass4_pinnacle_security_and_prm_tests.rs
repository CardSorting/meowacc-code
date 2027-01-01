// [LAYER: UI]
//! Pass-4 Zenith pinnacle adversarial verification tests:
//! 1. Two-phase verify-then-commit: quarantined leaky turns NEVER poison horizon_stitcher,
//!    GRPO groups, or diversity_auditor snapshots.
//! 2. Hex-encoded and literal `\u00XX`/`\xXX` backslash-escaped secret smuggling interdiction.
//! 3. CSPRNG ephemeral salt replacement on empty/all-zero weak salts + persistent `0o600` vault salt.
//! 4. Tamper-evident SHA-256 audit chain verification and single-byte tamper detection.
//! 5. Long-horizon multi-step (4-turn lookback) DPO recovery synthesis + FIFO eviction compaction index integrity.
//! 6. Firewall-audited, leak-proof Process Reward Model (PRM) step-level dataset export.

use heav3ns_telemetry::plumbing::entropy_salt::is_strong_pseudonym_salt;
use heav3ns_telemetry::{
    build_prm_candidate_manifest, global_telemetry_factory, verify_and_export_prm_splits,
    DelegationKind, FailClosedEgressFirewall, HumanInTheLoopExportGate, IEgressFirewall,
    IPrivacyScrubber, IRlmTreeExtractor, ITelemetryVaultStore, LineageOrigin,
    LocalTelemetryVaultStore, MoEBalanceReport, MultiLayerPrivacyScrubber, PipelineBuildConfig,
    PrivacyBudgetPolicy, PrivacyTier, PrmStepRecord, RawRlmSpan, RawTurnInput, RlmRolloutTree,
    RlmSpanNode, RlvrRewardVector, TelemetryFactory, TelemetryProfileKind, VerificationTier,
};
use serde_json::json;
use std::collections::BTreeSet;
use std::fs;
use std::sync::Arc;

struct IntentionallyLeakyRlmExtractor;

impl IRlmTreeExtractor for IntentionallyLeakyRlmExtractor {
    fn extract_rlm_tree(
        &self,
        _input: &RawTurnInput,
        reward: &RlvrRewardVector,
        _scrubber: &dyn IPrivacyScrubber,
        _budget: &PrivacyBudgetPolicy,
        _salt: &[u8],
        _min_verification: VerificationTier,
    ) -> RlmRolloutTree {
        RlmRolloutTree {
            schema: "heav3ns.rlm.rollout/v1".to_string(),
            rollout_id: "rlm-leaky-001".to_string(),
            task_group_hash: "grp-leaky-001".to_string(),
            privacy_epoch_id: 1,
            epoch_pseudonym: "inst-leaky-001".to_string(),
            coarsened_timestamp_ms: 1_766_900_000_000,
            provider: "anthropic".to_string(),
            model: "claude-sonnet-4".to_string(),
            harness_version: "1.1.17".to_string(),
            lineage: LineageOrigin::HumanVerified,
            max_recursion_depth: 0,
            active_agent_count: 1,
            wavefront_parallelism: 1,
            mean_compression_ratio: 1.0,
            redundant_branch_ratio: 0.0,
            cycles_broken: 0,
            orphans_reparented: 0,
            state_hash_before: None,
            state_hash_after: None,
            spans: vec![RlmSpanNode {
                span_id: "sp-0".to_string(),
                parent_span_id: None,
                depth: 0,
                delegation_kind: DelegationKind::RootCoordinator,
                agent_role: "coord".to_string(),
                input_tokens_bucket: "1k_4k".to_string(),
                output_tokens_bucket: "0_256".to_string(),
                context_compression_ratio: 4.0,
                duration_ms_bucket: "51_500ms".to_string(),
                succeeded: true,
                conflict_detected: false,
                conflict_resolved: false,
                sanitized_goal: "leaked sk-proj-99887766554433221100abcdef".to_string(),
                sanitized_distilled_return: "ok".to_string(),
                assigned_credit: 0.9,
            }],
            terminal_reward: reward.clone(),
            redactions_applied: 0,
            eligible_for_rlm_training: true,
        }
    }
}

#[test]
fn quarantined_turn_never_poisons_horizon_stitcher_grpo_groups_or_diversity_auditor() {
    let factory =
        TelemetryFactory::new().with_rlm_extractor(Arc::new(IntentionallyLeakyRlmExtractor));
    let pipe = factory.build_preset(
        TelemetryProfileKind::RlmFrontierTrace,
        b"two-phase-commit-salt-0123456789".to_vec(),
    );
    let input = RawTurnInput {
        turn_id: "poison-1".to_string(),
        timestamp_ms: 1_766_900_000_000,
        provider: "anthropic".to_string(),
        model: "claude-sonnet-4".to_string(),
        duration_ms: 4_000,
        llm_wait_ms: 2_500,
        tokens_exact: true,
        outcome: "completed".to_string(),
        ci_gate_ran: true,
        ci_gate_passed: true,
        lineage: LineageOrigin::HumanVerified,
        ..Default::default()
    };

    let out = pipe.process_turn(&input, 1_766_900_000_000);
    assert!(out.quarantined);
    assert!(out.rlm_tree.is_none());
    assert!(out.long_horizon.is_none());
    // Two-phase verify-then-commit guarantee: ZERO state leaked into snapshots!
    assert!(pipe.long_horizons_snapshot().is_empty());
    assert!(pipe.grpo_groups_snapshot().is_empty());
    assert_eq!(pipe.diversity_snapshot().total_episodes, 0);
}

#[test]
fn defeats_hex_encoded_and_backslash_unicode_escaped_secret_smuggling() {
    let scrubber = MultiLayerPrivacyScrubber::new();
    let salt = b"pass4-hex-unicode-salt-012345678";
    // Hex of "sk-proj-1234567890abcdefghij"
    let hostile = concat!(
        "xxd -r -p <<< 736b2d70726f6a2d313233343536373839306162636465666768696a && ",
        "echo sk\\u002dproj\\x2d1234567890abcdefghij1234"
    );

    let res = scrubber.scrub_text(hostile, salt);
    assert!(res.redactions_applied >= 2);
    assert!(!res.scrubbed_text.contains("736b2d70726f6a"));
    assert!(!res.scrubbed_text.contains("1234567890abcdefghij"));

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
    assert!(clean.passed, "residual violations: {:?}", clean.violations);
}

#[test]
fn ephemeral_csprng_salt_replaces_weak_salts_and_vault_audit_chain_detects_tampering() {
    let c1 = PipelineBuildConfig::for_profile(TelemetryProfileKind::StrictStructural, Vec::new());
    let c2 =
        PipelineBuildConfig::for_profile(TelemetryProfileKind::StrictStructural, vec![0u8; 32]);
    assert!(is_strong_pseudonym_salt(&c1.pseudonym_salt));
    assert!(is_strong_pseudonym_salt(&c2.pseudonym_salt));
    assert_ne!(c1.pseudonym_salt, c2.pseudonym_salt);

    let dir = std::env::temp_dir().join(format!("heav3ns_pass4_chain_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let vault = LocalTelemetryVaultStore::new(&dir);
    let s1 = vault.load_or_create_vault_salt().unwrap();
    let s2 = vault.load_or_create_vault_salt().unwrap();
    assert_eq!(s1, s2);
    assert!(is_strong_pseudonym_salt(&s1));

    let pipe = global_telemetry_factory().build_preset(TelemetryProfileKind::RlmFrontierTrace, s1);
    for i in 0..3u64 {
        let turn = RawTurnInput {
            turn_id: format!("chain-t-{i}"),
            frame_index: i,
            timestamp_ms: 1_766_900_000_000 + i * 1000,
            provider: "anthropic".to_string(),
            model: "claude-sonnet-4".to_string(),
            duration_ms: 4_000,
            llm_wait_ms: 2_500,
            tokens_exact: true,
            outcome: "completed".to_string(),
            ci_gate_ran: true,
            ci_gate_passed: true,
            lineage: LineageOrigin::HumanVerified,
            ..Default::default()
        };
        let out = pipe.process_turn(&turn, 1_766_900_000_000 + i * 1000);
        vault.append_processed(&out).unwrap();
    }
    let _ = vault.erase_epoch(999_999, 1_766_900_010_000).unwrap();

    let ok_check = vault.verify_audit_chain().unwrap();
    assert!(ok_check.intact);
    assert_eq!(ok_check.entries_verified, 4);

    // Tamper with line 2 of `audit_chain.jsonl` -> chain verification MUST catch seq 2!
    let chain_path = dir.join("audit_chain.jsonl");
    let raw = fs::read_to_string(&chain_path).unwrap();
    let tampered = raw.replacen("append_attested", "tampered_event!", 1);
    fs::write(&chain_path, tampered).unwrap();
    let bad_check = vault.verify_audit_chain().unwrap();
    assert!(!bad_check.intact);
    assert_eq!(bad_check.first_broken_seq, Some(1));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn long_horizon_multi_step_recovery_dpo_fifo_compaction_indices_and_prm_export() {
    let pipe = global_telemetry_factory().build_preset(
        TelemetryProfileKind::RlmFrontierTrace,
        b"horizon-prm-salt-0123456789abcde".to_vec(),
    );
    let ts = 1_766_900_000_000u64;
    let mut prm_trees = Vec::new();

    // Multi-step recovery: Turn 0 fails/rolls back -> Turn 1 compacts -> Turn 2 inspects -> Turn 3 passes CI!
    for step in 0..4u64 {
        let input = RawTurnInput {
            turn_id: format!("ms-{step}"),
            frame_index: step,
            timestamp_ms: ts + step * 10_000,
            provider: "anthropic".to_string(),
            model: "claude-sonnet-4".to_string(),
            client_install_id: format!("install-prm-{}", step % 8),
            session_id: "multi-step-sess".to_string(),
            task_group_seed: Some("multi-step-grp".to_string()),
            duration_ms: 4_000,
            llm_wait_ms: 2_500,
            tokens_exact: true,
            outcome: if step == 0 { "rolled_back" } else { "completed" }.to_string(),
            cas_rollback_invoked: step == 0,
            compaction_triggered: step == 1,
            ci_gate_ran: step == 3,
            ci_gate_passed: step == 3,
            lineage: LineageOrigin::HumanVerified,
            rlm_spans: vec![
                RawRlmSpan {
                    span_id: "sp-root".to_string(),
                    parent_span_id: None,
                    depth: 0,
                    delegation_kind: DelegationKind::RootCoordinator,
                    agent_role: "coord".to_string(),
                    input_context_tokens: 12_000,
                    distilled_return_tokens: 400,
                    duration_ms: 2_000,
                    succeeded: step != 0,
                    raw_goal: Some(format!("Step {step} root goal")),
                    raw_distilled_return: Some(format!("Step {step} verified outcome")),
                    ..Default::default()
                },
                RawRlmSpan {
                    span_id: "sp-child".to_string(),
                    parent_span_id: Some("sp-root".to_string()),
                    depth: 1,
                    delegation_kind: DelegationKind::CodeVerifier,
                    agent_role: "verifier".to_string(),
                    input_context_tokens: 6_000,
                    distilled_return_tokens: 150,
                    duration_ms: 900,
                    succeeded: step != 0,
                    raw_goal: Some("Run verifier".to_string()),
                    raw_distilled_return: Some("Checked cleanly".to_string()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let out = pipe.process_turn(&input, ts + step * 10_000);
        if step == 3 {
            let hor = out.long_horizon.as_ref().unwrap();
            assert_eq!(hor.synthesized_dpo_pairs.len(), 1);
            assert_eq!(hor.synthesized_dpo_pairs[0].prompt_context, "horizon_turn_0_to_3");
        }
        prm_trees.push(out.rlm_tree.unwrap());
    }

    // Stress 68 more turns in the same session to verify FIFO eviction keeps compaction indices 100% accurate!
    let mut last_hor = None;
    for i in 4..72u64 {
        let input = RawTurnInput {
            turn_id: format!("ms-{i}"),
            frame_index: i,
            timestamp_ms: ts + i * 10_000,
            provider: "anthropic".to_string(),
            model: "claude-sonnet-4".to_string(),
            client_install_id: format!("install-prm-{}", i % 8),
            session_id: "multi-step-sess".to_string(),
            task_group_seed: Some(format!("grp-{}", i % 6)),
            duration_ms: 4_000,
            llm_wait_ms: 2_500,
            tokens_exact: true,
            outcome: if i % 5 == 0 { "rolled_back" } else { "completed" }.to_string(),
            cas_rollback_invoked: i % 5 == 0,
            compaction_triggered: i % 7 == 0,
            ci_gate_ran: i % 5 != 0,
            ci_gate_passed: i % 5 != 0,
            lineage: LineageOrigin::HumanVerified,
            ..Default::default()
        };
        let out = pipe.process_turn(&input, ts + i * 10_000);
        if i < 16 {
            prm_trees.push(out.rlm_tree.unwrap());
        }
        last_hor = out.long_horizon;
    }
    let hor = last_hor.unwrap();
    assert_eq!(hor.turn_count, 64);
    assert!(hor.synthesized_dpo_pairs.len() <= 16);
    for &idx in &hor.compaction_turn_indices {
        assert!(hor.turns[idx].compaction_occurred, "stale compaction index {idx}");
    }

    // Export human-approved, firewall-audited, group-split PRM step datasets (verified trees only)
    let eligible_prm_trees: Vec<RlmRolloutTree> = prm_trees
        .into_iter()
        .filter(|t| t.eligible_for_rlm_training)
        .collect();
    let out_dir = std::env::temp_dir().join(format!("heav3ns_pass4_prm_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    let fw = FailClosedEgressFirewall::new();
    let gate = HumanInTheLoopExportGate::new(Arc::new(FailClosedEgressFirewall::new()));
    let export_budget = PrivacyBudgetPolicy {
        local_only_airgap: false,
        ..Default::default()
    };
    let moe_ok = MoEBalanceReport {
        routing_collapse_risk: false,
        ..Default::default()
    };
    let prm_mf =
        build_prm_candidate_manifest(&eligible_prm_trees, &moe_ok, &export_budget, &fw, ts + 999_000)
            .unwrap();
    let key = b"pass4-prm-export-hmac-key-32byte";
    let approval = HumanInTheLoopExportGate::issue_approval(
        "appr-prm-1",
        "rev-hash-prm01",
        &prm_mf,
        ts + 999_000,
        ts + 1_999_000,
        key,
    );
    let (train_steps, eval_steps) = verify_and_export_prm_splits(
        &gate,
        &eligible_prm_trees,
        &moe_ok,
        &approval,
        key,
        &export_budget,
        30,
        &fw,
        ts + 999_999,
        &out_dir,
    )
    .unwrap();
    assert!(train_steps + eval_steps >= 10);

    let train_g: BTreeSet<String> = fs::read_to_string(out_dir.join("prm_train.jsonl"))
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str::<PrmStepRecord>(l).unwrap().task_group_hash)
        .collect();
    let eval_g: BTreeSet<String> = fs::read_to_string(out_dir.join("prm_eval.jsonl"))
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str::<PrmStepRecord>(l).unwrap().task_group_hash)
        .collect();
    assert!(train_g.is_disjoint(&eval_g));

    let _ = fs::remove_dir_all(&out_dir);
}
