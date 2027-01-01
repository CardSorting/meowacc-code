// [LAYER: INFRASTRUCTURE]
use crate::infrastructure::workspace_cas_codec_io::{read_up_to, reject_symlink};
pub use crate::infrastructure::workspace_cas_codec_io::{
    decode_blob_to_vec_bounded, probe_encoded_size_opened_file, probe_encoded_size_streaming,
    stage_restore_blob_to_opened_file, stream_decode_blob_to_writer,
    validate_existing_blob_header, verify_blob_streaming, STREAM_CHUNK_BYTES,
};
use crate::infrastructure::workspace_cas_tx::{
    cas_fault_check, cas_telemetry, open_file_nofollow, BudgetedWriter, CasBudgetLedger,
};
pub use crate::infrastructure::workspace_cas_tx::{
    hex_lower_32, stream_hash_file, stream_hash_opened_file, sync_dir, CasObjectHeader,
    CAS_CODEC_NONE, CAS_CODEC_ZLIB, CAS_ENCODING_COMPRESSED, CAS_ENCODING_RAW, CAS_HEADER_LEN,
    CAS_OBJ_MAGIC, CAS_OBJ_VERSION,
};
use crate::plumbing::hash_and_math::now_ms;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileIdentity {
    len: u64,
    mtime_nanos: u128,
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
    #[cfg(unix)]
    ctime_sec: i64,
    #[cfg(unix)]
    ctime_nsec: i64,
}

