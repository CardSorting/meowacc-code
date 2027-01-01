// [LAYER: CORE]
#![forbid(unsafe_code)]
//! `meow_joy` — Standalone, memory-safe Rust package library for Joyzoning architectural
//! conformance, Repo Rot forensics, surgical healing, and bounded Zenith convergence loops.
//!
//! Designed to be consumed directly as a Rust library crate OR via the standalone `meow-joy` CLI
//! against any external repository without merging into a target codebase or agent harness.

pub mod core;
pub mod domain;
pub mod infrastructure;
pub mod plumbing;
pub mod protocol;
pub mod ui;

use crate::core::arch_engine::ArchEngine;
use crate::core::pressure_engine::PressureEngine;
use crate::core::refactor_healer::RefactorHealer;
use crate::core::spider_check::run_spider_check;
use crate::core::spider_engine::SpiderEngine;
use crate::core::suite_sweeper::SuiteSweeper;
use crate::core::trust_engine::TrustEngine;
use crate::core::zenith_ledger::ZenithLedger;
use crate::domain::arch_models::{
    ArchitecturalBaseline, BaselineDiff, EntityExplainAnswer, RemediationDecision,
    RemediationProposal,
};
use crate::domain::docs_rules::DocsCheckReport;
use crate::domain::doctor_models::{
    INIT_SCHEMA_VERSION, WorkspaceDoctorReport, WorkspaceInitReport, build_arch_pillar,
    build_docs_pillar, build_hygiene_pillar, build_skills_pillar, build_trust_pillar,
    synthesize_doctor_report,
};
use crate::domain::hygiene_models::{HygieneSchedulePolicy, HygieneSweepMode, HygieneSweepReport};
use crate::domain::interfaces::{ISkillDeployer, IWorkspaceHygieneSweeper};
use crate::domain::joy_rules::RuleExplanation;
use crate::domain::models::{
    AuditOptions, AuditReport, HealReport, SpiderCheckReport, ZenithObservation, ZenithPolicy,
    ZenithSession,
};
use crate::domain::pressure_models::{
    AdversarialScenario, PostRemediationCheck, PressureCeilingRequest, PressureDispositionRequest,
    PressureFinding, PressureFindingRequest, PressureLevel, PressureRecursiveRequest,
    PressureScenarioRequest, PressureSession, PressureTerminateRequest, PressureTribunalRequest,
    PressureVerifyRequest, QualityCeilingAnalysis, RecursiveAuditEntry, TerminationGateReport,
    TribunalChallenge,
};
use crate::domain::sweep_models::{
    CrossWorkspaceSweepReport, SweepApplyReport, SweepDecisionRecord, SweepKnowledgeBase,
    SweepRollbackReport,
};
use crate::domain::trust_models::{
    EvidenceDecisionRecord, LedgerIntegrityReport, SkillDeployReport, TrustDecisionRequest,
    TrustDiffReport, TrustLedger, TrustMode, TrustScanReport, TrustVerifyRequest,
    VerificationRecord, ZenithReviewReport,
};
use crate::domain::trust_rules::SecurityRuleExplanation;
use crate::domain::visual_docs::{
    ArchiveVerifyReport, VisualPlan, VisualPlateSpec, VisualRenderReport, VisualSweepReport,
    VisualTheme,
};
use crate::infrastructure::arch_store::FsArchBaselineStore;
use crate::infrastructure::disk_cache::{BinaryDiskCache, NoopAnalysisCache};
use crate::infrastructure::docs_scanner::{
    build_visual_plan, load_visual_specs_from_file, render_visual_plates, run_docs_check,
};
use crate::infrastructure::fs_scanner::FsWorkspaceScanner;
use crate::infrastructure::hygiene_sweeper::WorkspaceHygieneSweeper;
use crate::infrastructure::pressure_store::{
    FsPressureProbe, FsPressureStore, write_pressure_dossier_atomic,
};
use crate::infrastructure::sharded_cache::{DEFAULT_SHARD_COUNT, SingleFlightGroup};
use crate::infrastructure::skill_deployer::FsSkillDeployer;
use crate::infrastructure::sweep_store::FsSweepStore;
use crate::infrastructure::trust_store::{FsTrustScanner, FsTrustStore};
use crate::infrastructure::visual_archive::{
    sweep_and_seal_visuals_and_docs, verify_visual_archive,
};
use crate::infrastructure::zenith_store::FsZenithStore;
use crate::plumbing::bundled_skills::{
    SkillDocument, SkillSummary, get_bundled_skill, list_bundled_skills,
};
use std::path::{Path, PathBuf};

