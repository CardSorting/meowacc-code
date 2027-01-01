// [LAYER: UI]
//! Pass-12 Ultra-Compact NanoEdge (`0.5B–3B`, `1.58 bpw` BitNet, `<= 4 GiB` VRAM) &
//! Active Signal-Preserving Trace Compression Adversarial Tests.

use heav3ns_telemetry::compact_middle_out_tag_safe;
use heav3ns_telemetry::fold_action_trace_preserving_pivots;
use heav3ns_telemetry::format_telemetry_health_summary;
use heav3ns_telemetry::global_telemetry_factory;
use heav3ns_telemetry::LineageOrigin;
use heav3ns_telemetry::LocalModelClass;
use heav3ns_telemetry::LocalModelTargetSpec;
use heav3ns_telemetry::QuantizationScheme;
use heav3ns_telemetry::RawToolStep;
use heav3ns_telemetry::RawTrajectoryText;
use heav3ns_telemetry::RawTurnInput;
use heav3ns_telemetry::TelemetryProfileKind;

fn salt() -> Vec<u8> {
    b"pass12-nano-edge-compression-salt!".to_vec()
}

fn noisy_verified_turn(
    turn_id: &str,
    repeat_reads: usize,
    prompt_len_repeat: usize,
    prompt_tokens: u64,
    verified: bool,
) -> RawTurnInput {
    let mut steps = Vec::new();
    for _ in 0..repeat_reads {
        steps.push(RawToolStep {
            name: "read_file".to_string(),
            args: Some(serde_json::json!({ "path": "src/parser.rs" })),
            succeeded: true,
            duration_ms: 8,
            ..Default::default()
        });
    }
    // Critical failure -> recovery pivot that MUST survive compression!
    steps.push(RawToolStep {
        name: "run_command".to_string(),
        args: Some(serde_json::json!({ "cmd": "cargo test" })),
        succeeded: false,
        duration_ms: 40,
        raw_error_text: Some("bounds panic at line 42".to_string()),
        ..Default::default()
    });
    steps.push(RawToolStep {
        name: "edit_file".to_string(),
        args: Some(serde_json::json!({ "path": "src/parser.rs" })),
        succeeded: true,
        duration_ms: 15,
        ..Default::default()
    });
    steps.push(RawToolStep {
        name: "run_command".to_string(),
        args: Some(serde_json::json!({ "cmd": "cargo test" })),
        succeeded: true,
        duration_ms: 45,
        ..Default::default()
    });

    let filler = "diagnostic context line explaining redundant intermediate logs; ".repeat(prompt_len_repeat);
    let user_prompt = format!("GOAL: Fix parser panic safely. {filler} END_GOAL: Verify 0 warnings.");
    let assistant_response = format!(
        "SUMMARY: Diagnosed off-by-one slice. {filler} VERIFIED: cargo test exited 0."
    );

    RawTurnInput {
        client_install_id: "nano-edge-dev-01".to_string(),
        session_id: "sess-nano-01".to_string(),
        turn_id: turn_id.to_string(),
        frame_index: 1,
        timestamp_ms: 1_797_700_100_000,
        provider: "local".to_string(),
        model: "local-nano-3b-bitnet".to_string(),
        is_local_provider: true,
        harness: "heav3ns-micro".to_string(),
        harness_version: "1.1.13".to_string(),
        turn_kind: "repair".to_string(),
        outcome: "completed".to_string(),
        duration_ms: 210,
        llm_wait_ms: 110,
        tool_exec_ms: 80,
        ttft_ms: Some(25),
        prompt_tokens,
        cached_prompt_tokens: prompt_tokens / 3,
        completion_tokens: 512,
        reasoning_tokens: 128,
        llm_rounds: 2,
        retries: 1,
        files_changed_count: 1,
        commands_run: usize::from(verified),
        commands_sandboxed: usize::from(verified),
        commands_failed: 0,
        ci_gate_ran: verified,
        ci_gate_passed: verified,
        lineage: LineageOrigin::default(),
        tool_steps: steps,
        trajectory_text: Some(RawTrajectoryText {
            user_prompt: Some(user_prompt),
            assistant_response: Some(assistant_response),
            rejected_attempt: Some(format!("BAD_SLICE_START {filler} unchecked index")),
            chosen_recovery: Some(format!("SAFE_GET_START {filler} checked get() guard")),
            contrast_source: Some("verified_recovery".to_string()),
        }),
        ..Default::default()
    }
}

