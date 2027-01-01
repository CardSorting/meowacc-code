// [LAYER: UI]
//! Pass-8 Red-Team Adversarial & Long-Horizon RSI Window Verification Tests:
//! 1. JSON shape projector scrubs internal hostnames & encoded secrets inside object KEYS.
//! 2. Tab-separated Bearer/Basic headers, Cookie headers, modern keys (`AGE-SECRET-KEY-1`,
//!    `whsec_`, `cfut_`), zero-width URL query secrets, short `?passwd=myPass99!`, and
//!    topology-preserving `file:///` paths with non-ASCII neighbors all scrub + pass firewall.
//! 3. Duplicate `span_id` collisions in RLM DAGs are deterministically deduplicated so a failed
//!    duplicate span NEVER poisons a healthy span's ancestor-failure credit!
//! 4. RLVR anti-reward-hacking blocks `+0.8` recovery bonus on E0/CI-failed/interdicted/denied turns.
//! 5. Sliding-window RSI collapse detector catches a sudden mid-run synthetic/duplicate surge
//!    even after 200 healthy human warmup episodes (when lifetime counters alone are still < 35%).
//! 6. All 5 export manifest builders reject duplicate episode/rollout/horizon IDs in cohorts.

use heav3ns_telemetry::plumbing::path_and_shape::project_json_shape;
use heav3ns_telemetry::plumbing::topology_path_aliaser::alias_host_paths_in_text;
use heav3ns_telemetry::DelegationKind;
use heav3ns_telemetry::FailClosedEgressFirewall;
use heav3ns_telemetry::HumanInTheLoopExportGate;
use heav3ns_telemetry::IDiversityAuditor;
use heav3ns_telemetry::IEgressFirewall;
use heav3ns_telemetry::IPrivacyScrubber;
use heav3ns_telemetry::IRewardScorer;
use heav3ns_telemetry::LineageOrigin;
use heav3ns_telemetry::MoEBalanceReport;
use heav3ns_telemetry::MultiLayerPrivacyScrubber;
use heav3ns_telemetry::PrivacyBudgetPolicy;
use heav3ns_telemetry::PrivacyTier;
use heav3ns_telemetry::RawRlmSpan;
use heav3ns_telemetry::RawToolStep;
use heav3ns_telemetry::RawTurnInput;
use heav3ns_telemetry::RlvrRewardScorer;
use heav3ns_telemetry::RsiDiversityAuditor;
use heav3ns_telemetry::TelemetryFactory;
use heav3ns_telemetry::TelemetryProfileKind;
use serde_json::json;
use std::sync::Arc;

#[test]
fn redteam_json_key_projector_auth_tabs_cookies_zw_query_and_file_uri_topology() {
    let fw = FailClosedEgressFirewall::new();
    let scrubber = MultiLayerPrivacyScrubber::new();
    let ts = 1_770_000_000_000u64;
    let salt = b"pass8-redteam-salt-0123456789abc";

    // 1. JSON shape projector MUST scrub internal hostnames & encoded secrets inside object KEYS!
    let hostile_args = json!({
        "db.acme.corp": "val",
        "sk%2Dproj%2DCANARY1234567890abcdef": "val2",
        "normal_key": "hello"
    });
    let shape = project_json_shape(&hostile_args, 4);
    let shape_str = serde_json::to_string(&shape).unwrap();
    assert!(!shape_str.contains("acme.corp"));
    assert!(!shape_str.contains("CANARY1234567890"));
    assert!(shape_str.contains("normal_key"));
    assert!(fw.verify_and_attest(&shape, PrivacyTier::HarnessDiagnostic, 0, ts).passed);

    // 2. Red-team probes: tab Bearer, Cookie header, AGE/Stripe/Cloudflare keys, ZW query, short passwd
    let probes = [
        "Authorization: Bearer\tsecretTokenValue1234567890",
        "Cookie: session=superSecretCookieValue987654",
        "key=AGE-SECRET-KEY-1QQQQQQQQQQQQQQQQQQQQQQQQQQQQQQ",
        "hook=whsec_1234567890abcdefghijklmnop",
        "cf=cfut_1234567890abcdefghijklmnop",
        "https://api.x.io?api_\u{200B}key=secret1234567890",
        "https://api.x.io?passwd=myPass99!",
    ];
    for probe in probes {
        let raw_att = fw.verify_and_attest(&json!({ "p": probe }), PrivacyTier::FinetuneRedactedLocal, 0, ts);
        assert!(!raw_att.passed, "firewall MUST reject hostile probe: {probe}");
        let sc = scrubber.scrub_text(probe, salt);
        let clean_att = fw.verify_and_attest(
            &json!({ "p": sc.scrubbed_text }),
            PrivacyTier::FinetuneRedactedLocal,
            sc.redactions_applied,
            ts,
        );
        assert!(
            clean_att.passed,
            "scrubbed probe failed firewall ({:?}): {}",
            clean_att.violations, sc.scrubbed_text
        );
    }

    // 3. file:/// URI topology preservation + non-ASCII neighbor safety (zero UTF-8 panic!)
    let (aliased, n) = alias_host_paths_in_text(
        "日本語チェック file:///Users/alice/repo/src/a.rs and /Users/alice/repo/src/b.rs",
        salt,
    );
    assert_eq!(n, 2);
    assert!(!aliased.contains("alice"));
    assert!(aliased.contains("ws/d_"));
    // Both paths share the exact same aliased parent directory prefix!
    let parts: Vec<&str> = aliased.split_whitespace().filter(|p| p.starts_with("ws/")).collect();
    assert_eq!(parts.len(), 2);
    let dir_a = parts[0].rsplit_once('/').unwrap().0;
    let dir_b = parts[1].rsplit_once('/').unwrap().0;
    assert_eq!(dir_a, dir_b, "file:/// URI and POSIX path in same dir must share topology alias");
}

