// [LAYER: INFRASTRUCTURE]
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::Path;

pub const CAS_OBJ_MAGIC: [u8; 8] = *b"HCASOBJ\0";
pub const CAS_OBJ_VERSION: u8 = 1;
pub const CAS_ENCODING_RAW: u8 = 0;
pub const CAS_ENCODING_COMPRESSED: u8 = 1;
pub const CAS_CODEC_NONE: u8 = 0;
pub const CAS_CODEC_ZLIB: u8 = 1;
pub const CAS_HEADER_LEN: usize = 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CasObjectHeader {
    pub version: u8,
    pub encoding: u8,
    pub codec_id: u8,
    pub raw_len: u64,
    pub payload_len: u64,
    pub raw_sha256: [u8; 32],
}

impl CasObjectHeader {
    pub fn encode(&self) -> [u8; CAS_HEADER_LEN] {
        let mut out = [0u8; CAS_HEADER_LEN];
        out[0..8].copy_from_slice(&CAS_OBJ_MAGIC);
        out[8] = self.version;
        out[9] = self.encoding;
        out[10] = self.codec_id;
        out[11] = 0;
        out[12..20].copy_from_slice(&self.raw_len.to_be_bytes());
        out[20..28].copy_from_slice(&self.payload_len.to_be_bytes());
        out[28..60].copy_from_slice(&self.raw_sha256);
        out
    }

    pub fn decode_and_validate(
        bytes: &[u8; CAS_HEADER_LEN],
        actual_file_len: u64,
        expected_sha256: &str,
        expected_raw_len: Option<u64>,
    ) -> Result<Self, String> {
        if bytes[0..8] != CAS_OBJ_MAGIC {
            return Err("CAS_CORRUPT_HEADER: invalid magic".to_string());
        }
        let version = bytes[8];
        if version != CAS_OBJ_VERSION {
            return Err(format!(
                "CAS_UNSUPPORTED_VERSION: unsupported format version {version}"
            ));
        }
        let (encoding, codec_id, flags) = (bytes[9], bytes[10], bytes[11]);
        if flags != 0 {
            return Err(format!(
                "CAS_CORRUPT_HEADER: non-zero reserved flags {flags}"
            ));
        }
        match (encoding, codec_id) {
            (CAS_ENCODING_RAW, CAS_CODEC_NONE) | (CAS_ENCODING_COMPRESSED, CAS_CODEC_ZLIB) => {}
            _ => {
                return Err(format!(
                    "CAS_UNSUPPORTED_CODEC: invalid encoding={encoding} codec_id={codec_id}"
                ));
            }
        }
        let raw_len = u64::from_be_bytes(bytes[12..20].try_into().unwrap());
        let payload_len = u64::from_be_bytes(bytes[20..28].try_into().unwrap());
        let mut raw_sha256 = [0u8; 32];
        raw_sha256.copy_from_slice(&bytes[28..60]);
        if encoding == CAS_ENCODING_RAW && payload_len != raw_len {
            return Err(format!(
                "CAS_INVALID_LENGTH: raw object payload_len ({payload_len}) != raw_len ({raw_len})"
            ));
        }
        let expected_file_len = (CAS_HEADER_LEN as u64)
            .checked_add(payload_len)
            .ok_or_else(|| "CAS_INVALID_LENGTH: payload_len overflow".to_string())?;
        if actual_file_len != expected_file_len {
            return Err(format!(
                "CAS_TRUNCATED_OR_TRAILING: file length ({actual_file_len}) != header+payload ({expected_file_len})"
            ));
        }
        if let Some(exp_raw) = expected_raw_len {
            if raw_len != exp_raw {
                return Err(format!(
                    "CAS_INVALID_LENGTH: header raw_len ({raw_len}) != manifest size ({exp_raw})"
                ));
            }
        }
        let header_hex = hex_lower_32(&raw_sha256);
        if header_hex != expected_sha256 {
            return Err(format!(
                "CAS_HASH_MISMATCH: header sha256 ({header_hex}) != object identity ({expected_sha256})"
            ));
        }
        Ok(Self {
            version,
            encoding,
            codec_id,
            raw_len,
            payload_len,
            raw_sha256,
        })
    }
}

