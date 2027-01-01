// [LAYER: PLUMBING]
//! Pure, stateless trauma-informed SSI / disability claim phase rules, blind document magic-byte
//! classifier, and single-question gentle intake prompt templates (`0% I/O`).
//!
//! Core guarantees:
//! - **Minimum cognitive load**: at most ONE calm, plain-English prompt at a time
//! - **Medical-history shielding**: medical/disability/trauma fields are tagged `is_sensitive_medical`
//!   so agents NEVER echo, paraphrase, or re-ask traumatic details
//! - **Zero LLM exposure for file triage**: PDF/PNG/JPEG/TIFF/TXT classification uses magic bytes +
//!   normalized filenames purely locally.

use serde::{Deserialize, Serialize};

/// Ordered 8-phase touchless claim workflow designed to prevent overwhelm and trauma retelling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ClaimPhase {
    /// Phase 0: Calm welcome, optional caregiver/representative role, one-click consent.
    #[default]
    GentleIntake = 0,
    /// Phase 1: Blind local folder sweep (attach PDFs/scans ONCE before asking any medical questions).
    DocumentDropSweep = 1,
    /// Phase 2: Low-stress basics (name, birth date, address, phone/email).
    BasicIdentity = 2,
    /// Phase 3: Protected IDs (SSN + optional direct deposit), sealed & masked immediately.
    SensitiveIdsVault = 3,
    /// Phase 4: Shielded medical context (auto-satisfied by attached medical records; zero retelling).
    MedicalHistoryShielded = 4,
    /// Phase 5: Simple income & resource estimates (non-judgmental plain English).
    FinancialEligibility = 5,
    /// Phase 6: Origin-bound blind multi-page form staging on `https://www.ssa.gov/ssi`.
    OriginBoundStaging = 6,
    /// Phase 7: Calm human-only visual review & final submit (never auto-filed).
    CalmHumanReviewAndSubmit = 7,
}

impl ClaimPhase {
    pub const ALL: &'static [ClaimPhase] = &[
        Self::GentleIntake,
        Self::DocumentDropSweep,
        Self::BasicIdentity,
        Self::SensitiveIdsVault,
        Self::MedicalHistoryShielded,
        Self::FinancialEligibility,
        Self::OriginBoundStaging,
        Self::CalmHumanReviewAndSubmit,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn as_slug(self) -> &'static str {
        match self {
            Self::GentleIntake => "gentle_intake",
            Self::DocumentDropSweep => "document_drop_sweep",
            Self::BasicIdentity => "basic_identity",
            Self::SensitiveIdsVault => "sensitive_ids_vault",
            Self::MedicalHistoryShielded => "medical_history_shielded",
            Self::FinancialEligibility => "financial_eligibility",
            Self::OriginBoundStaging => "origin_bound_staging",
            Self::CalmHumanReviewAndSubmit => "calm_human_review_and_submit",
        }
    }

    pub fn friendly_title(self) -> &'static str {
        match self {
            Self::GentleIntake => "Getting set up (calm pace)",
            Self::DocumentDropSweep => "Gathering your saved papers",
            Self::BasicIdentity => "Basic contact details",
            Self::SensitiveIdsVault => "Protected ID & deposit details",
            Self::MedicalHistoryShielded => "Medical records (no need to re-type)",
            Self::FinancialEligibility => "Simple income & savings estimate",
            Self::OriginBoundStaging => "Filling the forms for you",
            Self::CalmHumanReviewAndSubmit => "Ready for your quiet review",
        }
    }
}

/// Returns `true` for emotionally sensitive / potentially traumatic fields that agents MUST NEVER
/// echo back, paraphrase, summarize aloud, or repeatedly probe.
pub fn is_traumatic_or_sensitive_medical_kind(field_kind: &str) -> bool {
    let k = field_kind.trim().to_ascii_lowercase();
    matches!(
        k.as_str(),
        "medical_condition"
            | "medical_onset_date"
            | "medical_treatment"
            | "medications"
            | "medical_provider"
            | "medical_record_number"
            | "doc_medical_record"
            | "doc_medication_list"
    )
}

