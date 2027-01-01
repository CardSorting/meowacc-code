// [LAYER: UI]
//! Pass-11 Local Quantized & Compact Model Fine-Tuning Target, Fail-Closed Cloud-Scale Rejection,
//! VRAM/Sequence Budget Gating, and Sub-3bpw QAD Priority Weighting Tests.

use heav3ns_telemetry::format_telemetry_health_summary;
use heav3ns_telemetry::global_telemetry_factory;
use heav3ns_telemetry::AdapterMethod;
use heav3ns_telemetry::DelegationKind;
use heav3ns_telemetry::ITelemetryFactory;
use heav3ns_telemetry::LineageOrigin;
use heav3ns_telemetry::LocalModelClass;
use heav3ns_telemetry::LocalModelTargetSpec;
use heav3ns_telemetry::PipelineBuildConfig;
use heav3ns_telemetry::QuantizationScheme;
use heav3ns_telemetry::RawRlmSpan;
use heav3ns_telemetry::RawToolStep;
use heav3ns_telemetry::RawTrajectoryText;
use heav3ns_telemetry::RawTurnInput;
use heav3ns_telemetry::TelemetryProfileKind;

fn sample_salt() -> Vec<u8> {
    b"pass11-local-model-target-salt-32b!".to_vec()
}

fn verified_turn(
    turn_id: &str,
    prompt_tokens: u64,
    completion_tokens: u64,
    depth: usize,
    with_recovery: bool,
) -> RawTurnInput {
    let mut tool_steps = vec![RawToolStep {
        name: "read_file".to_string(),
        args: Some(serde_json::json!({ "path": "src/lib.rs" })),
        succeeded: true,
        duration_ms: 14,
        ..Default::default()
    }];
    if with_recovery {
        tool_steps.push(RawToolStep {
            name: "run_command".to_string(),
            args: Some(serde_json::json!({ "cmd": "cargo test" })),
            succeeded: false,
            duration_ms: 45,
            raw_error_text: Some("assertion failed".to_string()),
            ..Default::default()
        });
        tool_steps.push(RawToolStep {
            name: "run_command".to_string(),
            args: Some(serde_json::json!({ "cmd": "cargo test" })),
            succeeded: true,
            duration_ms: 52,
            ..Default::default()
        });
    }
    let rlm_spans = if depth > 0 {
        vec![RawRlmSpan {
            span_id: format!("sp-{turn_id}"),
            parent_span_id: None,
            depth,
            delegation_kind: DelegationKind::default(),
            agent_role: "coder".to_string(),
            input_context_tokens: prompt_tokens / 2,
            distilled_return_tokens: completion_tokens / 2,
            duration_ms: 120,
            succeeded: true,
            raw_goal: Some("verified patch".to_string()),
            ..Default::default()
        }]
    } else {
        Vec::new()
    };

    RawTurnInput {
        client_install_id: "local-dev-01".to_string(),
        session_id: "sess-local-target".to_string(),
        turn_id: turn_id.to_string(),
        frame_index: 1,
        timestamp_ms: 1_797_700_000_000,
        provider: "local".to_string(),
        model: "local-student".to_string(),
        is_local_provider: true,
        harness: "heav3ns-micro".to_string(),
        harness_version: "1.1.13".to_string(),
        turn_kind: "coding".to_string(),
        outcome: "completed".to_string(),
        duration_ms: 320,
        llm_wait_ms: 180,
        tool_exec_ms: 95,
        ttft_ms: Some(40),
        prompt_tokens,
        cached_prompt_tokens: prompt_tokens / 4,
        completion_tokens,
        reasoning_tokens: 256,
        llm_rounds: 2,
        retries: usize::from(with_recovery),
        files_changed_count: 1,
        commands_run: 1,
        commands_sandboxed: 1,
        commands_failed: 0,
        ci_gate_ran: true,
        ci_gate_passed: true,
        lineage: LineageOrigin::default(),
        tool_steps,
        rlm_spans,
        task_group_seed: Some("grp-local-01".to_string()),
        trajectory_text: Some(RawTrajectoryText {
            user_prompt: Some("Fix parser edge case and run unit tests.".to_string()),
            assistant_response: Some("Patched boundary check; all 12 tests pass.".to_string()),
            rejected_attempt: with_recovery.then(|| "unchecked slice index".to_string()),
            chosen_recovery: with_recovery.then(|| "checked get() boundary guard".to_string()),
            contrast_source: with_recovery.then(|| "verified_recovery".to_string()),
        }),
        ..Default::default()
    }
}

