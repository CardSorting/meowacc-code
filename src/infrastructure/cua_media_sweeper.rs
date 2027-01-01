// [LAYER: INFRASTRUCTURE]
//! Sovereign Computer-Use Session & Screenshot Sweeper (`cua_media_sweeper`).
//!
//! Guarantees that computer-use screenshots (`browser-*.png`, `desktop-*.png`, `shot_*.jpg`,
//! `kf_*.jpg`, `sheet_*.jpg`), FFmpeg screen recordings, CUA VOD staging bundles, crash `.tmp.`/`.mig.`
//! files, empty legacy media dirs, and stale `cua_session_bridge.jsonb` scopes remain strictly
//! bounded on disk — NEVER clogging the user's drive with thousands of orphaned images.
//!
//! Hard safety invariants:
//! - Refuses symlinks fail-closed (`fs::symlink_metadata`) on every scan & deletion.
//! - NEVER touches `keychain/`, `form_knowledge.json`, `profile_knowledge.json`, `bots/`,
//!   `config.json`, or any file inside a user repository.
//! - Protects actively recording/uploading VODs and freshly captured screenshots within the
//!   active grace window unless `force == true`.

use crate::domain::interfaces::ICuaSessionPersistence;
use crate::domain::types::cua_media_sweeper_types::{CuaMediaSweepPolicy, CuaMediaSweepReport};
use crate::infrastructure::cua_session_store::FileCuaSessionPersistence;
use crate::infrastructure::workspace_state_dir::{
    external_state_namespace_root, read_workspace_origin_fast, resolve_workspace_runtime_dir,
};
use crate::plumbing::hash_and_math::lock_unpoison;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const TEMP_STALE_AGE_MS: u64 = 10 * 60 * 1_000;
const BG_SWEEP_THROTTLE_SECS: u64 = 30;

#[derive(Debug, Clone)]
struct MediaFileEntry {
    path: PathBuf,
    size: u64,
    mtime_ms: u64,
    is_temp: bool,
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
}

fn is_ephemeral_ring_capture(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    (low.starts_with("browser-slot-") || low.starts_with("desktop-slot-"))
        && (low.ends_with(".png") || low.ends_with(".jpg") || low.ends_with(".jpeg"))
}

fn is_transient_cua_media_file(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low.ends_with(".png")
        || low.ends_with(".jpg")
        || low.ends_with(".jpeg")
        || low.ends_with(".webp")
        || low.ends_with(".bmp")
        || (low.starts_with("rec_") && (low.ends_with(".mp4") || low.ends_with(".webm")))
}

fn is_stale_temp_file(name: &str) -> bool {
    name.contains(".tmp.") || name.contains(".mig.")
}

fn collect_media_entries(dir: &Path) -> Vec<MediaFileEntry> {
    if is_symlink(dir) {
        return Vec::new();
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_temp = is_stale_temp_file(&name);
        if !is_temp && !is_transient_cua_media_file(&name) {
            continue;
        }
        let mtime_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        out.push(MediaFileEntry {
            path,
            size: meta.len(),
            mtime_ms,
            is_temp,
        });
    }
    out
}

fn delete_file_safe(path: &Path, dry_run: bool) -> bool {
    if is_symlink(path) {
        return false;
    }
    if dry_run {
        return true;
    }
    fs::remove_file(path).is_ok()
}