/// Calm, single-question plain-English wording for a missing claim field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GentlePromptCopy {
    pub question: &'static str,
    pub why_needed: &'static str,
    pub skip_label: &'static str,
    pub is_sensitive_medical: bool,
    pub phase: ClaimPhase,
}

/// Returns trauma-informed, non-clinical copy for a single missing SSI field (ordered easy -> sensitive).
pub fn gentle_prompt_for_kind(field_kind: &str) -> GentlePromptCopy {
    match field_kind {
        "full_name" => GentlePromptCopy {
            question: "What is your full legal name as it appears on your Social Security card?",
            why_needed: "Needed so Social Security matches your application to your account.",
            skip_label: "Skip for now",
            is_sensitive_medical: false,
            phase: ClaimPhase::BasicIdentity,
        },
        "phone_number" => GentlePromptCopy {
            question: "What is the best phone number where Social Security can reach you (or a helper)?",
            why_needed: "Used only for scheduling or updates if they have a question.",
            skip_label: "Skip for now",
            is_sensitive_medical: false,
            phase: ClaimPhase::BasicIdentity,
        },
        "street_address" | "city" | "state" | "postal_code" => GentlePromptCopy {
            question: "What mailing address should we use for letters and updates?",
            why_needed: "Keeps important mail arriving safely. A P.O. box or helper address works too.",
            skip_label: "Skip for now",
            is_sensitive_medical: false,
            phase: ClaimPhase::BasicIdentity,
        },
        "date_of_birth" => GentlePromptCopy {
            question: "What is your date of birth (month/day/year)?",
            why_needed: "Used once to verify eligibility — stored encrypted so you never have to repeat it.",
            skip_label: "Skip for now",
            is_sensitive_medical: false,
            phase: ClaimPhase::BasicIdentity,
        },
        "ssn" => GentlePromptCopy {
            question: "When you're ready, share your Social Security Number (we seal it right away — I won't repeat it back).",
            why_needed: "Required by ssa.gov to start your SSI claim. Stored encrypted on your device only.",
            skip_label: "I'll enter this myself later",
            is_sensitive_medical: false,
            phase: ClaimPhase::SensitiveIdsVault,
        },
        "monthly_income" => GentlePromptCopy {
            question: "Roughly how much income comes in each month? A simple estimate is completely okay.",
            why_needed: "Helps Social Security calculate SSI support. You can skip if you aren't sure right now.",
            skip_label: "Skip — estimate later",
            is_sensitive_medical: false,
            phase: ClaimPhase::FinancialEligibility,
        },
        "total_resources" => GentlePromptCopy {
            question: "Roughly how much is currently in your checking/savings accounts? An estimate is fine.",
            why_needed: "Used for the SSI resource check. Exact pennies are not required to get started.",
            skip_label: "Skip — estimate later",
            is_sensitive_medical: false,
            phase: ClaimPhase::FinancialEligibility,
        },
        "doc_medical_record" => GentlePromptCopy {
            question: "You don't need to describe your medical history — simply drop any doctor or clinic PDFs into your claim folder and we'll attach them privately.",
            why_needed: "Attaching saved records directly avoids making you re-type painful details.",
            skip_label: "Continue without uploading yet",
            is_sensitive_medical: true,
            phase: ClaimPhase::DocumentDropSweep,
        },
        "medical_condition" => GentlePromptCopy {
            question: "Optional: if you don't have a medical PDF handy, share just a short label (or skip and let your doctor's records speak for you).",
            why_needed: "We store this sealed and will never repeat it back to you.",
            skip_label: "Skip — use my doctor's records instead",
            is_sensitive_medical: true,
            phase: ClaimPhase::MedicalHistoryShielded,
        },
        "medical_onset_date" => GentlePromptCopy {
            question: "Optional: roughly what month/year did things become hard to work? A guess or skip is completely okay.",
            why_needed: "Helps Social Security line up your records without needing a detailed story.",
            skip_label: "Skip for now",
            is_sensitive_medical: true,
            phase: ClaimPhase::MedicalHistoryShielded,
        },
        "medical_provider" => GentlePromptCopy {
            question: "Optional: just the name of a clinic or doctor so Social Security can request records directly.",
            why_needed: "This saves you from gathering or explaining old records yourself.",
            skip_label: "Skip for now",
            is_sensitive_medical: true,
            phase: ClaimPhase::MedicalHistoryShielded,
        },
        _ => GentlePromptCopy {
            question: "There is one optional detail we can add whenever you feel ready, or skip for now.",
            why_needed: "You stay in control of the pace and never have to repeat anything you already shared.",
            skip_label: "Skip for now",
            is_sensitive_medical: is_traumatic_or_sensitive_medical_kind(field_kind),
            phase: ClaimPhase::BasicIdentity,
        },
    }
}

