// [LAYER: INFRASTRUCTURE]
//! Thin compatibility re-export adapter over `meow-joy`'s zero-`unsafe` hygiene operations.

#[cfg(test)]
pub use meow_joy::infrastructure::hygiene_ops::resolve_git_dir;

#[cfg(test)]
pub use meow_joy::domain::hygiene_models::HygieneLedgerState;
#[cfg(test)]
pub use meow_joy::infrastructure::hygiene_ops::{
    is_git_index_locked, probe_git_objects, remove_confined_target, run_command_with_timeout,
    try_acquire_build_dir_locks,
};

#[cfg(test)]
pub fn load_hygiene_ledger(workspace_root: &std::path::Path) -> HygieneLedgerState {
    meow_joy::infrastructure::hygiene_ops::load_hygiene_ledger(workspace_root, None)
}

#[cfg(test)]
pub fn save_hygiene_ledger(
    workspace_root: &std::path::Path,
    state: &HygieneLedgerState,
) -> Result<(), String> {
    meow_joy::infrastructure::hygiene_ops::save_hygiene_ledger(workspace_root, None, state)
}
