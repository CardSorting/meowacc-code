// [LAYER: UI]
//! End-to-end verification tests for agent harness diagnostics, RLVR anti-reward-hacking,
//! RSI anti-feedback-loop-collapse auditing, local vault FIFO eviction, and cryptographic
//! human-in-the-loop dataset export gating.

use heav3ns_telemetry::{
    global_telemetry_factory, FailClosedEgressFirewall, HumanInTheLoopExportGate, IHumanExportGate,
    ITelemetryFactory, ITelemetryVaultStore, LineageOrigin, LocalTelemetryVaultStore,
    PipelineBuildConfig, PrivacyBudgetPolicy, PrivacyTier, RawToolStep, RawTrajectoryText,
    RawTurnInput, TelemetryProfileKind, VerificationTier,
};
use serde_json::json;
use std::fs;
use std::sync::Arc;

fn sample_verified_turn(idx: u64, lineage: LineageOrigin) -> RawTurnInput {
    let tool_variant = match idx % 4 {
        0 => "view_file",
        1 => "grep_search",
        2 => "list_dir",
        _ => "find_by_name",
    };
    RawTurnInput {
        turn_id: format!("turn-{idx}"),
        frame_index: idx,
        timestamp_ms: 1_766_600_000_000 + idx * 60_000,
        provider: "anthropic".to_string(),
        model: "claude-sonnet-4".to_string(),
        is_local_provider: false,
        harness: "heav3ns-code".to_string(),
        harness_version: "1.1.17".to_string(),
        client_install_id: format!("install-dev-{idx}"),
        session_id: format!("session-{idx}"),
        posture: "accept_edits".to_string(),
        turn_kind: "repair".to_string(),
        outcome: "completed".to_string(),
        duration_ms: 4_500,
        llm_rounds: 3,
        llm_wait_ms: 3_100,
        tool_exec_ms: 900,
        ttft_ms: Some(340),
        prompt_tokens: 10_000,
        cached_prompt_tokens: 8_000,
        completion_tokens: 600,
        reasoning_tokens: 200,
        tokens_exact: true,
        prefix_status: "stable".to_string(),
        compaction_triggered: false,
        loop_breaker_triggered: false,
        retries: 1,
        parallel_tool_rounds: 2,
        max_parallel_tools: 3,
        coalesced_reads: 1,
        files_changed_count: 2,
        lines_added: 40,
        lines_removed: 12,
        commands_run: 1,
        commands_sandboxed: 1,
        commands_failed: 0,
        approvals_requested: 1,
        approvals_granted: 1,
        approvals_denied: 0,
        cas_rollback_invoked: false,
        ci_gate_ran: true,
        ci_gate_passed: true,
        ci_gate_blocking_count: 0,
        privacy_interdictions: 0,
        lineage,
        tool_steps: vec![
            RawToolStep {
                name: tool_variant.to_string(),
                args: Some(json!({ "path": "/Users/alice/secret-repo/src/auth.rs" })),
                succeeded: true,
                denied: false,
                output_truncated: false,
                duration_ms: 18,
                error_category: None,
                raw_error_text: None,
            },
            RawToolStep {
                name: "edit_file".to_string(),
                args: Some(json!({ "path": "/Users/alice/secret-repo/src/auth.rs", "token": "sk-proj-secret1234567890abcdef" })),
                succeeded: false,
                denied: false,
                output_truncated: false,
                duration_ms: 25,
                error_category: Some("patch_mismatch".to_string()),
                raw_error_text: Some("failed on /Users/alice/secret-repo/src/auth.rs for alice@company.io".to_string()),
            },
            RawToolStep {
                name: "edit_file".to_string(),
                args: Some(json!({ "path": "/Users/alice/secret-repo/src/auth.rs", "retry": true })),
                succeeded: true,
                denied: false,
                output_truncated: false,
                duration_ms: 22,
                error_category: None,
                raw_error_text: None,
            },
            RawToolStep {
                name: "run_command".to_string(),
                args: Some(json!({ "cmd": "cargo test" })),
                succeeded: true,
                denied: false,
                output_truncated: false,
                duration_ms: 1_200,
                error_category: None,
                raw_error_text: None,
            },
        ],
        trajectory_text: Some(RawTrajectoryText {
            user_prompt: Some(format!(
                "Fix parser bug #{idx} in /Users/alice/secret-repo/main.rs (contact alice@company.io)"
            )),
            assistant_response: Some(format!(
                "Applied patch #{idx} and verified cargo test passed with key sk-ant-1234567890abcdefghij removed"
            )),
            rejected_attempt: Some(
                "First edit failed due to stale line range in /Users/alice/secret-repo/main.rs".to_string(),
            ),
            chosen_recovery: Some(format!(
                "Re-read target lines and applied clean verified patch #{idx} passing CI gate"
            )),
            contrast_source: Some("patch_retry_recovery".to_string()),
        }),
        ..Default::default()
    }
}

