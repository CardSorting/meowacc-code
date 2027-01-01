// [LAYER: DOMAIN]
//! Pure domain models for Runtime-Attested Arbiter Tool Execution Proof (`G98`, `G99`):
//! Prevents autonomous Arbiter bots from self-reporting `meowJoyClean`/`dogfoodQaPassed`/
//! `pressureCookerApplied` without real native tool execution at the current `workspace_epoch`
//! (`<= 3` structs per file, 0% I/O).

use serde::{Deserialize, Serialize};

pub const MAX_ARBITER_ATTESTATIONS: usize = 32;

/// Native assurance check categories attested by the runtime when `arbiter` executes tools (`G98`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArbiterToolAttestationKind {
    MeowJoyCheck,
    DocsCheck,
    PressureCooker,
    DogfoodQa,
    TrustAudit,
    SpiderCheck,
}

impl ArbiterToolAttestationKind {
    pub fn as_slug(self) -> &'static str {
        match self {
            Self::MeowJoyCheck => "meow_joy_check",
            Self::DocsCheck => "docs_check",
            Self::PressureCooker => "pressure_cooker",
            Self::DogfoodQa => "dogfood_qa",
            Self::TrustAudit => "trust_audit",
            Self::SpiderCheck => "spider_check",
        }
    }
}

/// Failure classification when verifying an Arbiter attestation against the live `workspace_epoch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArbiterAttestationGap {
    Missing,
    Failed,
    StaleAfterMutation,
}

/// Immutable runtime-stamped proof that `arbiter` executed a native tool on a given `workspace_epoch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArbiterToolAttestation {
    pub kind: ArbiterToolAttestationKind,
    pub tool_name: String,
    pub action: String,
    pub passed: bool,
    pub blocking_count: u32,
    pub workspace_epoch: u64,
    pub summary: String,
    pub recorded_at_ms: u64,
}

/// Deterministic readiness snapshot computed at `current_workspace_epoch` (`G99`, `G100`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArbiterReadinessSummary {
    pub workspace_epoch: u64,
    pub meow_joy_check_fresh: bool,
    pub docs_check_fresh: bool,
    pub pressure_cooker_attested: bool,
    pub dogfood_qa_fresh: bool,
    pub trust_audit_attested: bool,
    pub missing_or_stale_gates: Vec<String>,
    pub ready_for_closing_signoff: bool,
}

/// Bounded ledger of runtime-attested Arbiter tool executions attached to `ArbiterTriangulationState`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ArbiterAttestationLedger {
    #[serde(default)]
    pub attestations: Vec<ArbiterToolAttestation>,
}

impl ArbiterAttestationLedger {
    pub fn record(&mut self, att: ArbiterToolAttestation) {
        self.attestations.push(att);
        if self.attestations.len() > MAX_ARBITER_ATTESTATIONS {
            let excess = self.attestations.len() - MAX_ARBITER_ATTESTATIONS;
            self.attestations.drain(0..excess);
        }
    }

    pub fn latest_for(&self, kind: ArbiterToolAttestationKind) -> Option<&ArbiterToolAttestation> {
        self.attestations.iter().rev().find(|a| a.kind == kind)
    }

    /// Verifies that the latest execution of `kind` passed AND (when `require_fresh_epoch` is true)
    /// matches `current_workspace_epoch` (preventing post-mutation bait-and-switch).
    pub fn verify_gate(
        &self,
        kind: ArbiterToolAttestationKind,
        current_workspace_epoch: u64,
        require_fresh_epoch: bool,
    ) -> Result<&ArbiterToolAttestation, ArbiterAttestationGap> {
        let Some(latest) = self.latest_for(kind) else {
            return Err(ArbiterAttestationGap::Missing);
        };
        if !latest.passed || latest.blocking_count > 0 {
            return Err(ArbiterAttestationGap::Failed);
        }
        if require_fresh_epoch && latest.workspace_epoch < current_workspace_epoch {
            return Err(ArbiterAttestationGap::StaleAfterMutation);
        }
        Ok(latest)
    }

    /// Computes live readiness across all mandatory Closing Verification gates (`G99`, `G100`).
    pub fn readiness_summary(&self, current_workspace_epoch: u64) -> ArbiterReadinessSummary {
        let mut missing_or_stale = Vec::new();
        let check_one = |kind: ArbiterToolAttestationKind,
                         fresh: bool,
                         gaps: &mut Vec<String>|
         -> bool {
            match self.verify_gate(kind, current_workspace_epoch, fresh) {
                Ok(_) => true,
                Err(ArbiterAttestationGap::Missing) => {
                    gaps.push(format!("{}:missing", kind.as_slug()));
                    false
                }
                Err(ArbiterAttestationGap::Failed) => {
                    gaps.push(format!("{}:failed", kind.as_slug()));
                    false
                }
                Err(ArbiterAttestationGap::StaleAfterMutation) => {
                    gaps.push(format!("{}:stale_after_mutation", kind.as_slug()));
                    false
                }
            }
        };
        let meow_joy_check_fresh =
            check_one(ArbiterToolAttestationKind::MeowJoyCheck, true, &mut missing_or_stale);
        let docs_check_fresh =
            check_one(ArbiterToolAttestationKind::DocsCheck, true, &mut missing_or_stale);
        let pressure_cooker_attested = check_one(
            ArbiterToolAttestationKind::PressureCooker,
            false,
            &mut missing_or_stale,
        );
        let dogfood_qa_fresh =
            check_one(ArbiterToolAttestationKind::DogfoodQa, true, &mut missing_or_stale);
        let trust_audit_attested = self
            .verify_gate(ArbiterToolAttestationKind::TrustAudit, current_workspace_epoch, false)
            .is_ok();
        let ready = meow_joy_check_fresh
            && docs_check_fresh
            && pressure_cooker_attested
            && dogfood_qa_fresh;
        ArbiterReadinessSummary {
            workspace_epoch: current_workspace_epoch,
            meow_joy_check_fresh,
            docs_check_fresh,
            pressure_cooker_attested,
            dogfood_qa_fresh,
            trust_audit_attested,
            missing_or_stale_gates: missing_or_stale,
            ready_for_closing_signoff: ready,
        }
    }
}
