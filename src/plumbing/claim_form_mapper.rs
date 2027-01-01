// [LAYER: PLUMBING]
//! Pure, stateless Personal Claim Dossier normalization, deterministic form-field label mapping,
//! split-value decomposition (name / address / DoB), and SSI readiness checklist primitives (`0% I/O`).
//!
//! Enables an agent to **operationalize real government/benefits forms** (such as SSA/SSI at
//! `https://www.ssa.gov/ssi`) strictly via opaque `kch://profile/...` and `kch://doc/...` handles —
//! never guessing field names, never exposing plaintext to LLM context, and reporting exact
//! missing items in plain English for non-technical users.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Deterministic match between a web-form input field and a canonical keychain shape kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchedFormTarget {
    pub format_kind: &'static str,
    pub is_document_upload: bool,
    pub doc_category: Option<&'static str>,
}

/// Plain-English SSI claim completeness checklist entry (zero plaintext).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimChecklistItem {
    pub field_kind: String,
    pub label: String,
    pub present: bool,
    pub required_for_ssi: bool,
}

/// Splits a full name into `(first, middle, last)` safely without dropping suffixes/compounds.
pub fn split_full_name(full: &str) -> (String, Option<String>, String) {
    let parts: Vec<&str> = full.split_whitespace().collect();
    match parts.as_slice() {
        [] => (String::new(), None, String::new()),
        [only] => ((*only).to_string(), None, String::new()),
        [first, last] => ((*first).to_string(), None, (*last).to_string()),
        [first, rest @ ..] => {
            let last = rest[rest.len() - 1].to_string();
            let middle = rest[..rest.len() - 1].join(" ");
            ((*first).to_string(), Some(middle), last)
        }
    }
}

/// Decomposes a date of birth (`YYYY-MM-DD` or `MM/DD/YYYY`) into `(iso, mm, dd, yyyy, us_fmt)`.
pub fn normalize_dob_parts(raw: &str) -> Option<(String, String, String, String, String)> {
    let t = raw.trim();
    let (y, m, d) = if let Some((y, rest)) = t.split_once('-') {
        let (m, d) = rest.split_once('-')?;
        (y, m, d)
    } else if let Some((m, rest)) = t.split_once('/') {
        let (d, y) = rest.split_once('/')?;
        (y, m, d)
    } else {
        return None;
    };
    let yn: u32 = y.trim().parse().ok()?;
    let mn: u32 = m.trim().parse().ok()?;
    let dn: u32 = d.trim().parse().ok()?;
    if !(1900..=2100).contains(&yn) || !(1..=12).contains(&mn) || !(1..=31).contains(&dn) {
        return None;
    }
    let ys = format!("{yn:04}");
    let ms = format!("{mn:02}");
    let ds = format!("{dn:02}");
    Some((
        format!("{ys}-{ms}-{ds}"),
        ms.clone(),
        ds.clone(),
        ys.clone(),
        format!("{ms}/{ds}/{ys}"),
    ))
}

