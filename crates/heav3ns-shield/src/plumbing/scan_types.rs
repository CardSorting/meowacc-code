// [LAYER: PLUMBING]
//! Shared zero-cycle scan signal types, governed inline suppression parser
//! (`heav3ns-shield-ignore`), and whole-repo defense-surface telemetry with `file:line`
//! provenance anchors for `HEAV3NS-MICRO` (0% I/O, zero unsafe).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileRole {
    RuntimeCore,
    RuntimeInfra,
    RuntimeDomain,
    RuntimeUi,
    RuntimePlumbing,
    AgentConfig,
    HandoffOrMemory,
    WorkspaceDoc,
    Config,
    TestCode,
    Other,
}

impl FileRole {
    pub fn is_runtime_code(self) -> bool {
        matches!(
            self,
            Self::RuntimeCore
                | Self::RuntimeInfra
                | Self::RuntimeDomain
                | Self::RuntimeUi
                | Self::RuntimePlumbing
        )
    }

    pub fn is_workspace_surface(self) -> bool {
        matches!(
            self,
            Self::AgentConfig | Self::HandoffOrMemory | Self::WorkspaceDoc | Self::Config
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawCodeSignal {
    pub rule_id: String,
    pub file: String,
    pub line: usize,
    pub column: usize,
    pub role: FileRole,
    pub detail: String,
    pub redacted_snippet: String,
    pub low_confidence: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SuppressionRecord {
    pub rule_id: String,
    pub file: String,
    pub line: usize,
    pub reason: String,
    pub owner: String,
    pub expires: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct AstScanOutput {
    pub signals: Vec<RawCodeSignal>,
    pub suppressions: Vec<SuppressionRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SuppressionMatch {
    NotPresent,
    Valid(SuppressionRecord),
    Malformed { line: usize, snippet: String },
}

/// Whole-repository comment-immune defense-surface signals verifying architectural anti-contagion
/// controls across `HEAV3NS-MICRO` and target agent workspaces.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDefenseSignals {
    pub has_agent_orchestration: bool,
    pub has_shared_state_bridge: bool,
    pub has_context_pool_or_kb: bool,
    pub has_bot_invite_surfaces: bool,
    pub has_epistemic_trust_fence: bool,
    pub has_ground_truth_verification_gate: bool,
    pub has_source_isolation_manifest_check: bool,
    pub has_invite_admission_preflight: bool,
    pub has_provenance_tier_classification: bool,
    pub has_persistent_loop_lineage_tracker: bool,
    pub has_claim_echo_breaker: bool,
    pub has_stale_memory_quarantine_sweep: bool,
    pub has_non_regression_drift_monitor: bool,
    pub has_trojan_unicode_sanitizer: bool,
    pub has_strict_write_scope_enforcer: bool,
    pub has_settlement_chain_verifier: bool,
    #[serde(default)]
    pub evidence: BTreeMap<String, Vec<String>>,
}

const MAX_EVIDENCE_ANCHORS_PER_CONTROL: usize = 3;

impl FileDefenseSignals {
    pub fn record_evidence(&mut self, control: &str, location: String) {
        let slot = self.evidence.entry(control.to_string()).or_default();
        if slot.len() < MAX_EVIDENCE_ANCHORS_PER_CONTROL && !slot.contains(&location) {
            slot.push(location);
        }
    }

    pub fn merge_from(&mut self, other: &Self) {
        self.has_agent_orchestration |= other.has_agent_orchestration;
        self.has_shared_state_bridge |= other.has_shared_state_bridge;
        self.has_context_pool_or_kb |= other.has_context_pool_or_kb;
        self.has_bot_invite_surfaces |= other.has_bot_invite_surfaces;
        self.has_epistemic_trust_fence |= other.has_epistemic_trust_fence;
        self.has_ground_truth_verification_gate |= other.has_ground_truth_verification_gate;
        self.has_source_isolation_manifest_check |= other.has_source_isolation_manifest_check;
        self.has_invite_admission_preflight |= other.has_invite_admission_preflight;
        self.has_provenance_tier_classification |= other.has_provenance_tier_classification;
        self.has_persistent_loop_lineage_tracker |= other.has_persistent_loop_lineage_tracker;
        self.has_claim_echo_breaker |= other.has_claim_echo_breaker;
        self.has_stale_memory_quarantine_sweep |= other.has_stale_memory_quarantine_sweep;
        self.has_non_regression_drift_monitor |= other.has_non_regression_drift_monitor;
        self.has_trojan_unicode_sanitizer |= other.has_trojan_unicode_sanitizer;
        self.has_strict_write_scope_enforcer |= other.has_strict_write_scope_enforcer;
        self.has_settlement_chain_verifier |= other.has_settlement_chain_verifier;
        for (k, locs) in &other.evidence {
            let slot = self.evidence.entry(k.clone()).or_default();
            for loc in locs {
                if slot.len() >= MAX_EVIDENCE_ANCHORS_PER_CONTROL {
                    break;
                }
                if !slot.contains(loc) {
                    slot.push(loc.clone());
                }
            }
        }
    }
}

pub fn line_at(lines: &[&str], line_1: usize) -> String {
    lines
        .get(line_1.saturating_sub(1))
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn extract_quoted_attr(text: &str, key: &str) -> Option<String> {
    let needle = format!("{key}=\"");
    let start = text.find(&needle)? + needle.len();
    let rest = &text[start..];
    let end = rest.find('"')?;
    let val = rest[..end].trim();
    if val.is_empty() {
        None
    } else {
        Some(val.to_string())
    }
}

/// Checks the finding line and the line immediately above it for a governed suppression:
/// `heav3ns-shield-ignore: <RULE-ID> reason="<why>" owner="<@handle>" [expires="YYYY-MM-DD"]`.
/// Bare or malformed directives are rejected and flagged via `SUP-001`.
pub fn check_governed_suppression(
    lines: &[&str],
    file: &str,
    line_1: usize,
    rule_id: &str,
) -> SuppressionMatch {
    let candidates = [line_1, line_1.saturating_sub(1)];
    for &ln in &candidates {
        if ln == 0 {
            continue;
        }
        let Some(raw) = lines.get(ln - 1) else {
            continue;
        };
        let lower = raw.to_ascii_lowercase();
        let Some(pos) = lower.find("heav3ns-shield-ignore") else {
            continue;
        };
        let directive = &raw[pos..];
        let Some(after_colon) = directive.split_once(':').map(|(_, rest)| rest.trim()) else {
            return SuppressionMatch::Malformed {
                line: ln,
                snippet: raw.trim().to_string(),
            };
        };
        let target_rule = after_colon
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase();
        let reason = extract_quoted_attr(after_colon, "reason");
        let owner = extract_quoted_attr(after_colon, "owner");
        let expires = extract_quoted_attr(after_colon, "expires");
        if target_rule.is_empty() || reason.is_none() || owner.is_none() {
            return SuppressionMatch::Malformed {
                line: ln,
                snippet: raw.trim().to_string(),
            };
        }
        if target_rule == rule_id.to_ascii_uppercase() {
            return SuppressionMatch::Valid(SuppressionRecord {
                rule_id: target_rule,
                file: file.to_string(),
                line: ln,
                reason: reason.unwrap_or_default(),
                owner: owner.unwrap_or_default(),
                expires,
            });
        }
    }
    SuppressionMatch::NotPresent
}