#[test]
fn air_gap_profile_emits_nothing_and_writes_zero_files() {
    let dir = std::env::temp_dir().join(format!("heav3ns_tel_airgap_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let pipe = global_telemetry_factory()
        .build_preset(TelemetryProfileKind::AirGapSilent, b"salt-1234567890abcdef".to_vec());
    let vault = LocalTelemetryVaultStore::new(&dir);
    let out = pipe.process_turn(&sample_verified_turn(1, LineageOrigin::HumanVerified), 1_766_600_000_000);
    assert!(out.dropped_by_policy);
    assert_eq!(out.effective_tier, PrivacyTier::Off);
    assert!(out.structural_frame.is_none());
    assert!(out.harness_frame.is_none());
    assert!(out.sft_episode.is_none());
    vault.append_processed(&out).unwrap();
    assert!(!dir.exists());
}

#[test]
fn rlvr_anti_reward_hacking_caps_e0_unverified_claims_below_verified_ci_turns() {
    let pipe = global_telemetry_factory().build_preset(
        TelemetryProfileKind::FullGovernedLocal,
        b"salt-rlvr-test-0123456789".to_vec(),
    );
    let mut unverified = sample_verified_turn(10, LineageOrigin::HumanGuided);
    unverified.tool_steps.clear();
    unverified.commands_run = 0;
    unverified.ci_gate_ran = false;
    unverified.ci_gate_passed = false;
    unverified.approvals_granted = 0;

    let res_e0 = pipe.process_turn(&unverified, 1_766_600_100_000);
    assert_eq!(res_e0.reward.verification_tier, VerificationTier::E0Unverified);
    assert!(res_e0.reward.verified_outcome_reward <= 0.15);
    assert!(res_e0.reward.composite_reward <= 0.25);
    assert!(!res_e0.sft_episode.as_ref().unwrap().eligible_for_training);

    let res_e4 = pipe.process_turn(
        &sample_verified_turn(11, LineageOrigin::HumanVerified),
        1_766_600_200_000,
    );
    assert_eq!(res_e4.reward.verification_tier, VerificationTier::E4HumanAccepted);
    assert!(res_e4.reward.composite_reward > 0.75);
    assert!(res_e4.sft_episode.as_ref().unwrap().eligible_for_training);
    assert!(res_e4.dpo_pair.is_some());
}

#[test]
fn harness_diagnostics_capture_recovery_edges_and_zero_raw_values() {
    let pipe = global_telemetry_factory().build_preset(
        TelemetryProfileKind::HarnessEngineering,
        b"salt-harness-0123456789ab".to_vec(),
    );
    let out = pipe.process_turn(
        &sample_verified_turn(2, LineageOrigin::HumanVerified),
        1_766_600_000_000,
    );
    assert!(!out.quarantined);
    let hf = out.harness_frame.expect("tier-2 harness frame");
    assert_eq!(hf.step_transitions.len(), 4);
    assert!(hf.step_transitions[2].recovered_previous_failure);
    let serialized = serde_json::to_string(&hf).unwrap();
    assert!(!serialized.contains("/Users/alice"));
    assert!(!serialized.contains("sk-proj-"));
    assert!(!serialized.contains("alice@company.io"));
    assert!(!serialized.contains("cargo test"));
}

#[test]
fn benchmark_contamination_blocks_finetuning_ingestion() {
    let pipe = global_telemetry_factory().build_preset(
        TelemetryProfileKind::LocalFinetuneVault,
        b"salt-contam-0123456789abc".to_vec(),
    );
    let mut polluted = sample_verified_turn(99, LineageOrigin::HumanVerified);
    polluted.trajectory_text.as_mut().unwrap().assistant_response =
        Some("Solved SWE-bench task django__django-12345".to_string());

    let out = pipe.process_turn(&polluted, 1_766_600_000_000);
    assert!(!out.contamination.clean);
    assert!(out.contamination.is_benchmark_eval_fixture);
    assert!(out.sft_episode.is_none());
}

#[test]
fn human_export_gate_enforces_k_anonymity_synthetic_ceiling_signature_and_writes_verified_jsonl() {
    let dir = std::env::temp_dir().join(format!("heav3ns_tel_gate_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let vault = LocalTelemetryVaultStore::new(dir.join("vault")).with_max_stream_bytes(65_536);

    let mut cfg = PipelineBuildConfig::for_profile(
        TelemetryProfileKind::FullGovernedLocal,
        b"salt-export-0123456789abc".to_vec(),
    );
    cfg.budget.local_only_airgap = false;
    let pipe = global_telemetry_factory().build_pipeline(cfg.clone());

    for i in 0..6 {
        let lineage = if i == 5 {
            LineageOrigin::SyntheticSelfPlay
        } else {
            LineageOrigin::HumanVerified
        };
        let bundle = pipe.process_turn(&sample_verified_turn(i, lineage), 1_766_600_000_000);
        assert!(!bundle.quarantined);
        vault.append_processed(&bundle).unwrap();
    }

    let episodes = vault.list_sft_episodes().unwrap();
    let pairs = vault.list_dpo_pairs().unwrap();
    assert_eq!(episodes.len(), 6);
    assert_eq!(pairs.len(), 6);
    assert_eq!(vault.audit_corrupt_lines().unwrap(), 0);

    let gate = HumanInTheLoopExportGate::new(Arc::new(FailClosedEgressFirewall::new()));
    let export_budget = PrivacyBudgetPolicy {
        local_only_airgap: false,
        ..Default::default()
    };

    // 1. k-anonymity floor blocks tiny cohorts (<5)
    assert!(gate
        .build_candidate_manifest(&episodes[..3], &pairs[..3], &export_budget, 1_766_700_000_000)
        .is_err());

    // 2. Anti-collapse synthetic ceiling blocks synthetic-heavy cohorts (> 0.30)
    let mut synth_heavy = episodes.clone();
    for ep in synth_heavy.iter_mut().take(4) {
        ep.lineage = LineageOrigin::SyntheticSelfPlay;
    }
    assert!(gate
        .build_candidate_manifest(&synth_heavy, &pairs, &export_budget, 1_766_700_000_000)
        .is_err());

    // 3. Valid cohort builds attested manifest
    let manifest = gate
        .build_candidate_manifest(&episodes, &pairs, &export_budget, 1_766_700_000_000)
        .unwrap();
    assert!(manifest.all_attestations_passed);

    // 4. Cryptographic signing key & human approval enforcement
    let signing_key = b"human-review-hmac-key-32bytes-ok";
    let approval = HumanInTheLoopExportGate::issue_approval(
        "appr-001",
        "rev-hash-8f12a3b4",
        &manifest,
        1_766_700_000_000,
        1_766_800_000_000,
        signing_key,
    );

    // Reject weak key, wrong key, expired approval, PII reviewer_hash, and air-gap!
    assert!(gate
        .verify_approval(&manifest, &approval, b"short", &export_budget, 1_766_700_100_000)
        .is_err());
    assert!(gate
        .verify_approval(
            &manifest,
            &approval,
            b"wrong-signing-key-32bytes-xxxxxxx",
            &export_budget,
            1_766_700_100_000
        )
        .is_err());
    assert!(gate
        .verify_approval(&manifest, &approval, signing_key, &export_budget, 1_766_900_000_000)
        .is_err());

    let mut pii_reviewer = approval.clone();
    pii_reviewer.reviewer_hash = "alice@corp.io".to_string();
    assert!(gate
        .verify_approval(&manifest, &pii_reviewer, signing_key, &export_budget, 1_766_700_100_000)
        .is_err());

    let mut airgap_budget = export_budget.clone();
    airgap_budget.local_only_airgap = true;
    assert!(gate
        .verify_approval(&manifest, &approval, signing_key, &airgap_budget, 1_766_700_100_000)
        .is_err());

    // 5. Valid atomic verified JSONL export succeeds with zero secrets/PII!
    let export_file = dir.join("approved_dataset.jsonl");
    let final_manifest = gate
        .verify_and_export_jsonl(
            &episodes,
            &pairs,
            &approval,
            signing_key,
            &export_budget,
            1_766_700_100_000,
            &export_file,
        )
        .unwrap();
    assert_eq!(final_manifest.content_sha256, manifest.content_sha256);
    let exported_raw = fs::read_to_string(&export_file).unwrap();
    assert!(!exported_raw.contains("sk-ant-"));
    assert!(!exported_raw.contains("alice@company.io"));
    assert!(!exported_raw.contains("/Users/alice"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn local_vault_evicts_oldest_records_fifo_without_cliff_wipe() {
    let dir = std::env::temp_dir().join(format!("heav3ns_tel_fifo_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let vault = LocalTelemetryVaultStore::new(&dir).with_max_stream_bytes(4096);
    let pipe = global_telemetry_factory().build_preset(
        TelemetryProfileKind::LocalFinetuneVault,
        b"salt-fifo-0123456789abcde".to_vec(),
    );

    for i in 0..12 {
        let b = pipe.process_turn(
            &sample_verified_turn(i, LineageOrigin::HumanVerified),
            1_766_600_000_000 + i * 1000,
        );
        vault.append_processed(&b).unwrap();
    }
    let kept = vault.list_sft_episodes().unwrap();
    assert!(!kept.is_empty(), "FIFO eviction must retain newest episodes, never cliff-wipe");
    assert!(kept.len() < 12, "FIFO eviction must bound disk usage under 4096 bytes");
    let last = kept.last().unwrap();
    assert!(last.sanitized_task_summary.contains("#11"));

    let _ = fs::remove_dir_all(&dir);
}