pub fn hex_lower_32(bytes: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn sync_dir(dir: &Path) {
    let _ = sync_dir_strict(dir);
}

pub fn sync_dir_strict(dir: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        let d = fs::File::open(dir)
            .map_err(|e| format!("CAS_DIR_SYNC_OPEN_FAILED: '{}': {e}", dir.display()))?;
        d.sync_all()
            .map_err(|e| format!("CAS_DIR_SYNC_FAILED: '{}': {e}", dir.display()))?;
        cas_telemetry::record_dir_sync();
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
    }
    Ok(())
}

/// Real lock-free atomic persistence telemetry counters (always active, zero lock overhead).
/// Used to verify exact file syncs, directory syncs, journal writes, hardlink backups, and staging bytes.
pub mod cas_telemetry {
    use std::sync::atomic::{AtomicU64, Ordering};

    static FILE_SYNCS: AtomicU64 = AtomicU64::new(0);
    static DIR_SYNCS: AtomicU64 = AtomicU64::new(0);
    static JOURNAL_WRITES: AtomicU64 = AtomicU64::new(0);
    static LINKAT_BACKUPS: AtomicU64 = AtomicU64::new(0);
    static STAGING_BYTES: AtomicU64 = AtomicU64::new(0);

    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub struct CasTelemetrySnapshot {
        pub file_syncs: u64,
        pub dir_syncs: u64,
        pub journal_writes: u64,
        pub linkat_backups: u64,
        pub staging_bytes: u64,
    }

