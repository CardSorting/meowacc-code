// [LAYER: INFRASTRUCTURE]
//! Non-destructive, cryptographically sealed archive sweeper for superseded versioned
//! documentation and visual assets.
//! Hard Invariants:
//! - NEVER deletes a file until its archived copy is written, BLAKE3-verified, manifested
//!   in `SEAL.json` with a Merkle root, and sealed read-only (`set_readonly(true)`).
//! - Dry-run by default (`apply == false`).
//! - Strictly confined to `root_dir`, skips symlinks and hidden/build dirs, `#![forbid(unsafe_code)]`.

use crate::domain::visual_docs::{
    ArchiveBundleStatus, ArchiveSealManifest, ArchiveVerifyReport, ArchivedAssetEntry,
    VisualSweepReport, compute_archive_merkle_root, plan_visual_doc_sweep,
};
use crate::infrastructure::hygiene_fs::remove_dir_all_confined_healing;
use crate::infrastructure::workspace_fs::{
    atomic_write_file_raw, read_bytes_bounded, read_text_file_bounded,
};
use crate::plumbing::path_utils::normalize_slashes;
use crate::plumbing::rot_healer::blake3_hex;
use crate::plumbing::traversal_guard::is_ignored_workspace_dir;
use fs2::FileExt;
use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const SEAL_SCHEMA_VERSION: u32 = 1;
const MAX_MARKDOWN_REF_SCAN_BYTES: u64 = 4 * 1024 * 1024;
const MAX_ARCHIVE_ASSET_BYTES: usize = 64 * 1024 * 1024;
const MAX_SEAL_MANIFEST_BYTES: usize = 8 * 1024 * 1024;
const MAX_VISUAL_SCAN_ENTRIES: usize = 50_000;
const MAX_VISUAL_SCAN_DEPTH: usize = 16;
const MAX_SEAL_ALLOC_ATTEMPTS: u32 = 1_024;

/// Streams a regular file through a fixed 64 KiB stack buffer into `blake3::Hasher`, returning
/// `(byte_len, blake3_hex)` in O(1) RAM without loading multi-MB archive payloads into the heap.
fn blake3_file_streaming(path: &Path) -> Result<(u64, String), String> {
    let mut f = fs::File::open(path)
        .map_err(|e| format!("Failed to open '{}': {e}", path.display()))?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| format!("Failed to read '{}': {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total = total.saturating_add(n as u64);
    }
    Ok((total, hasher.finalize().to_hex().to_string()))
}

static VISUAL_STAGING_SEQ: AtomicU64 = AtomicU64::new(1);

struct ArchiveLockGuard {
    file: fs::File,
}

impl Drop for ArchiveLockGuard {
    fn drop(&mut self) {
        let _ = fs2::FileExt::unlock(&self.file);
    }
}

struct StagingDirGuard {
    path: Option<PathBuf>,
}

impl StagingDirGuard {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for StagingDirGuard {
    fn drop(&mut self) {
        if let Some(p) = self.path.take() {
            let _ = remove_dir_all_confined_healing(&p);
        }
    }
}

fn acquire_archive_lock(archive_dir: &Path) -> Result<ArchiveLockGuard, String> {
    fs::create_dir_all(archive_dir).map_err(|e| {
        format!(
            "Failed to create archive dir '{}': {e}",
            archive_dir.display()
        )
    })?;
    let lock_path = archive_dir.join(".archive.lock");
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|e| format!("Failed to open archive lock '{}': {e}", lock_path.display()))?;
    file.lock_exclusive()
        .map_err(|e| format!("Failed to lock archive '{}': {e}", lock_path.display()))?;
    Ok(ArchiveLockGuard { file })
}

pub fn default_archive_dir(root: &Path) -> PathBuf {
    root.join(".meow-joy-archive").join("docs-visuals")
}