/// Deterministic order asking easy, non-traumatic items FIRST and keeping medical items last/optional.
pub const GENTLE_QUESTION_PRIORITY: &[&str] = &[
    "doc_medical_record",
    "full_name",
    "phone_number",
    "street_address",
    "city",
    "state",
    "postal_code",
    "date_of_birth",
    "monthly_income",
    "total_resources",
    "ssn",
    "medical_provider",
    "medical_onset_date",
    "medical_condition",
];

/// Blind local classifier inspecting ONLY filename + leading magic bytes (zero LLM, zero text dump!).
/// Returns `(doc_category, mime_type)`.
pub fn classify_document_filename_and_magic(
    filename: &str,
    head_bytes: &[u8],
) -> (&'static str, &'static str) {
    let low = filename.trim().to_ascii_lowercase();
    let mime = if head_bytes.starts_with(b"%PDF-") || low.ends_with(".pdf") {
        "application/pdf"
    } else if head_bytes.starts_with(&[0x89, b'P', b'N', b'G']) || low.ends_with(".png") {
        "image/png"
    } else if head_bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || low.ends_with(".jpg")
        || low.ends_with(".jpeg")
    {
        "image/jpeg"
    } else if head_bytes.starts_with(b"II*\0")
        || head_bytes.starts_with(b"MM\0*")
        || low.ends_with(".tif")
        || low.ends_with(".tiff")
    {
        "image/tiff"
    } else if low.ends_with(".txt") || low.ends_with(".md") || low.ends_with(".csv") {
        "text/plain"
    } else {
        "application/octet-stream"
    };

    let cat = if contains_any(
        &low,
        &[
            "med",
            "medical",
            "clinic",
            "hospital",
            "doctor",
            "diagnosis",
            "mri",
            "xray",
            "x-ray",
            "chart",
            "lab",
            "health",
            "psych",
            "therapy",
            "discharge",
            "imaging",
            "disability",
        ],
    ) {
        "medical_record"
    } else if contains_any(&low, &["rx", "medication", "meds", "prescription", "pharmacy"]) {
        "medication_list"
    } else if contains_any(
        &low,
        &[
            "photo_id",
            "photo-id",
            "driver",
            "license",
            "passport",
            "state_id",
            "state-id",
            "id_card",
            "id-card",
            "gov_id",
        ],
    ) {
        "id_document"
    } else if contains_any(&low, &["birth", "birthcert", "birth_cert"]) {
        "birth_certificate"
    } else if contains_any(&low, &["w2", "w-2", "1099", "paystub", "pay_stub", "income", "tax"]) {
        "proof_of_income"
    } else if contains_any(&low, &["bank", "statement", "checking", "savings"]) {
        "bank_statement"
    } else if contains_any(&low, &["lease", "rent", "utility", "electric", "water", "bill"]) {
        "lease_or_utility"
    } else if contains_any(&low, &["award", "ssa", "benefit", "ssi", "ssdi", "determination"]) {
        "award_letter"
    } else {
        "supporting_other"
    };

    (cat, mime)
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}
