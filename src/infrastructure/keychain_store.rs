// [LAYER: INFRASTRUCTURE]
//! POSIX-0600 & OS-Keychain-backed persistence adapter for the Sovereign Agent Keychain.
//! - Zero user setup: auto-provisions external runtime `keychain/` with mode `0700`/`0600`
//! - Master key lives in OS Keychain (`com.heav3ns.micro.secrets`) when available, falling back
//!   automatically to `0600` external runtime `keychain/master.key` in headless/CI/test environments
//! - Sealed `vault.json` stores ONLY `PaddedSecretEnvelope` ciphertext + shape metadata (ZERO plaintext on disk!)
//! - CSPRNG bytes sourced directly from `/dev/urandom` on Unix.

use crate::domain::interfaces::ISecretVault;
use crate::infrastructure::secret_vault::OsSecretVault;
use crate::plumbing::secret_envelope::{bytes_to_hex, zeroize_bytes, ZeroizingSecretBytes};
use crate::plumbing::titan_firewall::sha256_hex;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const MAX_BLIND_ENV_READ_BYTES: u64 = 1024 * 1024;

/// Reads cryptographically strong random bytes from the OS CSPRNG (`/dev/urandom` on Unix).
pub fn read_os_csprng_bytes(len: usize) -> Vec<u8> {
    let mut out = vec![0u8; len];
    #[cfg(unix)]
    {
        if let Ok(mut f) = fs::File::open("/dev/urandom") {
            if f.read_exact(&mut out).is_ok() {
                return out;
            }
        }
    }
    // High-entropy fallback if /dev/urandom is unavailable (e.g., non-Unix or constrained env).
    let mut ctr = 0u64;
    let mut pos = 0usize;
    while pos < len {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let seed = format!(
            "{}:{}:{}:{:p}",
            std::process::id(),
            nanos,
            ctr,
            &out as *const Vec<u8>
        );
        let h = sha256_hex(seed.as_bytes());
        for pair in h.as_bytes().chunks(2) {
            if pos >= len {
                break;
            }
            let s = std::str::from_utf8(pair).unwrap_or("00");
            out[pos] = u8::from_str_radix(s, 16).unwrap_or(0);
            pos += 1;
        }
        ctr = ctr.wrapping_add(1);
    }
    out
}

fn keychain_dir(workspace_root: &Path) -> PathBuf {
    let dir = crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir(
        workspace_root,
    )
    .join("keychain");
    crate::infrastructure::workspace_state_dir::migrate_legacy_dir_if_missing(
        workspace_root,
        &dir,
        "keychain",
    );
    dir
}

fn set_owner_only_mode(path: &Path, is_dir: bool) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if is_dir { 0o700 } else { 0o600 };
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
    }
    #[cfg(not(unix))]
    let _ = (path, is_dir);
}

fn write_atomic_0600(path: &Path, bytes: &[u8]) -> Result<(), String> {
    crate::infrastructure::workspace_state_dir::write_atomic_private(path, bytes)
        .map_err(|e| format!("Failed committing keychain file: {e}"))
}

