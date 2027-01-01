// [LAYER: DOMAIN]
//! Bounded retention policy and deterministic audit/sweep report types for the
//! Computer-Use Session & Screenshot Sweeper (`CuaMediaSweeper`).
//! Prevents CUA screenshots, FFmpeg keyframes/contact-sheets, completed CUA VODs,
//! crash temp files, and stale CUA session scopes from accumulating unboundedly on disk.

use serde::{Deserialize, Serialize};

/// Default per-workspace screenshot retention cap (latest N images).
pub const DEFAULT_MAX_CUA_SCREENSHOTS_PER_WORKSPACE: usize = 16;
/// Default per-workspace CUA media byte ceiling (32 MiB).
pub const DEFAULT_MAX_CUA_MEDIA_BYTES_PER_WORKSPACE: u64 = 32 * 1024 * 1024;
/// Default global cross-workspace CUA media byte ceiling (128 MiB).
pub const DEFAULT_MAX_GLOBAL_CUA_MEDIA_BYTES: u64 = 128 * 1024 * 1024;
/// Default TTL for transient CUA screenshots / keyframes (24 hours).
pub const DEFAULT_CUA_SCREENSHOT_TTL_MS: u64 = 24 * 60 * 60 * 1_000;
/// Active-capture grace window protecting screenshots captured within the last 5 minutes unless `force == true`.
pub const DEFAULT_ACTIVE_CAPTURE_GRACE_MS: u64 = 5 * 60 * 1_000;
/// Default per-workspace CUA VOD session count cap.
pub const DEFAULT_MAX_CUA_VOD_SESSIONS_PER_WORKSPACE: usize = 8;
/// Default per-workspace CUA VOD byte ceiling (64 MiB).
pub const DEFAULT_MAX_CUA_VOD_BYTES_PER_WORKSPACE: u64 = 64 * 1024 * 1024;
/// Default retained CUA session bridge scopes per workspace (`cua_session_bridge.jsonb`).
pub const DEFAULT_MAX_PERSISTED_CUA_SCOPES: usize = 24;
/// Default minimum age before an un-origined legacy temp workspace/CAS bucket can be GC'd (24 hours).
pub const DEFAULT_ORPHAN_WORKSPACE_MIN_AGE_MS: u64 = 24 * 60 * 60 * 1_000;

/// Configurable retention bounds governing workspace and global CUA screenshot/session sweeps.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuaMediaSweepPolicy {
    pub max_screenshots_per_workspace: usize,
    pub max_media_bytes_per_workspace: u64,
    pub max_global_media_bytes: u64,
    pub screenshot_ttl_ms: u64,
    pub active_capture_grace_ms: u64,
    pub max_vod_sessions_per_workspace: usize,
    pub max_vod_bytes_per_workspace: u64,
    pub max_persisted_cua_scopes: usize,
    pub orphan_workspace_min_age_ms: u64,
    pub clear_ephemeral_captures: bool,
    pub prune_stale_sessions: bool,
    pub prune_empty_media_dirs: bool,
    pub prune_orphaned_workspaces: bool,
    pub dry_run: bool,
    pub force: bool,
}

impl Default for CuaMediaSweepPolicy {
    fn default() -> Self {
        Self {
            max_screenshots_per_workspace: DEFAULT_MAX_CUA_SCREENSHOTS_PER_WORKSPACE,
            max_media_bytes_per_workspace: DEFAULT_MAX_CUA_MEDIA_BYTES_PER_WORKSPACE,
            max_global_media_bytes: DEFAULT_MAX_GLOBAL_CUA_MEDIA_BYTES,
            screenshot_ttl_ms: DEFAULT_CUA_SCREENSHOT_TTL_MS,
            active_capture_grace_ms: DEFAULT_ACTIVE_CAPTURE_GRACE_MS,
            max_vod_sessions_per_workspace: DEFAULT_MAX_CUA_VOD_SESSIONS_PER_WORKSPACE,
            max_vod_bytes_per_workspace: DEFAULT_MAX_CUA_VOD_BYTES_PER_WORKSPACE,
            max_persisted_cua_scopes: DEFAULT_MAX_PERSISTED_CUA_SCOPES,
            orphan_workspace_min_age_ms: DEFAULT_ORPHAN_WORKSPACE_MIN_AGE_MS,
            clear_ephemeral_captures: false,
            prune_stale_sessions: true,
            prune_empty_media_dirs: true,
            prune_orphaned_workspaces: false,
            dry_run: false,
            force: false,
        }
    }
}

/// Deterministic summary emitted by a CUA screenshot & session sweep (or dry-run audit).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuaMediaSweepReport {
    pub scope: String,
    pub dry_run: bool,
    pub workspaces_scanned: usize,
    pub screenshots_scanned: usize,
    pub screenshots_deleted: usize,
    pub ephemeral_ring_captures_deleted: usize,
    pub vod_sessions_deleted: usize,
    pub temp_files_deleted: usize,
    pub empty_dirs_removed: usize,
    pub orphaned_workspaces_removed: usize,
    pub stale_cua_scopes_pruned: usize,
    pub bytes_before: u64,
    pub bytes_freed: u64,
    pub bytes_after: u64,
    pub protected_active_items: usize,
    pub elapsed_ms: u64,
}
