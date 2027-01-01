// [LAYER: UI]
//! Clap CLI argument definitions for the standalone `meow-joy` binary.

use crate::ui::pressure_cli::PressureCommand;
use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum OutputFormat {
    Text,
    Compact,
    Json,
    Sarif,
    Github,
}

#[derive(Debug, Parser)]
#[command(
    name = "meow-joy",
    version,
    about = "Standalone memory-safe Rust Joyzoning validator, TRUST & INTEGRITY security auditor, Repo Rot forensic engine, and bounded Zenith CLI",
    after_help = "QUICK WORKFLOWS:\n  meow-joy init <repo>                        One-command onboarding: deploy skills, baselines, trust ledger & doctor\n  meow-joy doctor .                           Unified 5-pillar workspace diagnostic (arch, security, docs, hygiene, skills)\n  meow-joy check . --rot --theme zenith       Architectural & Repo Rot audit\n  meow-joy trust scan . --fail-on high --save Evidence-first security scan + tamper-evident ledger\n  meow-joy trust diff . --fail-on-new         PR gate: new/regressed findings & §42 reassessment triggers\n  meow-joy trust zenith-review .              Automated 8-point §43 closure gate"
)]
pub struct Cli {
    /// Custom external cache directory (default: ~/.cache/meow-joy; never pollutes target repos)
    #[arg(long, global = true)]
    pub cache_dir: Option<PathBuf>,

    /// Disable persistent incremental disk cache
    #[arg(long, global = true, default_value_t = false)]
    pub no_cache: bool,

