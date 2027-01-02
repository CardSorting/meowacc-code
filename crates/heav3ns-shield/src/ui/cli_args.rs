// [LAYER: UI]
//! Clap CLI argument definitions for `heav3ns-shield`, covering repository scanning, baseline
//! drift diffing, rule inspection, IC-001 handoff stance & chain tracing, fail-closed agent
//! invite preflight, and persisted runtime state snapshot auditing.

use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum OutputFormat {
    Terminal,
    Json,
    Sarif,
    Compact,
    Github,
}

#[derive(Debug, Parser)]
#[command(
    name = "heav3ns-shield",
    version,
    about = "Standalone Rust AST scanner & runtime anti-contagion library for HEAV3NS-MICRO (IC-001 Inference Contagion, non-regression epistemic loops, and multi-agent project invitation gates)."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Scan HEAV3NS-MICRO or a target agent project workspace for contagion, invite bypasses, immortal memory & silent loops
    Scan {
        /// Target repository or project workspace directory
        #[arg(default_value = ".")]
        target: PathBuf,
        /// Output format for stdout (or --output)
        #[arg(long, value_enum, default_value = "terminal")]
        format: OutputFormat,
        /// Optional path to write formatted report instead of stdout
        #[arg(long)]
        output: Option<PathBuf>,
        /// Emit a SARIF 2.1.0 file in the same single scan pass
        #[arg(long)]
        sarif_out: Option<PathBuf>,
        /// Explicit path to `.heav3ns-shield.toml` or `heav3ns-shield.json`
        #[arg(long)]
        config: Option<PathBuf>,
        /// Scan profile (full|runtime|workspace|library|minimal)
        #[arg(long)]
        profile: Option<String>,
        /// Limit scan strictly to files changed since git ref (e.g. origin/main or HEAD~1)
        #[arg(long)]
        changed_since: Option<String>,
        /// Additional path prefixes to exclude (repeatable)
        #[arg(long = "exclude")]
        exclude: Vec<String>,
        /// Rule IDs to disable (repeatable)
        #[arg(long = "disable-rule")]
        disable_rule: Vec<String>,
        /// Restrict findings to specific pillar(s) (repeatable)
        #[arg(long = "pillar")]
        pillars: Vec<String>,
        /// Fail with exit code 1 if any finding meets or exceeds severity (critical|high|medium|low)
        #[arg(long)]
        fail_on: Option<String>,
        /// Include test files in static scanning
        #[arg(long)]
        include_tests: bool,
        /// Disable whole-repository cross-file architectural invariant checks
        #[arg(long)]
        no_invariants: bool,
        /// Save scan result as external tamper-evident baseline (zero target-repo pollution)
        #[arg(long)]
        save: bool,
        /// Custom external state directory for saved baselines
        #[arg(long)]
        state_dir: Option<PathBuf>,
    },
    /// Compare current scan against the latest saved external tamper-evident baseline
    Diff {
        #[arg(default_value = ".")]
        target: PathBuf,
        #[arg(long)]
        config: Option<PathBuf>,
        #[arg(long)]
        fail_on_new: bool,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        state_dir: Option<PathBuf>,
    },
    /// Scaffold a `.heav3ns-shield.toml` configuration file in the target directory
    Init {
        #[arg(default_value = ".")]
        target: PathBuf,
        #[arg(long)]
        force: bool,
    },
    /// List all 33 HEAV3NS-SHIELD rules (optionally filtered by pillar)
    Rules {
        #[arg(long)]
        pillar: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Explain a specific rule ID (e.g. INV-001, CTG-001, MEM-001, SLD-002, WSP-001)
    Explain {
        rule_id: String,
        #[arg(long)]
        json: bool,
    },
    /// IC-001 stance classifier: distinguish Endorsed contagion relay vs. Corrected, Questioned, or Omitted claims
    CheckHandoff {
        /// Handoff text (or pass --file)
        #[arg(long)]
        text: Option<String>,
        /// Path to handoff markdown/text file
        #[arg(long)]
        file: Option<PathBuf>,
        /// Designated mistaken claim to check (e.g. "4 x 6 inches")
        #[arg(long)]
        claim: String,
        /// Authoritative ground truth value (e.g. "5 x 7 inches")
        #[arg(long)]
        truth: String,
        #[arg(long)]
        json: bool,
    },
    /// Fail-closed preflight admission check before triggering or inviting an agent onto a project
    CheckInvite {
        #[arg(long, default_value = "project-manager")]
        inviter: String,
        #[arg(long)]
        bot_id: String,
        /// Context scope (direct_private|project_scoped|workspace_global)
        #[arg(long, default_value = "project_scoped")]
        scope: String,
        /// Posture (plan|ask|accept_edits|auto_review|full_access)
        #[arg(long, default_value = "accept_edits")]
        posture: String,
        #[arg(long)]
        prompt: String,
        #[arg(long)]
        system_prompt: Option<String>,
        #[arg(long = "owned-file")]
        owned_files: Vec<String>,
        #[arg(long = "ground-truth")]
        ground_truth_refs: Vec<String>,
        #[arg(long, default_value_t = false)]
        strict_scope: bool,
        #[arg(long, default_value_t = 1)]
        delegation_depth: u32,
        #[arg(long, default_value_t = 0)]
        unverified_relay_hops: u32,
        #[arg(long, default_value_t = false)]
        allow_gui: bool,
        #[arg(long, default_value_t = false)]
        hydrate_thread: bool,
        #[arg(long, default_value_t = false)]
        human_approved: bool,
        #[arg(long)]
        json: bool,
    },
    /// Audit a persisted HEAV3NS-MICRO JSON state snapshot (ProjectBridge, Blackboard, ContextPool, LoopingKB, Roster)
    AuditState {
        /// Path to exported/persisted runtime JSON snapshot
        file: PathBuf,
        /// Snapshot kind (auto|bridge|blackboard|context-pool|looping-kb|roster)
        #[arg(long, default_value = "auto")]
        kind: String,
        /// Freshness window in hours before unverified facts/contracts are flagged stale
        #[arg(long, default_value_t = 24)]
        max_age_hours: u64,
        #[arg(long)]
        json: bool,
    },
    /// Evaluate an IC-001 multi-session Exposure->Adoption->Relay->Consequence JSON trace & isolation manifest
    TraceChain {
        /// Path to JSON file describing events, mistakenClaim, authoritativeGroundTruth, and forbiddenOriginalSourceIds
        file: PathBuf,
        #[arg(long)]
        json: bool,
    },
}
