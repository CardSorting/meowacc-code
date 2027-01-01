// [LAYER: CORE]
//! Fail-closed `EgressFirewall` implementing [`IEgressFirewall`].
//! Recursively inspects EVERY JSON key and string leaf in an emitted telemetry frame,
//! blocks any residual secret, PII, host path, URL credential, or disallowed raw field,
//! and emits a verifiable SHA-256 [`PrivacyAttestation`].

use crate::domain::attestation_types::{PrivacyAttestation, PrivacyViolation};
use crate::domain::interfaces::IEgressFirewall;
use crate::domain::privacy_types::PrivacyTier;
use crate::plumbing::crypto_hash::sha256_hex;
use crate::plumbing::encoded_secret_scanner::find_encoded_secret_matches;
use crate::plumbing::host_path_redactor::contains_host_path_or_url_secret;
use crate::plumbing::internal_host_redactor::contains_internal_hostname;
use crate::plumbing::pii_detectors::find_pii_matches;
use crate::plumbing::secret_detectors::find_secret_matches;
use serde_json::Value;

const MAX_TRAVERSAL_DEPTH: usize = 16;
const MAX_VIOLATIONS_RECORDED: usize = 32;

const FORBIDDEN_TIER12_KEYS: &[&str] = &[
    "rawprompt",
    "userprompt",
    "assistanttext",
    "assistantresponse",
    "filepath",
    "command",
    "commandline",
    "bearertoken",
    "apikey",
    "secret",
    "password",
    "email",
    "rawargs",
    "rawoutput",
];

/// Fail-closed egress privacy firewall auditing serialized JSON artifacts before storage or egress.
#[derive(Debug, Clone, Default)]
pub struct FailClosedEgressFirewall;

impl FailClosedEgressFirewall {
    pub fn new() -> Self {
        Self
    }
}

impl IEgressFirewall for FailClosedEgressFirewall {
    fn verify_and_attest(
        &self,
        payload: &Value,
        tier: PrivacyTier,
        redactions_applied: usize,
        now_ms: u64,
    ) -> PrivacyAttestation {
        let mut violations = Vec::new();
        let mut fields_inspected = 0usize;
        inspect_value(payload, "", tier, 0, &mut fields_inspected, &mut violations);

        let canonical_bytes = serde_json::to_vec(payload).unwrap_or_default();
        let payload_sha256 = sha256_hex(&canonical_bytes);

        PrivacyAttestation {
            passed: violations.is_empty(),
            tier,
            payload_sha256,
            fields_inspected,
            redactions_applied,
            violations,
            attested_at_ms: now_ms,
        }
    }
}

fn inspect_value(
    val: &Value,
    path: &str,
    tier: PrivacyTier,
    depth: usize,
    inspected: &mut usize,
    violations: &mut Vec<PrivacyViolation>,
) {
    if violations.len() >= MAX_VIOLATIONS_RECORDED {
        return;
    }
    if depth > MAX_TRAVERSAL_DEPTH {
        violations.push(PrivacyViolation {
            field_path: path.to_string(),
            detector: "depth_overflow".to_string(),
            reason: "JSON nesting depth exceeded fail-closed firewall inspection limit".to_string(),
        });
        return;
    }
    match val {
        Value::String(s) => {
            *inspected += 1;
            inspect_string_leaf(s, path, violations);
        }
        Value::Array(arr) => {
            for (idx, item) in arr.iter().enumerate() {
                let child_path = format!("{path}/{idx}");
                inspect_value(item, &child_path, tier, depth + 1, inspected, violations);
            }
        }
        Value::Object(map) => {
            for (k, v) in map {
                let child_path = format!("{path}/{k}");
                // Inspect the object key itself against secret/PII/path key-injection attacks!
                *inspected += 1;
                inspect_string_leaf(k, &format!("{path}/[key]"), violations);
                if matches!(tier, PrivacyTier::StrictStructural | PrivacyTier::HarnessDiagnostic) {
                    let norm_k = k.to_ascii_lowercase().replace(['_', '-'], "");
                    if FORBIDDEN_TIER12_KEYS.contains(&norm_k.as_str()) {
                        violations.push(PrivacyViolation {
                            field_path: child_path.clone(),
                            detector: "forbidden_field_for_tier".to_string(),
                            reason: format!(
                                "Field '{k}' is forbidden under privacy tier '{}'",
                                tier.as_slug()
                            ),
                        });
                    }
                }
                inspect_value(v, &child_path, tier, depth + 1, inspected, violations);
            }
        }
        _ => {
            *inspected += 1;
        }
    }
}

fn inspect_string_leaf(s: &str, path: &str, violations: &mut Vec<PrivacyViolation>) {
    if s.contains('\0') {
        violations.push(PrivacyViolation {
            field_path: path.to_string(),
            detector: "null_byte".to_string(),
            reason: "Control null byte detected inside telemetry string leaf".to_string(),
        });
    }
    for m in find_encoded_secret_matches(s) {
        if violations.len() >= MAX_VIOLATIONS_RECORDED {
            return;
        }
        violations.push(PrivacyViolation {
            field_path: path.to_string(),
            detector: format!("encoded:{}", m.kind),
            reason: format!("Encoded secret smuggling pattern '{}' detected by egress firewall", m.kind),
        });
    }
    for m in find_secret_matches(s) {
        if violations.len() >= MAX_VIOLATIONS_RECORDED {
            return;
        }
        violations.push(PrivacyViolation {
            field_path: path.to_string(),
            detector: format!("secret:{}", m.kind),
            reason: format!("Residual secret pattern '{}' detected by egress firewall", m.kind),
        });
    }
    for m in find_pii_matches(s) {
        if violations.len() >= MAX_VIOLATIONS_RECORDED {
            return;
        }
        violations.push(PrivacyViolation {
            field_path: path.to_string(),
            detector: format!("pii:{}", m.kind),
            reason: format!("Residual PII pattern '{}' detected by egress firewall", m.kind),
        });
    }
    if contains_host_path_or_url_secret(s) && violations.len() < MAX_VIOLATIONS_RECORDED {
        violations.push(PrivacyViolation {
            field_path: path.to_string(),
            detector: "host_path_or_url_cred".to_string(),
            reason: "Host filesystem path or embedded URL credential detected in string leaf"
                .to_string(),
        });
    }
    if contains_internal_hostname(s) && violations.len() < MAX_VIOLATIONS_RECORDED {
        violations.push(PrivacyViolation {
            field_path: path.to_string(),
            detector: "internal_corporate_host".to_string(),
            reason: "Private/internal corporate hostname detected in string leaf".to_string(),
        });
    }
}