    /// Custom external state directory for Zenith sessions (default: ~/.local/state/meow-joy/zenith)
    #[arg(long, global = true)]
    pub state_dir: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Run a full Joyzoning architectural & Repo Rot forensic audit against any target repository
    Check {
        /// Target repository directory to audit
        #[arg(default_value = ".")]
        target: String,

        /// Enforcement theme: strict | relaxed | safety | zenith
        #[arg(long)]
        theme: Option<String>,

        /// Render the dedicated Repo Rot & Sediment forensic summary
        #[arg(long, default_value_t = false)]
        rot: bool,

        /// Block file-local rot (SPI-112/113/114/116) while keeping graph-wide rot as warnings
        #[arg(long, default_value_t = false)]
        rot_local: bool,

        /// Render the StabilityDoctor architectural hotspot & topology report
        #[arg(long, default_value_t = false)]
        doctor: bool,

        /// Comma-separated relative file paths for N-hop neighborhood-scoped audit
        #[arg(long)]
        scope: Option<String>,

        /// N-hop dependency radius around --scope files
        #[arg(long, default_value_t = 1)]
        neighborhood: usize,

        /// Output format: text | compact | json | sarif | github
        #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
        format: OutputFormat,

        /// Shorthand for --format json
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Surgically heal missing/misaligned [LAYER: <ZONE>] headers or unused JS/TS imports (SPI-112)
    Heal {
        /// Target repository directory
        #[arg(default_value = ".")]
        target: String,

        /// Stamp or align [LAYER: <ZONE>] headers
        #[arg(long, default_value_t = false)]
        headers: bool,

        /// Surgically prune unused JS/TS import bindings (SPI-112)
        #[arg(long, default_value_t = false)]
        rot: bool,

        /// Preview changes without writing to disk
        #[arg(long, default_value_t = false)]
        dry_run: bool,

        /// Output JSON
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Operate bounded self-judging Zenith convergence loops against any external target repository
    Zenith {
        #[command(subcommand)]
        action: ZenithCommand,
    },

    /// Cross-workspace Test Suite Sweeper & Semantic Consolidator (Mode A dry-run & Mode B safe apply)
    Sweep {
        #[command(subcommand)]
        action: SweepCommand,
    },

    /// Zero-unsafe workspace build-cache hygiene, nanosecond Rust target pruning & Git compaction
    Hygiene {
        #[command(subcommand)]
        action: HygieneCommand,
    },

    /// Native Documentation Sovereignty verifier ([LAYER] headers, relative links, Diátaxis hubs)
    DocsCheck {
        /// Target repository directory
        #[arg(default_value = ".")]
        target: String,

        /// Optional path to a docs.config.json manifest
        #[arg(long)]
        config: Option<PathBuf>,

        /// Output JSON
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Explain any SPI-xxx diagnostic rule or ZENITH protocol
    Explain {
        /// Diagnostic code (e.g., SPI-112, SPI-115, SPI-201, ZENITH)
        code: String,
    },

    /// Architectural Intelligence, baseline tracking, entity explainability & evidence-gated remediation
    Arch {
        #[command(subcommand)]
        action: ArchCommand,
    },

    /// Bounded v1 scoped code check for IDE inspectors & agent tools (JSON schema v1)
    SpiderCheck {
        /// Target repository directory
        #[arg(long, default_value = ".")]
        target: String,

        /// Relative workspace file paths to inspect (max 48)
        paths: Vec<String>,

        /// Enforcement theme override: strict | relaxed | safety | zenith
        #[arg(long)]
        theme: Option<String>,

        /// N-hop dependency neighborhood radius (0..3)
        #[arg(long, default_value_t = 1)]
        neighborhood: usize,

        /// Output JSON (default true for machine consumers; pass --text for compact human output)
        #[arg(long, default_value_t = false)]
        text: bool,
    },

    /// Run persistent NDJSON stdio daemon (`meow-joy/v1` protocol) backed by warm L1 hot caches
    Serve,

    /// Visual documentation planner & deterministic 16:9 SVG fallback plate renderer ("Show, Less Tell")
    Visual {
        #[command(subcommand)]
        action: VisualCommand,
    },

    /// List, inspect, or deploy canonical MEOW-JOY agent skills (`trust-integrity`, `visual-docs`, `dogfood-qa`, `zenith-long-horizon`, `pressure-cooker`)
    Skills {
        #[command(subcommand)]
        action: SkillsCommand,
    },

    /// TRUST & INTEGRITY — Zenith Assurance Architecture security scanning, ledger, verification & skill deployment
    Trust {
        #[command(subcommand)]
        action: TrustCommand,
    },

    /// PRESSURE-COOKER (HEAV3NS): `MAJO: DOWNWARD PRESSURE` adversarial examination, tribunal, remediation & 14-section dossier
    #[command(alias = "majo")]
    Pressure {
        #[command(subcommand)]
        action: PressureCommand,
    },

    /// Unified 5-pillar workspace diagnostic (Architecture/Rot, Security/Trust, Docs, Build Hygiene, Agent Skills)
    Doctor {
        #[arg(default_value = ".")]
        target: String,
        #[arg(long, default_value_t = false)]
        strict: bool,
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// One-command project onboarding: deploy modular skills + scaffolds, capture baselines & run doctor
    Init {
        #[arg(default_value = ".")]
        target: String,
        /// Skip engagement charter/handoff/CI scaffold templates
        #[arg(long, default_value_t = false)]
        no_scaffold: bool,
        /// Overwrite existing skill/scaffold files if present
        #[arg(long, default_value_t = false)]
        force: bool,
        #[arg(long, default_value_t = false)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum TrustCommand {
    /// Run an evidence-first security, supply-chain, agentic & integrity scan against any repository
    Scan {
        /// Target repository directory
        #[arg(default_value = ".")]
        target: String,

        /// Operational commission mode: full-audit | red-team | harden | deep-review | verify | workspace-hygiene | supply-chain | resilience | trust-report | continuous-assurance
        #[arg(long, default_value = "full-audit")]
        mode: String,

        /// Optional comma-separated relative path prefixes to restrict assessment scope
        #[arg(long)]
        scope: Option<String>,

        /// Persist/merge findings into external TrustLedger (~/.local/state/meow-joy/trust/)
        #[arg(long, default_value_t = false)]
        save: bool,

        /// Optional custom engagement identifier
        #[arg(long)]
        id: Option<String>,

        /// Output format: text | compact | json | sarif
        #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
        format: OutputFormat,

        /// Shorthand for --format json
        #[arg(long, default_value_t = false)]
        json: bool,

        /// Render Engineering Engagement Record Markdown directly
        #[arg(long, default_value_t = false)]
        markdown: bool,

        /// Exit non-zero if open findings meet or exceed severity: critical | high | medium | low | none
        #[arg(long, default_value = "high")]
        fail_on: String,
    },

    /// Compare current workspace against persisted external ledger (new/resolved/regressed & §42 triggers)
    Diff {
        #[arg(default_value = ".")]
        target: String,
        #[arg(long, default_value = "full-audit")]
        mode: String,
        /// Exit code 1 if new or regressed findings exist (ideal for PR gates)
        #[arg(long, default_value_t = false)]
        fail_on_new: bool,
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Run automated 8-point §43 Zenith Review closure gate (ledger integrity, owners, SoD, drift, suppressions)
    ZenithReview {
        #[arg(default_value = ".")]
        target: String,
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// List registered SEC-xxx security rules, categories, doctrines, and remediations
    Rules {
        #[arg(long)]
        category: Option<String>,
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Emit structured Engineering Record (§38), Executive Report (§39), or Sanitized Public Report (§40)
    Report {
        /// Target repository directory
        #[arg(default_value = ".")]
        target: String,

        /// Report audience: engineering | executive | public
        #[arg(long, default_value = "engineering")]
        audience: String,

        /// Commission mode for underlying scan
        #[arg(long, default_value = "full-audit")]
        mode: String,

        /// Optional file path to write the rendered Markdown report
        #[arg(long)]
        out: Option<PathBuf>,

        /// Output JSON wrapper
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Inspect persisted findings, Evidence-Based Decision Records, and verification history (No Duplicate Work)
    Ledger {
        /// Target repository directory
        #[arg(default_value = ".")]
        target: String,

        /// Output JSON
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Record verification (Levels 0-5) with Separation-of-Duties enforcement (§20-§22)
    Verify {
        /// Target repository directory
        #[arg(default_value = ".")]
        target: String,

        /// Stable finding identifier (e.g. TF-xxxxxxxxxxxx)
        #[arg(long)]
        finding: String,

        /// Verification level (0=Unverified .. 4=Independent .. 5=Operational)
        #[arg(long)]
        level: u8,

        /// Verifier identity (must differ from --implementer for Level 4+)
        #[arg(long)]
        verifier: String,

        /// Optional implementer identity to enforce §20 separation of duties
        #[arg(long)]
        implementer: Option<String>,

        /// Confirm defect was behaviorally reproduced before fix (required for Level 3+)
        #[arg(long, default_value_t = false)]
        reproduced: bool,

        /// Concrete evidence summary supporting verification
        #[arg(long)]
        evidence: String,

        /// Optional regression test reference protecting against recurrence
        #[arg(long)]
        regression_test: Option<String>,

        /// Resulting disposition: open | in-investigation | remediated | verified | accepted-risk | false-positive | contradicted
        #[arg(long, default_value = "verified")]
        disposition: String,

        /// Output JSON
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Record an Evidence-Based Decision Record (EBDR §7) bound to the workspace Merkle root
    Decide {
        /// Target repository directory
        #[arg(default_value = ".")]
        target: String,

        /// Decision identifier (e.g. DEC-001)
        #[arg(long)]
        id: String,

        /// Finding identifier (e.g. TF-xxxxxxxxxxxx)
        #[arg(long)]
        finding: String,

        /// Chosen action: remediate | isolate | configure | monitor | accept-risk | defer | remove
        #[arg(long)]
        action: String,

        /// Named owner accountable for this decision
        #[arg(long)]
        owner: String,

        /// Evidence-backed rationale
        #[arg(long)]
        rationale: String,

        /// Rejected alternative(s) (repeatable)
        #[arg(long = "rejected")]
        rejected: Vec<String>,

        /// Required validation criteria
        #[arg(long, default_value = "")]
        validation: String,

        /// Conditions triggering reassessment
        #[arg(long, default_value = "")]
        review: String,

        /// Output JSON
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Deploy the modular `trust-integrity` skill (+ optional engagement scaffolds & CI snippet) into any repository
    Deploy {
        /// Target repository directory
        #[arg(default_value = ".")]
        target: String,

        /// Skill(s) to deploy (default: trust-integrity; pass `all` for all MEOW-JOY skills)
        #[arg(long = "skill")]
        skills: Vec<String>,

        /// Also scaffold engagement charter, delegation handoff template, and CI workflow snippet
        #[arg(long, default_value_t = false)]
        scaffold: bool,

        /// Overwrite existing files if present (default preserves existing customizations)
        #[arg(long, default_value_t = false)]
        force: bool,

        /// Output JSON
        #[arg(long, default_value_t = false)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum SkillsCommand {
    /// List bundled canonical MEOW-JOY skills
    List {
        /// Output JSON
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Print the full SKILL.md (and optional references) for a bundled skill
    Show {
        #[arg(
            help = "Skill name (trust-integrity, visual-docs, dogfood-qa, zenith-long-horizon, or pressure-cooker)"
        )]
        name: String,
        #[arg(long, default_value_t = false)]
        references: bool,
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Deploy one or all bundled MEOW-JOY skills into any target repository's `.agents/skills/`
    Deploy {
        #[arg(
            help = "Skill name (trust-integrity, visual-docs, dogfood-qa, zenith-long-horizon, pressure-cooker, or all)"
        )]
        name: String,
        #[arg(default_value = ".")]
        target: String,
        #[arg(long, default_value_t = false)]
        scaffold: bool,
        #[arg(long, default_value_t = false)]
        force: bool,
        #[arg(long, default_value_t = false)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum VisualCommand {
    /// Analyze completed docs and emit grounded AI image-generation briefs + fallback SVG/Mermaid specs
    Plan {
        /// Target repository directory
        #[arg(default_value = ".")]
        target: String,

        /// Optional path to a docs.config.json manifest
        #[arg(long)]
        config: Option<PathBuf>,

        /// Output JSON
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Deterministic Tier-2 fallback: render publication-grade 16:9 SVG plates from a spec JSON or workspace
    Render {
        /// Path to a JSON file containing a `VisualPlateSpec` array or `VisualPlan` payload
        #[arg(long)]
        spec: Option<PathBuf>,

        /// Workspace target to auto-plan and render when `--spec` is omitted
        #[arg(long, default_value = ".")]
        target: String,

        /// Output directory for rendered `.svg` plates
        #[arg(long)]
        out: PathBuf,

        /// Visual theme: dark | light
        #[arg(long, default_value = "dark")]
        theme: String,

        /// Optional SemVer override stamped into SVG metadata, filenames, and VISUAL_GUIDE.md (e.g. v2.0.0)
        #[arg(long)]
        version: Option<String>,

        /// Also write a Joyzoned, version-stamped `VISUAL_GUIDE.md` linking all rendered plates
        #[arg(long, default_value_t = false)]
        guide: bool,

        /// Output JSON
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Non-destructive sweeper: archives & cryptographically seals old superseded docs/visuals (NEVER deletes)
    Sweep {
        /// Target repository directory
        #[arg(default_value = ".")]
        target: String,

        /// Separate sealed archive directory (default: <target>/.meow-joy-archive/docs-visuals)
        #[arg(long)]
        archive_dir: Option<PathBuf>,

        /// Apply archival & read-only cryptographic seal (default is dry-run preview)
        #[arg(long, default_value_t = false)]
        apply: bool,

        /// Also archive unreferenced orphan visual assets in docs/visuals/results directories
        #[arg(long, default_value_t = false)]
        include_orphans: bool,

        /// Audit reason recorded in SEAL.json
        #[arg(long, default_value = "superseded-docs-visuals-sweep")]
        reason: String,

        /// Output JSON
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Cryptographically verify every sealed doc/visual archive bundle (SEAL.json, BLAKE3, Merkle root, read-only)
    VerifyArchive {
        /// Target repository directory
        #[arg(default_value = ".")]
        target: String,

        /// Separate sealed archive directory (default: <target>/.meow-joy-archive/docs-visuals)
        #[arg(long)]
        archive_dir: Option<PathBuf>,

        /// Output JSON
        #[arg(long, default_value_t = false)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum ArchCommand {
    /// Build a reproducible workspace/subsystem/class/function architectural baseline
    Baseline {
        #[arg(default_value = ".")]
        target: String,
        /// Persist baseline snapshot to external state storage for historical comparison
        #[arg(long, default_value_t = false)]
        save: bool,
        /// Optional custom baseline ID
        #[arg(long)]
        id: Option<String>,
        /// List saved architectural baselines (alias for `arch history`)
        #[arg(long, default_value_t = false)]
        list: bool,
        #[arg(long, default_value_t = false)]
        json: bool,
    },
    /// Compare two saved baselines or latest saved baseline vs current workspace
    Diff {
        #[arg(default_value = ".")]
        target: String,
        #[arg(long)]
        before: Option<String>,
        #[arg(long)]
        after: Option<String>,
        #[arg(long, default_value_t = false)]
        json: bool,
    },
    /// Explain any subsystem, class, or function with evidence and explicit uncertainty
    Explain {
        /// Subsystem, class, or function name to explain
        query: String,
        #[arg(default_value = ".")]
        target: String,
        #[arg(long, default_value_t = false)]
        json: bool,
    },
    /// Generate evidence-gated, impact-aware remediation proposals (analysis-only by default)
    Remediate {
        #[arg(default_value = ".")]
        target: String,
        #[arg(long, default_value_t = false)]
        json: bool,
    },
    /// Verify post-remediation architectural delta against a saved baseline
    Verify {
        #[arg(default_value = ".")]
        target: String,
        #[arg(long)]
        before: Option<String>,
        #[arg(long, default_value_t = false)]
        json: bool,
    },
    /// List saved architectural baseline snapshots for a workspace
    History {
        #[arg(default_value = ".")]
        target: String,
        #[arg(long, default_value_t = false)]
        json: bool,
    },
    /// Record a Merkle-bound remediation decision (approved|rejected|deferred)
    Decide {
        #[arg(default_value = ".")]
        target: String,
        #[arg(long)]
        proposal: String,
        #[arg(long)]
        status: String,
        #[arg(long, default_value = "")]
        reason: String,
        #[arg(long, default_value_t = false)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum HygieneCommand {
    /// Non-destructive dry-run audit of reclaimable build caches, disk health, and protected paths
    Audit {
        #[arg(default_value = ".")]
        target: String,
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Reclaim stale build caches, run cohort-safe Rust target pruning, and compact loose Git objects
    Sweep {
        #[arg(default_value = ".")]
        target: String,
        /// Ignore the 30m active-build grace window and sweep all safe caches
        #[arg(long, default_value_t = false)]
        force: bool,
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Print JSON status snapshot of hygiene schedule, lifetime reclaimed bytes, and disk pressure
    Status {
        #[arg(default_value = ".")]
        target: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum SweepCommand {
    /// Mode A (Dry-Run default): Scan 1..N workspaces for test duplication, overlap, flakiness & safe consolidation
    Scan {
        /// One or more workspace directories to sweep
        #[arg(default_value = ".")]
        targets: Vec<String>,

        /// Output format: text | compact | json
        #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
        format: OutputFormat,

        /// Shorthand for --format json
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Mode B (Controlled Implementation): Apply explicitly authorized safe consolidations with atomic rollback
    Apply {
        /// Target workspace directory
        #[arg(default_value = ".")]
        target: String,

        /// Specific proposal ID(s) to consolidate (repeatable)
        #[arg(long = "proposal")]
        proposals: Vec<String>,

        /// Authorize all proposals proven `safe_to_auto_apply`
        #[arg(long, default_value_t = false)]
        apply_safe: bool,

        /// Preview consolidation without modifying any workspace files
        #[arg(long, default_value_t = false)]
        dry_run: bool,

        /// Run workspace test suite after consolidation and auto-rollback on failure
        #[arg(long, default_value_t = false)]
        verify: bool,

        /// Output JSON
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Restore all files from a previously saved sweep rollback snapshot byte-for-byte
    Rollback {
        /// Rollback snapshot identifier (e.g. snap_xxxxxxxxxxxx)
        snapshot_id: String,

        /// Output JSON
        #[arg(long, default_value_t = false)]
        json: bool,
    },

    /// Record a hash-validated rejection for a consolidation proposal in the Regression Knowledge Corpus
    Reject {
        /// Target workspace directory
        #[arg(default_value = ".")]
        target: String,

        /// Proposal ID to mark rejected
        #[arg(long)]
        proposal: String,

        /// Justification for keeping tests independent
        #[arg(long)]
        reason: String,
    },

    /// Inspect recorded consolidation decisions & rollback snapshots for a workspace
    History {
        /// Target workspace directory
        #[arg(default_value = ".")]
        target: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum ZenithCommand {
    /// Capture baseline audit and start a bounded Zenith session
    Start {
        /// Target repository directory
        #[arg(default_value = ".")]
        target: String,

        /// Session identifier (alphanumeric, `-`, `_`)
        #[arg(long)]
        id: String,

        /// Maximum bounded passes (1-8)
        #[arg(long, default_value_t = 4)]
        max_passes: usize,

        /// Minimum Pass Gravity before stopping cleanly
        #[arg(long, default_value_t = 1.0)]
        min_gravity: f64,

        /// Deep mode: require at least 2 passes before stopping on Zenith
        #[arg(long, default_value_t = false)]
        deep: bool,
    },

    /// Re-audit target repository after applying fixes and self-judge progress/regressions
    Observe {
        /// Session identifier
        id: String,

        /// Target repository directory (defaults to session's original target)
        #[arg(long)]
        target: Option<String>,

        /// Whether the project's test suite passed on this pass
        #[arg(long)]
        tests_passed: Option<bool>,

        /// Summary of changes and guarantees proven in this pass
        #[arg(long, default_value = "")]
        summary: String,
    },

    /// Inspect current status and history of a Zenith session
    Status {
        /// Session identifier
        id: String,
    },

    /// List all Zenith sessions in the external state directory
    List,

    /// Mark an active Zenith session finished
    Finish {
        /// Session identifier
        id: String,
    },
}