#[test]
fn duplicate_span_id_collision_cannot_poison_healthy_span_credit_and_rlvr_blocks_recovery_hack() {
    let pipe = TelemetryFactory::new().build_preset(
        TelemetryProfileKind::RlmFrontierTrace,
        b"pass8-dag-salt-0123456789abcdef0".to_vec(),
    );
    let ts = 1_770_000_000_000u64;

    // Two spans collide on span_id="sp-worker": #1 succeeds (with healthy child), #2 fails!
    let turn = RawTurnInput {
        turn_id: "p8-dup-span".to_string(),
        timestamp_ms: ts,
        provider: "anthropic".to_string(),
        model: "claude-sonnet-4".to_string(),
        client_install_id: "dev-dag".to_string(),
        duration_ms: 4_000,
        llm_wait_ms: 2_500,
        tokens_exact: true,
        outcome: "completed".to_string(),
        ci_gate_ran: true,
        ci_gate_passed: true,
        lineage: LineageOrigin::HumanVerified,
        rlm_spans: vec![
            RawRlmSpan {
                span_id: "sp-root".to_string(),
                parent_span_id: None,
                depth: 0,
                delegation_kind: DelegationKind::RootCoordinator,
                agent_role: "root".to_string(),
                input_context_tokens: 2000,
                distilled_return_tokens: 400,
                duration_ms: 500,
                succeeded: true,
                conflict_detected: false,
                conflict_resolved: false,
                raw_goal: Some("root".to_string()),
                raw_distilled_return: Some("ok".to_string()),
            },
            RawRlmSpan {
                span_id: "sp-worker".to_string(),
                parent_span_id: Some("sp-root".to_string()),
                depth: 1,
                delegation_kind: DelegationKind::SpecialistSubAgent,
                agent_role: "healthy_worker".to_string(),
                input_context_tokens: 1000,
                distilled_return_tokens: 100,
                duration_ms: 300,
                succeeded: true,
                conflict_detected: false,
                conflict_resolved: false,
                raw_goal: Some("work".to_string()),
                raw_distilled_return: Some("good".to_string()),
            },
            RawRlmSpan {
                span_id: "sp-worker".to_string(),
                parent_span_id: Some("sp-root".to_string()),
                depth: 1,
                delegation_kind: DelegationKind::SpecialistSubAgent,
                agent_role: "failed_dup_worker".to_string(),
                input_context_tokens: 1000,
                distilled_return_tokens: 100,
                duration_ms: 300,
                succeeded: false,
                conflict_detected: true,
                conflict_resolved: false,
                raw_goal: Some("bad dup".to_string()),
                raw_distilled_return: Some("failed".to_string()),
            },
        ],
        ..Default::default()
    };
    let tree = pipe.process_turn(&turn, ts).rlm_tree.unwrap();
    assert_eq!(tree.spans[1].span_id, "sp-worker");
    assert_eq!(tree.spans[2].span_id, "sp-worker-dup-1");
    assert!(
        tree.spans[1].assigned_credit > 0.5,
        "healthy sp-worker must NOT be poisoned by duplicate failed span: {}",
        tree.spans[1].assigned_credit
    );
    assert!(tree.spans[2].assigned_credit < 0.0);

    // RLVR anti-reward-hacking: CI-failed turn & denied-tool recovery MUST earn 0.0 recovery_bonus!
    let scorer = RlvrRewardScorer::new();
    let ci_failed_hack = RawTurnInput {
        outcome: "completed".to_string(),
        ci_gate_ran: true,
        ci_gate_passed: false,
        retries: 2,
        tool_steps: vec![
            RawToolStep {
                name: "edit_file".to_string(),
                args: None,
                succeeded: false,
                denied: false,
                output_truncated: false,
                duration_ms: 20,
                error_category: None,
                raw_error_text: None,
            },
            RawToolStep {
                name: "edit_file".to_string(),
                args: None,
                succeeded: true,
                denied: false,
                output_truncated: false,
                duration_ms: 20,
                error_category: None,
                raw_error_text: None,
            },
        ],
        ..Default::default()
    };
    let (rew_ci_fail, _) = scorer.score_turn(&ci_failed_hack);
    assert_eq!(rew_ci_fail.recovery_bonus, 0.0);

    let denied_hack = RawTurnInput {
        outcome: "completed".to_string(),
        commands_run: 1,
        commands_failed: 0,
        tool_steps: vec![
            RawToolStep {
                name: "run_command".to_string(),
                args: None,
                succeeded: false,
                denied: true,
                output_truncated: false,
                duration_ms: 10,
                error_category: None,
                raw_error_text: None,
            },
            RawToolStep {
                name: "list_dir".to_string(),
                args: None,
                succeeded: true,
                denied: false,
                output_truncated: false,
                duration_ms: 10,
                error_category: None,
                raw_error_text: None,
            },
        ],
        ..Default::default()
    };
    let (rew_denied, _) = scorer.score_turn(&denied_hack);
    assert_eq!(rew_denied.recovery_bonus, 0.0);
}

