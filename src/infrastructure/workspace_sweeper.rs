// [LAYER: INFRASTRUCTURE]
//! Thin agent-runtime adapter delegating workspace build-cache hygiene & Git maintenance
//! directly to `meow_joy::infrastructure::hygiene_sweeper::WorkspaceHygieneSweeper` (which
//! automatically invalidates `meow_joy::infrastructure::workspace_index` caches on reclamation).

use crate::domain::interfaces::IWorkspaceHygieneSweeper;
use crate::domain::types::workspace_hygiene::{
    HygieneSchedulePolicy, HygieneSweepMode, HygieneSweepReport,
};
use meow_joy::domain::interfaces::IWorkspaceHygieneSweeper as MeowJoyHygieneSweeperTrait;
use serde_json::Value;
use std::path::Path;

#[derive(Debug, Default, Clone)]
pub struct WorkspaceHygieneSweeper {
    inner: meow_joy::infrastructure::hygiene_sweeper::WorkspaceHygieneSweeper,
}

impl WorkspaceHygieneSweeper {
    pub fn new() -> Self {
        Self {
            inner: meow_joy::infrastructure::hygiene_sweeper::WorkspaceHygieneSweeper::new(),
        }
    }
}

impl IWorkspaceHygieneSweeper for WorkspaceHygieneSweeper {
    fn audit_workspace(
        &self,
        workspace_root: &Path,
        policy: &HygieneSchedulePolicy,
    ) -> Result<HygieneSweepReport, String> {
        self.inner.audit_workspace(workspace_root, policy)
    }

    fn sweep_workspace(
        &self,
        workspace_root: &Path,
        policy: &HygieneSchedulePolicy,
        force: bool,
        mode: HygieneSweepMode,
    ) -> Result<HygieneSweepReport, String> {
        self.inner
            .sweep_workspace(workspace_root, policy, force, mode)
    }

    fn status_snapshot(
        &self,
        workspace_root: &Path,
        policy: &HygieneSchedulePolicy,
    ) -> Result<Value, String> {
        self.inner.status_snapshot(workspace_root, policy)
    }

    fn is_sweep_due(
        &self,
        workspace_root: &Path,
        policy: &HygieneSchedulePolicy,
        current_ms: u64,
    ) -> bool {
        self.inner.is_sweep_due(workspace_root, policy, current_ms)
    }
}
