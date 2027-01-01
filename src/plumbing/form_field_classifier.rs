// [LAYER: PLUMBING]
//! Pure deterministic form-field canonicalizer, sensitivity classifier, and Keychain shape matcher.
//! Routes secrets & PII fail-closed to `AgentKeychain`, and reusable non-sensitive project/app facts
//! to `FormKnowledgeStore` so agents NEVER guess missing fields or leak sensitive data into plain KB.

use crate::plumbing::cua_form_planner::is_sensitive_form_field;
use crate::plumbing::pii_and_env_merge::scan_pii_spans;
use crate::plumbing::secret_envelope::scan_pasted_secrets;
use serde::{Deserialize, Serialize};

/// Deterministic sensitivity classification governing WHERE a user-provided form answer is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldSensitivity {
    /// Passwords, API keys, SSN, card/CVV, bank/routing, tax IDs — encrypted in `AgentKeychain`,
    /// masked input in UI, zero plaintext ever shown to LLM.
    SecretVault,
    /// Personal/contact PII (email, phone, street address, DOB, legal name) — encrypted in
    /// `AgentKeychain` (`kch://profile/...`), filled blindly by handle.
    PiiVault,
    /// Reusable non-sensitive app/project facts (website URL, privacy URL, category, descriptions,
    /// studio name) — stored in `FormKnowledgeStore` for 0ms deterministic reuse across forms.
    KnowledgePool,
}

impl FieldSensitivity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SecretVault => "secret_vault",
            Self::PiiVault => "pii_vault",
            Self::KnowledgePool => "knowledge_pool",
        }
    }

    pub fn requires_keychain_vault(&self) -> bool {
        matches!(self, Self::SecretVault | Self::PiiVault)
    }

    pub fn storage_destination_label(&self) -> &'static str {
        match self {
            Self::SecretVault => "Encrypted in Keychain Vault (masked · agent fills blindly)",
            Self::PiiVault => "Encrypted in Keychain Vault (agent fills blindly)",
            Self::KnowledgePool => "Saved in Workspace Knowledge Pool for future forms",
        }
    }
}

fn has_word_token(haystack_lower: &str, token: &str) -> bool {
    haystack_lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|w| w == token)
}

/// Normalizes arbitrary web/desktop form labels into stable canonical keys so facts and vault
/// profiles resolve deterministically across Google Play Console, App Store Connect, Stripe, etc.
pub fn canonicalize_form_field_key(label: &str, role: &str) -> String {
    let low = label.trim().to_ascii_lowercase();
    let r = role.trim().to_ascii_lowercase();

    if r.contains("secure") || r.contains("password") || low.contains("password") || low.contains("passcode") {
        return "account_password".to_string();
    }
    if low.contains("privacy policy") || (low.contains("privacy") && low.contains("url")) {
        return "privacy_policy_url".to_string();
    }
    if low.contains("account deletion") || low.contains("delete account url") {
        return "account_deletion_url".to_string();
    }
    if low.contains("support email") || low.contains("contact email") || (low.contains("email") && !low.contains("verify")) {
        return "contact_email".to_string();
    }
    if low.contains("phone") || low.contains("mobile") || low.contains("telephone") {
        return "contact_phone".to_string();
    }
    if low.contains("website") || low.contains("homepage") || low.contains("marketing url") || low.contains("support url") {
        return "website_url".to_string();
    }
    if low.contains("short description") || low.contains("subtitle") || low.contains("tagline") {
        return "short_description".to_string();
    }
    if low.contains("full description") || low.contains("long description") || low == "description" {
        return "full_description".to_string();
    }
    if low.contains("app name") || low.contains("application name") || low == "title" {
        return "app_name".to_string();
    }
    if low.contains("category") || low.contains("genre") {
        return "app_category".to_string();
    }
    if low.contains("company") || low.contains("organization") || low.contains("developer name") || low.contains("studio") {
        return "organization_name".to_string();
    }
    if low.contains("d-u-n-s") || low.contains("duns") {
        return "duns_number".to_string();
    }
    if has_word_token(&low, "ein") || low.contains("tax id") || has_word_token(&low, "tin") || has_word_token(&low, "vat") {
        return "tax_id".to_string();
    }
    if has_word_token(&low, "ssn") || low.contains("social security") {
        return "us_ssn".to_string();
    }
    if low.contains("street") || low.contains("mailing address") || low.contains("physical address") || low == "address" {
        return "street_address".to_string();
    }
    if low.contains("postal") || has_word_token(&low, "zip") {
        return "postal_code".to_string();
    }
    if low.contains("date of birth") || low.contains("birthday") || has_word_token(&low, "dob") {
        return "date_of_birth".to_string();
    }
    if low.contains("full name") || low.contains("legal name") || low.contains("contact name") {
        return "legal_full_name".to_string();
    }

    let mut slug = String::with_capacity(low.len().min(48));
    let mut prev_us = false;
    for ch in low.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            prev_us = false;
        } else if !prev_us && !slug.is_empty() {
            slug.push('_');
            prev_us = true;
        }
        if slug.len() >= 48 {
            break;
        }
    }
    let trimmed = slug.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "custom_field".to_string()
    } else {
        trimmed
    }
}