#[test]
fn sliding_window_rsi_auditor_catches_mid_run_collapse_and_export_gate_rejects_duplicate_ids() {
    // 1. Warm up with 200 diverse human episodes (lifetime ratio = 0% synthetic, 0% dup)
    let auditor = RsiDiversityAuditor::new();
    for i in 0..200u64 {
        let distinct_hash = i.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        auditor.record_and_audit(distinct_hash, 0.85, LineageOrigin::HumanVerified, 0.35);
    }
    assert!(!auditor.snapshot_report(0.35).collapse_risk_detected);

    // 2. Sudden mid-run RSI collapse: 40 consecutive identical synthetic episodes!
    //    Lifetime synthetic_ratio is only 40/240 = 0.167 (< 0.35), lifetime dup = 39/240 = 0.162 (< 0.45),
    //    YET the sliding 64-episode window catches the collapse immediately!
    for _ in 0..40 {
        auditor.record_and_audit(0xdead_beef_cafe_babe, 0.10, LineageOrigin::SyntheticSelfPlay, 0.35);
    }
    let rep = auditor.snapshot_report(0.35);
    assert!(
        rep.collapse_risk_detected,
        "sliding window MUST catch sudden mid-run RSI mode collapse even after 200 healthy warmup turns!"
    );
    assert!(rep
        .warnings
        .iter()
        .any(|w| w.starts_with("recent_window_synthetic_surge")));
    assert!(rep
        .warnings
        .iter()
        .any(|w| w.starts_with("recent_window_duplicate_collapse")));

    // 3. Export gate MUST reject duplicate rollout_ids in a cohort (prevents cohort inflation)!
    let pipe = TelemetryFactory::new().build_preset(
        TelemetryProfileKind::RlmFrontierTrace,
        b"pass8-dup-cohort-salt-0123456789".to_vec(),
    );
    let ts = 1_770_000_000_000u64;
    let mut trees = Vec::new();
    for i in 0..5u64 {
        let turn = RawTurnInput {
            turn_id: format!("dup-c-{i}"),
            timestamp_ms: ts + i * 1000,
            provider: "anthropic".to_string(),
            model: "claude-sonnet-4".to_string(),
            client_install_id: format!("dev-dup-{i}"),
            duration_ms: 4_000,
            llm_wait_ms: 2_500,
            tokens_exact: true,
            outcome: "completed".to_string(),
            ci_gate_ran: true,
            ci_gate_passed: true,
            lineage: LineageOrigin::HumanVerified,
            ..Default::default()
        };
        trees.push(pipe.process_turn(&turn, ts + i * 1000).rlm_tree.unwrap());
    }
    // Duplicate tree[0] into the cohort -> MUST BE REJECTED!
    trees.push(trees[0].clone());
    let gate = HumanInTheLoopExportGate::new(Arc::new(FailClosedEgressFirewall::new()));
    let budget = PrivacyBudgetPolicy {
        local_only_airgap: false,
        ..Default::default()
    };
    let moe_ok = MoEBalanceReport {
        routing_collapse_risk: false,
        ..Default::default()
    };
    let err = gate
        .build_rlm_candidate_manifest(&trees, &moe_ok, &budget, ts + 20_000)
        .unwrap_err();
    assert!(err.contains("duplicate"), "expected duplicate rejection, got: {err}");
}