#[test]
fn all_four_local_model_presets_validate_and_fit_within_local_vram_caps() {
    let classes = [
        LocalModelClass::EdgeCompact3BTo9B,
        LocalModelClass::WorkstationDense14BTo32B,
        LocalModelClass::LocalCompactMoe,
        LocalModelClass::LocalFlashTrellis265Bpw,
    ];
    for class in classes {
        let spec = LocalModelTargetSpec::for_class(class);
        assert!(
            spec.validate_local_ceiling().is_ok(),
            "preset {class:?} must validate cleanly"
        );
        assert_eq!(
            LocalModelClass::parse_slug(class.as_slug()),
            Some(class),
            "slug roundtrip must hold"
        );
        let pipe = global_telemetry_factory().build_preset_for_target(
            TelemetryProfileKind::RlmFrontierTrace,
            sample_salt(),
            spec.clone(),
        );
        let turn = verified_turn("t-preset", 4_096, 1_024, 2, true);
        let out = pipe.process_turn(&turn, 1_797_700_000_500);
        assert!(out.local_fit.fits_target, "preset {class:?} must admit normal turn");
        assert!(
            out.local_fit.estimated_train_vram_gib <= spec.max_vram_gib,
            "preset {:?} VRAM {:.2} > cap {:.2}",
            class,
            out.local_fit.estimated_train_vram_gib,
            spec.max_vram_gib
        );
        assert_eq!(out.local_fit.recommended_packing, "direct");
        assert!(out.local_fit.qad_priority_weight > 1.0);
        assert!(out.sft_episode.as_ref().is_some_and(|e| e.eligible_for_training));
    }
}

#[test]
fn rejects_cloud_scale_284b_unquantized_and_full_weight_targets_fail_closed() {
    // Cloud-scale unquantized 284B / 13B sparse-MoE must be rejected fail-closed!
    let cloud_284b = LocalModelTargetSpec {
        class: LocalModelClass::LocalCompactMoe,
        model_label: "cloud-284b-a13b-bf16".to_string(),
        max_total_params_b: 284.0,
        max_active_params_b: 13.0,
        effective_bpw: 16.0,
        quantization: QuantizationScheme::Bf16SmallDenseOnly,
        adapter_method: AdapterMethod::FullWeightsSmallOnly,
        lora_rank: 0,
        max_train_tokens: 131_072,
        max_tool_steps: 64,
        max_recursion_depth: 12,
        max_episode_bytes: 16_384,
        max_vram_gib: 640.0,
        stream_inactive_experts: false,
        enforce_fit_gate: true,
        enable_trace_compression: true,
    };
    assert!(cloud_284b.validate_local_ceiling().is_err());

    // Even a 4-bit non-streaming 284B target exceeds the local compact ceiling!
    let non_streaming_284b = LocalModelTargetSpec {
        effective_bpw: 4.0,
        quantization: QuantizationScheme::Int4Nf4Qlora,
        adapter_method: AdapterMethod::Qlora,
        lora_rank: 32,
        ..cloud_284b.clone()
    };
    assert!(non_streaming_284b.validate_local_ceiling().is_err());

    let cfg = PipelineBuildConfig::for_profile(
        TelemetryProfileKind::RlmFrontierTrace,
        sample_salt(),
    )
    .with_local_target(cloud_284b);
    let pipe = global_telemetry_factory().build_pipeline(cfg);
    let out = pipe.process_turn(&verified_turn("t-cloud-reject", 4_096, 512, 2, false), 1_797_700_000_500);
    assert!(!out.local_fit.fits_target);
    assert_eq!(out.local_fit.recommended_packing, "reject_invalid_target");
    assert_eq!(out.local_fit.qad_priority_weight, 0.0);
    assert!(
        out.sft_episode.as_ref().is_some_and(|e| !e.eligible_for_training),
        "invalid cloud target must gate SFT training eligibility to false"
    );
}

