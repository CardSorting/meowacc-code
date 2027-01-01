// [LAYER: CORE]
use crate::domain::interfaces::IWorkspaceHygieneSweeper;
use crate::domain::types::workspace_hygiene::{
    HygieneSchedulePolicy, HygieneSweepMode, HygieneSweepReport,
};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::workspace_hygiene::format_bytes_human;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Core application orchestrator for automatic scheduled workspace hygiene sweeping.
/// Depends strictly on `IWorkspaceHygieneSweeper` with zero direct I/O in `src/core/`.
pub struct WorkspaceHygieneScheduler {
    policy: Mutex<HygieneSchedulePolicy>,
    sweeper: Arc<dyn IWorkspaceHygieneSweeper>,
}

impl WorkspaceHygieneScheduler {
    pub fn new(sweeper: Arc<dyn IWorkspaceHygieneSweeper>) -> Self {
        Self {
            policy: Mutex::new(HygieneSchedulePolicy::default()),
            sweeper,
        }
    }

    pub fn with_policy(
        sweeper: Arc<dyn IWorkspaceHygieneSweeper>,
        policy: HygieneSchedulePolicy,
    ) -> Self {
        Self {
            policy: Mutex::new(policy.sanitized()),
            sweeper,
        }
    }

    pub fn policy(&self) -> HygieneSchedulePolicy {
        lock_unpoison(&self.policy).clone()
    }

    pub fn set_policy(&self, policy: HygieneSchedulePolicy) -> HygieneSchedulePolicy {
        let sanitized = policy.sanitized();
        *lock_unpoison(&self.policy) = sanitized.clone();
        sanitized
    }

    pub fn set_enabled(&self, enabled: bool) -> HygieneSchedulePolicy {
        let mut p = lock_unpoison(&self.policy);
        p.enabled = enabled;
        p.clone()
    }

    pub fn set_interval_hours(&self, hours: u64) -> HygieneSchedulePolicy {
        let mut p = lock_unpoison(&self.policy);
        let next = HygieneSchedulePolicy {
            interval_secs: hours.saturating_mul(3600),
            ..p.clone()
        }
        .sanitized();
        *p = next.clone();
        next
    }

    pub fn status(&self, workspace_root: &Path) -> Result<Value, String> {
        let policy = self.policy();
        self.sweeper.status_snapshot(workspace_root, &policy)
    }

    pub fn audit(&self, workspace_root: &Path) -> Result<HygieneSweepReport, String> {
        let policy = self.policy();
        self.sweeper.audit_workspace(workspace_root, &policy)
    }

    pub fn sweep(
        &self,
        workspace_root: &Path,
        force: bool,
        mode: HygieneSweepMode,
    ) -> Result<HygieneSweepReport, String> {
        let policy = self.policy();
        self.sweeper
            .sweep_workspace(workspace_root, &policy, force, mode)
    }

    pub fn is_due(&self, workspace_root: &Path, current_ms: u64) -> bool {
        let policy = self.policy();
        self.sweeper
            .is_sweep_due(workspace_root, &policy, current_ms)
    }

    pub fn maybe_run_scheduled(
        &self,
        workspace_root: &Path,
        workspace_idle: bool,
    ) -> Option<Result<HygieneSweepReport, String>> {
        if !workspace_idle {
            return None;
        }
        if !self.is_due(workspace_root, now_ms()) {
            return None;
        }
        Some(self.sweep(workspace_root, false, HygieneSweepMode::Scheduled))
    }