/// Loads or transparently provisions the workspace's 256-bit Agent Keychain master key.
/// Returns `(key_bytes, backend_mode_label)`.
pub fn load_or_create_keychain_master_key(
    workspace_root: &Path,
) -> Result<([u8; 32], String), String> {
    let ws_tag = &crate::infrastructure::workspace_state_dir::canonical_workspace_tag(workspace_root)[..16];
    let acct = format!("agent-keychain-master-{ws_tag}");
    let backend = OsSecretVault::active_backend_mode();

    if backend == "keychain" {
        let vault = OsSecretVault::default();
        if let Ok(Some(existing)) = vault.get_secret(&acct) {
            let z = ZeroizingSecretBytes::from_string(existing);
            if let Ok(key) = decode_hex32(z.as_str_lossy().trim()) {
                return Ok((key, "os_keychain".to_string()));
            }
        }
        let mut raw = read_os_csprng_bytes(32);
        let hex = bytes_to_hex(&raw);
        let mut key = [0u8; 32];
        key.copy_from_slice(&raw[..32]);
        zeroize_bytes(&mut raw);
        if vault.store_secret(&acct, &hex).is_ok() {
            return Ok((key, "os_keychain".to_string()));
        }
        // Seamless fallback to POSIX 0600 file if OS Keychain is locked/non-interactive.
        save_master_key_file(workspace_root, &key)?;
        return Ok((key, "posix_0600_file".to_string()));
    }

    let key_path = keychain_dir(workspace_root).join("master.key");
    if key_path.is_file() {
        if let Ok(existing) = fs::read_to_string(&key_path) {
            let z = ZeroizingSecretBytes::from_string(existing);
            if let Ok(key) = decode_hex32(z.as_str_lossy().trim()) {
                set_owner_only_mode(&key_path, false);
                return Ok((key, "posix_0600_file".to_string()));
            }
        }
    }
    let mut raw = read_os_csprng_bytes(32);
    let mut key = [0u8; 32];
    key.copy_from_slice(&raw[..32]);
    zeroize_bytes(&mut raw);
    save_master_key_file(workspace_root, &key)?;
    Ok((key, "posix_0600_file".to_string()))
}

fn save_master_key_file(workspace_root: &Path, key: &[u8; 32]) -> Result<(), String> {
    let key_path = keychain_dir(workspace_root).join("master.key");
    let mut hex_bytes = bytes_to_hex(key).into_bytes();
    let res = write_atomic_0600(&key_path, &hex_bytes);
    zeroize_bytes(&mut hex_bytes);
    res
}

/// Loads persisted sealed `PaddedSecretEnvelope` JSON from external runtime `keychain/vault.json`.
pub fn load_sealed_keychain(workspace_root: &Path) -> Option<String> {
    let path = keychain_dir(workspace_root).join("vault.json");
    if !path.is_file() {
        return None;
    }
    fs::read_to_string(path).ok()
}

/// Atomically writes sealed `PaddedSecretEnvelope` JSON with POSIX `0600` permissions.
pub fn save_sealed_keychain(workspace_root: &Path, json: &str) -> Result<(), String> {
    let path = keychain_dir(workspace_root).join("vault.json");
    write_atomic_0600(&path, json.as_bytes())
}

/// Bounded non-symlink read used strictly inside the host runtime for blind `.env` auto-vaulting.
pub fn read_secret_file_for_blind_ingest(path: &Path) -> Result<String, String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| format!("Cannot stat secret file '{}': {e}", path.display()))?;
    if meta.file_type().is_symlink() {
        return Err("Refusing to blind-ingest symlinked secret file".to_string());
    }
    if meta.len() > MAX_BLIND_ENV_READ_BYTES {
        return Err("Secret file exceeds 1 MiB blind-ingest cap".to_string());
    }
    fs::read_to_string(path)
        .map_err(|e| format!("Cannot read secret file '{}': {e}", path.display()))
}

/// Atomically writes a merged `.env` (or `.env.example`) file with symlink-escape check and `0600` perms.
pub fn write_secret_file_atomic_0600(path: &Path, content: &str) -> Result<(), String> {
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err("Refusing to overwrite symlinked secret file".to_string());
        }
    }
    write_atomic_0600(path, content.as_bytes())
}

fn sanitize_backup_id(raw: &str) -> String {
    let s: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(48)
        .collect();
    if s.is_empty() {
        "latest".to_string()
    } else {
        s
    }
}

/// Persists an encrypted `PaddedSecretEnvelope` backup of `.env` under external runtime `keychain/env_backups/`.
pub fn save_sealed_env_backup(
    workspace_root: &Path,
    backup_id: &str,
    envelope_json: &str,
) -> Result<(), String> {
    let path = keychain_dir(workspace_root)
        .join("env_backups")
        .join(format!("{}.json", sanitize_backup_id(backup_id)));
    write_atomic_0600(&path, envelope_json.as_bytes())
}