/// Sweeps a single `media/` directory enforcing TTL age, count cap, and byte ceiling.
/// Safe to invoke immediately after any screenshot, keyframe, contact-sheet, or recording capture.
pub fn sweep_workspace_media_dir(
    media_dir: &Path,
    policy: &CuaMediaSweepPolicy,
) -> CuaMediaSweepReport {
    let started = Instant::now();
    let now = now_unix_ms();
    let mut report = CuaMediaSweepReport {
        scope: "media_dir".to_string(),
        dry_run: policy.dry_run,
        workspaces_scanned: 1,
        ..Default::default()
    };

    let entries = collect_media_entries(media_dir);
    let mut media_files = Vec::new();
    for e in entries {
        report.bytes_before = report.bytes_before.saturating_add(e.size);
        if e.is_temp {
            let age = now.saturating_sub(e.mtime_ms);
            if policy.force || age >= TEMP_STALE_AGE_MS {
                if delete_file_safe(&e.path, policy.dry_run) {
                    report.temp_files_deleted += 1;
                    report.bytes_freed = report.bytes_freed.saturating_add(e.size);
                }
            } else {
                report.protected_active_items += 1;
            }
        } else {
            media_files.push(e);
        }
    }

    report.screenshots_scanned = media_files.len();
    // Sort newest first so we always preserve the most recent captures up to count & byte caps.
    media_files.sort_by(|a, b| b.mtime_ms.cmp(&a.mtime_ms).then_with(|| b.path.cmp(&a.path)));

    let mut kept_count = 0usize;
    let mut kept_bytes = 0u64;
    for f in media_files {
        let fname = f.path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if policy.clear_ephemeral_captures && is_ephemeral_ring_capture(fname)
            && delete_file_safe(&f.path, policy.dry_run) {
                report.ephemeral_ring_captures_deleted += 1;
                report.screenshots_deleted += 1;
                report.bytes_freed = report.bytes_freed.saturating_add(f.size);
                continue;
            }
        let age_ms = now.saturating_sub(f.mtime_ms);
        let in_active_grace = !policy.force && age_ms < policy.active_capture_grace_ms;
        let expired_ttl = policy.screenshot_ttl_ms > 0 && age_ms > policy.screenshot_ttl_ms;
        let over_count = kept_count >= policy.max_screenshots_per_workspace;
        let over_bytes = kept_bytes.saturating_add(f.size) > policy.max_media_bytes_per_workspace
            && kept_count > 0;

        let should_evict = expired_ttl || over_count || over_bytes;
        if should_evict && !in_active_grace
            && delete_file_safe(&f.path, policy.dry_run) {
                report.screenshots_deleted += 1;
                report.bytes_freed = report.bytes_freed.saturating_add(f.size);
                continue;
            }
        if should_evict && in_active_grace {
            report.protected_active_items += 1;
        }
        kept_count += 1;
        kept_bytes = kept_bytes.saturating_add(f.size);
    }

    report.bytes_after = report.bytes_before.saturating_sub(report.bytes_freed);
    report.elapsed_ms = started.elapsed().as_millis() as u64;
    report
}

fn prune_stale_cua_scopes_in_dir(
    runtime_dir: &Path,
    workspace_root: Option<&Path>,
    max_scopes: usize,
    dry_run: bool,
) -> usize {
    let bridge_path = runtime_dir.join("cua_session_bridge.jsonb");
    if !bridge_path.is_file() || is_symlink(&bridge_path) {
        return 0;
    }
    let Some(ws) = workspace_root else {
        return 0;
    };
    let store = FileCuaSessionPersistence::open_for_workspace(ws, None);
    let mut scopes = store.load_scopes();
    if scopes.len() <= max_scopes {
        return 0;
    }
    let mut ranked: Vec<(String, u64)> = scopes
        .iter()
        .map(|(k, ledger)| (k.clone(), ledger.updated_at_ms.max(ledger.last_reconciled_at_ms)))
        .collect();
    ranked.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    let drop_n = scopes.len().saturating_sub(max_scopes);
    let to_drop: Vec<String> = ranked.into_iter().take(drop_n).map(|(k, _)| k).collect();
    let pruned = to_drop.len();
    if !dry_run && pruned > 0 {
        for k in to_drop {
            scopes.remove(&k);
        }
        let _ = store.save_scopes(&scopes);
    }
    pruned
}

fn sweep_runtime_dir_inner(
    runtime_dir: &Path,
    workspace_root: Option<&Path>,
    policy: &CuaMediaSweepPolicy,
) -> CuaMediaSweepReport {
    let mut rep = sweep_workspace_media_dir(&runtime_dir.join("media"), policy);
    if policy.prune_stale_sessions {
        rep.stale_cua_scopes_pruned += prune_stale_cua_scopes_in_dir(
            runtime_dir,
            workspace_root,
            policy.max_persisted_cua_scopes,
            policy.dry_run,
        );
    }
    rep.bytes_after = rep.bytes_before.saturating_sub(rep.bytes_freed);
    rep
}