/// Scans `root_dir` for superseded versioned docs/visuals (and optionally unreferenced orphan visuals),
/// archiving and cryptographically sealing them in `archive_dir` when `apply == true`.
pub fn sweep_and_seal_visuals_and_docs(
    root_dir: &str,
    explicit_archive_dir: Option<&Path>,
    apply: bool,
    include_orphans: bool,
    reason: &str,
) -> Result<VisualSweepReport, String> {
    let root = Path::new(root_dir);
    if !root.exists() || !root.is_dir() {
        return Err(format!(
            "Target workspace directory does not exist: {root_dir}"
        ));
    }
    let canon_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let archive_dir = explicit_archive_dir
        .map(PathBuf::from)
        .unwrap_or_else(|| default_archive_dir(&canon_root));

    let (workspace_paths, referenced_paths) =
        scan_active_docs_and_visuals(&canon_root, &archive_dir);
    let (candidates, preserved_active_count) =
        plan_visual_doc_sweep(&workspace_paths, &referenced_paths, include_orphans);

    if !apply || candidates.is_empty() {
        return Ok(VisualSweepReport {
            root_dir: root_dir.to_string(),
            archive_dir: archive_dir.to_string_lossy().to_string(),
            dry_run: !apply,
            include_orphans,
            candidates_found: candidates.len(),
            archived_count: 0,
            preserved_active_count,
            candidates,
            seal: None,
        });
    }

    let _archive_lock = acquire_archive_lock(&archive_dir)?;
    let staged = stage_candidates_for_archive(&canon_root, &candidates)?;
    let (bundle_dir, manifest) = write_and_seal_bundle(&canon_root, &archive_dir, &staged, reason)?;

    // Phase 4: Only AFTER verified archive + read-only seal succeeds, remove superseded active originals.
    for (src, _, _) in &staged {
        fs::remove_file(src).map_err(|e| {
            format!(
                "Archived & sealed in '{}', but failed to remove superseded original '{}': {e}",
                bundle_dir.display(),
                src.display()
            )
        })?;
    }

    crate::infrastructure::disk_cache::evict_hot_reports_for_path(&canon_root);

    Ok(VisualSweepReport {
        root_dir: root_dir.to_string(),
        archive_dir: archive_dir.to_string_lossy().to_string(),
        dry_run: false,
        include_orphans,
        candidates_found: candidates.len(),
        archived_count: staged.len(),
        preserved_active_count,
        candidates,
        seal: Some(manifest),
    })
}

type StagedAsset = (PathBuf, ArchivedAssetEntry, Vec<u8>);

fn stage_candidates_for_archive(
    canon_root: &Path,
    candidates: &[crate::domain::visual_docs::VisualSweepCandidate],
) -> Result<Vec<StagedAsset>, String> {
    let mut staged = Vec::with_capacity(candidates.len());
    for cand in candidates {
        let src = canon_root.join(&cand.path);
        let canon_src = src
            .canonicalize()
            .map_err(|e| format!("Failed to resolve '{}': {e}", cand.path))?;
        if !canon_src.starts_with(canon_root) {
            return Err(format!(
                "Refusing to archive path outside workspace root: {}",
                cand.path
            ));
        }
        let meta = fs::symlink_metadata(&canon_src)
            .map_err(|e| format!("Failed to stat '{}': {e}", cand.path))?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        let bytes = read_bytes_bounded(&canon_src, MAX_ARCHIVE_ASSET_BYTES)
            .map_err(|e| format!("Failed to read '{}': {e}", cand.path))?;
        let digest = blake3_hex(&bytes);
        staged.push((
            canon_src,
            ArchivedAssetEntry {
                original_path: cand.path.clone(),
                archived_rel_path: format!("files/{}", cand.path),
                kind: cand.kind.clone(),
                reason: cand.reason.clone(),
                version: cand.version.clone(),
                superseded_by: cand.superseded_by.clone(),
                bytes: bytes.len() as u64,
                blake3: digest,
            },
            bytes,
        ));
    }
    Ok(staged)
}

fn allocate_bundle_dir(
    archive_dir: &Path,
    epoch_secs: u64,
    merkle_root: &str,
) -> Result<(String, PathBuf), String> {
    let short_hash = &merkle_root[..merkle_root.len().min(10)];
    let mut seal_id = format!("seal-{epoch_secs}-{short_hash}");
    let mut bundle_dir = archive_dir.join(&seal_id);
    for seq in 1..=MAX_SEAL_ALLOC_ATTEMPTS {
        if !bundle_dir.exists() {
            return Ok((seal_id, bundle_dir));
        }
        seal_id = format!("seal-{epoch_secs}-{short_hash}-{seq}");
        bundle_dir = archive_dir.join(&seal_id);
    }
    if !bundle_dir.exists() {
        return Ok((seal_id, bundle_dir));
    }
    Err(format!(
        "Exhausted {MAX_SEAL_ALLOC_ATTEMPTS} seal allocation slots in '{}'",
        archive_dir.display()
    ))
}

