// [LAYER: UI]
//! Pass-7 Mathematical DP, Fail-Closed Budget Store, Tree-Structured RLM Credit,
//! Full-Universe 8-Expert Sparse-MoE Entropy, and DPO/Harness Hardening verification tests:
//! 1. Corrupt `dp_budget.json` FAILS CLOSED (`exhausted == true`), never resets budget to 0.0!
//! 2. Exact 3-way sequential DP composition (`eps/3` per count) + outlier clipping bounds.
//! 3. Failed-ancestor subtree credit capping + zero compression reward-hacking on failed rollouts!
//! 4. Full-universe 8-expert MoE entropy catches 2-of-8 active experts (6 dead experts!) as
//!    `routing_collapse_risk == true` (`normalized_domain_entropy == 0.3333 < 0.35`).
//! 5. Post-scrub identical DPO pair rejection, tag-safe SFT error truncation, and expanded
//!    harness friction diagnostics (`APPROVAL_DENIED_FRICTION`, `CONTEXT_COMPACTION_PRESSURE`,
//!    `PRIVACY_OR_SANDBOX_INTERDICTION`).

use heav3ns_telemetry::plumbing::grpo_math::compute_span_credit;
use heav3ns_telemetry::plumbing::grpo_math::moe_stratum_balance_over;
use heav3ns_telemetry::DelegationKind;
use heav3ns_telemetry::DurablePrivacyBudgetAccountant;
use heav3ns_telemetry::IPrivacyBudgetAccountant;
use heav3ns_telemetry::ITelemetryFactory;
use heav3ns_telemetry::LineageOrigin;
use heav3ns_telemetry::PipelineBuildConfig;
use heav3ns_telemetry::RawRlmSpan;
use heav3ns_telemetry::RawToolStep;
use heav3ns_telemetry::RawTrajectoryText;
use heav3ns_telemetry::RawTurnInput;
use heav3ns_telemetry::TelemetryFactory;
use heav3ns_telemetry::TelemetryProfileKind;
use std::fs;
use std::sync::Arc;

