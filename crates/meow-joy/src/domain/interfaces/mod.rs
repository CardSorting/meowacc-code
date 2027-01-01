// [LAYER: DOMAIN]
//! Formal Domain interface traits (Contractual Sovereignty) decoupling `core` from `infrastructure`.

pub use crate::domain::arch_models::{ArchitecturalBaseline, RemediationDecision};
pub use crate::domain::hygiene_models::{
    HygieneSchedulePolicy, HygieneSweepMode, HygieneSweepReport,
};
pub use crate::domain::models::{
    ScannedFileEntry, ScannedWorkspace, StabilityConfig, ZenithSession,
};
pub use crate::domain::pressure_models::{PressureSession, PressureWorkspaceEvidence};
pub use crate::domain::sweep_models::{SweepKnowledgeBase, SweepRollbackSnapshot};
pub use crate::domain::trust_models::{SkillDeployReport, TrustLedger, TrustWorkspaceSnapshot};
use crate::plumbing::code_types::FileAnalysis;

/// Port for discovering, reading, hashing, and writing workspace files.
pub trait IWorkspaceScanner: Send + Sync {
    fn load_config(&self, root_dir: &str) -> Result<StabilityConfig, String>;
    fn scan_workspace(
        &self,
        root_dir: &str,
        config: &StabilityConfig,
    ) -> Result<ScannedWorkspace, String>;
    fn read_file(&self, root_dir: &str, relative_path: &str) -> Result<String, String>;
    fn write_file(&self, root_dir: &str, relative_path: &str, content: &str) -> Result<(), String>;
}

/// Port for persistent incremental analysis caching keyed by `(relative_path, blake3_hash)`.
pub trait IAnalysisCache: Send + Sync {
    fn load(&self, root_dir: &str) -> std::collections::HashMap<String, FileAnalysis>;
    fn save(
        &self,
        root_dir: &str,
        entries: &std::collections::HashMap<String, FileAnalysis>,
    ) -> Result<(), String>;
}

/// Port for persisting bounded Zenith convergence loop sessions outside target repositories.
pub trait IZenithStore: Send + Sync {
    fn load_session(&self, session_id: &str) -> Result<Option<ZenithSession>, String>;
    fn save_session(&self, session: &ZenithSession) -> Result<(), String>;
    fn list_sessions(&self) -> Result<Vec<ZenithSession>, String>;
}

/// Port for external Test Suite Sweeper knowledge retention, rollback snapshots, CI discovery, and verification.
pub trait ISweepStore: Send + Sync {
    fn load_knowledge(&self, root_dir: &str) -> Result<SweepKnowledgeBase, String>;
    fn save_knowledge(&self, root_dir: &str, kb: &SweepKnowledgeBase) -> Result<(), String>;
    fn save_snapshot(&self, snapshot: &SweepRollbackSnapshot) -> Result<(), String>;
    fn load_snapshot(&self, snapshot_id: &str) -> Result<Option<SweepRollbackSnapshot>, String>;
    fn discover_ci_workflows(&self, root_dir: &str) -> Vec<(String, String)>;
    fn run_verification(&self, root_dir: &str) -> (bool, String);
}

/// Port for workspace build-cache hygiene auditing, surgical pruning, and Git maintenance.
pub trait IWorkspaceHygieneSweeper: Send + Sync {
    fn audit_workspace(
        &self,
        workspace_root: &std::path::Path,
        policy: &HygieneSchedulePolicy,
    ) -> Result<HygieneSweepReport, String>;
    fn sweep_workspace(
        &self,
        workspace_root: &std::path::Path,
        policy: &HygieneSchedulePolicy,
        force: bool,
        mode: HygieneSweepMode,
    ) -> Result<HygieneSweepReport, String>;
    fn status_snapshot(
        &self,
        workspace_root: &std::path::Path,
        policy: &HygieneSchedulePolicy,
    ) -> Result<serde_json::Value, String>;
    fn is_sweep_due(
        &self,
        workspace_root: &std::path::Path,
        policy: &HygieneSchedulePolicy,
        now_ms: u64,
    ) -> bool;
}

/// Port for external architectural baseline persistence and historical comparison.
pub trait IArchBaselineStore: Send + Sync {
    fn save_baseline(&self, baseline: &ArchitecturalBaseline) -> Result<String, String>;
    fn load_baseline(
        &self,
        root_dir: &str,
        baseline_id: &str,
    ) -> Result<Option<ArchitecturalBaseline>, String>;
    fn load_latest_baseline(&self, root_dir: &str)
    -> Result<Option<ArchitecturalBaseline>, String>;
    fn list_baselines(&self, root_dir: &str) -> Result<Vec<String>, String>;
    fn record_decision(&self, root_dir: &str, decision: &RemediationDecision)
    -> Result<(), String>;
    fn load_decisions(&self, root_dir: &str) -> Result<Vec<RemediationDecision>, String>;
}

/// Port for universal repository discovery and raw static security/integrity scanning.
pub trait ITrustScanner: Send + Sync {
    fn scan_trust_workspace(&self, root_dir: &str) -> Result<TrustWorkspaceSnapshot, String>;
}

/// Port for persistent external TRUST & INTEGRITY engagement ledger storage (zero target-repo pollution).
/// `update_ledger` holds a single exclusive lock across the entire read-modify-write cycle.
pub trait ITrustStore: Send + Sync {
    fn load_ledger(&self, root_dir: &str) -> Result<Option<TrustLedger>, String>;
    fn save_ledger(&self, root_dir: &str, ledger: &TrustLedger) -> Result<(), String>;
    fn update_ledger(
        &self,
        root_dir: &str,
        mutate: &mut dyn FnMut(Option<TrustLedger>) -> Result<TrustLedger, String>,
    ) -> Result<TrustLedger, String>;
}

/// Port for deploying bundled MEOW-JOY agent skills and engagement scaffolds into any target repository.
pub trait ISkillDeployer: Send + Sync {
    fn deploy_skills(
        &self,
        target_dir: &str,
        skill_names: &[String],
        include_scaffold: bool,
        force: bool,
    ) -> Result<SkillDeployReport, String>;
}

/// Port for probing real workspace reality (Stage 0/1/2/3/6) for PRESSURE-COOKER without polluting `core`/`domain` with I/O.
pub trait IPressureProbe: Send + Sync {
    fn probe_workspace(&self, root_dir: &str) -> Result<PressureWorkspaceEvidence, String>;
}

/// Port for external, concurrency-safe (`fs2` locked) PRESSURE-COOKER session persistence (zero target-repo pollution).
pub trait IPressureStore: Send + Sync {
    fn load_session(&self, session_id: &str) -> Result<Option<PressureSession>, String>;
    fn save_session(&self, session: &PressureSession) -> Result<(), String>;
    fn update_session(
        &self,
        session_id: &str,
        mutate: &mut dyn FnMut(Option<PressureSession>) -> Result<PressureSession, String>,
    ) -> Result<PressureSession, String>;
    fn list_sessions(&self) -> Result<Vec<PressureSession>, String>;
}
