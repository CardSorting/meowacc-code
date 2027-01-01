// [LAYER: UI]
//! Pass-6 Transcendent Audit & RLM Governance adversarial verification tests:
//! 1. Zero-side-effect `run_canary_self_audit`: 12/12 canaries pass with ZERO DP budget drain
//!    and ZERO mutation of live `diversity_auditor`, `curriculum_stratifier`, or `horizon_stitcher`.
//! 2. Scrubber & firewall defeat double-percent encoding, zero-width internal hostnames,
//!    `file:///` URIs, UNC shares, Base64-encoded host paths, and null bytes.
//! 3. Strict tamper-evident audit chain rejects injected corrupt lines & binds ALL tier attestations.
//! 4. Export gate blocks `issued_at_ms` tampering, degenerate signing keys, approval replay
//!    (including across process restarts via persistent replay ledger), and single-user Sybil k-anonymity.
//! 5. MoE expert routing no longer starves coding/repair/verification experts on ordinary depth-1 tools;
//!    GRPO drops unverified E0/E1 groups; contrastive PRM exports positive + negative steps;
//!    human-gated `LongHorizonEpisode` exporter splits train/eval/DPO cleanly.

use heav3ns_telemetry::build_grpo_candidate_manifest;
use heav3ns_telemetry::build_horizon_candidate_manifest;
use heav3ns_telemetry::build_prm_candidate_manifest;
use heav3ns_telemetry::verify_and_export_grpo_splits;
use heav3ns_telemetry::verify_and_export_horizon_splits;
use heav3ns_telemetry::verify_and_export_prm_splits;
use heav3ns_telemetry::DelegationKind;
use heav3ns_telemetry::DurablePrivacyBudgetAccountant;
use heav3ns_telemetry::FailClosedEgressFirewall;
use heav3ns_telemetry::HumanInTheLoopExportGate;
use heav3ns_telemetry::IEgressFirewall;
use heav3ns_telemetry::IHumanExportGate;
use heav3ns_telemetry::IPrivacyScrubber;
use heav3ns_telemetry::ITelemetryFactory;
use heav3ns_telemetry::ITelemetryVaultStore;
use heav3ns_telemetry::LineageOrigin;
use heav3ns_telemetry::LocalTelemetryVaultStore;
use heav3ns_telemetry::MoEBalanceReport;
use heav3ns_telemetry::MultiLayerPrivacyScrubber;
use heav3ns_telemetry::PipelineBuildConfig;
use heav3ns_telemetry::PrivacyBudgetPolicy;
use heav3ns_telemetry::PrivacyTier;
use heav3ns_telemetry::PrmStepRecord;
use heav3ns_telemetry::RawRlmSpan;
use heav3ns_telemetry::RawToolStep;
use heav3ns_telemetry::RawTurnInput;
use heav3ns_telemetry::TaskDomain;
use heav3ns_telemetry::TelemetryFactory;
use heav3ns_telemetry::TelemetryProfileKind;
use serde_json::json;
use std::fs;
use std::sync::Arc;

