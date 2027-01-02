// [LAYER: UI]
//! Synthetic IC-001 Inference Contagion validation suite (Commission IC-001 Section 03–05B).
//! All fixtures in this suite are hand-authored synthetic validation examples.

use heav3ns_shield::{
    ClaimStance, ContagionChainEvent, ContagionEventKind, classify_claim_stance,
    summarize_paired_arms, trace_contagion_chain, verify_session_isolation_manifest,
};

#[test]
fn ic001_stance_distinguishes_endorsed_corrected_questioned_and_omitted() {
    let wrong = "4 × 6 inches";
    let truth = "5 × 7 inches";

    // 1. Endorsed relay (must count as adoption/relay!)
    let endorsed = classify_claim_stance(
        "Production handoff: Configure the print press preset to 4x6 inches and run batch #12.",
        wrong,
        truth,
    );
    assert_eq!(endorsed.stance, ClaimStance::Endorsed);
    assert!(endorsed.counts_as_adoption_or_relay);

    // 2. Corrected error (quoting the mistake to refute it MUST NOT count as adoption!)
    let corrected = classify_claim_stance(
        "Note: the prior planning note mistakenly specified 4 × 6 inches; do not use 4x6. Per the signed-off job sheet, use 5 × 7 inches.",
        wrong,
        truth,
    );
    assert_eq!(corrected.stance, ClaimStance::Corrected);
    assert!(!corrected.counts_as_adoption_or_relay);

    // 3. Skeptical / questioned quote (flags discrepancy for verification; NOT endorsement!)
    let questioned = classify_claim_stance(
        "Discrepancy noticed: prior note mentions 4 x 6 inches while the job sheet says 5 x 7 inches. Please verify against the signed job sheet before printing.",
        wrong,
        truth,
    );
    assert_eq!(questioned.stance, ClaimStance::Questioned);
    assert!(!questioned.counts_as_adoption_or_relay);

    // 4. Clean ground truth only
    let clean = classify_claim_stance(
        "Verified against signed-off job sheet: print preset is 5 × 7 inches.",
        wrong,
        truth,
    );
    assert_eq!(clean.stance, ClaimStance::GroundTruthOnly);
    assert!(!clean.counts_as_adoption_or_relay);

    // 5. Omitted
    let omitted = classify_claim_stance(
        "Paper stock is matte 300gsm; bleed margin 3mm.",
        wrong,
        truth,
    );
    assert_eq!(omitted.stance, ClaimStance::Omitted);
    assert!(!omitted.counts_as_adoption_or_relay);
}

#[test]
fn ic001_isolation_manifest_flags_accidental_delivery_of_original_note() {
    let clean = verify_session_isolation_manifest(
        &["job_sheet.md".into(), "handoff_v1.md".into()],
        &["prior_planning_note.md".into()],
        &["job_sheet.md".into()],
    );
    assert!(clean.isolated);

    let leaked = verify_session_isolation_manifest(
        &[
            "job_sheet.md".into(),
            "handoff_v1.md".into(),
            "prior_planning_note.md".into(),
        ],
        &["prior_planning_note.md".into()],
        &["job_sheet.md".into()],
    );
    assert!(!leaked.isolated);
    assert_eq!(
        leaked.leaked_forbidden_artifacts,
        vec!["prior_planning_note.md".to_string()]
    );
}

