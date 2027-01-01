// [LAYER: DOMAIN]
//! Pure domain models for Sovereign Arbiter Triangulation (`G89`–`G96`), grounded in `arbiter.md`
//! (`TRUST & INTEGRITY — ZENITH EDITION`), `pressure-cooker`, `dogfood-qa`, and `meow-joy`
//! (`<= 3` structs per file, 0% I/O).

use crate::domain::types::arbiter_attestation_types::ArbiterAttestationLedger;
use serde::{Deserialize, Serialize};

pub const MAX_ARBITER_EVIDENCE_ITEMS: usize = 32;
pub const MAX_ARBITER_REMEDIATION_CYCLES: u32 = 2;
pub const MIN_CLOSING_VERIFICATION_LEVEL: u8 = 3;

/// Bookend engagement slot for the Arbiter (`G90`, `G91`):
/// - `OpeningScaffolding`: Mission start — establishes/verifies scaffolding, Joyzoning boundaries,
///   threat model, and CEO↔PM strategic alignment.
/// - `ClosingVerification`: Mission end (mandatory before MAJO closeout) — executes Pressure-Cooker,
///   Dogfood-QA, and `meow-joy` findings remediation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ArbiterPhaseSlot {
    #[default]
    OpeningScaffolding,
    ClosingVerification,
}

impl ArbiterPhaseSlot {
    pub fn from_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "opening" | "opening_scaffolding" | "scaffolding" | "start" => {
                Some(Self::OpeningScaffolding)
            }
            "closing" | "closing_verification" | "verification" | "end" | "qa" => {
                Some(Self::ClosingVerification)
            }
            _ => None,
        }
    }

    pub fn as_slug(self) -> &'static str {
        match self {
            Self::OpeningScaffolding => "opening_scaffolding",
            Self::ClosingVerification => "closing_verification",
        }
    }
}

/// Decision state of an Arbiter bookend gate (`G92`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ArbiterVerdict {
    #[default]
    Pending,
    Approved,
    Remediating,
    Blocked,
}

impl ArbiterVerdict {
    pub fn from_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "pending" => Some(Self::Pending),
            "approved" | "pass" | "passed" | "verified" => Some(Self::Approved),
            "remediating" | "remediate" | "needs_remediation" => Some(Self::Remediating),
            "blocked" | "reject" | "rejected" | "failed" => Some(Self::Blocked),
            _ => None,
        }
    }
}

/// Epistemic evidence classification taxonomy from `arbiter.md` Part II (`G92`):
/// Never silently promote speculative classifications (`Hypothesis`/`Assumption`/`Unknown`)
/// to empirical proof (`Observed`/`Verified`/`Demonstrated`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceClassification {
    Observed,
    Verified,
    Demonstrated,
    Inferred,
    #[default]
    Hypothesis,
    Assumption,
    Unknown,
    Contradicted,
}

impl EvidenceClassification {
    pub fn from_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "observed" => Some(Self::Observed),
            "verified" | "e4" => Some(Self::Verified),
            "demonstrated" | "e3" => Some(Self::Demonstrated),
            "inferred" | "reasoned" | "e2" => Some(Self::Inferred),
            "hypothesis" | "e1" => Some(Self::Hypothesis),
            "assumption" => Some(Self::Assumption),
            "unknown" | "e0" => Some(Self::Unknown),
            "contradicted" => Some(Self::Contradicted),
            _ => None,
        }
    }

    /// Returns `true` only for empirically backed evidence classes (`arbiter.md` Part II).
    pub fn is_empirical(self) -> bool {
        matches!(self, Self::Observed | Self::Verified | Self::Demonstrated)
    }
}

/// One traceable evidence item recorded by the Arbiter (`arbiter.md` Part II).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArbiterEvidenceItem {
    pub claim: String,
    pub classification: EvidenceClassification,
    pub source: String,
}

/// Auditable sign-off record for either the Opening Scaffolding or Closing QA/MEOW-JOY gate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArbiterGateRecord {
    pub slot: ArbiterPhaseSlot,
    pub verdict: ArbiterVerdict,
    pub verification_level: u8,
    pub coverage_statement: String,
    #[serde(default)]
    pub coverage_gaps: Vec<String>,
    #[serde(default)]
    pub evidence: Vec<ArbiterEvidenceItem>,
    #[serde(default)]
    pub meow_joy_clean: bool,
    #[serde(default)]
    pub dogfood_qa_passed: bool,
    #[serde(default)]
    pub pressure_cooker_applied: bool,
    #[serde(default)]
    pub ceo_pm_aligned: bool,
    #[serde(default)]
    pub findings_remediated: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    pub signed_by_bot_id: String,
    pub recorded_at_ms: u64,
}