    #[inline]
    pub fn record_file_sync() {
        FILE_SYNCS.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn record_dir_sync() {
        DIR_SYNCS.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn record_journal_write() {
        JOURNAL_WRITES.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn record_linkat_backup() {
        LINKAT_BACKUPS.fetch_add(1, Ordering::Relaxed);
    }
    #[inline]
    pub fn record_staging_bytes(n: u64) {
        STAGING_BYTES.fetch_add(n, Ordering::Relaxed);
    }

    pub fn snapshot() -> CasTelemetrySnapshot {
        CasTelemetrySnapshot {
            file_syncs: FILE_SYNCS.load(Ordering::Relaxed),
            dir_syncs: DIR_SYNCS.load(Ordering::Relaxed),
            journal_writes: JOURNAL_WRITES.load(Ordering::Relaxed),
            linkat_backups: LINKAT_BACKUPS.load(Ordering::Relaxed),
            staging_bytes: STAGING_BYTES.load(Ordering::Relaxed),
        }
    }

    pub fn delta(
        before: CasTelemetrySnapshot,
        after: CasTelemetrySnapshot,
    ) -> CasTelemetrySnapshot {
        CasTelemetrySnapshot {
            file_syncs: after.file_syncs.saturating_sub(before.file_syncs),
            dir_syncs: after.dir_syncs.saturating_sub(before.dir_syncs),
            journal_writes: after.journal_writes.saturating_sub(before.journal_writes),
            linkat_backups: after.linkat_backups.saturating_sub(before.linkat_backups),
            staging_bytes: after.staging_bytes.saturating_sub(before.staging_bytes),
        }
    }
}

/// Exact logical-byte storage admission ledger operating under exclusive `CasLock`.
/// Enforces: `committed + reserved + staged <= max_bytes` at every observable point during ingestion.
/// Explicitly accounts for logical bytes of `blobs/` + `manifests/` + active staging reservations;
/// does not claim physical filesystem block quota enforcement.
#[derive(Debug, Clone)]
pub struct CasBudgetLedger {
    committed: u64,
    reserved: u64,
    staged: u64,
    max_bytes: u64,
}

impl CasBudgetLedger {
    pub fn new(committed: u64, max_bytes: u64) -> Self {
        Self {
            committed,
            reserved: 0,
            staged: 0,
            max_bytes,
        }
    }

    #[inline]
    pub fn committed(&self) -> u64 {
        self.committed
    }

    #[inline]
    pub fn reserved(&self) -> u64 {
        self.reserved
    }

    #[inline]
    pub fn staged(&self) -> u64 {
        self.staged
    }

    #[inline]
    pub fn max_bytes(&self) -> u64 {
        self.max_bytes
    }

    #[inline]
    pub fn total_accounted(&self) -> u64 {
        self.committed
            .saturating_add(self.reserved)
            .saturating_add(self.staged)
    }

    pub fn set_committed(&mut self, committed: u64) {
        self.committed = committed;
    }

    pub fn can_reserve(&self, bytes: u64) -> bool {
        self.total_accounted().saturating_add(bytes) <= self.max_bytes
    }

    pub fn reserve(&mut self, bytes: u64) -> Result<u64, String> {
        cas_fault_check("reservation_update")?;
        let projected = self.total_accounted().saturating_add(bytes);
        if projected > self.max_bytes {
            return Err(format!(
                "CAS_BUDGET_EXCEEDED: committed ({}) + reserved ({}) + staged ({}) + request ({bytes}) = {projected} exceeds workspace CAS logical budget ({} bytes); existing snapshots preserved",
                self.committed, self.reserved, self.staged, self.max_bytes
            ));
        }
        self.reserved = self.reserved.saturating_add(bytes);
        Ok(bytes)
    }

    /// Transitions a reservation into actual committed-staging bytes (or 0 on deduplication).
    /// Prevents double-counting or omission across `reserved -> staged`.
    pub fn finish_stage(&mut self, reserved_amount: u64, actual_staged_bytes: u64) {
        self.reserved = self.reserved.saturating_sub(reserved_amount);
        self.staged = self.staged.saturating_add(actual_staged_bytes);
    }

    pub fn release_reservation(&mut self, reserved_amount: u64) {
        let _ = cas_fault_check("reservation_release");
        self.reserved = self.reserved.saturating_sub(reserved_amount);
    }

    pub fn clear_staged(&mut self) {
        self.staged = 0;
    }
}

/// Write wrapper that enforces a hard upper bound equal to the pre-acquired staging reservation.
pub struct BudgetedWriter<W> {
    inner: W,
    written: u64,
    limit: u64,
    fault_tag: &'static str,
}

impl<W> BudgetedWriter<W> {
    pub fn new(inner: W, limit: u64, fault_tag: &'static str) -> Self {
        Self {
            inner,
            written: 0,
            limit,
            fault_tag,
        }
    }

    pub fn written(&self) -> u64 {
        self.written
    }

    pub fn into_inner(self) -> W {
        self.inner
    }
}

impl<W: Write> Write for BudgetedWriter<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if let Err(msg) = cas_fault_check(self.fault_tag) {
            return Err(std::io::Error::other(msg));
        }
        let next = self.written.saturating_add(buf.len() as u64);
        if next > self.limit {
            return Err(std::io::Error::new(
                std::io::ErrorKind::WriteZero,
                format!(
                    "CAS_BUDGET_EXCEEDED: staging write ({next} bytes) exceeded reservation ({} bytes)",
                    self.limit
                ),
            ));
        }
        let n = self.inner.write(buf)?;
        self.written = self.written.saturating_add(n as u64);
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

#[inline]
pub fn cas_fault_check(point: &str) -> Result<(), String> {
    #[cfg(test)]
    {
        fault_injection::check(point)
    }
    #[cfg(not(test))]
    {
        let _ = point;
        Ok(())
    }
}

/// Opens a regular file for reading with `O_NOFOLLOW` on macOS/Linux.
pub fn open_file_nofollow(path: &Path) -> std::io::Result<fs::File> {
    let mut opts = fs::OpenOptions::new();
    opts.read(true);
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(0x0100);
    }
    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "x86", target_arch = "riscv64")
    ))]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(0x20000);
    }
    #[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(0x8000);
    }
    opts.open(path)
}

/// Streams an already-opened `File` handle to compute its SHA-256 hex digest and byte count.
pub fn stream_hash_opened_file(file: &mut fs::File) -> Result<(String, u64), String> {
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Failed hashing opened file: {e}"))?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        hasher.update(&buf[..n]);
    }
    let digest: [u8; 32] = hasher.finalize().into();
    Ok((hex_lower_32(&digest), total))
}