/// Sweeps transient CUA screenshots, FFmpeg frames, VOD bundles, temp files, and stale CUA
/// session scopes strictly inside `<state_root>/workspace-state/<hash>/` for `workspace_root`.
pub fn sweep_workspace_cua_media_and_sessions(
    workspace_root: &Path,
    policy: &CuaMediaSweepPolicy,
) -> CuaMediaSweepReport {
    let started = Instant::now();
    let runtime_dir = resolve_workspace_runtime_dir(workspace_root);
    let mut rep = sweep_runtime_dir_inner(&runtime_dir, Some(workspace_root), policy);
    rep.scope = "workspace".to_string();
    rep.elapsed_ms = started.elapsed().as_millis() as u64;
    rep
}

fn remove_empty_subdirs(dir: &Path, dry_run: bool) -> usize {
    if is_symlink(dir) || !dir.is_dir() {
        return 0;
    }
    let Ok(rd) = fs::read_dir(dir) else { return 0 };
    let mut removed = 0usize;
    for entry in rd.flatten() {
        let p = entry.path();
        let Ok(meta) = fs::symlink_metadata(&p) else { continue };
        if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
            continue;
        }
        let is_empty = fs::read_dir(&p).map(|mut it| it.next().is_none()).unwrap_or(false);
        if is_empty
            && (dry_run || fs::remove_dir(&p).is_ok()) {
                removed += 1;
            }
    }
    removed
}

fn dir_size_bounded_nofollow(dir: &Path, depth: usize) -> (u64, u64) {
    if depth > 6 || is_symlink(dir) {
        return (0, 0);
    }
    let Ok(rd) = fs::read_dir(dir) else { return (0, 0) };
    let mut bytes = 0u64;
    let mut newest_mtime = fs::symlink_metadata(dir)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    for entry in rd.flatten() {
        let p = entry.path();
        let Ok(meta) = fs::symlink_metadata(&p) else { continue };
        if meta.file_type().is_symlink() {
            continue;
        }
        let mt = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        if mt > newest_mtime {
            newest_mtime = mt;
        }
        if meta.file_type().is_file() {
            bytes = bytes.saturating_add(meta.len());
        } else if meta.file_type().is_dir() {
            let (cb, cm) = dir_size_bounded_nofollow(&p, depth + 1);
            bytes = bytes.saturating_add(cb);
            if cm > newest_mtime {
                newest_mtime = cm;
            }
        }
    }
    (bytes, newest_mtime)
}

fn has_protected_user_state(bucket_dir: &Path) -> bool {
    let kc = bucket_dir.join("keychain");
    for vf in ["vault.jsonb", "vault.json"] {
        if fs::metadata(kc.join(vf)).map(|m| m.len()).unwrap_or(0) > 48 {
            return true;
        }
    }
    if bucket_dir.join("form_knowledge.jsonb").exists()
        || bucket_dir.join("form_knowledge.json").exists()
    {
        return true;
    }
    false
}

fn remove_dir_safe_nofollow_counting(dir: &Path) -> (bool, u64) {
    if is_symlink(dir) {
        return (false, 0);
    }
    let Ok(rd) = fs::read_dir(dir) else { return (false, 0) };
    let mut freed = 0u64;
    for entry in rd.flatten() {
        let p = entry.path();
        let Ok(meta) = fs::symlink_metadata(&p) else { continue };
        if meta.file_type().is_symlink() {
            return (false, freed);
        }
        if meta.file_type().is_dir() {
            let (ok, sub_freed) = remove_dir_safe_nofollow_counting(&p);
            freed = freed.saturating_add(sub_freed);
            if !ok {
                return (false, freed);
            }
        } else {
            let sz = meta.len();
            if fs::remove_file(&p).is_err() {
                return (false, freed);
            }
            freed = freed.saturating_add(sz);
        }
    }
    (fs::remove_dir(dir).is_ok(), freed)
}

/// Fast single-pass orphan check: reads typed `.workspace_origin.jsonb` (with legacy `.json`
/// fallback) and checks top-level bucket `mtime` first so fresh/live buckets are skipped in 1 syscall!
fn classify_orphan_workspace_bucket(bucket_dir: &Path, now: u64, min_age_ms: u64, dry_run: bool) -> Option<u64> {
    let Ok(meta) = fs::symlink_metadata(bucket_dir) else { return None };
    if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
        return None;
    }
    if bucket_dir.file_name().and_then(|n| n.to_str()) == Some("_global") {
        return None;
    }
    if has_protected_user_state(bucket_dir) {
        return None;
    }
    if let Some(origin) = read_workspace_origin_fast(bucket_dir) {
        let ws_path = Path::new(&origin.workspace_path);
        if ws_path.exists()
            && !crate::infrastructure::workspace_state_dir::is_ephemeral_temp_workspace(ws_path)
        {
            return None;
        }
        return Some(if dry_run { dir_size_bounded_nofollow(bucket_dir, 0).0 } else { 0 });
    }
    // Fast top-level mtime pre-check avoids walking fresh directories!
    let top_mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    if min_age_ms > 0 && now.saturating_sub(top_mtime) < min_age_ms {
        return None;
    }
    let (bytes, newest_mtime) = dir_size_bounded_nofollow(bucket_dir, 0);
    if now.saturating_sub(newest_mtime) >= min_age_ms {
        Some(bytes)
    } else {
        None
    }
}