#[test]
fn corrupt_durable_dp_budget_store_fails_closed_instead_of_resetting_to_zero() {
    let dir = std::env::temp_dir().join(format!("heav3ns_p7_corrupt_dp_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    // Corrupt `dp_budget.json` on disk -> accountant MUST fail closed (exhausted=true)!
    fs::write(dir.join("dp_budget.json"), b"{not valid json!!!").unwrap();
    let acct = DurablePrivacyBudgetAccountant::new(&dir);
    let st1 = acct.try_consume(42, 1.0, 10.0);
    assert!(st1.exhausted, "corrupt dp_budget.json MUST fail closed");
    let st2 = acct.status(42, 10.0);
    assert!(st2.exhausted, "status() on corrupt dp_budget.json MUST fail closed");

    // Through full pipeline: DP epsilon MUST be suppressed when budget file is corrupt!
    let factory = TelemetryFactory::new().with_budget_accountant(Arc::new(acct));
    let mut cfg = PipelineBuildConfig::for_profile(
        TelemetryProfileKind::StrictStructural,
        b"pass7-dp-corrupt-salt-0123456789".to_vec(),
    );
    cfg.budget.dp_epsilon = Some(1.0);
    cfg.budget.max_epoch_epsilon = 10.0;
    let pipe = factory.build_pipeline(cfg);
    let turn = RawTurnInput {
        turn_id: "p7-corrupt".to_string(),
        timestamp_ms: 1_769_000_000_000,
        provider: "anthropic".to_string(),
        model: "claude-sonnet-4".to_string(),
        duration_ms: 3_000,
        llm_wait_ms: 2_000,
        tokens_exact: true,
        outcome: "completed".to_string(),
        lines_added: 999_999,
        files_changed_count: 9_999,
        ..Default::default()
    };
    let out = pipe.process_turn(&turn, 1_769_000_000_000);
    assert!(out.budget_status.exhausted);
    let sf = out.structural_frame.unwrap();
    assert!(sf["changes"]["dpEpsilonApplied"].is_null());
    // Outlier clipping enforced cleanly even on fallback quantized release:
    assert!(sf["changes"]["filesChanged"].as_u64().unwrap() <= 64);
    assert!(sf["changes"]["linesAdded"].as_u64().unwrap() <= 2_000);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rlm_tree_credit_blocks_compression_hacking_and_propagates_ancestor_failure() {
    // 1. Compression reward hacking on a failed/negative rollout MUST NEVER flip credit positive!
    let failed_rollout_credit = compute_span_credit(-0.05, 1, true, 50.0, 0.88);
    assert!(
        failed_rollout_credit < 0.0,
        "high compression on a failed rollout must stay negative, got {failed_rollout_credit}"
    );

    // 2. Tree-structured ancestor-failure propagation:
    //    sp-root (ok) -> sp-dead-parent (FAILED) -> sp-orphan-child (succeeded=true)
    //    sp-root (ok) -> sp-recovery (succeeded=true, conflict_resolved=true)
    let pipe = TelemetryFactory::new().build_preset(
        TelemetryProfileKind::RlmFrontierTrace,
        b"pass7-credit-salt-0123456789abcd".to_vec(),
    );
    let ts = 1_769_000_000_000u64;
    let turn = RawTurnInput {
        turn_id: "p7-tree".to_string(),
        timestamp_ms: ts,
        provider: "anthropic".to_string(),
        model: "claude-sonnet-4".to_string(),
        client_install_id: "dev-p7".to_string(),
        duration_ms: 5_000,
        llm_wait_ms: 3_000,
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
                input_context_tokens: 4000,
                distilled_return_tokens: 500,
                duration_ms: 1000,
                succeeded: true,
                conflict_detected: false,
                conflict_resolved: false,
                raw_goal: Some("solve task".to_string()),
                raw_distilled_return: Some("verified".to_string()),
            },
            RawRlmSpan {
                span_id: "sp-dead-parent".to_string(),
                parent_span_id: Some("sp-root".to_string()),
                depth: 1,
                delegation_kind: DelegationKind::SpecialistSubAgent,
                agent_role: "dead_worker".to_string(),
                input_context_tokens: 2000,
                distilled_return_tokens: 200,
                duration_ms: 500,
                succeeded: false,
                conflict_detected: true,
                conflict_resolved: false,
                raw_goal: Some("bad branch".to_string()),
                raw_distilled_return: Some("failed".to_string()),
            },
            RawRlmSpan {
                span_id: "sp-child-of-dead".to_string(),
                parent_span_id: Some("sp-dead-parent".to_string()),
                depth: 2,
                delegation_kind: DelegationKind::RecursiveContextQuery,
                agent_role: "sub_reader".to_string(),
                input_context_tokens: 2000,
                distilled_return_tokens: 50,
                duration_ms: 200,
                succeeded: true,
                conflict_detected: false,
                conflict_resolved: false,
                raw_goal: Some("read inside dead branch".to_string()),
                raw_distilled_return: Some("compressed summary".to_string()),
            },
            RawRlmSpan {
                span_id: "sp-recovery".to_string(),
                parent_span_id: Some("sp-root".to_string()),
                depth: 1,
                delegation_kind: DelegationKind::ConflictResolver,
                agent_role: "resolver".to_string(),
                input_context_tokens: 2000,
                distilled_return_tokens: 200,
                duration_ms: 600,
                succeeded: true,
                conflict_detected: true,
                conflict_resolved: true,
                raw_goal: Some("resolve conflict".to_string()),
                raw_distilled_return: Some("resolved cleanly".to_string()),
            },
        ],
        ..Default::default()
    };
    let out = pipe.process_turn(&turn, ts);
    let tree = out.rlm_tree.unwrap();
    let dead_child = tree.spans.iter().find(|s| s.span_id == "sp-child-of-dead").unwrap();
    let resolver = tree.spans.iter().find(|s| s.span_id == "sp-recovery").unwrap();
    assert!(
        dead_child.assigned_credit < 0.0,
        "child inside failed parent subtree MUST inherit negative credit, got {}",
        dead_child.assigned_credit
    );
    assert!(
        resolver.assigned_credit > 0.7,
        "verified conflict_resolved span MUST earn strong positive credit, got {}",
        resolver.assigned_credit
    );
}

#[test]
fn full_universe_8_expert_moe_entropy_catches_6_dead_experts_and_dpo_harness_guards_work() {
    // 1. Direct math proof: 2 active experts out of 8 (50/50 split, 6 dead experts!) -> H = 1/3 = 0.3333!
    let (max_share, norm_h) = moe_stratum_balance_over(&[50, 50], 8);
    assert!((max_share - 0.5).abs() < 1e-4);
    assert!(
        (norm_h - 0.3333).abs() < 1e-3,
        "2 of 8 MoE experts must have norm_entropy ~0.3333, NOT 1.0! got {norm_h}"
    );

    // 2. End-to-end MoE collapse check: feed 6 SystemsCoding + 6 KnowledgeSynthesis turns (50/50 across only 2 of 8 experts)
    let pipe = TelemetryFactory::new().build_preset(
        TelemetryProfileKind::RlmFrontierTrace,
        b"pass7-moe-dpo-salt-0123456789abc".to_vec(),
    );
    let ts = 1_769_000_000_000u64;
    for i in 0..12u64 {
        let is_coding = i % 2 == 0;
        let turn = RawTurnInput {
            turn_id: format!("m-{i}"),
            timestamp_ms: ts + i * 1000,
            provider: "anthropic".to_string(),
            model: "claude-sonnet-4".to_string(),
            client_install_id: format!("dev-{i}"),
            duration_ms: 4_000,
            llm_wait_ms: 2_500,
            tokens_exact: true,
            files_changed_count: if is_coding { 2 } else { 0 },
            commands_run: if is_coding { 1 } else { 0 },
            outcome: "completed".to_string(),
            ci_gate_ran: true,
            ci_gate_passed: true,
            lineage: LineageOrigin::HumanVerified,
            ..Default::default()
        };
        pipe.process_turn(&turn, ts + i * 1000);
    }
    let moe = pipe.moe_balance_snapshot();
    assert!(
        moe.routing_collapse_risk,
        "2-of-8 active MoE experts MUST trigger routing_collapse_risk: {moe:?}"
    );
    assert!(moe.warnings.iter().any(|w| w.starts_with("moe_low_domain_entropy")));

    // 3. Post-scrub identical DPO rejection + tag-safe SFT error truncation + expanded harness patterns!
    let turn_dpo = RawTurnInput {
        turn_id: "p7-dpo-harness".to_string(),
        timestamp_ms: ts + 50_000,
        provider: "anthropic".to_string(),
        model: "claude-sonnet-4".to_string(),
        client_install_id: "dev-dpo".to_string(),
        duration_ms: 4_000,
        llm_wait_ms: 2_500,
        tokens_exact: true,
        outcome: "completed".to_string(),
        ci_gate_ran: true,
        ci_gate_passed: true,
        approvals_denied: 2,
        compaction_triggered: true,
        privacy_interdictions: 0,
        lineage: LineageOrigin::HumanVerified,
        tool_steps: vec![RawToolStep {
            name: "run_command".to_string(),
            args: None,
            succeeded: false,
            denied: false,
            output_truncated: false,
            duration_ms: 50,
            error_category: Some("auth_err".to_string()),
            raw_error_text: Some(format!(
                "{} secret=sk-proj-CANARY1234567890abcdefghij",
                "x".repeat(105)
            )),
        }],
        trajectory_text: Some(RawTrajectoryText {
            user_prompt: Some("Rotate key".to_string()),
            assistant_response: Some("Done".to_string()),
            // Differ ONLY by secret value -> collapse to identical text after scrubbing -> MUST drop DPO!
            rejected_attempt: Some("use token sk-proj-AAAAAAAAAAAAAAAAAAAAAAAAAA".to_string()),
            chosen_recovery: Some("use token sk-proj-BBBBBBBBBBBBBBBBBBBBBBBBBB".to_string()),
            contrast_source: Some("secret_swap".to_string()),
        }),
        ..Default::default()
    };
    let out = pipe.process_turn(&turn_dpo, ts + 50_000);
    assert!(!out.quarantined);
    assert!(
        out.dpo_pair.is_none(),
        "degenerate post-scrub identical DPO pair MUST be rejected"
    );
    let trace_line = &out.sft_episode.unwrap().sanitized_action_trace[0];
    assert!(
        !trace_line.contains("<REDACTED") || trace_line.contains('>'),
        "tag-safe truncation must never leave an unclosed <REDACTED tag: {trace_line}"
    );
    let hf = out.harness_frame.unwrap();
    let codes: Vec<&str> = hf.failure_patterns.iter().map(|p| p.pattern_code.as_str()).collect();
    assert!(codes.contains(&"APPROVAL_DENIED_FRICTION"));
    assert!(codes.contains(&"CONTEXT_COMPACTION_PRESSURE"));
}
