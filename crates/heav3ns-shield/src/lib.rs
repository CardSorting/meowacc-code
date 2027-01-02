// [LAYER: UI]
#![forbid(unsafe_code)]
//! `heav3ns_shield` — Standalone, memory-safe Rust library and semantic AST-backed CLI scanner
//! inspired by `MEOW-SHIELD` and purpose-built for `HEAV3NS-MICRO` to combat IC-001 Inference
//! Contagion, non-regression epistemic loops, immortal memory poisoning, and unsafe multi-agent
//! project invitations.
//!
//! Feature modes:
//! - `default = ["scanner", "cli"]`: full AST/workspace scanner + CLI binary.
//! - `default-features = false`: zero-bloat 0%-I/O runtime defensive guards (`blake3` + `serde`
//!   only) suitable for direct embedding inside `heav3ns-micro`.

#[cfg(feature = "scanner")]
pub mod core;
pub mod domain;
#[cfg(feature = "scanner")]
pub mod infrastructure;
pub mod plumbing;
#[cfg(feature = "scanner")]
pub mod ui;

pub use crate::domain::contagion_events::{
    ArmComparisonSummary, ContagionChainEvent, ContagionEventKind,
};
pub use crate::domain::core_enums::ShieldOperatingMode;
pub use crate::domain::delegation_policy::{
    DelegationInterface, DelegationPolicyDecision, DelegationPolicyRequest,
    DelegationPolicyVerdict, DelegationPolicyViolation, evaluate_delegation_policy,
};
pub use crate::domain::drift_models::NonRegressionDriftFinding;
pub use crate::domain::loop_containment::{
    ContainmentAction, DEFAULT_MAX_CHURN_STEPS_WITHOUT_MILESTONE, DEFAULT_MAX_CYCLES_PER_WORKFLOW,
    DEFAULT_MAX_RETRIES, DEFAULT_UNCHANGED_REASSESS_THRESHOLD, DurableLoopContainmentLedger,
    ExecutionObservation, ExecutionProgressCategory, LoopCauseClassification,
    LoopContainmentAssessment, WorkloadClass,
};
pub use crate::domain::memory_lifecycle::{
    DecisionAuthority, MemoryLifecycleLedger, MemoryLifecycleRecord, MemoryLifecycleStage,
    QuarantineRecoveryTicket, RetentionClass, attach_additive_firebreak_metadata,
    rollback_additive_firebreak_metadata,
};
#[cfg(feature = "scanner")]
pub use crate::domain::models::{
    BaselineDriftReport, Confidence, Finding, Pillar, PillarScore, ScanOptions, ScanProfile,
    Severity, ShieldBaseline, ShieldScanReport, ShieldScorecard,
};
#[cfg(feature = "scanner")]
pub use crate::domain::rules_catalog::{SHIELD_RULES, ShieldRuleSpec, lookup_rule};
pub use crate::domain::runtime_contagion::{
    ClaimStance, ClaimStanceResult, ContagionChainReport, EpistemicProvenanceTier,
    IsolationManifestVerdict, classify_claim_stance, summarize_paired_arms, trace_contagion_chain,
    verify_session_isolation_manifest,
};
pub use crate::domain::runtime_invite_gate::{
    AgentInviteDecision, AgentInviteRequest, InviteContextScope, InviteGateViolation,
    InvitePosture, InviteVerdict, MAX_SAFE_INVITE_DELEGATION_DEPTH, MAX_SAFE_RELAY_HOPS,
    evaluate_agent_invite, wrap_with_epistemic_fence,
};
pub use crate::domain::runtime_loop_breaker::{
    ArtifactStateFlip, CrossSessionEdge, CrossSessionLoopTracker,
    DEFAULT_MAX_CLAIM_ECHO_SESSIONS, DEFAULT_MAX_ROUTINE_UNCHANGED_SUCCESSES, LoopBreakVerdict,
};
pub use crate::domain::runtime_state_auditor::{
    StateAuditFinding, StateAuditReport, StateSnapshotKind, audit_persisted_state_json,
};
pub use crate::domain::state_integrity::{
    ContentOriginKind, EpistemicState, ProvenanceRecord, StateIntegrityTransition,
    VerificationEvidence,
};
#[cfg(feature = "scanner")]
pub use crate::plumbing::config_parser::{DEFAULT_TOML_TEMPLATE, RawShieldConfig};
pub use crate::plumbing::hashing::{
    blake3_hex, canonical_progress_fingerprint, detect_trojan_unicode_positions, escape_xml_fence,
    normalize_epistemic_text, strip_trojan_unicode,
};
#[cfg(feature = "scanner")]
pub use crate::plumbing::scan_types::SuppressionRecord;

#[cfg(feature = "scanner")]
use crate::core::shield_engine::Heav3nsShieldEngine;
#[cfg(feature = "scanner")]
use crate::infrastructure::baseline_store::FsBaselineStore;
#[cfg(feature = "scanner")]
use crate::infrastructure::fs_walker::{
    FsRepoWalker, list_git_changed_paths as infra_list_git_changed,
    load_repo_config as infra_load_repo_config,
};
#[cfg(feature = "scanner")]
use std::path::{Path, PathBuf};

pub fn engine_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Loads `.heav3ns-shield.toml` / `heav3ns-shield.json` from `target` (or an explicit path).
#[cfg(feature = "scanner")]
pub fn load_repo_config(
    target: &Path,
    explicit: Option<&Path>,
) -> Result<Option<(PathBuf, RawShieldConfig)>, String> {
    infra_load_repo_config(target, explicit)
}

/// Lists paths changed since `git_ref` for fast PR-scoped scanning.
#[cfg(feature = "scanner")]
pub fn list_git_changed_paths(target: &Path, git_ref: &str) -> Result<Vec<String>, String> {
    infra_list_git_changed(target, git_ref)
}

/// Scans `HEAV3NS-MICRO` or any agent-enabled project workspace for IC-001 Inference Contagion
/// risks, invite-admission bypasses, unfenced shared state, immortal memory, and silent loops.
#[cfg(feature = "scanner")]
pub fn scan_repository(
    target: impl AsRef<Path>,
    options: &ScanOptions,
    save_baseline: bool,
    state_dir: Option<PathBuf>,
) -> Result<(ShieldScanReport, Option<String>), String> {
    let walker = FsRepoWalker;
    let store = FsBaselineStore::new(state_dir);
    let engine = Heav3nsShieldEngine::new(&walker, &store, engine_version());
    engine.scan(target.as_ref(), options, save_baseline)
}

/// Compares current repository anti-contagion posture against the latest external baseline.
#[cfg(feature = "scanner")]
pub fn diff_repository(
    target: impl AsRef<Path>,
    options: &ScanOptions,
    state_dir: Option<PathBuf>,
) -> Result<(ShieldScanReport, Option<BaselineDriftReport>), String> {
    let walker = FsRepoWalker;
    let store = FsBaselineStore::new(state_dir);
    let engine = Heav3nsShieldEngine::new(&walker, &store, engine_version());
    engine.diff(target.as_ref(), options)
}
