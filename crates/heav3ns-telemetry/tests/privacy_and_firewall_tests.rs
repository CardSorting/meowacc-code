// [LAYER: UI]
//! Adversarial privacy, zero-width smuggling, key-injection, epoch pseudonymization,
//! and unconditional fail-closed egress firewall verification tests.

use heav3ns_telemetry::plumbing::crypto_hash::derive_epoch_pseudonym;
use heav3ns_telemetry::plumbing::json_shape_projector::project_json_shape;
use heav3ns_telemetry::plumbing::privacy_math::{apply_laplace_dp_u64, coarsen_timestamp_ms};
use heav3ns_telemetry::{
    ConsentGrant, FailClosedEgressFirewall, IEgressFirewall, IPrivacyScrubber,
    IStructuralExtractor, ITelemetryFactory, MultiLayerPrivacyScrubber, PipelineBuildConfig,
    PrivacyBudgetPolicy, PrivacyTier, RawTurnInput, RlvrRewardVector, TelemetryFactory,
    TelemetryProfileKind,
};
use serde_json::{json, Value};
use std::sync::Arc;

struct IntentionallyLeakyExtractor;

impl IStructuralExtractor for IntentionallyLeakyExtractor {
    fn extract_structural(
        &self,
        _input: &RawTurnInput,
        _reward: &RlvrRewardVector,
        _governance: &heav3ns_telemetry::GovernanceMetrics,
        _budget: &PrivacyBudgetPolicy,
        _salt: &[u8],
    ) -> Value {
        json!({
            "schema": "heav3ns.telemetry/v3",
            "note": "leaked sk-proj-1234567890abcdefghij123456"
        })
    }
}

#[test]
fn defeats_zero_width_obfuscation_lowercase_pem_and_nested_url_credentials() {
    let scrubber = MultiLayerPrivacyScrubber::new();
    let salt = b"unit-test-ephemeral-salt-32bytes!";
    let hostile = concat!(
        "Run curl postgres://admin:Sup3rS3cretPass@db.internal:5432/prod ",
        "with key sk-\u{200B}proj-ABCDEF1234567890abcdef1234 ",
        "and ssn 123-\u{200B}45-6789 and mailto:alice@corp-secret.io ",
        "from /Users/\u{200B}alice/private/main.rs\n",
        "-----begin openssh private key-----\nAAAAb3BlbnNzaC1rZXktdjE=\n-----end openssh private key-----"
    );

    let res = scrubber.scrub_text(hostile, salt);
    assert!(res.redactions_applied >= 5);
    assert!(!res.scrubbed_text.contains("Sup3rS3cretPass"));
    assert!(!res.scrubbed_text.contains("ABCDEF1234567890"));
    assert!(!res.scrubbed_text.contains("123-"));
    assert!(!res.scrubbed_text.contains("alice@corp-secret.io"));
    assert!(!res.scrubbed_text.contains("/Users/"));
    assert!(!res.scrubbed_text.contains("openssh-key-v1"));

    // Verify the scrubbed output passes the fail-closed egress firewall with 0 violations!
    let fw = FailClosedEgressFirewall::new();
    let att = fw.verify_and_attest(
        &json!({ "sanitized": res.scrubbed_text }),
        PrivacyTier::FinetuneRedactedLocal,
        res.redactions_applied,
        1_766_000_000_000,
    );
    assert!(att.passed, "expected zero residual leaks, got: {:?}", att.violations);
}

#[test]
fn defeats_json_object_key_injection_in_shape_projector_and_egress_firewall() {
    let hostile_args = json!({
        "sk-proj-1234567890abcdef12345678": "secret-val",
        "alice@private-org.com": 42,
        "/Users/alice/secrets.env": true,
        "safe_flag": true
    });
    let shape = project_json_shape(&hostile_args, 4);
    let shape_str = shape.to_string();
    assert!(!shape_str.contains("sk-proj-"));
    assert!(!shape_str.contains("alice@private-org.com"));
    assert!(!shape_str.contains("/Users/alice"));
    assert!(!shape_str.contains("secret-val"));
    assert!(shape_str.contains("safe_flag"));

    // Even if a raw hostile object bypasses shape projection, EgressFirewall MUST catch keys!
    let fw = FailClosedEgressFirewall::new();
    let att = fw.verify_and_attest(
        &json!({ "sk-proj-1234567890abcdef12345678": "ok", "alice@private-org.com": 1 }),
        PrivacyTier::HarnessDiagnostic,
        0,
        1_766_000_000_000,
    );
    assert!(!att.passed);
    assert!(att.violations.len() >= 2);
}

#[test]
fn epoch_pseudonyms_are_unlinkable_across_epochs_and_timestamps_are_coarsened() {
    let salt = b"epoch-rotation-secret-key-0123456789";
    let e1_a = derive_epoch_pseudonym("inst", salt, 100, "device-alice");
    let e1_b = derive_epoch_pseudonym("inst", salt, 100, "device-alice");
    let e2 = derive_epoch_pseudonym("inst", salt, 101, "device-alice");
    assert_eq!(e1_a, e1_b);
    assert_ne!(e1_a, e2);
    assert!(!e1_a.contains("alice"));

    let ts = 1_766_500_123_456u64;
    let bucket = 15 * 60 * 1000;
    let coarsened = coarsen_timestamp_ms(ts, bucket);
    assert_eq!(coarsened % bucket, 0);
    assert!(coarsened <= ts && ts - coarsened < bucket);

    let dp1 = apply_laplace_dp_u64(100, 1.0, 2.0, salt, "ev-1:la");
    let dp2 = apply_laplace_dp_u64(100, 1.0, 2.0, salt, "ev-1:la");
    assert_eq!(dp1, dp2);
}

#[test]
fn unconditional_fail_closed_quarantine_cannot_be_disabled_by_config() {
    let factory =
        TelemetryFactory::new().with_structural_extractor(Arc::new(IntentionallyLeakyExtractor));
    let mut cfg = PipelineBuildConfig::for_profile(
        TelemetryProfileKind::StrictStructural,
        b"salt-0123456789abcdef".to_vec(),
    );
    // Attempt to weaken config: pipeline MUST ignore this and still fail closed!
    cfg.budget.fail_closed_on_violation = false;
    cfg.consent = ConsentGrant {
        granted: true,
        max_allowed_tier: PrivacyTier::StrictStructural,
        remote_egress_allowed: true,
        local_finetune_vault_allowed: false,
        policy_version: "2026.12".to_string(),
        accepted_at_ms: 1,
        expires_at_ms: None,
    };
    let pipeline = factory.build_pipeline(cfg);
    let input = RawTurnInput {
        turn_id: "turn-1".to_string(),
        timestamp_ms: 1_766_500_000_000,
        provider: "anthropic".to_string(),
        model: "claude-sonnet-4".to_string(),
        duration_ms: 4_000,
        llm_wait_ms: 3_000,
        tokens_exact: true,
        outcome: "completed".to_string(),
        ..Default::default()
    };
    let out = pipeline.process_turn(&input, 1_766_500_000_000);
    assert!(out.quarantined);
    assert!(out.structural_frame.is_none());
    assert!(out.quarantine_reason.is_some());
}
