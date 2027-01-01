// [LAYER: INFRASTRUCTURE]
pub use crate::domain::types::cas_types::{CasFileEntry, CasReconcileStats, CasSnapshotManifest};
use crate::domain::types::tick_result::TurnReceipt;
pub use crate::infrastructure::workspace_cas_storage_gc::{
    ensure_cas_budget_locked, gc_unreferenced_blobs_locked,
    gc_unreferenced_blobs_with_pins_locked, reconcile_cas_locked, reconcile_cas_with_pins_locked,
};
pub use crate::infrastructure::workspace_cas_storage_lock::{
    acquire_cas_lock, acquire_cas_shared_lock, committed_cas_bytes_locked, is_valid_sha256_hex,
    load_manifests_with_paths, reject_if_symlink, validate_snapshot_manifest, CasLock,
    CasSharedLock, MAX_RECEIPTS_BYTES, MAX_STORED_SNAPSHOTS, MAX_WORKSPACE_CAS_BYTES,
};
use crate::infrastructure::workspace_cas_tx::{
    cas_fault_check, cas_telemetry, open_file_nofollow, sync_dir_strict,
};
use crate::plumbing::hash_and_math::now_ms;
use std::fs;
use std::io::Write;
use std::path::Path;

pub fn load_recent_receipts_bounded(cas_root: &Path, limit: usize) -> Vec<TurnReceipt> {
    use std::io::{Read, Seek, SeekFrom};
    let path = cas_root.join("receipts.jsonl");
    if reject_if_symlink(&path).is_err() {
        return Vec::new();
    }
    let Ok(mut file) = open_file_nofollow(&path) else {
        return Vec::new();
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let truncated = len > MAX_RECEIPTS_BYTES;
    if truncated
        && file
            .seek(SeekFrom::Start(len - MAX_RECEIPTS_BYTES))
            .is_err()
    {
        return Vec::new();
    }
    let mut buf = Vec::new();
    if file.take(MAX_RECEIPTS_BYTES).read_to_end(&mut buf).is_err() {
        return Vec::new();
    }
    let raw = String::from_utf8_lossy(&buf);
    let lines = raw.lines().skip(usize::from(truncated));
    let mut parsed: Vec<TurnReceipt> = lines
        .filter_map(|l| serde_json::from_str::<TurnReceipt>(l).ok())
        .collect();
    if parsed.len() > limit {
        parsed = parsed.split_off(parsed.len() - limit);
    }
    parsed
}

pub fn append_turn_receipt_locked(
    cas_root: &Path,
    receipt: &TurnReceipt,
    max_receipts_bytes: u64,
    _lock: &CasLock,
) -> Result<(), String> {
    let path = cas_root.join("receipts.jsonl");
    reject_if_symlink(&path)?;
    let line = serde_json::to_string(receipt)
        .map_err(|e| format!("Failed serializing turn receipt: {e}"))?;
    let entry_bytes = (line.len() as u64).saturating_add(1);
    if entry_bytes > max_receipts_bytes {
        return Err(format!(
            "RECEIPT_TOO_LARGE: single receipt ({entry_bytes} bytes) exceeds max receipts budget ({max_receipts_bytes} bytes); existing receipts preserved"
        ));
    }
    let existed_before = fs::symlink_metadata(&path).is_ok();
    let current_len = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    // Check if an interrupted prior append left a torn line lacking a trailing newline!
    let needs_leading_nl = if current_len > 0 {
        use std::io::{Read, Seek, SeekFrom};
        open_file_nofollow(&path).ok().is_some_and(|mut rf| {
            let mut last = [0u8; 1];
            rf.seek(SeekFrom::End(-1)).is_ok()
                && rf.read_exact(&mut last).is_ok()
                && last[0] != b'\n'
        })
    } else {
        false
    };
    let effective_bytes = entry_bytes.saturating_add(u64::from(needs_leading_nl));
    if current_len.saturating_add(effective_bytes) <= max_receipts_bytes {
        let mut opts = fs::OpenOptions::new();
        opts.create(true).append(true);
        #[cfg(target_os = "macos")]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600).custom_flags(0x0100);
        }
        #[cfg(all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "x86", target_arch = "riscv64")
        ))]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600).custom_flags(0x20000);
        }
        #[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600).custom_flags(0x8000);
        }
        #[cfg(all(
            unix,
            not(target_os = "macos"),
            not(all(
                target_os = "linux",
                any(
                    target_arch = "x86_64",
                    target_arch = "x86",
                    target_arch = "riscv64",
                    target_arch = "aarch64",
                    target_arch = "arm"
                )
            ))
        ))]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts
            .open(&path)
            .map_err(|e| format!("Failed opening receipts.jsonl: {e}"))?;
        if needs_leading_nl {
            file.write_all(b"\n")
                .map_err(|e| format!("Failed healing receipts.jsonl newline: {e}"))?;
        }
        writeln!(file, "{line}").map_err(|e| format!("Failed writing receipts.jsonl: {e}"))?;
        file.sync_all()
            .map_err(|e| format!("Failed syncing receipts.jsonl: {e}"))?;
        cas_telemetry::record_file_sync();
        if !existed_before {
            sync_dir_strict(cas_root)?;
        }
        return Ok(());
    }
    compact_receipts_atomic(cas_root, &path, &line, max_receipts_bytes)
}

fn compact_receipts_atomic(
    cas_root: &Path,
    path: &Path,
    new_line: &str,
    max_receipts_bytes: u64,
) -> Result<(), String> {
    use std::io::Read;
    let raw_bytes = match open_file_nofollow(path) {
        Ok(mut f) => {
            let mut buf = Vec::new();
            f.read_to_end(&mut buf)
                .map_err(|e| format!("Failed reading receipts.jsonl for compaction: {e}"))?;
            buf
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(format!("Failed opening receipts.jsonl for compaction: {e}")),
    };
    let existing = String::from_utf8_lossy(&raw_bytes);
    let mut lines: Vec<String> = existing
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(ToString::to_string)
        .collect();
    lines.push(new_line.to_string());
    let cap = max_receipts_bytes as usize;
    let mut kept_rev: Vec<&str> = Vec::new();
    let mut used = 0usize;
    for l in lines.iter().rev() {
        let need = l.len().saturating_add(1);
        if used.saturating_add(need) <= cap {
            kept_rev.push(l.as_str());
            used = used.saturating_add(need);
        } else {
            break;
        }
    }
    kept_rev.reverse();
    let mut out = String::with_capacity(used);
    for l in kept_rev {
        out.push_str(l);
        out.push('\n');
    }
    static RECEIPT_TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = RECEIPT_TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = cas_root.join(format!(
        ".receipts.jsonl.tmp.{}.{}.{}",
        std::process::id(),
        now_ms(),
        seq
    ));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let write_res = (|| -> Result<(), String> {
        let mut f = opts.open(&tmp).map_err(|e| format!("{e}"))?;
        f.write_all(out.as_bytes()).map_err(|e| format!("{e}"))?;
        cas_fault_check("receipt_compact_sync")?;
        f.sync_all().map_err(|e| format!("{e}"))?;
        cas_telemetry::record_file_sync();
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Failed writing compacted receipts temp file: {e}"));
    }
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Failed committing compacted receipts.jsonl: {e}")
    })?;
    cas_fault_check("receipt_compact_dir_sync").and_then(|()| sync_dir_strict(cas_root))?;
    Ok(())
}