impl FileIdentity {
    fn from_meta(meta: &fs::Metadata) -> Self {
        let mtime_nanos = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            Self {
                len: meta.len(),
                mtime_nanos,
                dev: meta.dev(),
                ino: meta.ino(),
                ctime_sec: meta.ctime(),
                ctime_nsec: meta.ctime_nsec(),
            }
        }
        #[cfg(not(unix))]
        {
            Self {
                len: meta.len(),
                mtime_nanos,
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct IngestedStagedBlob {
    pub sha256: String,
    pub raw_len: u64,
    pub encoded_disk_bytes: u64,
    pub staged_path: Option<PathBuf>,
    pub compressed: bool,
}

/// Exact worst-case logical staging bytes required before creating staging file(s) for `raw_len`.
/// - `raw_len <= 64 KiB`: single winning representation (`HEADER + raw_len`).
/// - `raw_len > 64 KiB`: dual staging (`(HEADER + raw_len) + (HEADER + raw_len + raw_len/1000 + 64)`).
pub fn max_staging_bytes_for(raw_len: u64) -> u64 {
    let raw_bound = (CAS_HEADER_LEN as u64).saturating_add(raw_len);
    if raw_len <= STREAM_CHUNK_BYTES as u64 {
        return raw_bound;
    }
    let comp_bound = (CAS_HEADER_LEN as u64)
        .saturating_add(raw_len)
        .saturating_add(raw_len / 1000)
        .saturating_add(64);
    raw_bound.saturating_add(comp_bound)
}

fn verify_source_unchanged(
    src: &fs::File,
    label: &str,
    recheck: &dyn Fn() -> Result<fs::Metadata, String>,
    initial_id: FileIdentity,
    raw_len: u64,
) -> Result<(), String> {
    let after_fd = src
        .metadata()
        .map_err(|e| format!("CAS_SOURCE_MUTATED: fd stat failed: {e}"))?;
    let after_path = recheck()?;
    if raw_len != initial_id.len
        || FileIdentity::from_meta(&after_fd) != initial_id
        || after_path.file_type().is_symlink()
        || FileIdentity::from_meta(&after_path) != initial_id
    {
        return Err(format!(
            "CAS_SOURCE_MUTATED: '{label}' changed during streaming capture"
        ));
    }
    Ok(())
}

/// Compatibility wrapper for direct callers without an external `CasBudgetLedger`.
pub fn ingest_file_streaming(
    src_path: &Path,
    blobs_dir: &Path,
    max_single_blob_bytes: u64,
    already_staged_hashes: &HashSet<String>,
) -> Result<Option<IngestedStagedBlob>, String> {
    let mut ledger = CasBudgetLedger::new(0, u64::MAX);
    ingest_file_streaming_budgeted(
        src_path,
        blobs_dir,
        max_single_blob_bytes,
        already_staged_hashes,
        false,
        &mut ledger,
    )
}

/// One-pass streaming ingestion from a path (for direct callers/unit tests).
pub fn ingest_file_streaming_budgeted(
    src_path: &Path,
    blobs_dir: &Path,
    max_single_blob_bytes: u64,
    already_staged_hashes: &HashSet<String>,
    may_already_exist_hint: bool,
    ledger: &mut CasBudgetLedger,
) -> Result<Option<IngestedStagedBlob>, String> {
    reject_symlink(src_path)?;
    let src = open_file_nofollow(src_path)
        .map_err(|e| format!("CAS_SOURCE_UNREADABLE: '{}': {e}", src_path.display()))?;
    let label = src_path.display().to_string();
    let recheck = || {
        fs::symlink_metadata(src_path)
            .map_err(|e| format!("CAS_SOURCE_MUTATED: '{label}' vanished during capture: {e}"))
    };
    ingest_opened_file_streaming_budgeted(
        src,
        &label,
        &recheck,
        blobs_dir,
        max_single_blob_bytes,
        already_staged_hashes,
        may_already_exist_hint,
        ledger,
    )
}

/// Descriptor-confined one-pass streaming ingestion operating on an already-opened `fs::File`
/// with a caller-supplied descriptor-relative `recheck` closure (zero path re-resolution TOCTOU).
#[allow(clippy::too_many_arguments)]
pub fn ingest_opened_file_streaming_budgeted(
    mut src: fs::File,
    label: &str,
    recheck: &dyn Fn() -> Result<fs::Metadata, String>,
    blobs_dir: &Path,
    max_single_blob_bytes: u64,
    already_staged_hashes: &HashSet<String>,
    may_already_exist_hint: bool,
    ledger: &mut CasBudgetLedger,
) -> Result<Option<IngestedStagedBlob>, String> {
    reject_symlink(blobs_dir)?;
    let initial_meta = src
        .metadata()
        .map_err(|e| format!("CAS_SOURCE_STAT_FAILED: '{label}': {e}"))?;
    if !initial_meta.is_file() || initial_meta.len() > max_single_blob_bytes {
        return Ok(None);
    }
    let initial_id = FileIdentity::from_meta(&initial_meta);
    verify_source_unchanged(&src, label, recheck, initial_id, initial_id.len)?;

    if initial_id.len <= STREAM_CHUNK_BYTES as u64 {
        return ingest_small_file_bounded(
            &mut src,
            label,
            recheck,
            initial_id,
            blobs_dir,
            max_single_blob_bytes,
            already_staged_hashes,
            ledger,
        );
    }

    let mut pre_checked_hash: Option<String> = None;
    if may_already_exist_hint {
        let mut h = Sha256::new();
        let mut buf = [0u8; STREAM_CHUNK_BYTES];
        let mut seen_len = 0u64;
        loop {
            let n = src
                .read(&mut buf)
                .map_err(|e| format!("CAS_SOURCE_READ_FAILED: {e}"))?;
            if n == 0 {
                break;
            }
            seen_len = seen_len.saturating_add(n as u64);
            if seen_len > max_single_blob_bytes {
                return Err(format!("CAS_SOURCE_MUTATED: '{label}' grew past limit"));
            }
            h.update(&buf[..n]);
        }
        verify_source_unchanged(&src, label, recheck, initial_id, seen_len)?;
        let digest: [u8; 32] = h.finalize().into();
        let hex = hex_lower_32(&digest);
        let dest = blobs_dir.join(&hex);
        reject_symlink(&dest)?;
        if already_staged_hashes.contains(&hex)
            || (dest.exists() && validate_existing_blob_header(&dest, &hex, seen_len).is_ok())
        {
            return Ok(Some(IngestedStagedBlob {
                sha256: hex,
                raw_len: seen_len,
                encoded_disk_bytes: 0,
                staged_path: None,
                compressed: false,
            }));
        }
        src.seek(SeekFrom::Start(0))
            .map_err(|e| format!("CAS_SOURCE_SEEK_FAILED: {e}"))?;
        pre_checked_hash = Some(hex);
    }

    ingest_large_file_dual_staged(
        &mut src,
        label,
        recheck,
        initial_id,
        blobs_dir,
        max_single_blob_bytes,
        already_staged_hashes,
        pre_checked_hash.as_deref(),
        ledger,
    )
}

#[allow(clippy::too_many_arguments)]
fn ingest_small_file_bounded(
    src: &mut fs::File,
    label: &str,
    recheck: &dyn Fn() -> Result<fs::Metadata, String>,
    initial_id: FileIdentity,
    blobs_dir: &Path,
    max_single_blob_bytes: u64,
    already_staged_hashes: &HashSet<String>,
    ledger: &mut CasBudgetLedger,
) -> Result<Option<IngestedStagedBlob>, String> {
    let mut buf = [0u8; STREAM_CHUNK_BYTES];
    let n = read_up_to(src, &mut buf).map_err(|e| format!("CAS_SOURCE_READ_FAILED: {e}"))?;
    let mut extra = [0u8; 1];
    if src
        .read(&mut extra)
        .map_err(|e| format!("CAS_SOURCE_READ_FAILED: {e}"))?
        != 0
    {
        return Err(format!("CAS_SOURCE_MUTATED: '{label}' grew during capture"));
    }
    let raw_len = n as u64;
    if raw_len > max_single_blob_bytes {
        return Err(format!(
            "CAS_SOURCE_MUTATED: '{label}' exceeded max_single_blob_bytes"
        ));
    }
    verify_source_unchanged(src, label, recheck, initial_id, raw_len)?;
    let data = &buf[..n];
    let raw_sha256: [u8; 32] = Sha256::digest(data).into();
    let sha256_hex = hex_lower_32(&raw_sha256);

    if already_staged_hashes.contains(&sha256_hex) {
        return Ok(Some(IngestedStagedBlob {
            sha256: sha256_hex,
            raw_len,
            encoded_disk_bytes: 0,
            staged_path: None,
            compressed: false,
        }));
    }
    let dest = blobs_dir.join(&sha256_hex);
    reject_symlink(&dest)?;
    if dest.exists() && validate_existing_blob_header(&dest, &sha256_hex, raw_len).is_ok() {
        return Ok(Some(IngestedStagedBlob {
            sha256: sha256_hex,
            raw_len,
            encoded_disk_bytes: 0,
            staged_path: None,
            compressed: false,
        }));
    }

    // Only attempt compression when raw_len > 16 (zlib framing alone is >= 11 bytes)
    let mut compressed_buf: Option<Vec<u8>> = None;
    if n > 16 {
        let mut enc = ZlibEncoder::new(Vec::with_capacity(n), Compression::fast());
        enc.write_all(data)
            .map_err(|e| format!("CAS_STAGE_COMP_WRITE_FAILED: {e}"))?;
        cas_fault_check("codec_finalize")?;
        let out = enc
            .finish()
            .map_err(|e| format!("CAS_COMPRESS_FINALIZE_FAILED: {e}"))?;
        if out.len() < n {
            compressed_buf = Some(out);
        }
    }

    let (encoding, codec_id, payload): (u8, u8, &[u8]) = match compressed_buf.as_deref() {
        Some(c) => (CAS_ENCODING_COMPRESSED, CAS_CODEC_ZLIB, c),
        None => (CAS_ENCODING_RAW, CAS_CODEC_NONE, data),
    };
    let disk_bytes = (CAS_HEADER_LEN as u64).saturating_add(payload.len() as u64);
    let reserved = ledger.reserve(disk_bytes)?;

    static SMALL_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = SMALL_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp_path = blobs_dir.join(format!(
        "ingest.tmp.{}.{}.{seq}.obj",
        std::process::id(),
        now_ms()
    ));
    let write_res = (|| -> Result<(), String> {
        cas_fault_check("stage_temp_create")?;
        let f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
            .map_err(|e| format!("CAS_STAGE_RAW_FAILED: {e}"))?;
        let mut bw = BudgetedWriter::new(f, reserved, "stage_write_raw");
        let header = CasObjectHeader {
            version: CAS_OBJ_VERSION,
            encoding,
            codec_id,
            raw_len,
            payload_len: payload.len() as u64,
            raw_sha256,
        };
        cas_fault_check("stage_header_write")?;
        bw.write_all(&header.encode())
            .map_err(|e| format!("CAS_STAGE_RAW_HEADER_FAILED: {e}"))?;
        bw.write_all(payload)
            .map_err(|e| format!("CAS_STAGE_RAW_WRITE_FAILED: {e}"))?;
        bw.flush()
            .map_err(|e| format!("CAS_STAGE_RAW_FLUSH_FAILED: {e}"))?;
        cas_fault_check("stage_sync")?;
        bw.into_inner()
            .sync_all()
            .map_err(|e| format!("CAS_STAGE_RAW_SYNC_FAILED: {e}"))?;
        cas_telemetry::record_file_sync();
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        ledger.release_reservation(reserved);
        return Err(e);
    }
    ledger.finish_stage(reserved, disk_bytes);
    Ok(Some(IngestedStagedBlob {
        sha256: sha256_hex,
        raw_len,
        encoded_disk_bytes: disk_bytes,
        staged_path: Some(tmp_path),
        compressed: encoding == CAS_ENCODING_COMPRESSED,
    }))
}

#[allow(clippy::too_many_arguments)]
fn ingest_large_file_dual_staged(
    src: &mut fs::File,
    label: &str,
    recheck: &dyn Fn() -> Result<fs::Metadata, String>,
    initial_id: FileIdentity,
    blobs_dir: &Path,
    max_single_blob_bytes: u64,
    already_staged_hashes: &HashSet<String>,
    pre_checked_hash: Option<&str>,
    ledger: &mut CasBudgetLedger,
) -> Result<Option<IngestedStagedBlob>, String> {
    let raw_limit = (CAS_HEADER_LEN as u64).saturating_add(initial_id.len);
    let comp_limit = (CAS_HEADER_LEN as u64)
        .saturating_add(initial_id.len)
        .saturating_add(initial_id.len / 1000)
        .saturating_add(64);
    let total_reserved = ledger.reserve(raw_limit.saturating_add(comp_limit))?;

    static STAGE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = STAGE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let (pid, ts) = (std::process::id(), now_ms());
    let raw_tmp_path = blobs_dir.join(format!("ingest.tmp.{pid}.{ts}.{seq}.raw"));
    let comp_tmp_path = blobs_dir.join(format!("ingest.tmp.{pid}.{ts}.{seq}.z"));

    struct TempPairGuard(Option<PathBuf>, Option<PathBuf>);
    impl Drop for TempPairGuard {
        fn drop(&mut self) {
            if let Some(ref p) = self.0 {
                let _ = fs::remove_file(p);
            }
            if let Some(ref p) = self.1 {
                let _ = fs::remove_file(p);
            }
        }
    }
    let mut guard = TempPairGuard(Some(raw_tmp_path.clone()), Some(comp_tmp_path.clone()));

    let outcome = (|| -> Result<IngestedStagedBlob, String> {
        cas_fault_check("stage_temp_create")?;
        let raw_file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&raw_tmp_path)
            .map_err(|e| format!("CAS_STAGE_RAW_FAILED: {e}"))?;
        let comp_file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&comp_tmp_path)
            .map_err(|e| format!("CAS_STAGE_COMP_FAILED: {e}"))?;

        let mut raw_bw = BudgetedWriter::new(
            BufWriter::with_capacity(STREAM_CHUNK_BYTES, raw_file),
            raw_limit,
            "stage_write_raw",
        );
        let mut comp_bw = BudgetedWriter::new(
            BufWriter::with_capacity(STREAM_CHUNK_BYTES, comp_file),
            comp_limit,
            "stage_write_comp",
        );
        let placeholder = [0u8; CAS_HEADER_LEN];
        cas_fault_check("stage_header_write")?;
        raw_bw
            .write_all(&placeholder)
            .map_err(|e| format!("CAS_STAGE_RAW_HEADER_FAILED: {e}"))?;
        comp_bw
            .write_all(&placeholder)
            .map_err(|e| format!("CAS_STAGE_COMP_HEADER_FAILED: {e}"))?;

        let mut comp_encoder = ZlibEncoder::new(comp_bw, Compression::fast());
        let mut hasher = Sha256::new();
        let mut buf = [0u8; STREAM_CHUNK_BYTES];
        let mut raw_len = 0u64;
        loop {
            let n = src
                .read(&mut buf)
                .map_err(|e| format!("CAS_SOURCE_READ_FAILED: '{label}': {e}"))?;
            if n == 0 {
                break;
            }
            raw_len = raw_len.saturating_add(n as u64);
            if raw_len > initial_id.len || raw_len > max_single_blob_bytes {
                return Err(format!(
                    "CAS_SOURCE_MUTATED: '{label}' grew during streaming capture"
                ));
            }
            let chunk = &buf[..n];
            hasher.update(chunk);
            raw_bw
                .write_all(chunk)
                .map_err(|e| format!("CAS_STAGE_RAW_WRITE_FAILED: {e}"))?;
            comp_encoder
                .write_all(chunk)
                .map_err(|e| format!("CAS_STAGE_COMP_WRITE_FAILED: {e}"))?;
        }

        verify_source_unchanged(src, label, recheck, initial_id, raw_len)?;
        raw_bw
            .flush()
            .map_err(|e| format!("CAS_STAGE_RAW_FLUSH_FAILED: {e}"))?;
        let mut raw_file = raw_bw
            .into_inner()
            .into_inner()
            .map_err(|e| format!("CAS_STAGE_RAW_UNWRAP_FAILED: {e}"))?;
        cas_fault_check("codec_finalize")?;
        let mut comp_bw = comp_encoder
            .finish()
            .map_err(|e| format!("CAS_COMPRESS_FINALIZE_FAILED: {e}"))?;
        comp_bw
            .flush()
            .map_err(|e| format!("CAS_STAGE_COMP_FLUSH_FAILED: {e}"))?;
        let comp_total_len = comp_bw.written();
        let mut comp_file = comp_bw
            .into_inner()
            .into_inner()
            .map_err(|e| format!("CAS_STAGE_COMP_UNWRAP_FAILED: {e}"))?;
        let comp_payload_len = comp_total_len.saturating_sub(CAS_HEADER_LEN as u64);

        let raw_sha256: [u8; 32] = hasher.finalize().into();
        let sha256_hex = hex_lower_32(&raw_sha256);
        if let Some(expected) = pre_checked_hash {
            if expected != sha256_hex {
                return Err(format!(
                    "CAS_SOURCE_MUTATED: '{label}' content hash changed during capture"
                ));
            }
        }

        if already_staged_hashes.contains(&sha256_hex) {
            return Ok(IngestedStagedBlob {
                sha256: sha256_hex,
                raw_len,
                encoded_disk_bytes: 0,
                staged_path: None,
                compressed: false,
            });
        }
        let dest = blobs_dir.join(&sha256_hex);
        reject_symlink(&dest)?;
        if dest.exists() && validate_existing_blob_header(&dest, &sha256_hex, raw_len).is_ok() {
            return Ok(IngestedStagedBlob {
                sha256: sha256_hex,
                raw_len,
                encoded_disk_bytes: 0,
                staged_path: None,
                compressed: false,
            });
        }

        if comp_payload_len < raw_len {
            drop(raw_file);
            if let Some(p) = guard.0.take() {
                let _ = fs::remove_file(p);
            }
            let header = CasObjectHeader {
                version: CAS_OBJ_VERSION,
                encoding: CAS_ENCODING_COMPRESSED,
                codec_id: CAS_CODEC_ZLIB,
                raw_len,
                payload_len: comp_payload_len,
                raw_sha256,
            };
            comp_file
                .seek(SeekFrom::Start(0))
                .map_err(|e| format!("CAS_STAGE_COMP_SEEK_FAILED: {e}"))?;
            comp_file
                .write_all(&header.encode())
                .map_err(|e| format!("CAS_STAGE_COMP_HEADER_COMMIT_FAILED: {e}"))?;
            cas_fault_check("stage_sync")?;
            comp_file
                .sync_all()
                .map_err(|e| format!("CAS_STAGE_COMP_SYNC_FAILED: {e}"))?;
            cas_telemetry::record_file_sync();
            drop(comp_file);
            Ok(IngestedStagedBlob {
                sha256: sha256_hex,
                raw_len,
                encoded_disk_bytes: (CAS_HEADER_LEN as u64).saturating_add(comp_payload_len),
                staged_path: guard.1.take(),
                compressed: true,
            })
        } else {
            drop(comp_file);
            if let Some(p) = guard.1.take() {
                let _ = fs::remove_file(p);
            }
            let header = CasObjectHeader {
                version: CAS_OBJ_VERSION,
                encoding: CAS_ENCODING_RAW,
                codec_id: CAS_CODEC_NONE,
                raw_len,
                payload_len: raw_len,
                raw_sha256,
            };
            raw_file
                .seek(SeekFrom::Start(0))
                .map_err(|e| format!("CAS_STAGE_RAW_SEEK_FAILED: {e}"))?;
            raw_file
                .write_all(&header.encode())
                .map_err(|e| format!("CAS_STAGE_RAW_HEADER_COMMIT_FAILED: {e}"))?;
            cas_fault_check("stage_sync")?;
            raw_file
                .sync_all()
                .map_err(|e| format!("CAS_STAGE_RAW_SYNC_FAILED: {e}"))?;
            cas_telemetry::record_file_sync();
            drop(raw_file);
            Ok(IngestedStagedBlob {
                sha256: sha256_hex,
                raw_len,
                encoded_disk_bytes: (CAS_HEADER_LEN as u64).saturating_add(raw_len),
                staged_path: guard.0.take(),
                compressed: false,
            })
        }
    })();

    match outcome {
        Ok(res) => {
            ledger.finish_stage(total_reserved, res.encoded_disk_bytes);
            Ok(Some(res))
        }
        Err(e) => {
            ledger.release_reservation(total_reserved);
            Err(e)
        }
    }
}
