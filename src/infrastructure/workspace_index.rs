// [LAYER: INFRASTRUCTURE]
//! Thin adapter over `meow-joy::infrastructure::workspace_index`, bridging `HEAV3NS-MICRO`'s
//! `CancellationToken` to `meow-joy`'s runtime-agnostic cooperative cancellation closure.

use crate::domain::types::runtime::CancellationToken;
pub use meow_joy::infrastructure::workspace_index::{
    invalidate_all_workspace_caches, invalidate_file_content_path,
    invalidate_workspace_index_for_path, is_workspace_contents_fresh_on_disk,
    is_workspace_index_fresh_if_cached, is_workspace_index_fresh_on_disk, read_text_cached_bounded,
    workspace_index_telemetry, IndexedFileEntry, WorkspaceFileIndex,
};
use std::path::Path;
use std::sync::Arc;

/// Returns a kernel-mtime-verified, `.gitignore`-aware, single-flight-built in-memory file index for `root`.
pub fn get_or_build_workspace_index(
    root: &Path,
    cancel: Option<&CancellationToken>,
) -> (Arc<WorkspaceFileIndex>, bool) {
    meow_joy::infrastructure::workspace_index::get_or_build_workspace_index_with_cancel(root, || {
        cancel.is_some_and(CancellationToken::is_cancelled)
    })
}