    pub fn handle_slash_command(
        &self,
        workspace_root: &Path,
        arg: &str,
        reconcile_cas: impl FnOnce() -> bool,
    ) -> String {
        let trimmed = arg.trim();
        let mut parts = trimmed.split_whitespace();
        let sub = parts.next().unwrap_or("status").to_ascii_lowercase();
        let rest: Vec<&str> = parts.collect();
        match sub.as_str() {
            "status" | "" => {
                let status = self.status(workspace_root);
                let audit = self.audit(workspace_root);
                match (status, audit) {
                    (Ok(st), Ok(rep)) => {
                        let enabled = st["enabled"].as_bool().unwrap_or(true);
                        let interval_h = self.policy().interval_secs / 3600;
                        let total_saved = st["totalReclaimedBytes"].as_u64().unwrap_or(0);
                        format!(
                            "Auto-Sweeper: {} (every {}h, lifetime reclaimed: {})\n{}\n\nTip: Run `/sweep now` to clean stale caches, `/sweep now --force` to ignore the 30m build grace window, or `/sweep off` to pause.",
                            if enabled { "ENABLED" } else { "PAUSED" },
                            interval_h.max(1),
                            format_bytes_human(total_saved),
                            rep.format_human_report()
                        )
                    }
                    (Err(e), _) | (_, Err(e)) => format!("Workspace hygiene status error: {e}"),
                }
            }
            "audit" | "dry-run" | "dryrun" | "check" => match self.audit(workspace_root) {
                Ok(rep) => rep.format_human_report(),
                Err(e) => format!("Workspace hygiene audit error: {e}"),
            },
            "now" | "run" | "clean" | "force" => {
                let force = sub == "force"
                    || rest
                        .iter()
                        .any(|t| matches!(*t, "--force" | "force" | "-f"));
                match self.sweep(workspace_root, force, HygieneSweepMode::Manual) {
                    Ok(mut rep) => {
                        rep.cas_reconciled = reconcile_cas();
                        rep.format_human_report()
                    }
                    Err(e) => format!("Workspace hygiene sweep error: {e}"),
                }
            }
            "on" | "enable" => {
                let p = self.set_enabled(true);
                format!(
                    "Workspace Auto-Sweeper ENABLED (interval: every {}h, threshold: {}).",
                    (p.interval_secs / 3600).max(1),
                    format_bytes_human(p.reclaim_threshold_bytes)
                )
            }
            "off" | "disable" | "pause" => {
                self.set_enabled(false);
                "Workspace Auto-Sweeper PAUSED for this session. Run `/sweep on` to re-enable."
                    .to_string()
            }
            "interval" => {
                if let Some(raw_h) = rest.first().and_then(|s| s.parse::<u64>().ok()) {
                    let p = self.set_interval_hours(raw_h.max(1));
                    format!(
                        "Workspace Auto-Sweeper interval set to every {} hour(s).",
                        (p.interval_secs / 3600).max(1)
                    )
                } else {
                    "Usage: /sweep interval <hours> (e.g., /sweep interval 6)".to_string()
                }
            }
            "protect" => {
                if let Some(raw_path) = rest.first() {
                    let mut p = self.policy();
                    p.protected_paths.push((*raw_path).to_string());
                    let updated = self.set_policy(p);
                    format!(
                        "Protected paths updated ({} active): {:?}",
                        updated.protected_paths.len(),
                        updated.protected_paths
                    )
                } else {
                    let p = self.policy();
                    format!("Protected paths: {:?}", p.protected_paths)
                }
            }
            _ => "Usage: /sweep [status | audit | now [--force] | on | off | interval <hours> | protect <path>]"
                .to_string(),
        }
    }
}

/// Dispatches the built-in `workspace_hygiene` agent tool via `IWorkspaceHygieneSweeper`.
pub fn dispatch_workspace_hygiene_tool(
    args: &serde_json::Map<String, Value>,
    cwd: &Path,
    sweeper: &dyn IWorkspaceHygieneSweeper,
    policy: &HygieneSchedulePolicy,
) -> Result<(Value, bool), String> {
    let action = args
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("audit")
        .trim()
        .to_ascii_lowercase();
    let force = args.get("force").and_then(Value::as_bool).unwrap_or(false);
    match action.as_str() {
        "status" => {
            let st = sweeper.status_snapshot(cwd, policy)?;
            Ok((st, false))
        }
        "audit" | "dry_run" | "dry-run" => {
            let rep = sweeper.audit_workspace(cwd, policy)?;
            Ok((
                json!({
                    "report": rep,
                    "text": rep.format_human_report()
                }),
                false,
            ))
        }
        "sweep" | "clean" | "run" => {
            let rep = sweeper.sweep_workspace(cwd, policy, force, HygieneSweepMode::Manual)?;
            Ok((
                json!({
                    "report": rep,
                    "text": rep.format_human_report()
                }),
                false,
            ))
        }
        other => Err(format!(
            "Unsupported workspace_hygiene action '{other}'. Use 'status', 'audit', or 'sweep'."
        )),
    }
}
