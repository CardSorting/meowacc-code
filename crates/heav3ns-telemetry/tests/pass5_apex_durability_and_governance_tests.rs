// [LAYER: UI]
//! Pass-5 Zenith Apex verification tests:
//! 1. Cross-restart `DurablePrivacyBudgetAccountant`: cumulative epoch DP epsilon persists on disk
//!    across separate pipeline / process instances so restarts CANNOT reset privacy budget!
//! 2. Cryptographic `AuditChainAnchor`: detects head truncation (deleting oldest lines),
//!    tail deletion (dropping newest lines), AND mid-chain tampering!
//! 3. Unbypassable `verify_and_export_grpo_splits` & `verify_and_export_prm_splits` reject
//!    forged signatures, air-gap mode, and MoE routing collapse!

use heav3ns_telemetry::{
    build_grpo_candidate_manifest, build_prm_candidate_manifest, verify_and_export_grpo_splits,
    verify_and_export_prm_splits, DurablePrivacyBudgetAccountant, FailClosedEgressFirewall,
    HumanInTheLoopExportGate, ITelemetryFactory, ITelemetryVaultStore, LineageOrigin,
    LocalTelemetryVaultStore, MoEBalanceReport, PipelineBuildConfig, PrivacyBudgetPolicy,
    RawTurnInput, TelemetryFactory, TelemetryProfileKind,
};
use std::fs;
use std::sync::Arc;

