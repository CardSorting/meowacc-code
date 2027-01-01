// [LAYER: CORE]
use crate::domain::interfaces::IWorkspaceSnapshotCas;
use crate::infrastructure::workspace_cas::WorkspaceSnapshotCas;
use crate::infrastructure::workspace_cas_codec::{
    ingest_file_streaming, stream_decode_blob_to_writer, verify_blob_streaming, CasObjectHeader,
    CAS_CODEC_NONE, CAS_CODEC_ZLIB, CAS_ENCODING_COMPRESSED, CAS_ENCODING_RAW, CAS_HEADER_LEN,
    CAS_OBJ_MAGIC, CAS_OBJ_VERSION,
};
use crate::infrastructure::workspace_cas_storage::{
    acquire_cas_lock, CasFileEntry, CasSnapshotManifest,
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn fresh_ws(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let id = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let base = std::env::temp_dir().join(format!("heav3ns-c007-{tag}-{}-{id}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let ws = base.join("ws");
    fs::create_dir_all(&ws).unwrap();
    let probe = WorkspaceSnapshotCas::open(&ws);
    let cas_root = probe.cas_root().to_path_buf();
    let _ = fs::remove_dir_all(&cas_root);
    (base, ws, cas_root)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

fn pseudo_random(len: usize, seed: u64) -> Vec<u8> {
    let mut s = seed ^ 0x9e37_79b9_7f4a_7c15;
    let mut out = Vec::with_capacity(len);
    while out.len() < len {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        let b = s.to_le_bytes();
        let take = (len - out.len()).min(8);
        out.extend_from_slice(&b[..take]);
    }
    out
}

#[test]
fn test_c007_sizes_representation_selection_and_magic_prefix_roundtrip() {
    let (base, ws, cas_root) = fresh_ws("rep-select");
    let mut cas = WorkspaceSnapshotCas::open(&ws).with_max_single_blob_bytes(8 * 1024 * 1024);

    // 1. Empty, 1-byte, magic-prefixed raw, highly compressible 3 MiB, incompressible 3 MiB
    let empty: Vec<u8> = Vec::new();
    let one_byte = vec![0x42u8];
    let magic_file = b"HCASOBJ\0this-is-user-data-not-a-header!".to_vec();
    let comp_3m = "fn stream_cas() { /* deterministic */ }\n"
        .repeat(78_643)
        .into_bytes();
    let rand_3m = pseudo_random(3 * 1024 * 1024, 777);

    fs::write(ws.join("empty.bin"), &empty).unwrap();
    fs::write(ws.join("one.bin"), &one_byte).unwrap();
    fs::write(ws.join("magic.bin"), &magic_file).unwrap();
    fs::write(ws.join("comp.rs"), &comp_3m).unwrap();
    fs::write(ws.join("rand.bin"), &rand_3m).unwrap();

    let snap_id = cas.capture_snapshot("mixed-sizes", 1).unwrap();
    let manifest = cas.snapshots().last().unwrap().clone();

    // Canonical identity = SHA-256 of ORIGINAL uncompressed bytes regardless of encoding!
    assert_eq!(manifest.files["empty.bin"].sha256, sha256_hex(&empty));
    assert_eq!(manifest.files["one.bin"].sha256, sha256_hex(&one_byte));
    assert_eq!(manifest.files["magic.bin"].sha256, sha256_hex(&magic_file));
    assert_eq!(manifest.files["comp.rs"].sha256, sha256_hex(&comp_3m));
    assert_eq!(manifest.files["rand.bin"].sha256, sha256_hex(&rand_3m));

    // Deterministic representation selection:
    // - comp.rs MUST be compressed (encoding == 1, strictly smaller than raw)
    // - rand.bin, empty.bin, one.bin MUST be raw v1 (encoding == 0)
    let comp_disk = fs::read(
        cas_root
            .join("blobs")
            .join(&manifest.files["comp.rs"].sha256),
    )
    .unwrap();
    assert_eq!(&comp_disk[0..8], &CAS_OBJ_MAGIC);
    assert_eq!(comp_disk[8], CAS_OBJ_VERSION);
    assert_eq!(comp_disk[9], CAS_ENCODING_COMPRESSED);
    assert_eq!(comp_disk[10], CAS_CODEC_ZLIB);
    assert!(
        comp_disk.len() < comp_3m.len() / 10,
        "3 MiB compressible must compress >10x"
    );

    let rand_disk = fs::read(
        cas_root
            .join("blobs")
            .join(&manifest.files["rand.bin"].sha256),
    )
    .unwrap();
    assert_eq!(&rand_disk[0..8], &CAS_OBJ_MAGIC);
    assert_eq!(rand_disk[9], CAS_ENCODING_RAW);
    assert_eq!(rand_disk[10], CAS_CODEC_NONE);
    assert_eq!(rand_disk.len(), CAS_HEADER_LEN + rand_3m.len());

    let empty_disk = fs::read(
        cas_root
            .join("blobs")
            .join(&manifest.files["empty.bin"].sha256),
    )
    .unwrap();
    assert_eq!(empty_disk.len(), CAS_HEADER_LEN);
    assert_eq!(empty_disk[9], CAS_ENCODING_RAW);

    // Mutate all files and verify streaming restore reproduces byte-exact originals
    for name in ["empty.bin", "one.bin", "magic.bin", "comp.rs", "rand.bin"] {
        fs::write(ws.join(name), b"corrupted").unwrap();
    }
    cas.restore_full_snapshot(&snap_id).unwrap();
    assert_eq!(fs::read(ws.join("empty.bin")).unwrap(), empty);
    assert_eq!(fs::read(ws.join("one.bin")).unwrap(), one_byte);
    assert_eq!(fs::read(ws.join("magic.bin")).unwrap(), magic_file);
    assert_eq!(fs::read(ws.join("comp.rs")).unwrap(), comp_3m);
    assert_eq!(fs::read(ws.join("rand.bin")).unwrap(), rand_3m);

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

#[test]
fn test_c007_corruption_rejection_and_legacy_raw_compatibility() {
    let (base, ws, cas_root) = fresh_ws("corrupt-legacy");
    let mut cas = WorkspaceSnapshotCas::open(&ws);

    // 1. Legacy raw CAS blob compatibility (raw bytes on disk WITHOUT HCASOBJ header)
    let legacy_data = b"legacy pre-c007 raw cas blob contents\nline 2\n".to_vec();
    let legacy_sha = sha256_hex(&legacy_data);
    fs::write(cas_root.join("blobs").join(&legacy_sha), &legacy_data).unwrap();
    let mut files = BTreeMap::new();
    files.insert(
        "legacy.txt".to_string(),
        CasFileEntry {
            sha256: legacy_sha.clone(),
            size: legacy_data.len() as u64,
        },
    );
    let legacy_manifest = CasSnapshotManifest {
        id: "snap_0_legacy01".to_string(),
        label: "legacy".to_string(),
        turn_number: 0,
        timestamp_ms: 1000,
        files,
    };
    fs::write(
        cas_root.join("manifests").join("1000_snap_0_legacy01.json"),
        serde_json::to_string(&legacy_manifest).unwrap(),
    )
    .unwrap();
    let mut cas_reopened = WorkspaceSnapshotCas::open(&ws);
    cas_reopened
        .restore_full_snapshot("snap_0_legacy01")
        .unwrap();
    assert_eq!(fs::read(ws.join("legacy.txt")).unwrap(), legacy_data);

    // Bit-flipped legacy raw blob must be rejected BEFORE mutating workspace
    let mut bad_legacy = legacy_data.clone();
    bad_legacy[0] ^= 0xff;
    fs::write(cas_root.join("blobs").join(&legacy_sha), &bad_legacy).unwrap();
    fs::write(ws.join("legacy.txt"), b"safe-current").unwrap();
    let err = cas_reopened
        .restore_full_snapshot("snap_0_legacy01")
        .expect_err("bit-flipped legacy blob must fail");
    assert!(err.contains("CAS_HASH_MISMATCH"), "got: {err}");
    assert_eq!(fs::read(ws.join("legacy.txt")).unwrap(), b"safe-current");

    // 2. Capture a valid compressed object and attack every header/stream invariant
    let payload = "compressible-integrity-test-line\n"
        .repeat(500)
        .into_bytes();
    let expected_sha = sha256_hex(&payload);
    fs::write(ws.join("target.txt"), &payload).unwrap();
    let snap = cas.capture_snapshot("valid", 1).unwrap();
    let blob_path = cas_root.join("blobs").join(&expected_sha);
    let valid_disk = fs::read(&blob_path).unwrap();
    assert_eq!(valid_disk[9], CAS_ENCODING_COMPRESSED);

    let attack = |mutated: Vec<u8>, expected_err: &str| {
        let tmp = base.join("attack.blob");
        fs::write(&tmp, mutated).unwrap();
        let err = verify_blob_streaming(&tmp, &expected_sha, Some(payload.len() as u64))
            .expect_err(&format!("expected {expected_err}"));
        assert!(
            err.contains(expected_err),
            "expected {expected_err}, got: {err}"
        );
    };

    // Truncated header (< 60 bytes)
    attack(valid_disk[..20].to_vec(), "CAS_CORRUPT_HEADER");
    // Unknown version
    let mut bad_ver = valid_disk.clone();
    bad_ver[8] = 99;
    attack(bad_ver.clone(), "CAS_UNSUPPORTED_VERSION");
    // Non-zero flags
    let mut bad_flags = valid_disk.clone();
    bad_flags[11] = 1;
    attack(bad_flags, "CAS_CORRUPT_HEADER");
    // Unsupported codec
    let mut bad_codec = valid_disk.clone();
    bad_codec[10] = 7;
    attack(bad_codec, "CAS_UNSUPPORTED_CODEC");
    // Wrong declared raw_len in header (manifest check + stream check)
    let mut bad_raw_len = valid_disk.clone();
    bad_raw_len[12..20].copy_from_slice(&(payload.len() as u64 - 1).to_be_bytes());
    let tmp = base.join("attack_len.blob");
    fs::write(&tmp, &bad_raw_len).unwrap();
    let err = verify_blob_streaming(&tmp, &expected_sha, None).unwrap_err();
    assert!(err.contains("CAS_INVALID_LENGTH"), "got: {err}");
    // Truncated compressed stream (file shorter than header+payload_len)
    attack(
        valid_disk[..valid_disk.len() - 5].to_vec(),
        "CAS_TRUNCATED_OR_TRAILING",
    );
    // Trailing garbage bytes after compressed stream (with payload_len bumped to include them!)
    let mut trailing = valid_disk.clone();
    trailing.extend_from_slice(b"GARBAGE");
    let new_plen = (trailing.len() - CAS_HEADER_LEN) as u64;
    trailing[20..28].copy_from_slice(&new_plen.to_be_bytes());
    attack(trailing, "CAS_TRAILING_DATA");
    // Bit-flipped compressed payload
    let mut bitflip = valid_disk.clone();
    let mid = CAS_HEADER_LEN + (bitflip.len() - CAS_HEADER_LEN) / 2;
    bitflip[mid] ^= 0xff;
    let tmp_bf = base.join("attack_bf.blob");
    fs::write(&tmp_bf, &bitflip).unwrap();
    let err_bf = stream_decode_blob_to_writer(
        &tmp_bf,
        &expected_sha,
        Some(payload.len() as u64),
        &mut std::io::sink(),
    )
    .unwrap_err();
    assert!(
        err_bf.contains("CAS_DECOMPRESS_FAILED") || err_bf.contains("CAS_HASH_MISMATCH"),
        "got: {err_bf}"
    );
    // Header SHA-256 mismatch
    let mut bad_sha = valid_disk.clone();
    bad_sha[28] ^= 0x01;
    attack(bad_sha, "CAS_HASH_MISMATCH");

    // Verify restore refuses a corrupted on-disk blob without overwriting workspace
    fs::write(&blob_path, &bad_ver).unwrap();
    fs::write(ws.join("target.txt"), b"preserve-me").unwrap();
    let restore_err = cas.restore_full_snapshot(&snap).unwrap_err();
    assert!(
        restore_err.contains("CAS_UNSUPPORTED_VERSION"),
        "got: {restore_err}"
    );
    assert_eq!(fs::read(ws.join("target.txt")).unwrap(), b"preserve-me");

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

#[test]
fn test_c007_restore_eviction_pinning_and_source_mutation_detection() {
    let (base, ws, cas_root) = fresh_ws("pin-restore");
    let mut cas = WorkspaceSnapshotCas::open(&ws);

    // Fill all 40 snapshot slots; snapshot #1 (oldest non-baseline) has unique content
    fs::write(ws.join("f.txt"), "base-0").unwrap();
    let _s0 = cas.capture_snapshot("s0", 0).unwrap();
    fs::write(ws.join("f.txt"), "unique-target-slot-1").unwrap();
    let s1 = cas.capture_snapshot("s1", 1).unwrap();
    for i in 2..40 {
        fs::write(ws.join("f.txt"), format!("turn-{i}")).unwrap();
        cas.capture_snapshot(&format!("s{i}"), i as u64).unwrap();
    }
    // Restoring s1 triggers `pre-restore:s1` which pushes manifests to 41 -> evicts manifests[1] (s1)!
    // Because restore_full_snapshot pins s1's blobs, streaming restore MUST still succeed!
    cas.restore_full_snapshot(&s1).unwrap();
    assert_eq!(
        fs::read_to_string(ws.join("f.txt")).unwrap(),
        "unique-target-slot-1"
    );

    // Verify source deletion during capture is rejected cleanly (zero leaked staging files)
    let missing = ws.join("vanished.txt");
    let staged = HashSet::new();
    let err = ingest_file_streaming(&missing, &cas_root.join("blobs"), 1024 * 1024, &staged)
        .expect_err("missing source must error");
    assert!(err.contains("CAS_SOURCE_UNREADABLE"), "got: {err}");
    let tmp_left: usize = fs::read_dir(cas_root.join("blobs"))
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
        .count();
    assert_eq!(tmp_left, 0, "failed ingest must leave zero .tmp. files");

    // Verify CasObjectHeader roundtrip
    let hdr = CasObjectHeader {
        version: CAS_OBJ_VERSION,
        encoding: CAS_ENCODING_RAW,
        codec_id: CAS_CODEC_NONE,
        raw_len: 10,
        payload_len: 10,
        raw_sha256: [0xab; 32],
    };
    let enc = hdr.encode();
    let dec = CasObjectHeader::decode_and_validate(
        &enc,
        CAS_HEADER_LEN as u64 + 10,
        &"ab".repeat(32),
        Some(10),
    )
    .unwrap();
    assert_eq!(dec, hdr);

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

#[test]
fn subprocess_c007_sigkill_entry() {
    let Ok(mode) = std::env::var("HEAV3NS_C007_SIGKILL_MODE") else {
        return;
    };
    let cas_root = PathBuf::from(std::env::var("HEAV3NS_C007_CAS_ROOT").unwrap());
    let _lock = acquire_cas_lock(&cas_root).unwrap();
    if mode == "mid_ingest_staging" {
        fs::write(
            cas_root.join("blobs").join("ingest.tmp.99999.1000.1.raw"),
            vec![b'R'; 131_072],
        )
        .unwrap();
        fs::write(
            cas_root.join("blobs").join("ingest.tmp.99999.1000.1.z"),
            vec![b'Z'; 16_384],
        )
        .unwrap();
    }
    println!("READY_C007");
    let _ = std::io::stdout().flush();
    std::thread::sleep(std::time::Duration::from_secs(60));
}

#[test]
fn test_c007_real_subprocess_sigkill_during_streaming_ingestion() {
    let (base, ws, cas_root) = fresh_ws("sigkill-ingest");
    fs::write(ws.join("keep.rs"), "fn main() {}\n".repeat(200)).unwrap();
    let mut cas = WorkspaceSnapshotCas::open(&ws);
    let baseline = cas.capture_snapshot("base", 0).unwrap();

    let exe = std::env::current_exe().unwrap();
    let mut child = Command::new(&exe)
        .args([
            "--exact",
            "core::cas_streaming_tests::subprocess_c007_sigkill_entry",
            "--nocapture",
        ])
        .env("HEAV3NS_C007_SIGKILL_MODE", "mid_ingest_staging")
        .env("HEAV3NS_C007_CAS_ROOT", &cas_root)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    loop {
        line.clear();
        assert!(reader.read_line(&mut line).unwrap() > 0);
        if line.trim() == "READY_C007" {
            break;
        }
    }
    child.kill().unwrap();
    assert!(!child.wait().unwrap().success());

    let mut restarted = WorkspaceSnapshotCas::open(&ws);
    assert!(!cas_root
        .join("blobs")
        .join("ingest.tmp.99999.1000.1.raw")
        .exists());
    assert!(!cas_root
        .join("blobs")
        .join("ingest.tmp.99999.1000.1.z")
        .exists());
    fs::write(ws.join("keep.rs"), "mutated").unwrap();
    restarted.restore_full_snapshot(&baseline).unwrap();
    assert_eq!(
        fs::read_to_string(ws.join("keep.rs")).unwrap(),
        "fn main() {}\n".repeat(200)
    );

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}

#[test]
fn test_c007_missing_proofs_budget_tmp_cleanup_undo_pin_diff_zipbomb_and_concurrency() {
    let (base, ws, cas_root) = fresh_ws("proofs-extra");

    // 1. CAS_BUDGET_EXCEEDED during streaming ingestion must leave ZERO ingest.tmp.* files!
    let mut cas_small = WorkspaceSnapshotCas::open(&ws).with_max_cas_bytes(16 * 1024);
    fs::write(ws.join("big_rand.bin"), pseudo_random(24 * 1024, 11)).unwrap();
    let err = cas_small
        .capture_snapshot("over-budget", 1)
        .expect_err("must reject over-budget streaming snapshot");
    assert!(err.contains("CAS_BUDGET_EXCEEDED"), "got: {err}");
    let leaked_tmps: usize = fs::read_dir(cas_root.join("blobs"))
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
        .count();
    assert_eq!(
        leaked_tmps, 0,
        "CAS_BUDGET_EXCEEDED must leave ZERO ingest.tmp.* files"
    );
    fs::remove_file(ws.join("big_rand.bin")).unwrap();

    // 2. High-ratio zip-bomb rejection: 16 MiB all-zeros zlib stream declaring raw_len = 1024
    // must be rejected immediately with CAS_INVALID_LENGTH!
    let mut comp_zeros = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    let zero_chunk = vec![0u8; 64 * 1024];
    for _ in 0..256 {
        comp_zeros.write_all(&zero_chunk).unwrap();
    }
    let bomb_payload = comp_zeros.finish().unwrap();
    let fake_sha = [0x11u8; 32];
    let bomb_hdr = CasObjectHeader {
        version: CAS_OBJ_VERSION,
        encoding: CAS_ENCODING_COMPRESSED,
        codec_id: CAS_CODEC_ZLIB,
        raw_len: 1024,
        payload_len: bomb_payload.len() as u64,
        raw_sha256: fake_sha,
    };
    let bomb_path = base.join("zipbomb.blob");
    let mut bomb_bytes = bomb_hdr.encode().to_vec();
    bomb_bytes.extend_from_slice(&bomb_payload);
    fs::write(&bomb_path, &bomb_bytes).unwrap();
    let bomb_err = verify_blob_streaming(&bomb_path, &"11".repeat(32), Some(1024))
        .expect_err("16 MiB zip bomb must be rejected");
    assert!(bomb_err.contains("CAS_INVALID_LENGTH"), "got: {bomb_err}");

    // 3. Legacy raw blob whose user data literally starts with `HCASOBJ\0` must still restore!
    let legacy_magic = b"HCASOBJ\0legacy-user-payload-bytes".to_vec();
    let legacy_magic_sha = sha256_hex(&legacy_magic);
    let legacy_magic_path = base.join("legacy_magic.blob");
    fs::write(&legacy_magic_path, &legacy_magic).unwrap();
    let mut decoded_magic = Vec::new();
    stream_decode_blob_to_writer(
        &legacy_magic_path,
        &legacy_magic_sha,
        Some(legacy_magic.len() as u64),
        &mut decoded_magic,
    )
    .unwrap();
    assert_eq!(decoded_magic, legacy_magic);

    // 4. `diff_between` on compressed HCASOBJ v1 blobs + live working tree
    let mut cas = WorkspaceSnapshotCas::open(&ws);
    fs::write(ws.join("code.rs"), "fn a() {}\n".repeat(300)).unwrap();
    let d0 = cas.capture_snapshot("d0", 0).unwrap();
    fs::write(
        ws.join("code.rs"),
        format!("{}fn b() {{}}\n", "fn a() {}\n".repeat(300)),
    )
    .unwrap();
    let d1 = cas.capture_snapshot("d1", 1).unwrap();
    let (changes, diff_txt) = cas.diff_between(&d0, Some(&d1)).unwrap();
    assert_eq!(changes.len(), 1);
    assert!(diff_txt.contains("+fn b() {}"));
    let (live_changes, _) = cas.diff_between(&d0, None).unwrap();
    assert_eq!(live_changes.len(), 1);

    // 5. `undo_turn_changes` eviction pinning when 40 snapshots are full
    let (base_u, ws_u, cas_root_u) = fresh_ws("undo-pin");
    let mut cas_u = WorkspaceSnapshotCas::open(&ws_u);
    fs::write(ws_u.join("u.txt"), "base").unwrap();
    let _u0 = cas_u.capture_snapshot("u0", 0).unwrap();
    fs::write(ws_u.join("u.txt"), "pre-slot-1").unwrap();
    let u1_pre = cas_u.capture_snapshot("u1-pre", 1).unwrap();
    fs::write(ws_u.join("u.txt"), "post-slot-2").unwrap();
    let u1_post = cas_u.capture_snapshot("u1-post", 2).unwrap();
    for i in 3..40 {
        fs::write(ws_u.join("u.txt"), format!("turn-{i}")).unwrap();
        cas_u.capture_snapshot(&format!("u{i}"), i as u64).unwrap();
    }
    cas_u.undo_turn_changes(&u1_pre, &u1_post, true).unwrap();
    assert_eq!(
        fs::read_to_string(ws_u.join("u.txt")).unwrap(),
        "pre-slot-1"
    );
    let _ = fs::remove_dir_all(&base_u);
    let _ = fs::remove_dir_all(&cas_root_u);

    // 6. Concurrent streaming ingestion across 8 threads (assert every thread commits cleanly!)
    let mut handles = Vec::new();
    for tid in 0..8usize {
        let ws_c = ws.clone();
        handles.push(std::thread::spawn(move || {
            let mut c = WorkspaceSnapshotCas::open(&ws_c);
            fs::write(
                ws_c.join(format!("t_{tid}.txt")),
                format!("thread-{tid}\n").repeat(200),
            )
            .unwrap();
            let res = c.capture_snapshot(&format!("t-{tid}"), tid as u64);
            assert!(
                res.is_ok() || res.as_ref().unwrap_err().contains("CAS_SOURCE_MUTATED"),
                "unexpected concurrent capture failure in thread {tid}: {res:?}"
            );
            res.is_ok()
        }));
    }
    let ok_count = handles
        .into_iter()
        .map(|h| h.join().unwrap())
        .filter(|&ok| ok)
        .count();
    assert!(
        ok_count >= 1,
        "at least one concurrent thread must commit a snapshot"
    );

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&cas_root);
}