/// Fail-closed sensitivity classification for a form field (and optional candidate value).
/// Any secret or PII signal forces `SecretVault` or `PiiVault` so plaintext NEVER enters plain KB.
pub fn classify_field_sensitivity(label: &str, role: &str, candidate_value: Option<&str>) -> FieldSensitivity {
    if is_sensitive_form_field(role, label) {
        return FieldSensitivity::SecretVault;
    }
    if let Some(val) = candidate_value {
        if !scan_pasted_secrets(val).is_empty() {
            return FieldSensitivity::SecretVault;
        }
        if !scan_pii_spans(val).is_empty() {
            return FieldSensitivity::PiiVault;
        }
    }
    let low = label.trim().to_ascii_lowercase();
    let secret_phrases = ["tax id", "passport", "license number", "driver", "recovery code"];
    let secret_words = ["ein", "tin", "vat", "ssn", "2fa", "otp"];
    if secret_phrases.iter().any(|n| low.contains(n)) || secret_words.iter().any(|w| has_word_token(&low, w)) {
        return FieldSensitivity::SecretVault;
    }
    let pii_phrases = [
        "email", "e-mail", "phone", "mobile", "telephone", "address", "street",
        "postal", "birth", "legal name", "full name", "first name",
        "last name", "contact name", "duns", "d-u-n-s",
    ];
    let pii_words = ["zip", "dob"];
    if pii_phrases.iter().any(|n| low.contains(n)) || pii_words.iter().any(|w| has_word_token(&low, w)) {
        return FieldSensitivity::PiiVault;
    }
    FieldSensitivity::KnowledgePool
}

/// Maps standardized WCAG 2.1/2.2 SC 1.3.5 HTML `autocomplete` tokens into canonical field keys
/// so forms work deterministically even with non-English labels or icon-only inputs.
pub fn canonicalize_wcag_autocomplete_token(autocomplete: &str) -> Option<&'static str> {
    let tok = autocomplete
        .split_whitespace()
        .last()
        .unwrap_or("")
        .to_ascii_lowercase();
    match tok.as_str() {
        "email" => Some("contact_email"),
        "tel" | "tel-national" | "tel-local" => Some("contact_phone"),
        "current-password" | "new-password" => Some("account_password"),
        "one-time-code" => Some("one_time_code"),
        "username" => Some("account_username"),
        "name" => Some("legal_full_name"),
        "given-name" => Some("first_name"),
        "family-name" => Some("last_name"),
        "organization" => Some("organization_name"),
        "street-address" | "address-line1" => Some("street_address"),
        "postal-code" => Some("postal_code"),
        "country" | "country-name" => Some("country"),
        "bday" => Some("date_of_birth"),
        "url" => Some("website_url"),
        "cc-number" => Some("payment_card_number"),
        "cc-csc" => Some("payment_card_cvv"),
        _ => None,
    }
}

/// Canonicalizes a form field using WCAG 1.3.5 `autocomplete` first (when unambiguous),
/// falling back to semantic label/role classification.
pub fn canonicalize_form_field_with_autocomplete(
    label: &str,
    role: &str,
    autocomplete: Option<&str>,
) -> String {
    if let Some(ac) = autocomplete.and_then(canonicalize_wcag_autocomplete_token) {
        return ac.to_string();
    }
    canonicalize_form_field_key(label, role)
}

/// Fail-closed sensitivity classification combining WCAG 1.3.5 `autocomplete` tokens with
/// label/role/value classification.
pub fn classify_field_sensitivity_with_autocomplete(
    label: &str,
    role: &str,
    autocomplete: Option<&str>,
    candidate_value: Option<&str>,
) -> FieldSensitivity {
    if let Some(tok) = autocomplete
        .and_then(|s| s.split_whitespace().last())
        .map(|s| s.to_ascii_lowercase())
    {
        if matches!(
            tok.as_str(),
            "current-password" | "new-password" | "one-time-code" | "cc-number" | "cc-csc" | "cc-exp"
        ) {
            return FieldSensitivity::SecretVault;
        }
        if matches!(
            tok.as_str(),
            "email"
                | "tel"
                | "tel-national"
                | "name"
                | "given-name"
                | "family-name"
                | "street-address"
                | "address-line1"
                | "postal-code"
                | "bday"
        ) {
            return FieldSensitivity::PiiVault;
        }
    }
    classify_field_sensitivity(label, role, candidate_value)
}