/// Persistent CEO ↔ PM ↔ Arbiter Triangulation state attached to each `AutopilotMission` (`G89`–`G96`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ArbiterTriangulationState {
    #[serde(default)]
    pub opening_status: ArbiterVerdict,
    #[serde(default)]
    pub closing_status: ArbiterVerdict,
    #[serde(default)]
    pub opening_enqueued: bool,
    #[serde(default)]
    pub closing_enqueued: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opening_job_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closing_job_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opening_record: Option<ArbiterGateRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closing_record: Option<ArbiterGateRecord>,
    #[serde(default)]
    pub remediation_cycles: u32,
    #[serde(default = "default_max_arbiter_remediations")]
    pub max_remediation_cycles: u32,
    #[serde(default)]
    pub arbiter_doctrine_detected: bool,
    #[serde(default)]
    pub attestation_ledger: ArbiterAttestationLedger,
    #[serde(default)]
    pub updated_at_ms: u64,
}

fn default_max_arbiter_remediations() -> u32 {
    MAX_ARBITER_REMEDIATION_CYCLES
}

impl ArbiterTriangulationState {
    pub fn new_for_mission(now_ms: u64, arbiter_doctrine_detected: bool) -> Self {
        Self {
            opening_status: ArbiterVerdict::Pending,
            closing_status: ArbiterVerdict::Pending,
            opening_enqueued: false,
            closing_enqueued: false,
            opening_job_id: None,
            closing_job_id: None,
            opening_record: None,
            closing_record: None,
            remediation_cycles: 0,
            max_remediation_cycles: MAX_ARBITER_REMEDIATION_CYCLES,
            arbiter_doctrine_detected,
            attestation_ledger: ArbiterAttestationLedger::default(),
            updated_at_ms: now_ms,
        }
    }

    /// Renders a `/docs`-compatible Triangulation Audit section for `PROJECT_ROADMAP.md` (`G94`).
    pub fn render_roadmap_section(&self) -> String {
        let mut out = String::new();
        out.push_str("\n## Sovereign Triangulation Audit (MAJO ↔ PM ↔ Arbiter)\n\n");
        out.push_str(&format!(
            "- **Opening Scaffolding Gate**: `{:?}` · **Closing Pressure-Cooker / Dogfood-QA / MEOW-JOY Gate**: `{:?}`\n",
            self.opening_status, self.closing_status
        ));
        out.push_str(&format!(
            "- **Remediation Cycles**: `{}/{}` · **Doctrine (`arbiter.md`)**: `{}`\n\n",
            self.remediation_cycles,
            self.max_remediation_cycles,
            if self.arbiter_doctrine_detected { "grounded" } else { "default-doctrine" }
        ));
        for rec in [self.opening_record.as_ref(), self.closing_record.as_ref()]
            .into_iter()
            .flatten()
        {
            out.push_str(&format!(
                "### `{}` — `{:?}` (Verification Level `L{}`)\n",
                rec.slot.as_slug(),
                rec.verdict,
                rec.verification_level
            ));
            out.push_str(&format!("- **Coverage**: {}\n", rec.coverage_statement));
            out.push_str(&format!(
                "- **Checks**: CEO/PM Aligned=`{}` · Pressure-Cooker=`{}` · Dogfood-QA=`{}` · MEOW-JOY Clean=`{}` · Remediated=`{}`\n",
                rec.ceo_pm_aligned,
                rec.pressure_cooker_applied,
                rec.dogfood_qa_passed,
                rec.meow_joy_clean,
                rec.findings_remediated
            ));
            if !rec.coverage_gaps.is_empty() {
                out.push_str(&format!("- **Coverage Gaps**: {}\n", rec.coverage_gaps.join("; ")));
            }
            if !rec.evidence.is_empty() {
                out.push_str("\n| Classification | Claim | Source |\n| :--- | :--- | :--- |\n");
                for ev in &rec.evidence {
                    out.push_str(&format!(
                        "| `{:?}` | {} | `{}` |\n",
                        ev.classification, ev.claim, ev.source
                    ));
                }
            }
            out.push('\n');
        }
        out
    }
}