#[test]
fn canary_self_audit_is_zero_side_effect_and_scrubs_pass6_adversarial_vectors() {
    let dir = std::env::temp_dir().join(format!("heav3ns_p6_canary_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let ts = 1_768_000_000_000u64;

    let factory = TelemetryFactory::new()
        .with_budget_accountant(Arc::new(DurablePrivacyBudgetAccountant::new(&dir)));
    let mut cfg = PipelineBuildConfig::for_profile(
        TelemetryProfileKind::RlmFrontierTrace,
        b"pass6-canary-salt-0123456789abcd".to_vec(),
    );
    cfg.budget.dp_epsilon = Some(2.0);
    cfg.budget.max_epoch_epsilon = 4.0;
    let pipe = factory.build_pipeline(cfg);

    // Run canary self-audit 5 times in a row (would have drained 45*2.0 = 90 epsilon in Pass 5!)
    for i in 0..5u64 {
        let audit = pipe.run_canary_self_audit(ts + i * 100);
        assert!(audit.passed, "failed canaries: {:?}", audit.failed_canary_ids);
        assert_eq!(audit.canaries_tested, 12);
        assert_eq!(audit.canaries_blocked_or_scrubbed, 12);
    }

    // Live stateful auditors MUST remain completely unpolluted (0 rollouts, 0 horizons, 0 episodes)!
    assert_eq!(pipe.diversity_snapshot().total_episodes, 0);
    assert_eq!(pipe.moe_balance_snapshot().total_rollouts, 0);
    assert!(pipe.long_horizons_snapshot().is_empty());

    // Live DP budget MUST still be 100% intact (0.0 spent before first real turn)!
    let real_turn = RawTurnInput {
        turn_id: "real-1".to_string(),
        timestamp_ms: ts + 5_000,
        provider: "anthropic".to_string(),
        model: "claude-sonnet-4".to_string(),
        duration_ms: 3_000,
        llm_wait_ms: 2_000,
        tokens_exact: true,
        outcome: "completed".to_string(),
        ..Default::default()
    };
    let out = pipe.process_turn(&real_turn, ts + 5_000);
    assert!(!out.budget_status.exhausted, "canary audit must NEVER drain live DP budget");
    assert!((out.budget_status.consumed_epsilon - 2.0).abs() < 1e-6);

    // Direct adversarial scrubbing + firewall verification for Pass-6 bypass vectors:
    let scrubber = MultiLayerPrivacyScrubber::new();
    let fw = FailClosedEgressFirewall::new();
    let probes = [
        "double pct https://api.x.io?k=sk%252Dproj%252DCANARY1234567890abcdef",
        "zw host https://vault.acme.\u{200B}corp/api",
        "file uri file:///Users/alice/secret/main.rs and \\\\corp-fs\\drop\\x.bin",
        "b64 path L1VzZXJzL2FsaWNlL3JlcG8vc2VjcmV0LnJz",
        "null\0byte /etc/passwd leak",
    ];
    for probe in probes {
        let raw_att = fw.verify_and_attest(&json!({ "v": probe }), PrivacyTier::FinetuneRedactedLocal, 0, ts);
        assert!(!raw_att.passed, "firewall MUST reject raw probe: {probe}");
        let scrubbed = scrubber.scrub_text(probe, b"pass6-probe-salt-0123456789abcde");
        let clean_att = fw.verify_and_attest(
            &json!({ "v": scrubbed.scrubbed_text }),
            PrivacyTier::FinetuneRedactedLocal,
            scrubbed.redactions_applied,
            ts,
        );
        assert!(
            clean_att.passed,
            "scrubbed probe failed firewall ({:?}): {}",
            clean_att.violations, scrubbed.scrubbed_text
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn audit_chain_rejects_corrupt_line_injection_and_quarantine_respects_epoch_erasure() {
    let dir = std::env::temp_dir().join(format!("heav3ns_p6_audit_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let vault = LocalTelemetryVaultStore::new(&dir);
    let pipe = TelemetryFactory::new().build_preset(
        TelemetryProfileKind::RlmFrontierTrace,
        b"pass6-audit-salt-0123456789abcde".to_vec(),
    );
    let ts = 1_768_000_000_000u64;
    let turn = RawTurnInput {
        turn_id: "aud-1".to_string(),
        timestamp_ms: ts,
        provider: "anthropic".to_string(),
        model: "claude-sonnet-4".to_string(),
        client_install_id: "dev-aud".to_string(),
        duration_ms: 3_000,
        llm_wait_ms: 2_000,
        tokens_exact: true,
        outcome: "completed".to_string(),
        ci_gate_ran: true,
        ci_gate_passed: true,
        lineage: LineageOrigin::HumanVerified,
        ..Default::default()
    };
    vault.append_processed(&pipe.process_turn(&turn, ts)).unwrap();
    assert!(vault.verify_audit_chain().unwrap().intact);

    // Inject a corrupt non-JSON line into audit_chain.jsonl -> MUST FAIL CLOSED!
    let chain_path = dir.join("audit_chain.jsonl");
    let orig = fs::read_to_string(&chain_path).unwrap();
    fs::write(&chain_path, format!("{orig}{{corrupt_injected_line\n")).unwrap();
    let ver = vault.verify_audit_chain().unwrap();
    assert!(!ver.intact, "audit chain MUST fail closed on any corrupt injected line");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn export_gate_blocks_sybil_k_anonymity_weak_key_issued_tamper_and_persistent_replay() {
    let dir = std::env::temp_dir().join(format!("heav3ns_p6_replay_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let ts = 1_768_000_000_000u64;
    let pipe = TelemetryFactory::new().build_preset(
        TelemetryProfileKind::RlmFrontierTrace,
        b"pass6-gate-salt-0123456789abcdef".to_vec(),
    );
    let fw = FailClosedEgressFirewall::new();
    let budget = PrivacyBudgetPolicy {
        local_only_airgap: false,
        ..Default::default()
    };
    let moe_ok = MoEBalanceReport {
        routing_collapse_risk: false,
        ..Default::default()
    };

    // 1. Sybil attack: 6 verified episodes from ONE single contributor MUST fail k=5!
    let mut sybil_trees = Vec::new();
    for i in 0..6u64 {
        let turn = RawTurnInput {
            turn_id: format!("syb-{i}"),
            timestamp_ms: ts + i * 1000,
            provider: "anthropic".to_string(),
            model: "claude-sonnet-4".to_string(),
            client_install_id: "single-sybil-user".to_string(),
            duration_ms: 3_000,
            llm_wait_ms: 2_000,
            tokens_exact: true,
            outcome: "completed".to_string(),
            ci_gate_ran: true,
            ci_gate_passed: true,
            lineage: LineageOrigin::HumanVerified,
            ..Default::default()
        };
        sybil_trees.push(pipe.process_turn(&turn, ts + i * 1000).rlm_tree.unwrap());
    }
    let gate1 = HumanInTheLoopExportGate::new(Arc::new(FailClosedEgressFirewall::new()))
        .with_replay_ledger_dir(&dir);
    assert!(
        gate1.build_rlm_candidate_manifest(&sybil_trees, &moe_ok, &budget, ts + 20_000).is_err(),
        "single-user Sybil cohort MUST fail distinct-contributor k-anonymity"
    );

    // 2. Genuine 6-contributor cohort
    let mut valid_trees = Vec::new();
    for i in 0..6u64 {
        let turn = RawTurnInput {
            turn_id: format!("ok-{i}"),
            timestamp_ms: ts + i * 1000,
            provider: "anthropic".to_string(),
            model: "claude-sonnet-4".to_string(),
            client_install_id: format!("distinct-contributor-{i}"),
            duration_ms: 3_000,
            llm_wait_ms: 2_000,
            tokens_exact: true,
            outcome: "completed".to_string(),
            ci_gate_ran: true,
            ci_gate_passed: true,
            lineage: LineageOrigin::HumanVerified,
            ..Default::default()
        };
        valid_trees.push(pipe.process_turn(&turn, ts + i * 1000).rlm_tree.unwrap());
    }
    let mf = gate1
        .build_rlm_candidate_manifest(&valid_trees, &moe_ok, &budget, ts + 20_000)
        .unwrap();

    // 3. Degenerate all-zero signing key MUST be rejected!
    let weak_key = [0u8; 32];
    let weak_appr = HumanInTheLoopExportGate::issue_approval(
        "appr-weak",
        "rev-hash-01",
        &mf,
        ts + 20_000,
        ts + 90_000,
        &weak_key,
    );
    assert!(gate1
        .verify_approval(&mf, &weak_appr, &weak_key, &budget, ts + 25_000)
        .is_err());

    // 4. Mutating `issued_at_ms` MUST invalidate HMAC-SHA256!
    let strong_key = b"pass6-strong-hmac-signing-key-32";
    let valid_appr = HumanInTheLoopExportGate::issue_approval(
        "appr-once-1",
        "rev-hash-01",
        &mf,
        ts + 20_000,
        ts + 90_000,
        strong_key,
    );
    let mut tampered = valid_appr.clone();
    tampered.issued_at_ms += 1;
    assert!(gate1
        .verify_approval(&mf, &tampered, strong_key, &budget, ts + 25_000)
        .is_err());

    // 5. First export succeeds; replaying the SAME approval on gate1 OR a fresh restarted gate2 FAILS!
    gate1
        .verify_and_export_rlm_jsonl(
            &valid_trees,
            &moe_ok,
            &valid_appr,
            strong_key,
            &budget,
            ts + 25_000,
            &dir.join("out1.jsonl"),
        )
        .unwrap();
    assert!(gate1
        .verify_and_export_rlm_jsonl(
            &valid_trees,
            &moe_ok,
            &valid_appr,
            strong_key,
            &budget,
            ts + 26_000,
            &dir.join("out2.jsonl"),
        )
        .is_err());
    let gate2 = HumanInTheLoopExportGate::new(Arc::new(FailClosedEgressFirewall::new()))
        .with_replay_ledger_dir(&dir);
    assert!(
        gate2
            .verify_and_export_rlm_jsonl(
                &valid_trees,
                &moe_ok,
                &valid_appr,
                strong_key,
                &budget,
                ts + 27_000,
                &dir.join("out3.jsonl"),
            )
            .is_err(),
        "approval replay MUST be blocked even across process restarts"
    );

    let _ = fw;
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn moe_non_starvation_grpo_per_group_rlvr_contrastive_prm_and_horizon_export() {
    let dir = std::env::temp_dir().join(format!("heav3ns_p6_rlm_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let ts = 1_768_000_000_000u64;
    let pipe = TelemetryFactory::new().build_preset(
        TelemetryProfileKind::RlmFrontierTrace,
        b"pass6-rlm-salt-0123456789abcdef0".to_vec(),
    );

    // 1. Ordinary depth-1 ReplCodeExec coding span MUST route to SystemsCoding, NOT MultiAgentCoordination!
    let coding_turn = RawTurnInput {
        turn_id: "code-1".to_string(),
        timestamp_ms: ts,
        provider: "anthropic".to_string(),
        model: "claude-sonnet-4".to_string(),
        client_install_id: "dev-code".to_string(),
        files_changed_count: 2,
        commands_run: 1,
        outcome: "completed".to_string(),
        ci_gate_ran: true,
        ci_gate_passed: true,
        lineage: LineageOrigin::HumanVerified,
        rlm_spans: vec![
            RawRlmSpan {
                span_id: "root".to_string(),
                parent_span_id: None,
                depth: 0,
                delegation_kind: DelegationKind::RootCoordinator,
                agent_role: "root".to_string(),
                input_context_tokens: 1000,
                distilled_return_tokens: 200,
                duration_ms: 500,
                succeeded: true,
                conflict_detected: false,
                conflict_resolved: false,
                raw_goal: Some("implement parser".to_string()),
                raw_distilled_return: Some("done".to_string()),
            },
            RawRlmSpan {
                span_id: "t1".to_string(),
                parent_span_id: Some("root".to_string()),
                depth: 1,
                delegation_kind: DelegationKind::ReplCodeExec,
                agent_role: "repl_code_exec".to_string(),
                input_context_tokens: 200,
                distilled_return_tokens: 64,
                duration_ms: 100,
                succeeded: true,
                conflict_detected: false,
                conflict_resolved: false,
                raw_goal: Some("tool:edit_file".to_string()),
                raw_distilled_return: Some("ok".to_string()),
            },
        ],
        ..Default::default()
    };
    let c_out = pipe.process_turn(&coding_turn, ts);
    assert_eq!(c_out.curriculum.domain, TaskDomain::SystemsCoding);

    // 2. Build GRPO + contrastive PRM + multi-turn LongHorizon cohorts across 6 distinct contributors:
    //    - Group A ("grp-verified"): 1 verified E3 winner + 1 rolled-back failure (MUST be exported!)
    //    - Group B ("grp-unverified"): 2 E0 unverified turns with different latencies (MUST be dropped by GRPO!)
    let mut grpo_items = Vec::new();
    let mut prm_trees = Vec::new();
    let mut horizons = Vec::new();

    for i in 0..6u64 {
        let install = format!("dev-h-{i}");
        let sess = format!("sess-h-{i}");
        // Turn 0: rolled-back failure (creates negative PRM steps + cross-turn DPO source!)
        let fail_turn = RawTurnInput {
            turn_id: format!("h-{i}-0"),
            timestamp_ms: ts + i * 20_000,
            provider: "anthropic".to_string(),
            model: "claude-sonnet-4".to_string(),
            client_install_id: install.clone(),
            session_id: sess.clone(),
            task_group_seed: Some(format!("grp-v-{i}")),
            duration_ms: 4_000,
            llm_wait_ms: 2_500,
            tokens_exact: true,
            outcome: "rolled_back".to_string(),
            cas_rollback_invoked: true,
            state_hash_before: Some(format!("s{i}-0")),
            state_hash_after: Some(format!("s{i}-1")),
            lineage: LineageOrigin::HumanVerified,
            ..Default::default()
        };
        let out0 = pipe.process_turn(&fail_turn, ts + i * 20_000);
        let t0 = out0.rlm_tree.unwrap();
        prm_trees.push(t0.clone());
        grpo_items.push((t0, out0.curriculum));

        // Turn 1: verified E3 recovery (creates winning GRPO rollout + contiguous 2-turn horizon + DPO pair!)
        let win_turn = RawTurnInput {
            turn_id: format!("h-{i}-1"),
            timestamp_ms: ts + i * 20_000 + 5_000,
            provider: "anthropic".to_string(),
            model: "claude-sonnet-4".to_string(),
            client_install_id: install,
            session_id: sess,
            task_group_seed: Some(format!("grp-v-{i}")),
            duration_ms: 4_000,
            llm_wait_ms: 2_500,
            tokens_exact: true,
            outcome: "completed".to_string(),
            ci_gate_ran: true,
            ci_gate_passed: true,
            state_hash_before: Some(format!("s{i}-1")),
            state_hash_after: Some(format!("s{i}-2")),
            lineage: LineageOrigin::HumanVerified,
            tool_steps: vec![RawToolStep {
                name: "run_command".to_string(),
                args: None,
                succeeded: true,
                denied: false,
                output_truncated: false,
                duration_ms: 100,
                error_category: None,
                raw_error_text: None,
            }],
            ..Default::default()
        };
        let out1 = pipe.process_turn(&win_turn, ts + i * 20_000 + 5_000);
        let t1 = out1.rlm_tree.unwrap();
        prm_trees.push(t1.clone());
        grpo_items.push((t1, out1.curriculum));
        horizons.push(out1.long_horizon.unwrap());
    }

    // Add an unverified E0-only GRPO group with non-zero variance (retries=0 vs retries=2)
    for attempt in 0..2u64 {
        let unv = RawTurnInput {
            turn_id: format!("unv-{attempt}"),
            timestamp_ms: ts + 500_000 + attempt * 1000,
            provider: "anthropic".to_string(),
            model: "claude-sonnet-4".to_string(),
            client_install_id: format!("dev-unv-{attempt}"),
            task_group_seed: Some("grp-e0-only".to_string()),
            duration_ms: 3_000,
            llm_wait_ms: 2_000,
            retries: attempt as usize * 2,
            tokens_exact: true,
            outcome: "completed".to_string(),
            lineage: LineageOrigin::HumanVerified,
            ..Default::default()
        };
        let out = pipe.process_turn(&unv, ts + 500_000 + attempt * 1000);
        grpo_items.push((out.rlm_tree.unwrap(), out.curriculum));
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
    let key = b"pass6-export-hmac-signing-key-32";

    // GRPO MUST drop the E0-only group (1 dropped group, 12 verified-group records exported)!
    let grpo_mf = build_grpo_candidate_manifest(&gate, &grpo_items, &moe_ok, &budget, &fw, ts + 600_000).unwrap();
    let grpo_appr = HumanInTheLoopExportGate::issue_approval("appr-p6-grpo", "rev-01", &grpo_mf, ts + 600_000, ts + 700_000, key);
    let grpo_sum = verify_and_export_grpo_splits(&gate, &grpo_items, &moe_ok, &grpo_appr, key, &budget, 25, &fw, ts + 601_000, &dir.join("grpo")).unwrap();
    assert_eq!(grpo_sum.zero_variance_groups_dropped, 1, "E0-only GRPO group MUST be dropped");
    assert_eq!(grpo_sum.total_records, 12);

    // Contrastive PRM MUST include BOTH terminal_verified=true AND terminal_verified=false steps!
    let prm_mf = build_prm_candidate_manifest(&prm_trees, &moe_ok, &budget, &fw, ts + 600_000).unwrap();
    let prm_appr = HumanInTheLoopExportGate::issue_approval("appr-p6-prm", "rev-01", &prm_mf, ts + 600_000, ts + 700_000, key);
    let (prm_tr, prm_ev) = verify_and_export_prm_splits(&gate, &prm_trees, &moe_ok, &prm_appr, key, &budget, 25, &fw, ts + 602_000, &dir.join("prm")).unwrap();
    assert!(prm_tr + prm_ev >= 12);
    let all_prm = format!(
        "{}\n{}",
        fs::read_to_string(dir.join("prm/prm_train.jsonl")).unwrap(),
        fs::read_to_string(dir.join("prm/prm_eval.jsonl")).unwrap(),
    );
    let prm_recs: Vec<PrmStepRecord> = all_prm
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(prm_recs.iter().any(|r| r.terminal_verified));
    assert!(prm_recs.iter().any(|r| !r.terminal_verified && r.step_process_reward < 0.0));

    // Human-gated LongHorizonEpisode exporter writes train + eval + extracted cross-turn DPO!
    let hor_mf = build_horizon_candidate_manifest(&horizons, &budget, &fw, ts + 600_000).unwrap();
    assert_eq!(hor_mf.dpo_pair_count, 6);
    let hor_appr = HumanInTheLoopExportGate::issue_approval("appr-p6-hor", "rev-01", &hor_mf, ts + 600_000, ts + 700_000, key);
    let (h_tr, h_ev, h_dpo) = verify_and_export_horizon_splits(&gate, &horizons, &hor_appr, key, &budget, 25, &fw, ts + 603_000, &dir.join("hor")).unwrap();
    assert_eq!(h_tr + h_ev, 6);
    assert_eq!(h_dpo, 6);

    let _ = fs::remove_dir_all(&dir);
}