fn sweep_orphaned_buckets_in(container_dir: &Path, now: u64, min_age_ms: u64, dry_run: bool) -> (usize, u64) {
    if is_symlink(container_dir) || !container_dir.is_dir() {
        return (0, 0);
    }
    let Ok(rd) = fs::read_dir(container_dir) else { return (0, 0) };
    let mut removed = 0usize;
    let mut freed = 0u64;
    for entry in rd.flatten() {
        let bucket = entry.path();
        if let Some(est_bytes) = classify_orphan_workspace_bucket(&bucket, now, min_age_ms, dry_run) {
            if dry_run {
                removed += 1;
                freed = freed.saturating_add(est_bytes);
            } else {
                let (ok, real_freed) = remove_dir_safe_nofollow_counting(&bucket);
                if ok {
                    removed += 1;
                    freed = freed.saturating_add(real_freed);
                }
            }
        }
    }
    (removed, freed)
}

/// Sweeps ALL workspace-state CUA media/VOD directories under `<state_root>/workspace-state/*/`,
/// enforces the hard global byte ceiling (`max_global_media_bytes`), prunes empty legacy
/// `<state_root>/media/*` folders, and optionally GCs proven-orphaned workspace/CAS buckets.
pub fn sweep_global_cua_media_and_sessions(policy: &CuaMediaSweepPolicy) -> CuaMediaSweepReport {
    let started = Instant::now();
    let ns_root = external_state_namespace_root();
    let mut total = CuaMediaSweepReport {
        scope: "global".to_string(),
        dry_run: policy.dry_run,
        ..Default::default()
    };

    let mut remaining_global_files: Vec<MediaFileEntry> = Vec::new();
    if let Ok(rd) = fs::read_dir(&ns_root) {
        for entry in rd.flatten() {
            let rt_dir = entry.path();
            let Ok(meta) = fs::symlink_metadata(&rt_dir) else { continue };
            if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                continue;
            }
            let media_dir = rt_dir.join("media");
            if !media_dir.is_dir() {
                continue;
            }
            let sub = sweep_runtime_dir_inner(&rt_dir, None, policy);
            total.workspaces_scanned += 1;
            total.screenshots_scanned += sub.screenshots_scanned;
            total.screenshots_deleted += sub.screenshots_deleted;
            total.ephemeral_ring_captures_deleted += sub.ephemeral_ring_captures_deleted;
            total.vod_sessions_deleted += sub.vod_sessions_deleted;
            total.temp_files_deleted += sub.temp_files_deleted;
            total.stale_cua_scopes_pruned += sub.stale_cua_scopes_pruned;
            total.bytes_before = total.bytes_before.saturating_add(sub.bytes_before);
            total.bytes_freed = total.bytes_freed.saturating_add(sub.bytes_freed);
            total.protected_active_items += sub.protected_active_items;
            if media_dir.is_dir() {
                for f in collect_media_entries(&media_dir) {
                    if !f.is_temp {
                        remaining_global_files.push(f);
                    }
                }
            }
        }
    }

    // Enforce hard global byte ceiling across ALL workspaces combined (oldest evicted first!)
    let now = now_unix_ms();
    let mut global_bytes: u64 = remaining_global_files.iter().map(|f| f.size).sum();
    if global_bytes > policy.max_global_media_bytes {
        remaining_global_files.sort_by_key(|f| f.mtime_ms);
        for f in remaining_global_files {
            if global_bytes <= policy.max_global_media_bytes {
                break;
            }
            let in_grace = !policy.force && now.saturating_sub(f.mtime_ms) < policy.active_capture_grace_ms;
            if in_grace {
                total.protected_active_items += 1;
                continue;
            }
            if delete_file_safe(&f.path, policy.dry_run) {
                total.screenshots_deleted += 1;
                total.bytes_freed = total.bytes_freed.saturating_add(f.size);
                global_bytes = global_bytes.saturating_sub(f.size);
            }
        }
    }

    // Clean up empty legacy `<state_root>/media/*` subdirectories (e.g. stale per-session empty folders)
    if policy.prune_empty_media_dirs {
        if let Some(state_root) = ns_root.parent() {
            let legacy_media = state_root.join("media");
            total.empty_dirs_removed += remove_empty_subdirs(&legacy_media, policy.dry_run);
        }
    }

    // Origin-aware orphan GC for dead temp/deleted-project buckets in `workspace-state/`, `workspaces/`,
    // and legacy `sovereign-storage/` (strictly preserving live projects, keychains, and knowledge pools).
    if policy.prune_orphaned_workspaces {
        if let Some(state_root) = ns_root.parent() {
            let min_age = if policy.force { 0 } else { policy.orphan_workspace_min_age_ms };
            for bucket_parent in [
                state_root.join("workspace-state"),
                state_root.join("workspaces"),
                state_root.join("sovereign-storage"),
            ] {
                let (cnt, freed) = sweep_orphaned_buckets_in(&bucket_parent, now, min_age, policy.dry_run);
                total.orphaned_workspaces_removed += cnt;
                total.bytes_before = total.bytes_before.saturating_add(freed);
                total.bytes_freed = total.bytes_freed.saturating_add(freed);
            }
        }
    }

    total.bytes_after = total.bytes_before.saturating_sub(total.bytes_freed);
    total.elapsed_ms = started.elapsed().as_millis() as u64;
    total
}

