// [LAYER: PLUMBING]
//! Pure, stateless origin-binding, anti-phishing, field-type matching, and final-legal-submit
//! gate primitives for Delegated Blind Form-Fill (`Agent Keychain AutoFill`, `0% I/O`).
//!
//! Defeats:
//! - Phishing/lookalike origins (`ssa.gov.evil.com`, `evil-ssa.gov`, `xn--...` punycode)
//! - Cleartext HTTP downgrades (`http://ssa.gov`), userinfo confusion (`user@ssa.gov`), backslashes
//! - Raw IP literals & non-standard ports
//! - Field-type confusion attacks (e.g. typing an SSN into a public `comment`/`search`/`notes` box)
//! - Unconfirmed final legal submissions (`Submit Application`, `Sign and Submit`, `Certify`).

const VERIFIED_GOV_ROOT_DOMAINS: &[&str] = &[
    "ssa.gov",
    "login.gov",
    "id.me",
    "healthcare.gov",
    "irs.gov",
    "va.gov",
    "medicare.gov",
    "benefits.gov",
    "studentaid.gov",
    "usajobs.gov",
];

/// Parses an HTTPS URL into `(canonical_host, canonical_path)`.
/// Rejects HTTP cleartext, `user@host`, backslashes, control chars, punycode (`xn--`),
/// raw IP literals, non-standard ports (only implicit or `:443`), and malformed hosts.
pub fn parse_canonical_https_origin(url: &str) -> Option<(String, String)> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.contains('\\') || trimmed.bytes().any(|b| b <= 0x20) {
        return None;
    }
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("HTTPS://"))?;
    if rest.is_empty() {
        return None;
    }
    let (authority, path_raw) = match rest.find(['/', '?', '#']) {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() || authority.contains('@') || authority.starts_with('[') {
        return None;
    }
    let host_raw = match authority.rsplit_once(':') {
        Some((h, port)) => {
            if port != "443" {
                return None;
            }
            h
        }
        None => authority,
    };
    let host = host_raw.trim_end_matches('.').to_ascii_lowercase();
    // Reject empty, punycode IDN homographs, single-label hosts, or raw IPv4 literals.
    if host.is_empty()
        || !host.contains('.')
        || host.contains("xn--")
        || host.split('.').any(|lbl| lbl.is_empty() || !lbl.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        || host.split('.').all(|lbl| lbl.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let path = path_raw
        .split(['?', '#'])
        .next()
        .unwrap_or("/")
        .to_string();
    let norm_path = if path.is_empty() { "/".to_string() } else { path };
    Some((host, norm_path))
}

/// Returns `true` when `target_url` matches the exact granted HTTPS origin (or approved subdomain)
/// AND stays within the granted path prefix boundary.
pub fn origin_matches_grant(target_url: &str, granted_origin_url: &str) -> bool {
    let Some((t_host, t_path)) = parse_canonical_https_origin(target_url) else {
        return false;
    };
    let Some((g_host, g_path)) = parse_canonical_https_origin(granted_origin_url) else {
        return false;
    };
    let host_ok = t_host == g_host
        || (g_host.starts_with("*.")
            && t_host.ends_with(&g_host[1..])
            && t_host.len() > g_host.len() - 1);
    if !host_ok {
        return false;
    }
    if g_path == "/" {
        return true;
    }
    let gp = g_path.trim_end_matches('/');
    t_path == gp || t_path.starts_with(&format!("{gp}/"))
}

/// Returns `true` for curated, trusted US government & identity-verification HTTPS hosts.
/// Strictly matches exact domain or `.domain` boundary (`ssa.gov.evil.com` -> `false`!).
pub fn is_builtin_verified_gov_host(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    VERIFIED_GOV_ROOT_DOMAINS
        .iter()
        .any(|root| h == *root || h.ends_with(&format!(".{root}")))
}

/// Prevents field-type confusion attacks (e.g., pasting an SSN into a public `comment`, `notes`,
/// `search`, or `message` input box).
pub fn field_matches_secret_shape(field_purpose: &str, format_kind: &str) -> bool {
    let f = field_purpose.trim().to_ascii_lowercase();
    let k = format_kind.trim().to_ascii_lowercase();

    // Never allow high-sensitivity identity/financial data into generic free-text or search fields!
    if [
        "search", "query", "comment", "notes", "memo", "bio", "public", "feedback", "chat",
        "message_body", "title", "subject",
    ]
    .iter()
    .any(|bad| f.contains(bad))
        && matches!(
            k.as_str(),
            "opaque_secret" | "ssn" | "payment_card" | "iban_bank_account" | "bank_routing_number" | "bank_account_number" | "card_cvv" | "card_cvc" | "tax_id_ein" | "tax_id_itin" | "passport_number" | "drivers_license"
        )
    {
        return false;
    }

    match k.as_str() {
        "ssn" => f.contains("ssn") || f.contains("social") || f.contains("tin"),
        "bank_routing_number" => f.contains("routing") || f.contains("aba") || f.contains("rtn"),
        "bank_account_number" | "iban_bank_account" => {
            f.contains("account") || f.contains("iban") || f.contains("acct") || f.contains("deposit")
        }
        "bank_name" => f.contains("bank") || f.contains("institution"),
        "payment_card" => f.contains("card") || f.contains("cc") || f.contains("pan") || f.contains("payment"),
        "card_cvv" | "card_cvc" => f.contains("cvv") || f.contains("cvc") || f.contains("security_code"),
        "full_name" | "first_name" | "middle_name" | "last_name" => f.contains("name"),
        "city" => f.contains("city") || f.contains("municipality"),
        "state" => f.contains("state") || f.contains("province"),
        "postal_code" => f.contains("zip") || f.contains("postal"),
        "street_line_2" => f.contains("apt") || f.contains("suite") || f.contains("line_2") || f.contains("line 2") || f.contains("address"),
        "dob_month" => (f.contains("dob") || f.contains("birth")) && f.contains("month"),
        "dob_day" => (f.contains("dob") || f.contains("birth")) && f.contains("day"),
        "dob_year" => (f.contains("dob") || f.contains("birth")) && f.contains("year"),
        "date_of_birth" | "dob_us" => f.contains("dob") || f.contains("birth"),
        "email_address" => f.contains("email") || f.contains("mail"),
        "phone_number" => f.contains("phone") || f.contains("tel") || f.contains("mobile"),
        "street_address" => f.contains("address") || f.contains("street") || f.contains("mailing") || f.contains("residence"),
        "passport_number" => f.contains("passport"),
        "drivers_license" => f.contains("license") || f.contains("dl"),
        "tax_id_ein" | "tax_id_itin" | "tax_id" => f.contains("ein") || f.contains("itin") || f.contains("tin") || f.contains("tax"),
        "medical_condition" => f.contains("condition") || f.contains("diagnosis") || f.contains("impairment") || f.contains("medical") || f.contains("history"),
        "medical_onset_date" => f.contains("onset") || f.contains("began") || f.contains("unable") || f.contains("date"),
        "medical_provider" => f.contains("provider") || f.contains("doctor") || f.contains("physician") || f.contains("hospital") || f.contains("clinic"),
        "medications" => f.contains("medication") || f.contains("prescription") || f.contains("meds"),
        "medical_treatment" => f.contains("treatment") || f.contains("therapy") || f.contains("hospital"),
        "medical_record_number" => f.contains("mrn") || f.contains("medical") || f.contains("patient") || f.contains("claim"),
        "monthly_income" => f.contains("income") || f.contains("earnings") || f.contains("wages"),
        "total_resources" => f.contains("resource") || f.contains("asset") || f.contains("balance"),
        other if other.starts_with("doc_") => f.contains("upload") || f.contains("attach") || f.contains("document") || f.contains("record") || f.contains("file") || f.contains("doc") || f.contains("id") || f.contains("proof"),
        _ => !f.is_empty(),
    }
}

/// Returns `true` for irreversible final legal/government submission buttons that MUST pause
/// for explicit human visual review even under an active `DelegatedFillGrant`.
pub fn is_final_legal_submit_label(label: &str) -> bool {
    let low = label.trim().to_ascii_lowercase();
    [
        "submit application",
        "sign and submit",
        "sign & submit",
        "certify and submit",
        "certify & submit",
        "submit claim",
        "final submit",
        "confirm submission",
        "file application",
        "file claim",
        "complete filing",
        "authorize payment",
        "authorize direct deposit",
        "electronically sign",
    ]
    .iter()
    .any(|p| low.contains(p))
}