/// Returns the compiled `meow-joy` crate version string.
pub fn engine_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Returns process-wide L1 hot cache, 16-shard JSONB state DB, single-flight coalescer,
/// and off-lock FIFO WAL persistence queue statistics.
pub fn hot_cache_stats() -> serde_json::Value {
    let (analysis_repos, analysis_hits, analysis_misses) =
        crate::infrastructure::disk_cache::analysis_hot_cache_stats();
    let (scanned_files, file_hits, file_misses) =
        crate::infrastructure::fs_scanner::scanned_file_cache_stats();
    let (reports_cached, report_hits, report_misses) =
        crate::infrastructure::disk_cache::report_hot_cache_stats();
    let (state_ram, state_ram_hits, state_reads, state_writes, state_bak) =
        crate::infrastructure::state_io::state_jsonb_stats();
    let wal = crate::infrastructure::wal_queue::global_persistence_queue_stats();
    let sf = audit_single_flight().stats();
    serde_json::json!({
        "analysisReposCached": analysis_repos,
        "analysisL1Hits": analysis_hits,
        "analysisL1Misses": analysis_misses,
        "scannedFilesCached": scanned_files,
        "fileL1Hits": file_hits,
        "fileL1Misses": file_misses,
        "reportsCached": reports_cached,
        "reportL1Hits": report_hits,
        "reportL1Misses": report_misses,
        "stateJsonb": {
            "ramEntries": state_ram,
            "ramHits": state_ram_hits,
            "diskReads": state_reads,
            "writes": state_writes,
            "bakRecoveries": state_bak,
        },
        "persistenceQueue": {
            "depth": wal.depth,
            "maxItems": wal.max_items,
            "peakDepth": wal.peak_depth,
            "enqueued": wal.enqueued_total,
            "coalesced": wal.coalesced_total,
            "groupCommits": wal.group_commits,
            "rejected": wal.rejected_total,
            "failedWrites": wal.failed_writes,
            "ewmaCommitUs": wal.ewma_commit_us,
        },
        "singleFlight": {
            "activeInflight": sf.active_inflight,
            "maxInflight": sf.max_inflight,
            "leadersExecuted": sf.leaders_executed,
            "followersCoalesced": sf.followers_coalesced,
            "saturationRejections": sf.saturation_rejections,
            "deadlineTimeouts": sf.deadline_timeouts,
        },
    })
}

/// Flushes all off-lock FIFO WAL persistence writes through the reserved control barrier.
pub fn flush_persistence_queue() -> bool {
    crate::infrastructure::wal_queue::flush_global_persistence_queue()
}

fn audit_single_flight() -> &'static SingleFlightGroup<AuditReport> {
    static SF: std::sync::OnceLock<SingleFlightGroup<AuditReport>> = std::sync::OnceLock::new();
    SF.get_or_init(|| {
        SingleFlightGroup::new(
            DEFAULT_SHARD_COUNT,
            128,
            std::time::Duration::from_secs(30),
        )
    })
}

/// Clears all process-wide L1 hot caches (analysis + stat-verified scanner caches).
pub fn clear_hot_caches() {
    crate::infrastructure::disk_cache::clear_analysis_hot_cache();
    crate::infrastructure::fs_scanner::clear_scanned_file_cache();
}

/// Evicts a single file path from the L1 stat-verified scan & report caches (call after external writes).
pub fn evict_file_cache(path: &Path) {
    crate::infrastructure::fs_scanner::evict_scanned_file_cache(path);
    crate::infrastructure::disk_cache::evict_hot_reports_for_path(path);
}

/// Returns structured rule metadata for an `SPI-xxx` diagnostic code.
pub fn explain_rule(code: &str) -> Option<RuleExplanation> {
    crate::domain::joy_rules::explain_rule(code)
}

/// Renders a human-readable explanation for an `SPI-xxx` diagnostic code or `ZENITH` protocol.
pub fn explain(code: &str) -> Option<String> {
    crate::ui::formatters::format_explain_output(code)
}

/// Audits `root_dir` using the default filesystem scanner and external incremental binary cache.
pub fn audit_project(root_dir: &str, options: &AuditOptions) -> Result<AuditReport, String> {
    audit_project_with_cache(root_dir, options, None)
}