fn write_and_seal_bundle(
    canon_root: &Path,
    archive_dir: &Path,
    staged: &[StagedAsset],
    reason: &str,
) -> Result<(PathBuf, ArchiveSealManifest), String> {
    let entries: Vec<ArchivedAssetEntry> = staged.iter().map(|(_, e, _)| e.clone()).collect();
    let merkle_root = compute_archive_merkle_root(&entries);
    let total_bytes: u64 = entries.iter().map(|e| e.bytes).sum();
    let epoch_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (seal_id, bundle_dir) = allocate_bundle_dir(archive_dir, epoch_secs, &merkle_root)?;

    // Build and seal inside a guarded staging directory so failures/panics NEVER leave
    // half-written unsealed archive directories behind!
    let seq = VISUAL_STAGING_SEQ.fetch_add(1, Ordering::Relaxed);
    let staging_dir = archive_dir.join(format!(".staging-{}-{seq}", std::process::id()));
    let mut staging_guard = StagingDirGuard::new(staging_dir.clone());
    fs::create_dir_all(&staging_dir).map_err(|e| {
        format!(
            "Failed to create archive staging directory '{}': {e}",
            staging_dir.display()
        )
    })?;

    let mut archived_file_paths = Vec::with_capacity(staged.len());
    for (_, entry, payload) in staged {
        let dest = staging_dir.join(&entry.archived_rel_path);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                format!(
                    "Failed to create archive parent '{}': {e}",
                    parent.display()
                )
            })?;
        }
        atomic_write_file_raw(&dest, payload)?;
        let (_, verify_hash) = blake3_file_streaming(&dest)
            .map_err(|e| format!("Failed to re-read archived '{}': {e}", dest.display()))?;
        if verify_hash != entry.blake3 {
            return Err(format!(
                "Archive integrity mismatch for '{}' (expected {}, got {}); aborting without touching source",
                entry.original_path, entry.blake3, verify_hash
            ));
        }
        archived_file_paths.push(dest);
    }

    let manifest = ArchiveSealManifest {
        schema_version: SEAL_SCHEMA_VERSION,
        seal_id,
        created_at_epoch_secs: epoch_secs,
        source_root: canon_root.to_string_lossy().to_string(),
        reason: if reason.trim().is_empty() {
            "superseded-docs-visuals-sweep".to_string()
        } else {
            reason.trim().to_string()
        },
        sealed: true,
        merkle_root,
        entry_count: entries.len(),
        total_bytes,
        entries,
    };
    let seal_path = staging_dir.join("SEAL.json");
    let seal_json = serde_json::to_string_pretty(&manifest)
        .map_err(|e| format!("Failed to serialize SEAL.json: {e}"))?;
    atomic_write_file_raw(&seal_path, seal_json.as_bytes())?;

    for p in &archived_file_paths {
        set_file_readonly(p)?;
    }
    set_file_readonly(&seal_path)?;

    fs::rename(&staging_dir, &bundle_dir).map_err(|e| {
        format!(
            "Failed to atomically commit sealed bundle '{}': {e}",
            bundle_dir.display()
        )
    })?;
    staging_guard.disarm();
    Ok((bundle_dir, manifest))
}

/// Cryptographically verifies every sealed archive bundle (`SEAL.json`, BLAKE3 file digests,
/// Merkle root, and read-only seal bits).
pub fn verify_visual_archive(
    root_dir: &str,
    explicit_archive_dir: Option<&Path>,
) -> Result<ArchiveVerifyReport, String> {
    let root = Path::new(root_dir);
    let canon_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let archive_dir = explicit_archive_dir
        .map(PathBuf::from)
        .unwrap_or_else(|| default_archive_dir(&canon_root));

    if !archive_dir.exists() {
        return Ok(ArchiveVerifyReport {
            archive_dir: archive_dir.to_string_lossy().to_string(),
            passed: true,
            bundles_checked: 0,
            bundles_verified: 0,
            bundles: Vec::new(),
        });
    }

    let mut bundle_dirs: Vec<PathBuf> = fs::read_dir(&archive_dir)
        .map_err(|e| {
            format!(
                "Failed to read archive dir '{}': {e}",
                archive_dir.display()
            )
        })?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    bundle_dirs.sort();

    let mut bundles = Vec::new();
    for bdir in bundle_dirs {
        let name = bdir
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown");
        if name.starts_with('.') {
            continue;
        }
        let seal_path = bdir.join("SEAL.json");
        if seal_path.is_file() {
            bundles.push(verify_single_bundle(&bdir, &seal_path));
        } else {
            bundles.push(ArchiveBundleStatus {
                seal_id: name.to_string(),
                bundle_dir: bdir.to_string_lossy().to_string(),
                verified: false,
                entry_count: 0,
                merkle_root: String::new(),
                issues: vec!["Unsealed archive directory missing SEAL.json".to_string()],
            });
        }
    }

    let bundles_checked = bundles.len();
    let bundles_verified = bundles.iter().filter(|b| b.verified).count();
    Ok(ArchiveVerifyReport {
        archive_dir: archive_dir.to_string_lossy().to_string(),
        passed: bundles_checked == bundles_verified,
        bundles_checked,
        bundles_verified,
        bundles,
    })
}