/// Deterministically maps an arbitrary web-form field descriptor (`label`, `name`, `input_type`,
/// `accept`) onto a canonical keychain profile or document `format_kind`.
pub fn match_form_field_target(
    label: &str,
    name: &str,
    input_type: &str,
    accept: &str,
) -> Option<MatchedFormTarget> {
    let low = format!("{label} {name} {accept}")
        .trim()
        .to_ascii_lowercase();
    let typ = input_type.trim().to_ascii_lowercase();

    // 1. File upload / document attachment fields
    if typ == "file"
        || low.contains("upload")
        || low.contains("attach ")
        || low.contains("supporting document")
    {
        let (doc_kind, cat) = if low.contains("medical")
            || low.contains("doctor")
            || low.contains("clinic")
            || low.contains("hospital")
            || low.contains("diagnosis")
            || low.contains("disability")
        {
            ("doc_medical_record", "medical_record")
        } else if low.contains("medication") || low.contains("prescription") {
            ("doc_medication_list", "medication_list")
        } else if low.contains("birth") {
            ("doc_birth_certificate", "birth_certificate")
        } else if low.contains("photo id")
            || low.contains("driver")
            || low.contains("passport")
            || low.contains("state id")
            || low.contains("government id")
        {
            ("doc_id_document", "id_document")
        } else if low.contains("w-2")
            || low.contains("w2")
            || low.contains("1099")
            || low.contains("tax")
            || low.contains("pay stub")
            || low.contains("income")
        {
            ("doc_proof_of_income", "proof_of_income")
        } else if low.contains("bank") || low.contains("statement") {
            ("doc_bank_statement", "bank_statement")
        } else if low.contains("lease") || low.contains("rent") || low.contains("utility") {
            ("doc_lease_or_utility", "lease_or_utility")
        } else if low.contains("award") || low.contains("ssa letter") || low.contains("benefit letter") {
            ("doc_award_letter", "award_letter")
        } else {
            ("doc_supporting_other", "other")
        };
        return Some(MatchedFormTarget {
            format_kind: doc_kind,
            is_document_upload: true,
            doc_category: Some(cat),
        });
    }

    // 2. Identity & SSN
    if low.contains("social security") || has_word(&low, "ssn") || low.contains("ssn_") {
        return text_target("ssn");
    }
    if low.contains("driver's license") || low.contains("drivers license") || has_word(&low, "dl") {
        return text_target("drivers_license");
    }
    if low.contains("passport") {
        return text_target("passport_number");
    }

    // 3. Name fields (split before combined!)
    if low.contains("first name") || low.contains("given name") || low.contains("fname") || low.contains("first_name") {
        return text_target("first_name");
    }
    if low.contains("middle name") || low.contains("middle initial") || low.contains("mname") || low.contains("middle_name") {
        return text_target("middle_name");
    }
    if low.contains("last name") || low.contains("surname") || low.contains("family name") || low.contains("lname") || low.contains("last_name") {
        return text_target("last_name");
    }
    if low.contains("full name") || low.contains("applicant name") || low.contains("legal name") || low.contains("full_name") {
        return text_target("full_name");
    }

    // 4. Date of Birth (split parts before full!)
    if (low.contains("birth") || low.contains("dob")) && low.contains("month") {
        return text_target("dob_month");
    }
    if (low.contains("birth") || low.contains("dob")) && low.contains("day") {
        return text_target("dob_day");
    }
    if (low.contains("birth") || low.contains("dob")) && low.contains("year") {
        return text_target("dob_year");
    }
    if low.contains("date of birth") || low.contains("birth date") || low.contains("birthdate") || has_word(&low, "dob") {
        if low.contains("mm/dd/yyyy") {
            return text_target("dob_us");
        }
        return text_target("date_of_birth");
    }

    // 5. Address fields (split before full!)
    if low.contains("apt") || low.contains("suite") || low.contains("line 2") || low.contains("address 2") || low.contains("street_line_2") {
        return text_target("street_line_2");
    }
    if low.contains("zip") || low.contains("postal code") || low.contains("postal_code") {
        return text_target("postal_code");
    }
    if has_word(&low, "city") || low.contains("municipality") {
        return text_target("city");
    }
    if (has_word(&low, "state") && !low.contains("statement") && !low.contains("state id"))
        || low.contains("province")
    {
        return text_target("state");
    }
    if low.contains("street address") || low.contains("mailing address") || low.contains("home address") || low.contains("address line 1") || low.contains("street_line_1") {
        return text_target("street_address");
    }

    // 6. Contact
    if low.contains("email") || low.contains("e-mail") || typ == "email" {
        return text_target("email_address");
    }
    if low.contains("phone") || low.contains("telephone") || low.contains("mobile") || typ == "tel" {
        return text_target("phone_number");
    }

    // 7. Direct Deposit / Financial
    if low.contains("routing") || has_word(&low, "aba") || has_word(&low, "rtn") {
        return text_target("bank_routing_number");
    }
    if low.contains("account number") || low.contains("checking account") || low.contains("savings account") || low.contains("direct deposit") || low.contains("acct") {
        return text_target("bank_account_number");
    }
    if low.contains("bank name") || low.contains("financial institution") {
        return text_target("bank_name");
    }
    if low.contains("monthly income") || low.contains("gross income") || low.contains("earned income") {
        return text_target("monthly_income");
    }
    if low.contains("resources") || low.contains("total assets") || low.contains("bank balance") {
        return text_target("total_resources");
    }

    // 8. Medical history & disability claim fields
    if low.contains("onset") || low.contains("unable to work") || low.contains("disability began") || low.contains("condition started") {
        return text_target("medical_onset_date");
    }
    if low.contains("medication") || low.contains("prescription") || low.contains("meds") {
        return text_target("medications");
    }
    if low.contains("provider") || low.contains("doctor") || low.contains("physician") || low.contains("hospital") || low.contains("clinic") {
        return text_target("medical_provider");
    }
    if low.contains("medical condition") || low.contains("medical history") || low.contains("disabling condition") || low.contains("diagnosis") || low.contains("impairment") || low.contains("health condition") {
        return text_target("medical_condition");
    }
    if low.contains("treatment") || low.contains("therapy") || low.contains("hospitalization") {
        return text_target("medical_treatment");
    }

    None
}