#[test]
fn edge_compact_target_gates_oversized_sequences_and_deep_recursion() {
    let edge = LocalModelTargetSpec::for_class(LocalModelClass::EdgeCompact3BTo9B);
    let pipe = global_telemetry_factory().build_preset_for_target(
        TelemetryProfileKind::LocalFinetuneVault,
        sample_salt(),
        edge,
    );

    // Compact turn fits EdgeCompact3BTo9B (<= 16,384 tokens, depth <= 4).
    let compact = verified_turn("t-edge-ok", 3_000, 800, 2, false);
    let ok_out = pipe.process_turn(&compact, 1_797_700_000_600);
    assert!(ok_out.local_fit.fits_target);
    assert!(ok_out.sft_episode.as_ref().is_some_and(|e| e.eligible_for_training));

    // Oversized 40k-token, depth-9 turn is cleanly gated out for the 3B-9B edge model.
    let oversized = verified_turn("t-edge-big", 36_000, 4_000, 9, true);
    let rej_out = pipe.process_turn(&oversized, 1_797_700_000_700);
    assert!(!rej_out.local_fit.fits_target);
    assert_eq!(rej_out.local_fit.recommended_packing, "reject_oversized");
    assert_eq!(rej_out.local_fit.qad_priority_weight, 0.0);
    assert!(rej_out.local_fit.rejection_reasons.iter().any(|r| r.contains("sequence_tokens")));
    assert!(rej_out.local_fit.rejection_reasons.iter().any(|r| r.contains("recursion_depth")));
    assert!(
        rej_out.sft_episode.as_ref().is_some_and(|e| !e.eligible_for_training),
        "oversized trace must not be marked eligible for EdgeCompact3BTo9B training"
    );
}

#[test]
fn trellis_265bpw_qad_prioritizes_concise_verified_recovery_over_unverified_or_bloated() {
    let trellis = LocalModelTargetSpec::for_class(LocalModelClass::LocalFlashTrellis265Bpw);
    assert_eq!(
        trellis.model_label,
        "DeepSeek-V4.1-Flash-1214-TrellisMX-2.65bpw-FLARE"
    );
    assert!((trellis.effective_bpw - 2.65).abs() < 1e-6);

    let pipe = global_telemetry_factory().build_preset_for_target(
        TelemetryProfileKind::RlmFrontierTrace,
        sample_salt(),
        trellis,
    );

    let concise_recovery = verified_turn("t-qad-gold", 6_000, 1_200, 3, true);
    let bloated_no_recovery = verified_turn("t-qad-bloat", 54_000, 6_000, 3, false);
    let mut unverified = verified_turn("t-qad-unver", 4_000, 600, 1, false);
    unverified.ci_gate_ran = false;
    unverified.ci_gate_passed = false;
    unverified.commands_run = 0;
    unverified.commands_sandboxed = 0;

    let gold = pipe.process_turn(&concise_recovery, 1_797_700_000_800);
    let bloat = pipe.process_turn(&bloated_no_recovery, 1_797_700_000_900);
    let unver = pipe.process_turn(&unverified, 1_797_700_001_000);

    assert!(gold.local_fit.fits_target);
    assert!(bloat.local_fit.fits_target);
    assert!(
        gold.local_fit.qad_priority_weight > bloat.local_fit.qad_priority_weight + 0.3,
        "concise recovery ({:.3}) must strongly outrank bloated trace ({:.3}) for 2.65bpw QAD",
        gold.local_fit.qad_priority_weight,
        bloat.local_fit.qad_priority_weight
    );
    assert_eq!(
        unver.local_fit.qad_priority_weight, 0.0,
        "unverified turn must get zero QAD priority weight"
    );

    let summary = format_telemetry_health_summary(
        &gold,
        &pipe.diversity_snapshot(),
        &pipe.moe_balance_snapshot(),
    );
    assert!(summary.contains("target=local_flash_trellis_265bpw"));
    assert!(summary.contains("fit=true"));
    assert!(summary.contains("qad_w="));
}