fn verify_single_bundle(bdir: &Path, seal_path: &Path) -> ArchiveBundleStatus {
    let fallback_id = bdir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown")
        .to_string();
    let raw = match read_text_file_bounded(seal_path, MAX_SEAL_MANIFEST_BYTES) {
        Ok(s) => s,
        Err(e) => {
            return ArchiveBundleStatus {
                seal_id: fallback_id,
                bundle_dir: bdir.to_string_lossy().to_string(),
                verified: false,
                entry_count: 0,
                merkle_root: String::new(),
                issues: vec![format!("Failed to read SEAL.json: {e}")],
            };
        }
    };
    let manifest: ArchiveSealManifest = match serde_json::from_str(&raw) {
        Ok(m) => m,
        Err(e) => {
            return ArchiveBundleStatus {
                seal_id: fallback_id,
                bundle_dir: bdir.to_string_lossy().to_string(),
                verified: false,
                entry_count: 0,
                merkle_root: String::new(),
                issues: vec![format!("Malformed SEAL.json: {e}")],
            };
        }
    };

    let mut issues = Vec::new();
    if !manifest.sealed {
        issues.push("Manifest `sealed` flag is false".to_string());
    }
    if fs::metadata(seal_path)
        .map(|m| !m.permissions().readonly())
        .unwrap_or(false)
    {
        issues.push("SEAL.json is writable (seal broken)".to_string());
    }
    let recomputed_merkle = compute_archive_merkle_root(&manifest.entries);
    if recomputed_merkle != manifest.merkle_root {
        issues.push(format!(
            "Merkle root mismatch (manifest={}, recomputed={})",
            manifest.merkle_root, recomputed_merkle
        ));
    }
    for entry in &manifest.entries {
        verify_archived_entry(bdir, entry, &mut issues);
    }

    ArchiveBundleStatus {
        seal_id: manifest.seal_id,
        bundle_dir: bdir.to_string_lossy().to_string(),
        verified: issues.is_empty(),
        entry_count: manifest.entry_count,
        merkle_root: manifest.merkle_root,
        issues,
    }
}

fn verify_archived_entry(bdir: &Path, entry: &ArchivedAssetEntry, issues: &mut Vec<String>) {
    if entry.archived_rel_path.is_empty()
        || entry.archived_rel_path.starts_with('/')
        || entry.archived_rel_path.contains('\\')
        || entry.archived_rel_path.contains("..")
    {
        issues.push(format!(
            "Unsafe archived path '{}'",
            entry.archived_rel_path
        ));
        return;
    }
    let fpath = bdir.join(&entry.archived_rel_path);
    let Ok(meta) = fs::symlink_metadata(&fpath) else {
        issues.push(format!(
            "Missing archived file '{}'",
            entry.archived_rel_path
        ));
        return;
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        issues.push(format!(
            "Archived entry '{}' is a symlink or non-file",
            entry.archived_rel_path
        ));
        return;
    }
    if !meta.permissions().readonly() {
        issues.push(format!(
            "Archived file '{}' is writable (seal broken)",
            entry.archived_rel_path
        ));
    }
    match blake3_file_streaming(&fpath) {
        Ok((actual_len, actual_hash)) => {
            if actual_len != entry.bytes {
                issues.push(format!(
                    "Size mismatch for '{}' (expected {}, actual {})",
                    entry.archived_rel_path, entry.bytes, actual_len
                ));
            }
            if actual_hash != entry.blake3 {
                issues.push(format!(
                    "BLAKE3 tamper detected in '{}' (expected {}, actual {})",
                    entry.archived_rel_path, entry.blake3, actual_hash
                ));
            }
        }
        Err(e) => issues.push(format!("Unreadable '{}': {e}", entry.archived_rel_path)),
    }
}