/// Core SSI application checklist evaluated purely from available shape kinds (zero plaintext!).
pub fn build_ssi_readiness_checklist(available_kinds: &BTreeSet<String>) -> (Vec<ClaimChecklistItem>, u32) {
    let specs: &[(&str, &str, bool)] = &[
        ("full_name", "Full legal name", true),
        ("date_of_birth", "Date of birth", true),
        ("ssn", "Social Security Number (SSN)", true),
        ("street_address", "Home or mailing street address", true),
        ("city", "City", true),
        ("state", "State", true),
        ("postal_code", "ZIP / postal code", true),
        ("phone_number", "Phone number", true),
        ("medical_condition", "Primary medical/disability condition(s)", true),
        ("medical_onset_date", "Date condition began / stopped working", true),
        ("medical_provider", "Doctors, clinics, or hospitals", true),
        ("medications", "Current medications", false),
        ("monthly_income", "Monthly income amount", true),
        ("total_resources", "Total resources / bank balances", true),
        ("bank_routing_number", "Direct deposit bank routing number", false),
        ("bank_account_number", "Direct deposit bank account number", false),
        ("doc_medical_record", "Supporting medical records (PDF/scan)", true),
        ("doc_id_document", "Photo ID document (optional for initial filing)", false),
    ];

    let mut items = Vec::with_capacity(specs.len());
    let mut req_total = 0u32;
    let mut req_have = 0u32;
    for &(kind, label, required) in specs {
        let present = available_kinds.contains(kind)
            || (kind == "full_name"
                && available_kinds.contains("first_name")
                && available_kinds.contains("last_name"))
            || (kind == "date_of_birth" && available_kinds.contains("dob_us"));
        if required {
            req_total += 1;
            if present {
                req_have += 1;
            }
        }
        items.push(ClaimChecklistItem {
            field_kind: kind.to_string(),
            label: label.to_string(),
            present,
            required_for_ssi: required,
        });
    }
    let pct = if req_total == 0 {
        100
    } else {
        (req_have * 100) / req_total
    };
    (items, pct)
}

fn text_target(kind: &'static str) -> Option<MatchedFormTarget> {
    Some(MatchedFormTarget {
        format_kind: kind,
        is_document_upload: false,
        doc_category: None,
    })
}

fn has_word(haystack: &str, word: &str) -> bool {
    haystack
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|tok| tok == word)
}