/// One-pass streaming SHA-256 hash of a path using a fixed 64 KiB buffer (zero whole-blob Vec).
pub fn stream_hash_file(
    path: &Path,
    max_single_blob_bytes: u64,
) -> Result<Option<(String, u64)>, String> {
    if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(format!("Refusing symlink: '{}'", path.display()));
    }
    let mut f = match open_file_nofollow(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(format!(
                "Failed opening '{}' for hashing: {e}",
                path.display()
            ))
        }
    };
    let meta = f
        .metadata()
        .map_err(|e| format!("Failed stat '{}': {e}", path.display()))?;
    if !meta.is_file() || meta.len() > max_single_blob_bytes {
        return Ok(None);
    }
    let (hex, total) = stream_hash_opened_file(&mut f)?;
    if total > max_single_blob_bytes {
        return Ok(None);
    }
    Ok(Some((hex, total)))
}

/// Deterministic fault-injection and real-subprocess SIGKILL pause seam (compiled ONLY under `#[cfg(test)]`).
/// Zero runtime overhead in production builds.
#[cfg(test)]
pub mod fault_injection {
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicUsize, Ordering};

    type HookFn = Box<dyn FnOnce()>;

    thread_local! {
        static ACTIVE_FAULT: RefCell<Option<(String, usize)>> = const { RefCell::new(None) };
        static ACTIVE_HOOK: RefCell<Option<(String, usize, HookFn)>> = const { RefCell::new(None) };
    }

    static PAUSE_HITS: AtomicUsize = AtomicUsize::new(0);

    pub struct ScopedFaultGuard;

    impl Drop for ScopedFaultGuard {
        fn drop(&mut self) {
            ACTIVE_FAULT.with(|f| *f.borrow_mut() = None);
            ACTIVE_HOOK.with(|h| *h.borrow_mut() = None);
        }
    }

    /// Arm a deterministic injected error on the `nth` (1-indexed) hit of `point` on the current thread.
    pub fn arm_fault(point: &str, trigger_on_hit: usize) -> ScopedFaultGuard {
        ACTIVE_FAULT.with(|f| *f.borrow_mut() = Some((point.to_string(), trigger_on_hit.max(1))));
        ScopedFaultGuard
    }

    /// Arm a deterministic adversarial callback on the `nth` (1-indexed) hit of `point` on the current thread.
    pub fn arm_hook<F: FnOnce() + 'static>(
        point: &str,
        trigger_on_hit: usize,
        cb: F,
    ) -> ScopedFaultGuard {
        ACTIVE_HOOK.with(|h| {
            *h.borrow_mut() = Some((point.to_string(), trigger_on_hit.max(1), Box::new(cb)))
        });
        ScopedFaultGuard
    }

    pub fn check(point: &str) -> Result<(), String> {
        // Real subprocess SIGKILL pause hook (only when explicitly enabled via env var in test subprocess)
        if let Ok(pause_point) = std::env::var("HEAV3NS_CAS_PAUSE_AT") {
            if pause_point == point {
                let target_hit: usize = std::env::var("HEAV3NS_CAS_PAUSE_HIT")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(1)
                    .max(1);
                let hit = PAUSE_HITS.fetch_add(1, Ordering::SeqCst) + 1;
                if hit == target_hit {
                    use std::io::Write;
                    println!("CAS_PAUSED:{point}");
                    let _ = std::io::stdout().flush();
                    std::thread::sleep(std::time::Duration::from_secs(60));
                }
            }
        }
        let hook_to_run = ACTIVE_HOOK.with(|cell| {
            let mut slot = cell.borrow_mut();
            let trigger = match slot.as_mut() {
                Some((ref target, ref mut remaining, _)) if target == point => {
                    if *remaining <= 1 {
                        true
                    } else {
                        *remaining -= 1;
                        false
                    }
                }
                _ => false,
            };
            if trigger {
                slot.take().map(|(_, _, cb)| cb)
            } else {
                None
            }
        });
        if let Some(cb) = hook_to_run {
            cb();
        }
        ACTIVE_FAULT.with(|cell| {
            let mut slot = cell.borrow_mut();
            if let Some((ref target, ref mut remaining)) = *slot {
                if target == point {
                    if *remaining <= 1 {
                        *slot = None;
                        return Err(format!("CAS_INJECTED_FAULT:{point}"));
                    }
                    *remaining -= 1;
                }
            }
            Ok(())
        })
    }
}