/// Matches a canonical form key against an existing `AgentKeychain` slot's `(handle, format_kind)`.
pub fn vault_slot_matches_canonical_key(canonical_key: &str, handle: &str, format_kind: &str) -> bool {
    let h_low = handle.to_ascii_lowercase();
    let f_low = format_kind.to_ascii_lowercase();
    let expected_profile = format!("kch://profile/{canonical_key}");
    if h_low == expected_profile || h_low.ends_with(&format!("/{canonical_key}")) {
        return true;
    }
    match canonical_key {
        "contact_email" => f_low == "email_address" || h_low.contains("email"),
        "contact_phone" => f_low == "phone_number" || h_low.contains("phone"),
        "us_ssn" => f_low == "us_ssn" || h_low.contains("ssn"),
        "street_address" => f_low == "street_address" || h_low.contains("address"),
        "date_of_birth" => f_low == "date_of_birth" || h_low.contains("dob") || h_low.contains("birth"),
        "legal_full_name" => f_low == "full_name" || h_low.contains("full_name"),
        _ => false,
    }
}

/// Builds a calm, plain-English prompt asking the user for missing form info with explicit storage clarity.
pub fn build_plain_english_field_question(domain: &str, label: &str, sensitivity: FieldSensitivity) -> String {
    let site = if domain.trim().is_empty() { "This form" } else { domain.trim() };
    let clean_label = if label.trim().is_empty() { "this field" } else { label.trim() };
    match sensitivity {
        FieldSensitivity::SecretVault => format!(
            "{site} asks for \"{clean_label}\". Enter it once — it will be encrypted in your Keychain Vault and filled blindly without exposing plaintext to the AI."
        ),
        FieldSensitivity::PiiVault => format!(
            "{site} asks for \"{clean_label}\". Enter it once — it will be saved encrypted in your Keychain Vault and reused automatically on future forms."
        ),
        FieldSensitivity::KnowledgePool => format!(
            "{site} asks for \"{clean_label}\". Enter it once — it will be saved in your Workspace Knowledge Pool so agents can fill it automatically next time."
        ),
    }
}

/// Extracts a clean hostname/domain label from a URL or window title.
pub fn extract_domain_scope(url_or_title: &str) -> String {
    let trimmed = url_or_title.trim();
    if let Some(rest) = trimmed.strip_prefix("https://").or_else(|| trimmed.strip_prefix("http://")) {
        let host = rest.split('/').next().unwrap_or("").split(':').next().unwrap_or("");
        if !host.is_empty() {
            return host.to_ascii_lowercase();
        }
    }
    trimmed.chars().take(64).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonicalizes_and_classifies_secrets_pii_and_knowledge_facts_strictly() {
        assert_eq!(canonicalize_form_field_key("Email address", "textfield"), "contact_email");
        assert_eq!(canonicalize_form_field_key("Privacy policy URL", "textfield"), "privacy_policy_url");
        assert_eq!(canonicalize_form_field_key("Developer website", "textfield"), "website_url");
        assert_eq!(canonicalize_form_field_key("Tax ID (EIN)", "textfield"), "tax_id");

        assert_eq!(classify_field_sensitivity("Email address", "textfield", None), FieldSensitivity::PiiVault);
        assert_eq!(classify_field_sensitivity("Password", "securetextfield", None), FieldSensitivity::SecretVault);
        assert_eq!(classify_field_sensitivity("Tax ID", "textfield", None), FieldSensitivity::SecretVault);
        assert_eq!(classify_field_sensitivity("TIN number", "textfield", None), FieldSensitivity::SecretVault);
        // Word-boundary guard: 'listing' contains 'tin', 'private' contains 'vat', 'adobe' contains 'dob'!
        assert_eq!(classify_field_sensitivity("Default store listing language", "combobox", Some("en-US")), FieldSensitivity::KnowledgePool);
        assert_eq!(canonicalize_form_field_key("Default store listing language", "combobox"), "default_store_listing_language");
        assert_eq!(classify_field_sensitivity("Private release notes", "textarea", Some("v1.0")), FieldSensitivity::KnowledgePool);
        assert_eq!(classify_field_sensitivity("Website", "textfield", Some("https://play.onjoysword.top")), FieldSensitivity::KnowledgePool);
        // Even if label sounds benign, PII value forces PiiVault fail-closed!
        assert_eq!(classify_field_sensitivity("Support contact", "textfield", Some("founder@heav3ns.dev")), FieldSensitivity::PiiVault);

        assert!(vault_slot_matches_canonical_key("contact_email", "kch://pii/EMAIL_ADDRESS_3", "email_address"));
        assert!(vault_slot_matches_canonical_key("contact_phone", "kch://profile/contact_phone", "phone_number"));
        assert!(!vault_slot_matches_canonical_key("contact_phone", "kch://pii/EMAIL_ADDRESS_3", "email_address"));
    }
}