/// Audits `root_dir` with an optional custom external cache directory.
pub fn audit_project_with_cache(
    root_dir: &str,
    options: &AuditOptions,
    cache_dir: Option<PathBuf>,
) -> Result<AuditReport, String> {
    let started = std::time::Instant::now();
    let root_path = Path::new(root_dir);
    let report_key = if options.use_cache {
        let canon = root_path
            .canonicalize()
            .unwrap_or_else(|_| root_path.to_path_buf());
        let key = format!(
            "audit:{}:{:?}:{}:{}:{:?}:{:?}",
            canon.to_string_lossy(),
            options.theme,
            options.rot_local_only,
            options.neighborhood_depth,
            options.scope_files,
            cache_dir
        );
        if let Some(mut hit) =
            crate::infrastructure::disk_cache::lookup_hot_audit_report(&key, &canon)
        {
            hit.telemetry.cache_hits = hit.summary.total_files;
            hit.telemetry.cache_misses = 0;
            hit.telemetry.scan_ms = 0.0;
            hit.telemetry.analyze_ms = 0.0;
            hit.telemetry.graph_ms = 0.0;
            hit.telemetry.total_ms =
                (started.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
            return Ok(hit);
        }
        Some((key, canon))
    } else {
        None
    };

    let run_audit = || -> Result<AuditReport, String> {
        let scanner = FsWorkspaceScanner::new();
        let report = if options.use_cache {
            let cache = BinaryDiskCache::new(cache_dir.clone());
            let engine = SpiderEngine::new(&scanner, &cache);
            engine.audit_project(root_dir, options)?
        } else {
            let cache = NoopAnalysisCache;
            let engine = SpiderEngine::new(&scanner, &cache);
            engine.audit_project(root_dir, options)?
        };
        if let Some((ref key, ref canon)) = report_key {
            crate::infrastructure::disk_cache::store_hot_audit_report(key.clone(), canon, &report);
        }
        Ok(report)
    };

    if let Some((ref key, _)) = report_key {
        audit_single_flight().execute(key, run_audit)
    } else {
        run_audit()
    }
}

/// Executes a bounded v1 `spider_check` forensic inspection on `requested_paths` and their
/// dependency neighborhood using the native `MEOW-JOY` AST/graph engine and incremental cache.
pub fn spider_check(
    root_dir: &str,
    requested_paths: &[String],
    options: &AuditOptions,
) -> Result<SpiderCheckReport, String> {
    spider_check_with_cache(root_dir, requested_paths, options, None)
}

/// Executes `spider_check` with an optional custom external cache directory.
pub fn spider_check_with_cache(
    root_dir: &str,
    requested_paths: &[String],
    options: &AuditOptions,
    cache_dir: Option<PathBuf>,
) -> Result<SpiderCheckReport, String> {
    let scanner = FsWorkspaceScanner::new();
    if options.use_cache {
        let cache = BinaryDiskCache::new(cache_dir);
        run_spider_check(&scanner, &cache, root_dir, requested_paths, options)
    } else {
        let cache = NoopAnalysisCache;
        run_spider_check(&scanner, &cache, root_dir, requested_paths, options)
    }
}

/// Stamps or aligns `[LAYER: <ZONE>]` headers in `root_dir`.
pub fn heal_headers(root_dir: &str, dry_run: bool) -> Result<HealReport, String> {
    let scanner = FsWorkspaceScanner::new();
    let healer = RefactorHealer::new(&scanner);
    healer.heal_headers(root_dir, dry_run)
}

/// Surgically prunes unused JS/TS import bindings (`SPI-112`) in `root_dir`.
pub fn heal_rot(root_dir: &str, dry_run: bool) -> Result<HealReport, String> {
    let scanner = FsWorkspaceScanner::new();
    let healer = RefactorHealer::new(&scanner);
    healer.heal_unused_imports(root_dir, dry_run)
}

/// Starts a bounded Zenith convergence session against `root_dir`, storing state externally.
pub fn zenith_start(
    session_id: &str,
    root_dir: &str,
    policy: ZenithPolicy,
    state_dir: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
    use_cache: bool,
) -> Result<ZenithSession, String> {
    let scanner = FsWorkspaceScanner::new();
    let store = FsZenithStore::new(state_dir);
    if use_cache {
        let cache = BinaryDiskCache::new(cache_dir);
        ZenithLedger::new(&scanner, &cache, &store).start(session_id, root_dir, policy, true)
    } else {
        let cache = NoopAnalysisCache;
        ZenithLedger::new(&scanner, &cache, &store).start(session_id, root_dir, policy, false)
    }
}

/// Records a post-pass observation and self-judges next tier or stopping criterion.
pub fn zenith_observe(
    session_id: &str,
    root_dir: Option<&str>,
    tests_passed: Option<bool>,
    summary: String,
    state_dir: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
    use_cache: bool,
) -> Result<(ZenithSession, ZenithObservation), String> {
    let scanner = FsWorkspaceScanner::new();
    let store = FsZenithStore::new(state_dir);
    if use_cache {
        let cache = BinaryDiskCache::new(cache_dir);
        ZenithLedger::new(&scanner, &cache, &store).observe(
            session_id,
            root_dir,
            tests_passed,
            summary,
            true,
        )
    } else {
        let cache = NoopAnalysisCache;
        ZenithLedger::new(&scanner, &cache, &store).observe(
            session_id,
            root_dir,
            tests_passed,
            summary,
            false,
        )
    }
}

/// Reads an existing Zenith session status from external state storage.
pub fn zenith_status(
    session_id: &str,
    state_dir: Option<PathBuf>,
) -> Result<ZenithSession, String> {
    let scanner = FsWorkspaceScanner::new();
    let cache = NoopAnalysisCache;
    let store = FsZenithStore::new(state_dir);
    ZenithLedger::new(&scanner, &cache, &store).status(session_id)
}

/// Lists all Zenith sessions in external state storage.
pub fn zenith_list(state_dir: Option<PathBuf>) -> Result<Vec<ZenithSession>, String> {
    let scanner = FsWorkspaceScanner::new();
    let cache = NoopAnalysisCache;
    let store = FsZenithStore::new(state_dir);
    ZenithLedger::new(&scanner, &cache, &store).list()
}

/// Finalizes an active Zenith session cleanly.
pub fn zenith_finish(
    session_id: &str,
    state_dir: Option<PathBuf>,
) -> Result<ZenithSession, String> {
    let scanner = FsWorkspaceScanner::new();
    let cache = NoopAnalysisCache;
    let store = FsZenithStore::new(state_dir);
    ZenithLedger::new(&scanner, &cache, &store).finish(session_id)
}

/// Mode A (Dry-Run default): Sweeps one or more workspaces for test duplication, overlapping
/// guarantees, excessive infrastructure, flakiness, and safe consolidation proposals.
pub fn sweep_workspaces(
    roots: &[String],
    state_dir: Option<PathBuf>,
) -> Result<CrossWorkspaceSweepReport, String> {
    let scanner = FsWorkspaceScanner::new();
    let store = FsSweepStore::new(state_dir);
    SuiteSweeper::new(&scanner, &store).sweep_workspaces(roots)
}

/// Mode B (Controlled Implementation): Applies explicitly authorized safe test consolidations
/// with atomic rollback snapshots and optional post-consolidation verification + auto-rollback.
pub fn sweep_apply(
    root_dir: &str,
    proposal_ids: &[String],
    apply_safe: bool,
    dry_run: bool,
    verify: bool,
    state_dir: Option<PathBuf>,
) -> Result<SweepApplyReport, String> {
    let scanner = FsWorkspaceScanner::new();
    let store = FsSweepStore::new(state_dir);
    SuiteSweeper::new(&scanner, &store).apply_consolidation(
        root_dir,
        proposal_ids,
        apply_safe,
        dry_run,
        verify,
    )
}

/// Restores all files from a previously captured sweep rollback snapshot byte-for-byte.
pub fn sweep_rollback(
    snapshot_id: &str,
    state_dir: Option<PathBuf>,
) -> Result<SweepRollbackReport, String> {
    let scanner = FsWorkspaceScanner::new();
    let store = FsSweepStore::new(state_dir);
    SuiteSweeper::new(&scanner, &store).rollback_snapshot(snapshot_id)
}

/// Records a hash-validated rejection for a consolidation proposal in the Regression Knowledge Corpus.
pub fn sweep_reject(
    root_dir: &str,
    proposal_id: &str,
    reason: &str,
    state_dir: Option<PathBuf>,
) -> Result<SweepDecisionRecord, String> {
    let scanner = FsWorkspaceScanner::new();
    let store = FsSweepStore::new(state_dir);
    SuiteSweeper::new(&scanner, &store).reject_proposal(root_dir, proposal_id, reason)
}

/// Reads the persisted Sweep Regression Knowledge Corpus and rollback history for `root_dir`.
pub fn sweep_history(
    root_dir: &str,
    state_dir: Option<PathBuf>,
) -> Result<SweepKnowledgeBase, String> {
    let scanner = FsWorkspaceScanner::new();
    let store = FsSweepStore::new(state_dir);
    SuiteSweeper::new(&scanner, &store).history(root_dir)
}

/// Runs a non-destructive dry-run workspace build-cache hygiene audit.
pub fn hygiene_audit(
    root_dir: &str,
    policy: &HygieneSchedulePolicy,
    state_dir: Option<PathBuf>,
) -> Result<HygieneSweepReport, String> {
    WorkspaceHygieneSweeper::with_state_dir(state_dir).audit_workspace(Path::new(root_dir), policy)
}

/// Executes a crash-safe, Git-tracked-safe workspace build-cache hygiene sweep.
pub fn hygiene_sweep(
    root_dir: &str,
    policy: &HygieneSchedulePolicy,
    force: bool,
    mode: HygieneSweepMode,
    state_dir: Option<PathBuf>,
) -> Result<HygieneSweepReport, String> {
    WorkspaceHygieneSweeper::with_state_dir(state_dir).sweep_workspace(
        Path::new(root_dir),
        policy,
        force,
        mode,
    )
}

/// Returns a structured JSON status snapshot of workspace hygiene policy, disk health, and ledger.
pub fn hygiene_status(
    root_dir: &str,
    policy: &HygieneSchedulePolicy,
    state_dir: Option<PathBuf>,
) -> Result<serde_json::Value, String> {
    WorkspaceHygieneSweeper::with_state_dir(state_dir).status_snapshot(Path::new(root_dir), policy)
}

/// Explicitly prunes dead/expired external hygiene state directories and orphan trash staging dirs.
pub fn hygiene_prune_state(state_dir: Option<PathBuf>) -> usize {
    crate::infrastructure::hygiene_ops::prune_hygiene_state_root(state_dir.as_deref(), None, true)
}

/// Runs native Documentation Sovereignty & Diátaxis Guardrails verification on `root_dir`.
pub fn docs_check(
    root_dir: &str,
    explicit_config: Option<&Path>,
) -> Result<DocsCheckReport, String> {
    run_docs_check(root_dir, explicit_config)
}

/// Evaluates documentation readiness and produces a grounded "Show, Less Tell" visual plan
/// (AI image-generation briefs + deterministic Tier-2 SVG specs + Tier-4 Mermaid fallbacks).
pub fn visual_plan(root_dir: &str, explicit_config: Option<&Path>) -> Result<VisualPlan, String> {
    build_visual_plan(root_dir, explicit_config)
}

/// Deterministic Tier-2 fallback renderer: writes versioned 16:9 SVG plates
/// (and optional `VISUAL_GUIDE.md`) atomically into `out_dir`.
pub fn visual_render(
    specs: &[VisualPlateSpec],
    out_dir: &Path,
    theme: VisualTheme,
    write_guide: bool,
) -> Result<VisualRenderReport, String> {
    render_visual_plates(specs, out_dir, theme, write_guide, None)
}

/// Deterministic Tier-2 fallback renderer with explicit SemVer override (`vX.Y.Z`).
pub fn visual_render_versioned(
    specs: &[VisualPlateSpec],
    out_dir: &Path,
    theme: VisualTheme,
    write_guide: bool,
    version_override: Option<&str>,
) -> Result<VisualRenderReport, String> {
    render_visual_plates(specs, out_dir, theme, write_guide, version_override)
}

/// Non-destructive archive-and-seal sweeper for superseded versioned docs & visuals.
/// Dry-run by default (`apply = false`); on `apply = true`, copies, BLAKE3-verifies, seals
/// read-only with `SEAL.json` + Merkle root in a separate archive directory before cleaning active paths.
pub fn visual_sweep(
    root_dir: &str,
    archive_dir: Option<&Path>,
    apply: bool,
    include_orphans: bool,
    reason: &str,
) -> Result<VisualSweepReport, String> {
    sweep_and_seal_visuals_and_docs(root_dir, archive_dir, apply, include_orphans, reason)
}

/// Lists all canonical agent skills bundled in this `MEOW-JOY` binary/crate.
pub fn skills_list() -> Vec<SkillSummary> {
    list_bundled_skills()
}

/// Retrieves a bundled canonical agent skill (optionally with its full reference documents).
pub fn skill_get(name: &str, include_references: bool) -> Option<SkillDocument> {
    get_bundled_skill(name, include_references)
}

/// Deploys one or more bundled MEOW-JOY skills (and optional engagement scaffolds) into `target_dir`.
pub fn skills_deploy(
    target_dir: &str,
    skill_names: &[String],
    include_scaffold: bool,
    force: bool,
) -> Result<SkillDeployReport, String> {
    FsSkillDeployer::new().deploy_skills(target_dir, skill_names, include_scaffold, force)
}

/// Returns structured rule metadata for a `SEC-xxx` security rule or `TRUST` Zenith doctrine.
pub fn explain_security_rule(code: &str) -> Option<SecurityRuleExplanation> {
    crate::domain::trust_rules::explain_security_rule(code)
}

/// Lists all registered `SEC-xxx` / `TRUST` security rules (optionally filtered by category).
pub fn trust_rules(category: Option<&str>) -> Vec<SecurityRuleExplanation> {
    crate::domain::trust_rules::list_security_rules(category)
}

/// Runs a TRUST & INTEGRITY — Zenith Edition evidence-first security & integrity scan against `root_dir`.
pub fn trust_scan(
    root_dir: &str,
    mode: TrustMode,
    scope_filter: &[String],
    save_ledger: bool,
    custom_engagement_id: Option<&str>,
    state_dir: Option<PathBuf>,
) -> Result<TrustScanReport, String> {
    let scanner = FsTrustScanner::new();
    let store = FsTrustStore::new(state_dir);
    TrustEngine::new(&scanner, &store).scan(
        root_dir,
        mode,
        scope_filter,
        save_ledger,
        custom_engagement_id,
    )
}

/// Compares current workspace against persisted external `TrustLedger` (new, resolved, regressed, §42 triggers).
pub fn trust_diff(
    root_dir: &str,
    mode: TrustMode,
    state_dir: Option<PathBuf>,
) -> Result<TrustDiffReport, String> {
    let scanner = FsTrustScanner::new();
    let store = FsTrustStore::new(state_dir);
    TrustEngine::new(&scanner, &store).diff(root_dir, mode)
}

/// Runs the automated 8-point §43 Zenith Review closure gate against `root_dir`.
pub fn trust_zenith_review(
    root_dir: &str,
    state_dir: Option<PathBuf>,
) -> Result<ZenithReviewReport, String> {
    let scanner = FsTrustScanner::new();
    let store = FsTrustStore::new(state_dir);
    TrustEngine::new(&scanner, &store).zenith_review(root_dir)
}

/// Verifies cryptographic tamper-evidence of a persisted `TrustLedger`.
pub fn trust_verify_ledger_integrity(ledger: &TrustLedger) -> LedgerIntegrityReport {
    crate::domain::trust_diff::verify_ledger_integrity(ledger)
}

/// Loads the persisted external TRUST & INTEGRITY engagement ledger for `root_dir`.
pub fn trust_ledger(
    root_dir: &str,
    state_dir: Option<PathBuf>,
) -> Result<Option<TrustLedger>, String> {
    let scanner = FsTrustScanner::new();
    let store = FsTrustStore::new(state_dir);
    TrustEngine::new(&scanner, &store).load_ledger(root_dir)
}

/// Records a verification entry (Levels 0-5) enforcing §20 Separation of Duties and §22 Assurance Arguments.
pub fn trust_verify(
    root_dir: &str,
    req: &TrustVerifyRequest,
    state_dir: Option<PathBuf>,
) -> Result<VerificationRecord, String> {
    let scanner = FsTrustScanner::new();
    let store = FsTrustStore::new(state_dir);
    TrustEngine::new(&scanner, &store).verify_finding(root_dir, req)
}

/// Records an Evidence-Based Decision Record (EBDR §7) bound to the workspace Merkle root.
pub fn trust_decide(
    root_dir: &str,
    req: &TrustDecisionRequest,
    state_dir: Option<PathBuf>,
) -> Result<EvidenceDecisionRecord, String> {
    let scanner = FsTrustScanner::new();
    let store = FsTrustStore::new(state_dir);
    TrustEngine::new(&scanner, &store).record_decision(root_dir, req)
}

/// Writes a rendered trust assurance report to disk atomically (creating parent directories if needed).
pub fn trust_write_report_file(path: &Path, content: &str) -> Result<(), String> {
    crate::infrastructure::trust_store::write_trust_report_atomic(path, content)
}

/// Runs the unified 5-pillar `meow-joy doctor` workspace diagnostic concurrently using scoped threads.
pub fn workspace_doctor(
    root_dir: &str,
    state_dir: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
    use_cache: bool,
) -> Result<WorkspaceDoctorReport, String> {
    let started = std::time::Instant::now();
    let root = Path::new(root_dir);
    if !root.exists() || !root.is_dir() {
        return Err(format!(
            "Target directory does not exist or is not a directory: {root_dir}"
        ));
    }

    let audit_opts = AuditOptions {
        theme: Some(crate::domain::models::Theme::Zenith),
        use_cache,
        ..AuditOptions::default()
    };
    let policy = HygieneSchedulePolicy::default();
    let (arch_res, trust_res, docs_res, hyg_res) = std::thread::scope(|s| {
        let t_arch = s.spawn(|| audit_project_with_cache(root_dir, &audit_opts, cache_dir.clone()));
        let t_trust = s.spawn(|| trust_zenith_review(root_dir, state_dir.clone()));
        let t_docs = s.spawn(|| docs_check(root_dir, None));
        let t_hyg = s.spawn(|| hygiene_audit(root_dir, &policy, state_dir.clone()));
        (
            t_arch
                .join()
                .unwrap_or_else(|_| Err("arch pillar panicked".to_string())),
            t_trust
                .join()
                .unwrap_or_else(|_| Err("trust pillar panicked".to_string())),
            t_docs
                .join()
                .unwrap_or_else(|_| Err("docs pillar panicked".to_string())),
            t_hyg
                .join()
                .unwrap_or_else(|_| Err("hygiene pillar panicked".to_string())),
        )
    });
    let missing_skills: Vec<&str> = [
        "trust-integrity",
        "dogfood-qa",
        "visual-docs",
        "zenith-long-horizon",
        "pressure-cooker",
    ]
        .into_iter()
        .filter(|s| {
            !root
                .join(".agents")
                .join("skills")
                .join(s)
                .join("SKILL.md")
                .exists()
        })
        .collect();

    let pillars = vec![
        build_arch_pillar(root_dir, arch_res),
        build_trust_pillar(root_dir, trust_res),
        build_docs_pillar(root_dir, docs_res),
        build_hygiene_pillar(root_dir, hyg_res),
        build_skills_pillar(root_dir, &missing_skills),
    ];
    let duration_ms = (started.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
    Ok(synthesize_doctor_report(
        root_dir.to_string(),
        pillars,
        duration_ms,
    ))
}

/// One-command project onboarding (`meow-joy init`): deploys canonical skills + optional scaffolds,
/// captures Day-0 external architectural baseline & tamper-evident Trust ledger, and runs `workspace_doctor`.
pub fn workspace_init(
    root_dir: &str,
    include_scaffold: bool,
    force: bool,
    state_dir: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
    use_cache: bool,
) -> Result<WorkspaceInitReport, String> {
    let started = std::time::Instant::now();
    let skills_deploy = skills_deploy(root_dir, &["all".to_string()], include_scaffold, force)?;
    let mut warnings = Vec::new();
    let arch_baseline_id = match arch_baseline(
        root_dir,
        use_cache,
        true,
        Some("init_baseline"),
        state_dir.clone(),
        cache_dir.clone(),
    ) {
        Ok(b) => Some(b.baseline_id),
        Err(e) => {
            warnings.push(format!("Arch baseline skipped: {e}"));
            None
        }
    };
    let (trust_engagement_id, trust_merkle_root) = match trust_scan(
        root_dir,
        TrustMode::FullAudit,
        &[],
        true,
        Some("init-trust"),
        state_dir.clone(),
    ) {
        Ok(t) => (Some(t.engagement_id), Some(t.merkle_root)),
        Err(e) => {
            warnings.push(format!("Trust baseline skipped: {e}"));
            (None, None)
        }
    };
    let doctor = workspace_doctor(root_dir, state_dir, cache_dir, use_cache)?;
    let duration_ms = (started.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
    Ok(WorkspaceInitReport {
        schema_version: INIT_SCHEMA_VERSION.to_string(),
        target_dir: skills_deploy.target_dir.clone(),
        skills_deploy,
        arch_baseline_id,
        trust_engagement_id,
        trust_merkle_root,
        doctor,
        warnings,
        duration_ms,
    })
}

/// Cryptographically verifies all sealed doc/visual archive bundles (`SEAL.json`, BLAKE3, Merkle root, read-only seal).
pub fn visual_verify_archive(
    root_dir: &str,
    archive_dir: Option<&Path>,
) -> Result<ArchiveVerifyReport, String> {
    verify_visual_archive(root_dir, archive_dir)
}

/// Parses a `VisualPlateSpec` array, single `VisualPlateSpec`, or `VisualPlan` JSON file.
pub fn visual_load_specs(path: &Path) -> Result<Vec<VisualPlateSpec>, String> {
    load_visual_specs_from_file(path)
}

/// Builds a reproducible workspace/subsystem/class/function architectural baseline.
pub fn arch_baseline(
    root_dir: &str,
    use_cache: bool,
    save: bool,
    custom_id: Option<&str>,
    state_dir: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
) -> Result<ArchitecturalBaseline, String> {
    let scanner = FsWorkspaceScanner::new();
    let store = FsArchBaselineStore::new(state_dir);
    if use_cache {
        let cache = BinaryDiskCache::new(cache_dir);
        ArchEngine::new(&scanner, &cache, &store).build_baseline(root_dir, true, save, custom_id)
    } else {
        let cache = NoopAnalysisCache;
        ArchEngine::new(&scanner, &cache, &store).build_baseline(root_dir, false, save, custom_id)
    }
}

/// Compares two architectural baselines (or latest saved vs current workspace).
pub fn arch_diff(
    root_dir: &str,
    before_id: Option<&str>,
    after_id: Option<&str>,
    use_cache: bool,
    state_dir: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
) -> Result<BaselineDiff, String> {
    let scanner = FsWorkspaceScanner::new();
    let store = FsArchBaselineStore::new(state_dir);
    if use_cache {
        let cache = BinaryDiskCache::new(cache_dir);
        ArchEngine::new(&scanner, &cache, &store)
            .diff_baselines(root_dir, before_id, after_id, true)
    } else {
        let cache = NoopAnalysisCache;
        ArchEngine::new(&scanner, &cache, &store)
            .diff_baselines(root_dir, before_id, after_id, false)
    }
}

/// Explains any subsystem, class, or function with evidence and explicit uncertainty.
pub fn arch_explain(
    root_dir: &str,
    query: &str,
    use_cache: bool,
    state_dir: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
) -> Result<EntityExplainAnswer, String> {
    let scanner = FsWorkspaceScanner::new();
    let store = FsArchBaselineStore::new(state_dir);
    if use_cache {
        let cache = BinaryDiskCache::new(cache_dir);
        ArchEngine::new(&scanner, &cache, &store).explain_entity(root_dir, query, true)
    } else {
        let cache = NoopAnalysisCache;
        ArchEngine::new(&scanner, &cache, &store).explain_entity(root_dir, query, false)
    }
}

/// Generates evidence-gated, analysis-only remediation proposals with impact graphs.
pub fn arch_remediate(
    root_dir: &str,
    use_cache: bool,
    state_dir: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
) -> Result<Vec<RemediationProposal>, String> {
    let scanner = FsWorkspaceScanner::new();
    let store = FsArchBaselineStore::new(state_dir);
    if use_cache {
        let cache = BinaryDiskCache::new(cache_dir);
        ArchEngine::new(&scanner, &cache, &store).propose_remediations(root_dir, true)
    } else {
        let cache = NoopAnalysisCache;
        ArchEngine::new(&scanner, &cache, &store).propose_remediations(root_dir, false)
    }
}

/// Verifies post-remediation architectural delta against a saved baseline.
pub fn arch_verify(
    root_dir: &str,
    before_id: Option<&str>,
    use_cache: bool,
    state_dir: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
) -> Result<BaselineDiff, String> {
    let scanner = FsWorkspaceScanner::new();
    let store = FsArchBaselineStore::new(state_dir);
    if use_cache {
        let cache = BinaryDiskCache::new(cache_dir);
        ArchEngine::new(&scanner, &cache, &store).verify_remediation(root_dir, before_id, true)
    } else {
        let cache = NoopAnalysisCache;
        ArchEngine::new(&scanner, &cache, &store).verify_remediation(root_dir, before_id, false)
    }
}

/// Lists saved architectural baseline snapshots for `root_dir`.
pub fn arch_list_baselines(
    root_dir: &str,
    state_dir: Option<PathBuf>,
) -> Result<Vec<String>, String> {
    let scanner = FsWorkspaceScanner::new();
    let store = FsArchBaselineStore::new(state_dir);
    let cache = NoopAnalysisCache;
    ArchEngine::new(&scanner, &cache, &store).list_baselines(root_dir)
}

/// Loads saved architectural baseline snapshots in chronological order for `root_dir`.
pub fn arch_history_baselines(
    root_dir: &str,
    state_dir: Option<PathBuf>,
) -> Result<Vec<ArchitecturalBaseline>, String> {
    let scanner = FsWorkspaceScanner::new();
    let store = FsArchBaselineStore::new(state_dir);
    ArchEngine::new(&scanner, &NoopAnalysisCache, &store).load_history(root_dir)
}

/// Records a Merkle-bound remediation decision (`approved|rejected|deferred`) for `proposal_id`.
pub fn arch_decide(
    root_dir: &str,
    proposal_id: &str,
    status: &str,
    rationale: &str,
    use_cache: bool,
    state_dir: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
) -> Result<RemediationDecision, String> {
    let scanner = FsWorkspaceScanner::new();
    let store = FsArchBaselineStore::new(state_dir);
    if use_cache {
        let cache = BinaryDiskCache::new(cache_dir);
        ArchEngine::new(&scanner, &cache, &store).record_decision(
            root_dir,
            proposal_id,
            status,
            rationale,
            true,
        )
    } else {
        let cache = NoopAnalysisCache;
        ArchEngine::new(&scanner, &cache, &store).record_decision(
            root_dir,
            proposal_id,
            status,
            rationale,
            false,
        )
    }
}

/// Returns PRESSURE-COOKER doctrine explanation for `PRESSURE`, `MAJO`, `PC-E0..E4`.
pub fn explain_pressure_doctrine(code: &str) -> Option<String> {
    crate::domain::pressure_rules::explain_pressure_doctrine(code)
}

/// Invokes `MAJO: DOWNWARD PRESSURE` (default Level 4) against `root_dir`, probing Stage 0–5 reality.
pub fn pressure_invoke(
    root_dir: &str,
    level: PressureLevel,
    custom_id: Option<&str>,
    invocation: Option<String>,
    state_dir: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
    use_cache: bool,
) -> Result<(PressureSession, TerminationGateReport), String> {
    let ws = FsWorkspaceScanner::new();
    let probe = FsPressureProbe::new();
    let store = FsPressureStore::new(state_dir);
    if use_cache {
        let cache = BinaryDiskCache::new(cache_dir);
        PressureEngine::new(&ws, &cache, &probe, &store)
            .invoke(root_dir, level, custom_id, invocation, true)
    } else {
        let cache = NoopAnalysisCache;
        PressureEngine::new(&ws, &cache, &probe, &store)
            .invoke(root_dir, level, custom_id, invocation, false)
    }
}

/// Inspects a persisted PRESSURE-COOKER session and its Section VI Termination Gate.
pub fn pressure_status(
    session_id: &str,
    state_dir: Option<PathBuf>,
) -> Result<(PressureSession, TerminationGateReport), String> {
    let ws = FsWorkspaceScanner::new();
    let cache = NoopAnalysisCache;
    let probe = FsPressureProbe::new();
    let store = FsPressureStore::new(state_dir);
    PressureEngine::new(&ws, &cache, &probe, &store).status(session_id)
}

/// Lists all persisted PRESSURE-COOKER sessions in external state storage.
pub fn pressure_list(state_dir: Option<PathBuf>) -> Result<Vec<PressureSession>, String> {
    let ws = FsWorkspaceScanner::new();
    let cache = NoopAnalysisCache;
    let probe = FsPressureProbe::new();
    let store = FsPressureStore::new(state_dir);
    PressureEngine::new(&ws, &cache, &probe, &store).list()
}

/// Stage 2: Records a concrete adversarial scenario on an active PRESSURE-COOKER session.
pub fn pressure_add_scenario(
    session_id: &str,
    req: &PressureScenarioRequest,
    state_dir: Option<PathBuf>,
) -> Result<AdversarialScenario, String> {
    let ws = FsWorkspaceScanner::new();
    let cache = NoopAnalysisCache;
    let probe = FsPressureProbe::new();
    let store = FsPressureStore::new(state_dir);
    PressureEngine::new(&ws, &cache, &probe, &store).add_scenario(session_id, req)
}

/// Stage 4: Records a Downward Pressure Tribunal perspective challenge & counterargument.
pub fn pressure_add_tribunal(
    session_id: &str,
    req: &PressureTribunalRequest,
    state_dir: Option<PathBuf>,
) -> Result<TribunalChallenge, String> {
    let ws = FsWorkspaceScanner::new();
    let cache = NoopAnalysisCache;
    let probe = FsPressureProbe::new();
    let store = FsPressureStore::new(state_dir);
    PressureEngine::new(&ws, &cache, &probe, &store).add_tribunal(session_id, req)
}

/// Stage 5: Registers a substantiated finding with full 11-field schema.
pub fn pressure_add_finding(
    session_id: &str,
    req: &PressureFindingRequest,
    state_dir: Option<PathBuf>,
) -> Result<PressureFinding, String> {
    let ws = FsWorkspaceScanner::new();
    let cache = NoopAnalysisCache;
    let probe = FsPressureProbe::new();
    let store = FsPressureStore::new(state_dir);
    PressureEngine::new(&ws, &cache, &probe, &store).add_finding(session_id, req)
}

/// Stage 5 / Principle 4: Applies mandatory disposition (`remediate|accept|defer|reject`).
pub fn pressure_dispose(
    session_id: &str,
    req: &PressureDispositionRequest,
    state_dir: Option<PathBuf>,
) -> Result<PressureFinding, String> {
    let ws = FsWorkspaceScanner::new();
    let cache = NoopAnalysisCache;
    let probe = FsPressureProbe::new();
    let store = FsPressureStore::new(state_dir);
    PressureEngine::new(&ws, &cache, &probe, &store).dispose_finding(session_id, req)
}

/// Stage 6: Independent Post-Remediation Assault (enforces `verifier != implementer` + live workspace delta).
pub fn pressure_verify(
    session_id: &str,
    req: &PressureVerifyRequest,
    state_dir: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
    use_cache: bool,
) -> Result<PostRemediationCheck, String> {
    let ws = FsWorkspaceScanner::new();
    let probe = FsPressureProbe::new();
    let store = FsPressureStore::new(state_dir);
    if use_cache {
        let cache = BinaryDiskCache::new(cache_dir);
        PressureEngine::new(&ws, &cache, &probe, &store).verify_remediation(session_id, req, true)
    } else {
        let cache = NoopAnalysisCache;
        PressureEngine::new(&ws, &cache, &probe, &store).verify_remediation(session_id, req, false)
    }
}

/// Stage 7: Recursive Pressure audit of reviewers, auditors, tools, or Pressure-Cooker itself.
pub fn pressure_recursive(
    session_id: &str,
    req: &PressureRecursiveRequest,
    state_dir: Option<PathBuf>,
) -> Result<RecursiveAuditEntry, String> {
    let ws = FsWorkspaceScanner::new();
    let cache = NoopAnalysisCache;
    let probe = FsPressureProbe::new();
    let store = FsPressureStore::new(state_dir);
    PressureEngine::new(&ws, &cache, &probe, &store).recursive_audit(session_id, req)
}

/// Stage 8: Authors explicit 8-point Quality Ceiling Determination.
pub fn pressure_set_ceiling(
    session_id: &str,
    req: &PressureCeilingRequest,
    state_dir: Option<PathBuf>,
) -> Result<QualityCeilingAnalysis, String> {
    let ws = FsWorkspaceScanner::new();
    let cache = NoopAnalysisCache;
    let probe = FsPressureProbe::new();
    let store = FsPressureStore::new(state_dir);
    PressureEngine::new(&ws, &cache, &probe, &store).set_ceiling(session_id, req)
}

/// Section VI: Evaluates all 7 Termination Conditions, BLAKE3 integrity, and Executive Verdict.
pub fn pressure_gate(
    session_id: &str,
    state_dir: Option<PathBuf>,
) -> Result<TerminationGateReport, String> {
    let ws = FsWorkspaceScanner::new();
    let cache = NoopAnalysisCache;
    let probe = FsPressureProbe::new();
    let store = FsPressureStore::new(state_dir);
    PressureEngine::new(&ws, &cache, &probe, &store).evaluate_gate(session_id)
}

/// Section VI: Concludes examination once Termination Conditions pass (or with explicit disclosure).
pub fn pressure_terminate(
    session_id: &str,
    req: &PressureTerminateRequest,
    state_dir: Option<PathBuf>,
) -> Result<(PressureSession, TerminationGateReport), String> {
    let ws = FsWorkspaceScanner::new();
    let cache = NoopAnalysisCache;
    let probe = FsPressureProbe::new();
    let store = FsPressureStore::new(state_dir);
    PressureEngine::new(&ws, &cache, &probe, &store).terminate(session_id, req)
}

/// Atomically writes a rendered 14-section PRESSURE-COOKER Final Dossier to disk.
pub fn pressure_write_dossier_file(path: &Path, content: &str) -> Result<(), String> {
    write_pressure_dossier_atomic(path, content)
}