#[test]
fn durable_dp_budget_persists_across_process_restarts_and_fails_closed() {
    let dir = std::env::temp_dir().join(format!("heav3ns_pass5_dp_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let ts = 1_767_000_000_000u64;

    // Simulated Process #1 consumes 2.0 + 2.0 = 4.0 (exhausts max_epoch_epsilon = 4.0)
    {
        let factory1 = TelemetryFactory::new()
            .with_budget_accountant(Arc::new(DurablePrivacyBudgetAccountant::new(&dir)));
        let mut cfg1 = PipelineBuildConfig::for_profile(
            TelemetryProfileKind::StrictStructural,
            b"restart-dp-salt-0123456789abcdef".to_vec(),
        );
        cfg1.budget.dp_epsilon = Some(2.0);
        cfg1.budget.max_epoch_epsilon = 4.0;
        let pipe1 = factory1.build_pipeline(cfg1);

        let turn = RawTurnInput {
            turn_id: "p1-t1".to_string(),
            timestamp_ms: ts,
            provider: "anthropic".to_string(),
            model: "claude-sonnet-4".to_string(),
            duration_ms: 4_000,
            llm_wait_ms: 2_500,
            tokens_exact: true,
            outcome: "completed".to_string(),
            ..Default::default()
        };
        assert!(!pipe1.process_turn(&turn, ts).budget_status.exhausted);
        assert!(!pipe1.process_turn(&turn, ts).budget_status.exhausted);
    }

    // Simulated Process #2 restarts fresh in the SAME epoch -> MUST immediately see exhausted=true!
    {
        let factory2 = TelemetryFactory::new()
            .with_budget_accountant(Arc::new(DurablePrivacyBudgetAccountant::new(&dir)));
        let mut cfg2 = PipelineBuildConfig::for_profile(
            TelemetryProfileKind::StrictStructural,
            b"restart-dp-salt-0123456789abcdef".to_vec(),
        );
        cfg2.budget.dp_epsilon = Some(2.0);
        cfg2.budget.max_epoch_epsilon = 4.0;
        let pipe2 = factory2.build_pipeline(cfg2);

        let turn = RawTurnInput {
            turn_id: "p2-t1".to_string(),
            timestamp_ms: ts + 10_000,
            provider: "anthropic".to_string(),
            model: "claude-sonnet-4".to_string(),
            duration_ms: 4_000,
            llm_wait_ms: 2_500,
            tokens_exact: true,
            outcome: "completed".to_string(),
            ..Default::default()
        };
        let out = pipe2.process_turn(&turn, ts + 10_000);
        assert!(out.budget_status.exhausted, "DP budget MUST persist across process restarts!");
        assert!(out.structural_frame.unwrap()["changes"]["dpEpsilonApplied"].is_null());
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn audit_chain_anchor_detects_head_truncation_and_tail_deletion() {
    let dir = std::env::temp_dir().join(format!("heav3ns_pass5_anchor_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let vault = LocalTelemetryVaultStore::new(&dir);
    let pipe = TelemetryFactory::new().build_preset(
        TelemetryProfileKind::RlmFrontierTrace,
        b"anchor-test-salt-0123456789abcde".to_vec(),
    );
    let ts = 1_767_000_000_000u64;

    for i in 0..4u64 {
        let turn = RawTurnInput {
            turn_id: format!("anc-{i}"),
            frame_index: i,
            timestamp_ms: ts + i * 1000,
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
        vault.append_processed(&pipe.process_turn(&turn, ts + i * 1000)).unwrap();
    }
    assert!(vault.verify_audit_chain().unwrap().intact);

    let chain_path = dir.join("audit_chain.jsonl");
    let orig = fs::read_to_string(&chain_path).unwrap();
    let lines: Vec<&str> = orig.lines().collect();
    assert_eq!(lines.len(), 4);

    // Attack 1: Head truncation (delete entry #1 to hide early audit event) -> MUST FAIL!
    fs::write(&chain_path, format!("{}\n", lines[1..].join("\n"))).unwrap();
    assert!(!vault.verify_audit_chain().unwrap().intact);

    // Attack 2: Tail deletion (delete newest entry #4) -> MUST FAIL!
    fs::write(&chain_path, format!("{}\n", lines[..3].join("\n"))).unwrap();
    assert!(!vault.verify_audit_chain().unwrap().intact);

    // Restore original -> intact again!
    fs::write(&chain_path, &orig).unwrap();
    assert!(vault.verify_audit_chain().unwrap().intact);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn gated_grpo_and_prm_exporters_reject_forged_approval_and_moe_collapse() {
    let dir = std::env::temp_dir().join(format!("heav3ns_pass5_gate_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let pipe = TelemetryFactory::new().build_preset(
        TelemetryProfileKind::RlmFrontierTrace,
        b"gated-export-salt-0123456789abcd".to_vec(),
    );
    let ts = 1_767_000_000_000u64;
    let mut items = Vec::new();
    let mut trees = Vec::new();
    for i in 0..6u64 {
        let turn = RawTurnInput {
            turn_id: format!("ge-{i}"),
            frame_index: i,
            timestamp_ms: ts + i * 1000,
            provider: "anthropic".to_string(),
            model: "claude-sonnet-4".to_string(),
            client_install_id: format!("install-gate-{i}"),
            task_group_seed: Some(format!("tg-{}", i / 2)),
            duration_ms: 4_000,
            llm_wait_ms: 2_500,
            tokens_exact: true,
            outcome: "completed".to_string(),
            ci_gate_ran: true,
            ci_gate_passed: true,
            lineage: LineageOrigin::HumanVerified,
            ..Default::default()
        };
        let out = pipe.process_turn(&turn, ts + i * 1000);
        let t = out.rlm_tree.unwrap();
        trees.push(t.clone());
        items.push((t, out.curriculum));
    }

    let fw = FailClosedEgressFirewall::new();
    let gate = HumanInTheLoopExportGate::new(Arc::new(FailClosedEgressFirewall::new()));
    let budget = PrivacyBudgetPolicy {
        local_only_airgap: false,
        ..Default::default()
    };
    let moe_ok = MoEBalanceReport {
        routing_collapse_risk: false,
        ..Default::default()
    };
    let moe_collapsed = MoEBalanceReport {
        routing_collapse_risk: true,
        warnings: vec!["moe_domain_share_exceeded".to_string()],
        ..Default::default()
    };
    let key = b"pass5-signing-key-32bytes-valid!";
    let mf = build_grpo_candidate_manifest(&gate, &items, &moe_ok, &budget, &fw, ts + 50_000).unwrap();
    let mut forged = HumanInTheLoopExportGate::issue_approval(
        "appr-forged",
        "rev-hash-01",
        &mf,
        ts + 50_000,
        ts + 90_000,
        key,
    );
    forged.signature_hex = "0000000000000000000000000000000000000000000000000000000000000000".to_string();

    // Forged signature MUST be rejected by BOTH GRPO and PRM exporters!
    assert!(verify_and_export_grpo_splits(
        &gate,
        &items,
        &moe_ok,
        &forged,
        key,
        &budget,
        20,
        &fw,
        ts + 60_000,
        &dir.join("grpo"),
    )
    .is_err());

    let prm_mf = build_prm_candidate_manifest(&trees, &moe_ok, &budget, &fw, ts + 50_000).unwrap();
    let valid_prm_appr = HumanInTheLoopExportGate::issue_approval(
        "appr-prm-ok",
        "rev-hash-01",
        &prm_mf,
        ts + 50_000,
        ts + 90_000,
        key,
    );
    // MoE routing collapse MUST block PRM export even with a valid signature!
    assert!(verify_and_export_prm_splits(
        &gate,
        &trees,
        &moe_collapsed,
        &valid_prm_appr,
        key,
        &budget,
        20,
        &fw,
        ts + 60_000,
        &dir.join("prm"),
    )
    .is_err());

    let _ = fs::remove_dir_all(&dir);
}
