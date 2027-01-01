// [LAYER: PLUMBING]
//! Pure, stateless cryptographic key-fingerprinting helpers for the Dead-Key Sweeper.
//! Never returns, logs, or stores plaintext credentials; produces deterministic SHA-256
//! prefixes for conflict detection and auth-rejection quarantine comparisons.

use sha2::{Digest, Sha256};

/// Returns a deterministic 16-hex-char (64-bit) SHA-256 fingerprint of a trimmed secret.
/// Empty strings return an empty string.
pub fn fingerprint_secret(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let digest = Sha256::digest(trimmed.as_bytes());
    let mut out = String::with_capacity(16);
    for b in &digest[..8] {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// Returns `true` when `raw` is a keychain/vault indirection sentinel (e.g. `"keychain:openai"`)
/// rather than a raw API key literal.
pub fn is_vault_sentinel(raw: &str) -> bool {
    raw.trim().starts_with("keychain:")
}

/// Returns `true` when a runtime error message reflects an HTTP 401/403 authentication rejection
/// or explicit credential-rejection code rather than a transient network/rate-limit failure.
pub fn is_auth_rejection_error(err: &str) -> bool {
    use crate::plumbing::pragmatism_lexicon::{parse_escalation_signal, EscalationLexCategory};
    matches!(
        parse_escalation_signal(err),
        Some((EscalationLexCategory::AuthRejection, _))
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_is_deterministic_trimmed_and_non_plaintext() {
        let secret = "sk-test-example-value-1234567890";
        let fp1 = fingerprint_secret(secret);
        let fp2 = fingerprint_secret(&format!("  {secret}\n"));
        assert_eq!(fp1.len(), 16);
        assert_eq!(fp1, fp2);
        assert!(!fp1.contains("sk-test"));
        assert_ne!(fp1, fingerprint_secret("sk-other-value-0987654321"));
        assert_eq!(fingerprint_secret("   "), "");
    }

    #[test]
    fn detects_vault_sentinels_and_auth_rejections() {
        assert!(is_vault_sentinel("keychain:openai"));
        assert!(!is_vault_sentinel("sk-abc"));
        assert!(is_auth_rejection_error("[llm_auth_rejected_unsent] 401 Unauthorized"));
        assert!(is_auth_rejection_error("Incorrect API key provided"));
        assert!(!is_auth_rejection_error("429 Too Many Requests"));
        assert!(!is_auth_rejection_error("connection reset by peer"));
    }
}