#[test]
fn nano_edge_05b_3b_bitnet_158bpw_preset_validates_under_4gib_vram() {
    let spec = LocalModelTargetSpec::for_class(LocalModelClass::NanoEdge05BTo3B);
    assert!(spec.validate_local_ceiling().is_ok());
    assert_eq!(spec.quantization, QuantizationScheme::TernaryBitNet158Bpw);
    assert!((spec.effective_bpw - 1.58).abs() < 1e-6);
    assert!(spec.max_vram_gib <= 4.0);
    assert_eq!(LocalModelClass::parse_slug("nano"), Some(LocalModelClass::NanoEdge05BTo3B));
    assert_eq!(LocalModelClass::parse_slug("bitnet"), Some(LocalModelClass::NanoEdge05BTo3B));

    let pipe = global_telemetry_factory().build_preset_for_target(
        TelemetryProfileKind::LocalFinetuneVault,
        salt(),
        spec.clone(),
    );
    let turn = noisy_verified_turn("t-nano-clean", 3, 2, 2_048, true);
    let out = pipe.process_turn(&turn, 1_797_700_100_500);
    assert!(out.local_fit.fits_target);
    assert!(
        out.local_fit.estimated_train_vram_gib <= 4.0,
        "NanoEdge VRAM {:.2} GiB must stay <= 4.0 GiB",
        out.local_fit.estimated_train_vram_gib
    );
    assert!(out.local_fit.qad_priority_weight > 1.2);
}

#[test]
fn active_trace_compressor_folds_repetitive_steps_preserves_pivots_and_salvages_for_nano_edge() {
    let spec = LocalModelTargetSpec::for_class(LocalModelClass::NanoEdge05BTo3B);
    let pipe = global_telemetry_factory().build_preset_for_target(
        TelemetryProfileKind::RlmFrontierTrace,
        salt(),
        spec,
    );

    // 15 redundant reads + 3 recovery steps = 18 steps (> 12 NanoEdge cap) + 10k tokens (> 8,192 cap)
    let noisy = noisy_verified_turn("t-nano-salvage", 15, 45, 9_600, true);
    let out = pipe.process_turn(&noisy, 1_797_700_100_600);

    // Raw turn overflowed NanoEdge token & step budgets, but active compression salvaged it cleanly!
    assert!(!out.local_fit.fits_target);
    assert!(out.compression.applied);
    assert!(out.compression.salvaged_for_target);
    assert!(out.compression.duplicate_steps_folded >= 14);
    assert!(out.compression.recovery_pivots_preserved >= 1);
    assert!(out.compression.steps_after <= 12);
    assert!(
        out.compression.compression_ratio > 2.0,
        "expected >2x compression, got {:.2}x",
        out.compression.compression_ratio
    );
    assert!(!out.quarantined, "compressed episode must pass fail-closed firewall");
    assert!(out.attestations.iter().all(|a| a.passed));

    let ep = out.sft_episode.as_ref().expect("sft episode");
    assert!(ep.eligible_for_training, "salvaged verified trace must be eligible for NanoEdge");
    assert!(ep.sanitized_action_trace.iter().any(|s| s.contains("read_file:ok[x15]")));
    assert!(ep.sanitized_action_trace.iter().any(|s| s.contains("run_command:err")));
    assert!(ep.sanitized_action_trace.iter().any(|s| s.contains("run_command:ok")));
    assert!(ep.sanitized_task_summary.starts_with("GOAL:"));
    assert!(ep.sanitized_task_summary.ends_with("0 warnings."));

    let summary = format_telemetry_health_summary(
        &out,
        &pipe.diversity_snapshot(),
        &pipe.moe_balance_snapshot(),
    );
    assert!(summary.contains("target=nano_edge_05b_3b"));
    assert!(summary.contains("comp_x="));
}

#[test]
fn compression_never_salvages_unverified_e0_turns_and_preserves_utf8_and_redaction_tags() {
    let spec = LocalModelTargetSpec::for_class(LocalModelClass::NanoEdge05BTo3B);
    let pipe = global_telemetry_factory().build_preset_for_target(
        TelemetryProfileKind::LocalFinetuneVault,
        salt(),
        spec,
    );

    // Unverified E0 turn must NEVER become eligible_for_training even if compressed!
    let unverified = noisy_verified_turn("t-nano-e0", 15, 30, 9_500, false);
    let out = pipe.process_turn(&unverified, 1_797_700_100_700);
    assert!(
        out.sft_episode.as_ref().is_some_and(|e| !e.eligible_for_training),
        "compression must never elevate unverified E0 turns into training eligibility"
    );

    // UTF-8 + [REDACTED:...] tag integrity under aggressive middle-out compaction
    let raw = format!(
        "Start 🚀 [REDACTED:api_key] {} [REDACTED:email] End ✅",
        "middle payload 日本語 ".repeat(20)
    );
    let compacted = compact_middle_out_tag_safe(&raw, 96);
    assert!(compacted.len() <= 96);
    assert!(std::str::from_utf8(compacted.as_bytes()).is_ok());
    // Must not leave a broken half-open `[REDACTED:` tag!
    assert_eq!(compacted.matches('[').count(), compacted.matches(']').count());

    // Direct RLE pivot check
    let steps = vec![
        "read_file:ok".to_string(),
        "read_file:ok".to_string(),
        "read_file:ok".to_string(),
        "cmd:err".to_string(),
        "edit:ok".to_string(),
        "cmd:ok".to_string(),
    ];
    let (folded, count, pivots) = fold_action_trace_preserving_pivots(&steps, 4);
    assert_eq!(count, 2);
    assert_eq!(pivots, 1);
    assert_eq!(folded[0], "read_file:ok[x3]");
    assert!(folded.iter().any(|s| s == "cmd:err"));
    assert!(folded.iter().any(|s| s == "cmd:ok"));
}
