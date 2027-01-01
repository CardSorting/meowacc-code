// [LAYER: INFRASTRUCTURE]
use crate::infrastructure::workspace_cas_tx::{
    cas_fault_check, cas_telemetry, hex_lower_32, open_file_nofollow, stream_hash_file,
    CasObjectHeader, CAS_ENCODING_COMPRESSED, CAS_ENCODING_RAW, CAS_HEADER_LEN, CAS_OBJ_MAGIC,
};
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;

pub const STREAM_CHUNK_BYTES: usize = 64 * 1024;

pub(crate) fn reject_symlink(path: &Path) -> Result<(), String> {
    if let Ok(m) = fs::symlink_metadata(path) {
        if m.file_type().is_symlink() {
            return Err(format!("Refusing symlink: '{}'", path.display()));
        }
    }
    Ok(())
}

pub(crate) fn read_up_to<R: Read>(reader: &mut R, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut total = 0usize;
    while total < buf.len() {
        match reader.read(&mut buf[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(total)
}

/// Full O(1)-memory streaming cryptographic verification of an already-committed CAS object
/// (HCASOBJ v1 compressed, HCASOBJ v1 raw, or legacy raw) before accepting a deduplication hit.
///
/// Post-011 R2 reconciliation: verifies symlink safety, header invariants, full decompression
/// (for compressed HCASOBJ v1), exact raw length, zero trailing bytes, and full raw-content
/// `SHA-256 == expected_sha256` via `verify_blob_streaming`, so corrupted payloads are NEVER
/// accepted as valid dedup hits and are automatically healed by atomic replacement on capture.
pub fn validate_existing_blob_header(
    blob_path: &Path,
    expected_sha256: &str,
    expected_raw_len: u64,
) -> Result<(), String> {
    verify_blob_streaming(blob_path, expected_sha256, Some(expected_raw_len)).map(|_| ())
}

/// Zero-disk-write streaming probe on an already-opened descriptor-confined file.
pub fn probe_encoded_size_opened_file(
    f: &mut fs::File,
    max_single_blob_bytes: u64,
) -> Result<Option<(String, u64, u64)>, String> {
    let meta = f
        .metadata()
        .map_err(|e| format!("Failed stat opened file: {e}"))?;
    if !meta.is_file() || meta.len() > max_single_blob_bytes {
        return Ok(None);
    }
    struct CountingSink(u64);
    impl Write for CountingSink {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0 = self.0.saturating_add(buf.len() as u64);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut hasher = Sha256::new();
    let mut enc = ZlibEncoder::new(CountingSink(0), Compression::fast());
    let mut buf = [0u8; STREAM_CHUNK_BYTES];
    let mut raw_len = 0u64;
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| format!("Failed reading opened file: {e}"))?;
        if n == 0 {
            break;
        }
        raw_len = raw_len.saturating_add(n as u64);
        if raw_len > max_single_blob_bytes {
            return Ok(None);
        }
        hasher.update(&buf[..n]);
        let _ = enc.write_all(&buf[..n]);
    }
    let comp_len = enc.finish().map(|s| s.0).unwrap_or(raw_len);
    let winning_payload = if raw_len > 16 && comp_len < raw_len {
        comp_len
    } else {
        raw_len
    };
    let digest: [u8; 32] = hasher.finalize().into();
    Ok(Some((
        hex_lower_32(&digest),
        raw_len,
        (CAS_HEADER_LEN as u64).saturating_add(winning_payload),
    )))
}

/// Zero-disk-write streaming probe computing `(sha256, raw_len, exact_encoded_disk_bytes)`
/// in bounded O(1) memory via `Sha256` + `ZlibEncoder::new(CountingSink)` for accurate pre-eviction feasibility.
pub fn probe_encoded_size_streaming(
    path: &Path,
    max_single_blob_bytes: u64,
) -> Result<Option<(String, u64, u64)>, String> {
    reject_symlink(path)?;
    let mut f = match open_file_nofollow(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(format!(
                "Failed opening '{}' for probe: {e}",
                path.display()
            ))
        }
    };
    probe_encoded_size_opened_file(&mut f, max_single_blob_bytes)
}

fn stream_legacy_raw_body<W: Write>(
    file: &mut fs::File,
    prefix: &[u8],
    expected_raw_len: Option<u64>,
    hasher: &mut Sha256,
    buf: &mut [u8; STREAM_CHUNK_BYTES],
    writer: &mut W,
) -> Result<u64, String> {
    let mut decoded_len = 0u64;
    if !prefix.is_empty() {
        decoded_len = decoded_len.saturating_add(prefix.len() as u64);
        if expected_raw_len.is_some_and(|exp| decoded_len > exp) {
            return Err("CAS_INVALID_LENGTH: legacy raw blob exceeded expected length".to_string());
        }
        hasher.update(prefix);
        writer
            .write_all(prefix)
            .map_err(|e| format!("CAS_LEGACY_RESTORE_WRITE_FAILED: {e}"))?;
    }
    loop {
        let n = file
            .read(buf)
            .map_err(|e| format!("CAS_LEGACY_READ_FAILED: {e}"))?;
        if n == 0 {
            break;
        }
        decoded_len = decoded_len.saturating_add(n as u64);
        if expected_raw_len.is_some_and(|exp| decoded_len > exp) {
            return Err("CAS_INVALID_LENGTH: legacy raw blob exceeded expected length".to_string());
        }
        hasher.update(&buf[..n]);
        writer
            .write_all(&buf[..n])
            .map_err(|e| format!("CAS_LEGACY_RESTORE_WRITE_FAILED: {e}"))?;
    }
    if let Some(exp_raw) = expected_raw_len {
        if decoded_len != exp_raw {
            return Err(format!(
                "CAS_INVALID_LENGTH: legacy raw blob ({decoded_len}) != manifest size ({exp_raw})"
            ));
        }
    }
    Ok(decoded_len)
}

/// Streams a CAS blob (HCASOBJ v1 raw/compressed OR legacy raw) directly into `writer`
/// in bounded 64 KiB chunks, recomputing SHA-256 and verifying exact raw length and zero trailing bytes.
pub fn stream_decode_blob_to_writer<W: Write>(
    blob_path: &Path,
    expected_sha256: &str,
    expected_raw_len: Option<u64>,
    writer: &mut W,
) -> Result<u64, String> {
    reject_symlink(blob_path)?;
    let mut file = open_file_nofollow(blob_path)
        .map_err(|e| format!("CAS blob '{expected_sha256}' missing or unreadable: {e}"))?;
    let file_len = file
        .metadata()
        .map_err(|e| format!("CAS blob '{expected_sha256}' stat failed: {e}"))?
        .len();
    let mut prefix = [0u8; CAS_HEADER_LEN];
    let prefix_n = read_up_to(&mut file, &mut prefix)
        .map_err(|e| format!("CAS blob '{expected_sha256}' header read failed: {e}"))?;

    let mut hasher = Sha256::new();
    let mut buf = [0u8; STREAM_CHUNK_BYTES];
    let mut decoded_len = 0u64;

    if prefix_n >= CAS_OBJ_MAGIC.len() && prefix[0..8] == CAS_OBJ_MAGIC {
        let parsed = if prefix_n < CAS_HEADER_LEN {
            Err("CAS_CORRUPT_HEADER: truncated HCASOBJ header".to_string())
        } else {
            CasObjectHeader::decode_and_validate(
                &prefix,
                file_len,
                expected_sha256,
                expected_raw_len,
            )
        };
        match parsed {
            Ok(header) => {
                match header.encoding {
                    CAS_ENCODING_RAW => {
                        let mut limited = file.take(header.payload_len);
                        loop {
                            let n = limited
                                .read(&mut buf)
                                .map_err(|e| format!("CAS_RAW_READ_FAILED: {e}"))?;
                            if n == 0 {
                                break;
                            }
                            decoded_len = decoded_len.saturating_add(n as u64);
                            if decoded_len > header.raw_len {
                                return Err(
                                    "CAS_INVALID_LENGTH: raw payload exceeded declared raw_len"
                                        .to_string(),
                                );
                            }
                            hasher.update(&buf[..n]);
                            writer
                                .write_all(&buf[..n])
                                .map_err(|e| format!("CAS_RESTORE_WRITE_FAILED: {e}"))?;
                        }
                        if decoded_len != header.raw_len {
                            return Err(format!("CAS_TRUNCATED_STREAM: raw decoded ({decoded_len}) != declared ({})", header.raw_len));
                        }
                    }
                    CAS_ENCODING_COMPRESSED => {
                        let limited = BufReader::with_capacity(
                            STREAM_CHUNK_BYTES,
                            file.take(header.payload_len),
                        );
                        let mut decoder = ZlibDecoder::new(limited);
                        loop {
                            let n = decoder
                                .read(&mut buf)
                                .map_err(|e| format!("CAS_DECOMPRESS_FAILED: {e}"))?;
                            if n == 0 {
                                break;
                            }
                            decoded_len = decoded_len.saturating_add(n as u64);
                            if decoded_len > header.raw_len {
                                return Err("CAS_INVALID_LENGTH: decompressed bytes exceeded declared raw_len".to_string());
                            }
                            hasher.update(&buf[..n]);
                            writer
                                .write_all(&buf[..n])
                                .map_err(|e| format!("CAS_RESTORE_WRITE_FAILED: {e}"))?;
                        }
                        if decoded_len != header.raw_len {
                            return Err(format!("CAS_TRUNCATED_STREAM: decompressed ({decoded_len}) != declared ({})", header.raw_len));
                        }
                        if decoder.total_in() != header.payload_len {
                            return Err(format!(
                            "CAS_TRAILING_DATA: compressed stream consumed {} bytes != declared payload_len {}",
                            decoder.total_in(), header.payload_len
                        ));
                        }
                        let mut inner = decoder.into_inner();
                        let mut extra = [0u8; 1];
                        if inner.read(&mut extra).unwrap_or(1) != 0 {
                            return Err(
                                "CAS_TRAILING_DATA: unexpected bytes after compressed zlib stream"
                                    .to_string(),
                            );
                        }
                    }
                    _ => unreachable!("validated in decode_and_validate"),
                }
            }
            Err(hdr_err) => {
                if expected_raw_len == Some(file_len)
                    && stream_hash_file(blob_path, u64::MAX)
                        .ok()
                        .flatten()
                        .is_some_and(|(h, _)| h == expected_sha256)
                {
                    decoded_len = stream_legacy_raw_body(
                        &mut file,
                        &prefix[..prefix_n],
                        Some(file_len),
                        &mut hasher,
                        &mut buf,
                        writer,
                    )?;
                } else {
                    return Err(hdr_err);
                }
            }
        }
    } else {
        decoded_len = stream_legacy_raw_body(
            &mut file,
            &prefix[..prefix_n],
            expected_raw_len,
            &mut hasher,
            &mut buf,
            writer,
        )?;
    }

    let computed: [u8; 32] = hasher.finalize().into();
    let computed_hex = hex_lower_32(&computed);
    if computed_hex != expected_sha256 {
        return Err(format!(
            "CAS_HASH_MISMATCH: decoded sha256 ({computed_hex}) != expected ({expected_sha256})"
        ));
    }
    Ok(decoded_len)
}

pub fn verify_blob_streaming(
    blob_path: &Path,
    expected_sha256: &str,
    expected_raw_len: Option<u64>,
) -> Result<u64, String> {
    let mut sink = std::io::sink();
    stream_decode_blob_to_writer(blob_path, expected_sha256, expected_raw_len, &mut sink)
}

/// One-pass verified restoration staging into an already-opened descriptor-confined `File` handle:
/// decodes, verifies SHA-256 + length + zero trailing bytes, flushes, and `sync_all()`s directly.
pub fn stage_restore_blob_to_opened_file(
    blob_path: &Path,
    expected_sha256: &str,
    expected_raw_len: Option<u64>,
    dest_file: fs::File,
) -> Result<(), String> {
    struct RestoreWriteGuard<W> {
        inner: W,
    }
    impl<W: Write> Write for RestoreWriteGuard<W> {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            let n = self.inner.write(buf)?;
            if let Err(msg) = cas_fault_check("restore_temp_write") {
                return Err(std::io::Error::other(msg));
            }
            Ok(n)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            self.inner.flush()
        }
    }
    let mut bw = RestoreWriteGuard {
        inner: BufWriter::with_capacity(STREAM_CHUNK_BYTES, dest_file),
    };
    stream_decode_blob_to_writer(blob_path, expected_sha256, expected_raw_len, &mut bw)?;
    bw.flush().map_err(|e| format!("temp flush failed: {e}"))?;
    let f = bw
        .inner
        .into_inner()
        .map_err(|e| format!("temp unwrap failed: {e}"))?;
    cas_fault_check("restore_sync")?;
    f.sync_all().map_err(|e| format!("temp sync failed: {e}"))?;
    cas_telemetry::record_file_sync();
    Ok(())
}

/// Bounded decode helper used ONLY for unified text diffs of changed files in `diff_between`.
pub fn decode_blob_to_vec_bounded(
    blob_path: &Path,
    expected_sha256: &str,
    expected_raw_len: Option<u64>,
    max_bytes: u64,
) -> Result<Vec<u8>, String> {
    if let Some(exp) = expected_raw_len {
        if exp > max_bytes {
            return Err(format!(
                "Diff blob ({exp} bytes) exceeds {max_bytes} byte cap"
            ));
        }
    }
    struct BoundedVecWriter {
        buf: Vec<u8>,
        cap: usize,
    }
    impl Write for BoundedVecWriter {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            if self.buf.len().saturating_add(data.len()) > self.cap {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "decoded diff blob exceeded bounded memory cap",
                ));
            }
            self.buf.extend_from_slice(data);
            Ok(data.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut writer = BoundedVecWriter {
        buf: Vec::new(),
        cap: max_bytes.min(usize::MAX as u64) as usize,
    };
    stream_decode_blob_to_writer(blob_path, expected_sha256, expected_raw_len, &mut writer)?;
    Ok(writer.buf)
}