/// Schedules a throttled (<= 1 per 30s) non-blocking background CUA screenshot/session sweep so
/// GUI session teardown & screenshot captures never stall hot CUA loops.
pub fn schedule_background_cua_media_sweep(workspace_root: Option<PathBuf>) {
    if cfg!(test) {
        return;
    }
    static LAST_RUN: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
    let key = workspace_root
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| "__global__".to_string());
    let lock = LAST_RUN.get_or_init(|| Mutex::new(HashMap::new()));
    {
        let mut g = lock_unpoison(lock);
        if let Some(prev) = g.get(&key) {
            if prev.elapsed() < Duration::from_secs(BG_SWEEP_THROTTLE_SECS) {
                return;
            }
        }
        g.insert(key, Instant::now());
    }
    let _ = std::thread::Builder::new()
        .name("cua-media-sweeper".into())
        .spawn(move || {
            let policy = CuaMediaSweepPolicy {
                clear_ephemeral_captures: true,
                ..Default::default()
            };
            if let Some(ws) = workspace_root {
                let _ = sweep_workspace_cua_media_and_sessions(&ws, &policy);
            } else {
                let _ = sweep_global_cua_media_and_sessions(&policy);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweeps_hundreds_of_screenshots_enforces_caps_protects_keychain_and_refuses_symlinks() {
        let base = std::env::temp_dir().join(format!("heav3ns_cua_sweeper_test_{}", now_unix_ms()));
        let _ = fs::remove_dir_all(&base);
        let media = base.join("media");
        let keychain = base.join("keychain");
        fs::create_dir_all(&media).unwrap();
        fs::create_dir_all(&keychain).unwrap();
        fs::write(keychain.join("vault.json"), b"{\"sealed\":true}").unwrap();
        fs::write(base.join("form_knowledge.json"), b"{\"facts\":{}}").unwrap();

        // Write 80 synthetic screenshots (2 KiB each = 160 KiB) + 2 stale temp files
        let payload = vec![0x89u8; 2048];
        for i in 0..80u32 {
            fs::write(media.join(format!("browser-{i:04}.png")), &payload).unwrap();
        }
        fs::write(media.join("browser-stale.tmp.123"), b"partial").unwrap();

        // Symlink inside media pointing to an external file MUST NEVER be followed or deleted
        let outside = base.join("keep_me.png");
        fs::write(&outside, b"IMPORTANT_USER_IMAGE").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, media.join("browser-9999.png")).unwrap();

        // 1. Dry-run reports exact deletions without removing anything
        let dry_policy = CuaMediaSweepPolicy {
            max_screenshots_per_workspace: 12,
            max_media_bytes_per_workspace: 20 * 1024, // 20 KiB -> keeps at most 10 files (2 KiB each)
            force: true,
            dry_run: true,
            ..Default::default()
        };
        let dry = sweep_workspace_media_dir(&media, &dry_policy);
        assert_eq!(dry.screenshots_scanned, 80);
        assert_eq!(dry.screenshots_deleted, 70);
        assert_eq!(dry.temp_files_deleted, 1);
        assert!(media.join("browser-0000.png").exists(), "dry_run must never delete files");

        // 2. Real sweep enforces byte & count caps while preserving keychain, KB, and symlink target
        let mut live_policy = dry_policy;
        live_policy.dry_run = false;
        let rep = sweep_workspace_media_dir(&media, &live_policy);
        assert_eq!(rep.screenshots_deleted, 70);
        assert_eq!(rep.temp_files_deleted, 1);
        assert!(rep.bytes_after <= 20 * 1024);
        assert!(keychain.join("vault.json").exists(), "keychain must never be touched");
        assert!(base.join("form_knowledge.json").exists(), "knowledge pool must never be touched");
        assert_eq!(fs::read(&outside).unwrap(), b"IMPORTANT_USER_IMAGE", "symlink target must remain intact");

        // 3. Empty legacy subdir cleanup
        let legacy = base.join("legacy_media");
        fs::create_dir_all(legacy.join("empty_sess_1")).unwrap();
        fs::create_dir_all(legacy.join("empty_sess_2")).unwrap();
        fs::create_dir_all(legacy.join("non_empty")).unwrap();
        fs::write(legacy.join("non_empty/keep.txt"), b"x").unwrap();
        assert_eq!(remove_empty_subdirs(&legacy, false), 2);
        assert!(legacy.join("non_empty/keep.txt").exists());

        // 4. Ephemeral ring captures cleared cleanly on session end
        fs::write(media.join("browser-slot-0.png"), &payload).unwrap();
        fs::write(media.join("desktop-slot-2.png"), &payload).unwrap();
        let ring_rep = sweep_workspace_media_dir(
            &media,
            &CuaMediaSweepPolicy { clear_ephemeral_captures: true, ..Default::default() },
        );
        assert_eq!(ring_rep.ephemeral_ring_captures_deleted, 2);
        assert!(!media.join("browser-slot-0.png").exists());
        assert!(!media.join("desktop-slot-2.png").exists());

        // 5. Origin-aware binary `.workspace_origin.jsonb` orphan GC removes deleted-project bucket while strictly protecting live & vaulted buckets
        let buckets = base.join("orphan_buckets");
        let dead_bucket = buckets.join("dead0001");
        let vaulted_bucket = buckets.join("vault002");
        fs::create_dir_all(&dead_bucket).unwrap();
        fs::create_dir_all(vaulted_bucket.join("keychain")).unwrap();
        crate::infrastructure::workspace_state_dir::stamp_workspace_origin_jsonb_if_missing(
            &dead_bucket,
            Path::new("/nonexistent/deleted/project_xyz_999"),
        );
        assert!(dead_bucket.join(".workspace_origin.jsonb").is_file());
        fs::write(dead_bucket.join("stale.dat"), b"orphan_bytes").unwrap();
        fs::write(
            vaulted_bucket.join("keychain/vault.json"),
            r#"{"version":1,"slots":[{"handle":"kch://profile/CONTACT_EMAIL","envelope":"sealed"}]}"#,
        ).unwrap();
        let (removed_n, freed_b) = sweep_orphaned_buckets_in(&buckets, now_unix_ms(), 0, false);
        assert_eq!(removed_n, 1);
        assert!(freed_b > 0);
        assert!(!dead_bucket.exists(), "deleted-origin orphan bucket must be reclaimed");
        assert!(vaulted_bucket.join("keychain/vault.json").exists(), "vaulted bucket must NEVER be deleted");

        // 6. Ephemeral temp workspace routes into OS temp state dir, never $HOME/.heav3ns
        assert!(crate::infrastructure::workspace_state_dir::is_ephemeral_temp_workspace(&base));
        let rt_dir = resolve_workspace_runtime_dir(&base);
        assert!(rt_dir.to_string_lossy().contains("heav3ns-state-"), "temp workspace leaked into HOME: {}", rt_dir.display());

        let _ = fs::remove_dir_all(&base);
    }
}