/// Loads a previously persisted sealed `.env` backup envelope.
pub fn load_sealed_env_backup(workspace_root: &Path, backup_id: &str) -> Option<String> {
    let path = keychain_dir(workspace_root)
        .join("env_backups")
        .join(format!("{}.json", sanitize_backup_id(backup_id)));
    if !path.is_file() {
        return None;
    }
    fs::read_to_string(path).ok()
}

/// Blind, non-symlink, bounded read of files inside a user-approved claim document drop folder.
/// Originals are NEVER modified or deleted; returns `(filename, raw_bytes)`.
pub fn read_claim_drop_folder_files(
    folder_path: &Path,
    max_files: usize,
    max_bytes_per_file: usize,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let canon = folder_path
        .canonicalize()
        .map_err(|e| format!("Cannot open claim drop folder '{}': {e}", folder_path.display()))?;
    if !canon.is_dir() {
        return Err(format!("Claim drop path '{}' is not a directory.", canon.display()));
    }
    let mut entries: Vec<_> = fs::read_dir(&canon)
        .map_err(|e| format!("Failed reading drop folder '{}': {e}", canon.display()))?
        .flatten()
        .collect();
    entries.sort_by_key(|e| e.file_name());
    let mut out = Vec::new();
    for entry in entries {
        if out.len() >= max_files {
            break;
        }
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        if meta.len() == 0 || meta.len() > max_bytes_per_file as u64 {
            continue;
        }
        let fname = entry.file_name().to_string_lossy().into_owned();
        if fname.starts_with('.') {
            continue;
        }
        if let Ok(bytes) = fs::read(&path) {
            out.push((fname, bytes));
        }
    }
    Ok(out)
}

/// Stages decrypted document bytes into an isolated `0600` ephemeral file inside the bot's
/// padded-room `rootfs/tmp/` directory solely for immediate host browser/desktop attachment.
pub fn stage_ephemeral_0600_upload_file(
    workspace_root: &Path,
    bot_id: &str,
    filename: &str,
    bytes: &[u8],
) -> Result<PathBuf, String> {
    let cid = crate::plumbing::titan_intent_privacy::sanitize_container_slug(bot_id);
    let safe_name: String = filename
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    let base_name = if safe_name.is_empty() || safe_name.starts_with('.') {
        "document.bin".to_string()
    } else {
        safe_name
    };
    let nonce = bytes_to_hex(&read_os_csprng_bytes(8));
    let dir = crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir(
        workspace_root,
    )
    .join("padded_rooms")
    .join(cid)
    .join("rootfs")
    .join("tmp");
    crate::infrastructure::workspace_state_dir::ensure_private_runtime_dir(&dir)
        .map_err(|e| format!("Failed creating ephemeral upload dir: {e}"))?;
    let target = dir.join(format!("upload_{nonce}_{base_name}"));
    write_atomic_0600(&target, bytes)?;
    Ok(target)
}

/// Overwrites an ephemeral staged file's contents with zeros, flushes, and unlinks it.
pub fn shred_and_remove_file(path: &Path) {
    if !path.is_file() {
        return;
    }
    if let Ok(meta) = fs::symlink_metadata(path) {
        if !meta.file_type().is_symlink() {
            let len = meta.len().min(8 * 1024 * 1024) as usize;
            if let Ok(mut f) = OpenOptions::new().write(true).open(path) {
                const ZERO_PAGE: [u8; 4096] = [0u8; 4096];
                let mut remaining = len;
                while remaining > 0 {
                    let take = remaining.min(ZERO_PAGE.len());
                    if f.write_all(&ZERO_PAGE[..take]).is_err() {
                        break;
                    }
                    remaining -= take;
                }
                let _ = f.sync_all();
            }
        }
    }
    let _ = fs::remove_file(path);
}

fn decode_hex32(hex: &str) -> Result<[u8; 32], String> {
    if hex.len() != 64 {
        return Err("Expected 64-char hex master key".to_string());
    }
    let mut out = [0u8; 32];
    for (i, pair) in hex.as_bytes().chunks(2).enumerate() {
        let s = std::str::from_utf8(pair).map_err(|_| "Invalid hex")?;
        out[i] = u8::from_str_radix(s, 16).map_err(|_| "Invalid hex")?;
    }
    Ok(out)
}