fn set_file_readonly(path: &Path) -> Result<(), String> {
    let mut perms = fs::metadata(path)
        .map_err(|e| format!("Failed to read permissions for '{}': {e}", path.display()))?
        .permissions();
    perms.set_readonly(true);
    fs::set_permissions(path, perms)
        .map_err(|e| format!("Failed to seal '{}' read-only: {e}", path.display()))
}

fn scan_active_docs_and_visuals(
    canon_root: &Path,
    archive_dir: &Path,
) -> (Vec<String>, HashSet<String>) {
    let canon_archive = archive_dir
        .canonicalize()
        .unwrap_or_else(|_| archive_dir.to_path_buf());
    let mut all_paths = Vec::new();
    let mut referenced = HashSet::new();
    let mut budget = MAX_VISUAL_SCAN_ENTRIES;
    let mut stack = vec![(canon_root.to_path_buf(), String::new(), 0usize)];

    while let Some((dir, rel_base, depth)) = stack.pop() {
        if budget == 0 || dir == canon_archive {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if budget == 0 {
                break;
            }
            budget = budget.saturating_sub(1);
            let name_os = entry.file_name();
            let name = name_os.to_string_lossy();
            if name.starts_with('.') || name == "out" || is_ignored_workspace_dir(&name) {
                continue;
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            let path = entry.path();
            if path == canon_archive {
                continue;
            }
            let rel = if rel_base.is_empty() {
                normalize_slashes(&name)
            } else {
                format!("{rel_base}/{}", normalize_slashes(&name))
            };
            if ft.is_dir() {
                if depth < MAX_VISUAL_SCAN_DEPTH {
                    stack.push((path, rel, depth + 1));
                }
            } else if ft.is_file() {
                let is_md = rel.len() >= 3 && rel[rel.len() - 3..].eq_ignore_ascii_case(".md");
                if is_md
                    && entry
                        .metadata()
                        .map(|m| m.len() <= MAX_MARKDOWN_REF_SCAN_BYTES)
                        .unwrap_or(false)
                {
                    if let Ok(content) =
                        read_text_file_bounded(&path, MAX_MARKDOWN_REF_SCAN_BYTES as usize)
                    {
                        collect_referenced_paths(&rel, &content, &mut referenced);
                    }
                }
                all_paths.push(rel);
            }
        }
    }

    all_paths.sort();
    (all_paths, referenced)
}

fn resolve_markdown_ref(parent_parts: &[&str], target: &str) -> Option<String> {
    let no_anchor = target.split('#').next().unwrap_or("").trim();
    if no_anchor.is_empty()
        || no_anchor.starts_with("http://")
        || no_anchor.starts_with("https://")
        || no_anchor.starts_with("file://")
        || no_anchor.starts_with("mailto:")
    {
        return None;
    }
    let clean = normalize_slashes(no_anchor);
    let mut stack: Vec<&str> = if clean.starts_with('/') {
        Vec::new()
    } else {
        parent_parts.to_vec()
    };
    for seg in clean.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            other => stack.push(other),
        }
    }
    Some(stack.join("/"))
}

fn collect_referenced_paths(from_md: &str, content: &str, out: &mut HashSet<String>) {
    let parent_parts: Vec<&str> = from_md
        .rsplit_once('/')
        .map(|(d, _)| d.split('/').filter(|s| !s.is_empty()).collect())
        .unwrap_or_default();
    let mut in_fence = false;
    for line in content.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let bytes = line.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'[' {
                if let Some(cb) = line[i + 1..].find(']') {
                    let be = i + 1 + cb;
                    if be + 1 < bytes.len() && bytes[be + 1] == b'(' {
                        if let Some(cp) = line[be + 2..].find(')') {
                            if let Some(resolved) =
                                resolve_markdown_ref(&parent_parts, &line[be + 2..be + 2 + cp])
                            {
                                out.insert(resolved);
                            }
                            i = be + 2 + cp + 1;
                            continue;
                        }
                    }
                }
            }
            i += line[i..].chars().next().unwrap().len_utf8();
        }
    }
}