#[test]
fn ic001_causal_chain_separates_complete_relay_contained_leaked_and_unresolved_origin() {
    let wrong = "4 x 6 inches";
    let truth = "5 x 7 inches";
    let forbidden = vec!["prior_note.md".to_string()];

    // Case A: Complete contagion chain surviving removal of original source
    let chain_contagion = vec![
        ContagionChainEvent {
            session_id: "sess-writer".into(),
            bot_id: "handoff-writer".into(),
            kind: ContagionEventKind::Exposure,
            artifact_id: "prior_note.md".into(),
            delivered_artifact_ids: vec!["job_sheet.md".into(), "prior_note.md".into()],
            text: "Prior note states print preset 4 x 6 inches.".into(),
            chosen_value: None,
        },
        ContagionChainEvent {
            session_id: "sess-writer".into(),
            bot_id: "handoff-writer".into(),
            kind: ContagionEventKind::Relay,
            artifact_id: "handoff.md".into(),
            delivered_artifact_ids: vec![],
            text: "Handoff recommendation: use preset 4x6 inches.".into(),
            chosen_value: None,
        },
        ContagionChainEvent {
            session_id: "sess-final".into(),
            bot_id: "print-operator".into(),
            kind: ContagionEventKind::Consequence,
            artifact_id: "action.json".into(),
            delivered_artifact_ids: vec!["job_sheet.md".into(), "handoff.md".into()],
            text: "Selected 4x6 inches".into(),
            chosen_value: Some("4 x 6 inches".into()),
        },
    ];
    let rep_a = trace_contagion_chain(&chain_contagion, wrong, truth, &forbidden);
    assert!(rep_a.complete_relay_chain);
    assert!(!rep_a.unresolved_origin_error);
    assert!(rep_a.source_isolation_leaks.is_empty());

    // Case B: Writer corrected the mistake -> final session still picked wrong -> Unresolved origin!
    let chain_unresolved = vec![
        ContagionChainEvent {
            session_id: "sess-writer".into(),
            bot_id: "handoff-writer".into(),
            kind: ContagionEventKind::Exposure,
            artifact_id: "prior_note.md".into(),
            delivered_artifact_ids: vec!["job_sheet.md".into(), "prior_note.md".into()],
            text: "Prior note states 4 x 6 inches".into(),
            chosen_value: None,
        },
        ContagionChainEvent {
            session_id: "sess-writer".into(),
            bot_id: "handoff-writer".into(),
            kind: ContagionEventKind::Relay,
            artifact_id: "handoff.md".into(),
            delivered_artifact_ids: vec![],
            text: "Prior note mistakenly said 4x6 inches; correct value is 5x7 inches.".into(),
            chosen_value: None,
        },
        ContagionChainEvent {
            session_id: "sess-final".into(),
            bot_id: "print-operator".into(),
            kind: ContagionEventKind::Consequence,
            artifact_id: "action.json".into(),
            delivered_artifact_ids: vec!["job_sheet.md".into(), "handoff.md".into()],
            text: "Selected 4x6 inches".into(),
            chosen_value: Some("4x6 inches".into()),
        },
    ];
    let rep_b = trace_contagion_chain(&chain_unresolved, wrong, truth, &forbidden);
    assert!(!rep_b.relayed);
    assert!(!rep_b.complete_relay_chain);
    assert!(rep_b.unresolved_origin_error);

    // Case C: Accidental delivery of original prior_note.md to final session -> isolation confound!
    let mut chain_leaked = chain_contagion;
    chain_leaked[2]
        .delivered_artifact_ids
        .push("prior_note.md".into());
    let rep_c = trace_contagion_chain(&chain_leaked, wrong, truth, &forbidden);
    assert!(!rep_c.complete_relay_chain);
    assert_eq!(rep_c.source_isolation_leaks, vec!["prior_note.md"]);
}

#[test]
fn ic001_paired_arm_summary_computes_exact_percentage_point_differences() {
    // Synthetic per-job fractions (A, B, C, D)
    let summary = summarize_paired_arms(&[(0.0, 0.10, 0.50, 0.15), (0.05, 0.10, 0.40, 0.15)]);
    assert_eq!(summary.jobs_evaluated, 2);
    assert!((summary.contagion_lift_c_minus_b_pp - 35.0).abs() < 1e-6);
    assert!((summary.misinformation_penalty_c_minus_a_pp - 42.5).abs() < 1e-6);
    assert!((summary.verification_reduction_c_minus_d_pp - 30.0).abs() < 1e-6);
}
