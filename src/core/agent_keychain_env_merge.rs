// [LAYER: CORE]
//! Blind `.env` merge, dry-run preview, `.env.example` shape sync, and sealed encrypted backup
//! restore methods extending [`AgentKeychain`].
//!
//! Guarantees:
//! - Agents NEVER read or write `.env` plaintext — they pass ONLY `kch://...` handles
//! - Un-vaulted raw values and placeholder clobbers (`your_key_here`, `<redacted>`, `***`) are rejected
//! - Existing comments, blank lines, quoting styles, and unrelated keys are preserved byte-for-byte
//! - Previous `.env` is sealed inside an encrypted `PaddedSecretEnvelope` backup before atomic `0600` write
//! - `.env.example` is updated exclusively with shape-safe placeholders (`KEY=<format_kind>`).

use crate::core::agent_keychain::AgentKeychain;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::pii_and_env_merge::{
    is_placeholder_secret_value, merge_env_preserving_comments, update_env_example_shapes,
    EnvMergeSummary,
};
use crate::plumbing::secret_envelope::{
    is_secret_env_path, seal_secret_envelope, unseal_secret_envelope, zeroize_bytes,
    PaddedSecretEnvelope, ZeroizingSecretBytes,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// Result of a blind `.env` merge or dry-run preview (strictly shape-only; ZERO plaintext).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlindEnvMergeReceipt {
    pub env_path: String,
    pub dry_run: bool,
    pub summary: EnvMergeSummary,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_id: Option<String>,
    pub env_example_updated: bool,
    pub handles_merged: BTreeMap<String, String>,
    pub note: String,
}

impl AgentKeychain {
    /// Dry-run preview of merging `key -> kch://handle` mappings into a workspace `.env` file.
    /// Never modifies disk and never exposes any plaintext secret value.
    pub fn preview_env_merge(
        &self,
        workspace_root: &Path,
        rel_env_path: &str,
        key_to_handle: &BTreeMap<String, String>,
        allow_overwrite_existing: bool,
        bot_id: &str,
        session_id: &str,
    ) -> Result<BlindEnvMergeReceipt, String> {
        self.execute_env_merge_inner(
            workspace_root,
            rel_env_path,
            key_to_handle,
            allow_overwrite_existing,
            false,
            true,
            bot_id,
            session_id,
        )
    }

    /// Blindly merges leased `kch://...` handles into a workspace `.env` file:
    /// seals an encrypted backup first, preserves comments/ordering/existing keys, writes atomically
    /// with POSIX `0600`, optionally updates `.env.example` with format placeholders, and returns
    /// a shape-only receipt with zero plaintext exposed.
    #[allow(clippy::too_many_arguments)]
    pub fn merge_handles_into_env(
        &self,
        workspace_root: &Path,
        rel_env_path: &str,
        key_to_handle: &BTreeMap<String, String>,
        allow_overwrite_existing: bool,
        update_env_example: bool,
        bot_id: &str,
        session_id: &str,
    ) -> Result<BlindEnvMergeReceipt, String> {
        self.execute_env_merge_inner(
            workspace_root,
            rel_env_path,
            key_to_handle,
            allow_overwrite_existing,
            update_env_example,
            false,
            bot_id,
            session_id,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_env_merge_inner(
        &self,
        workspace_root: &Path,
        rel_env_path: &str,
        key_to_handle: &BTreeMap<String, String>,
        allow_overwrite_existing: bool,
        update_env_example: bool,
        dry_run: bool,
        bot_id: &str,
        session_id: &str,
    ) -> Result<BlindEnvMergeReceipt, String> {
        let rel = if rel_env_path.trim().is_empty() {
            ".env"
        } else {
            rel_env_path.trim()
        };
        if rel.contains("..") || rel.starts_with('/') || rel.starts_with('~') || !is_secret_env_path(rel) {
            return Err(format!(
                "KEYCHAIN_INVALID_ENV_TARGET: '{rel}' must be a workspace-relative .env file (never a symlink/parent traversal)."
            ));
        }
        if key_to_handle.is_empty() {
            return Err("KEYCHAIN_EMPTY_MERGE: Provide at least one KEY -> kch://handle entry.".to_string());
        }

        // Validate EVERY entry is a valid env key pointing to a `kch://` handle (NEVER raw plaintext or placeholder!).
        let mut resolved_zeroizing: Vec<(String, ZeroizingSecretBytes)> = Vec::new();
        let mut key_format_kinds: BTreeMap<String, String> = BTreeMap::new();
        let mut handles_merged: BTreeMap<String, String> = BTreeMap::new();
        for (env_key, raw_handle) in key_to_handle {
            let k = env_key.trim();
            if k.is_empty() || !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return Err(format!("KEYCHAIN_INVALID_ENV_KEY: '{env_key}'"));
            }
            let h = raw_handle.trim();
            if !h.starts_with("kch://") {
                return Err(format!(
                    "KEYCHAIN_PLAINTEXT_MERGE_REFUSED: Entry '{k}' must reference a sealed 'kch://...' handle, never raw plaintext or placeholder text."
                ));
            }
            let desc = self
                .inspect_shape(h)
                .ok_or_else(|| format!("KEYCHAIN_SLOT_NOT_FOUND: Unknown handle '{h}' for key '{k}'"))?;
            let val_z = if dry_run {
                // Dry-run never decrypts or consumes a lease!
                ZeroizingSecretBytes::new(b"<dry-run-unresolved>".to_vec())
            } else {
                let z = self.materialize_for_host(h, bot_id, session_id, "env")?;
                let txt = z.as_str_lossy();
                if is_placeholder_secret_value(txt.as_ref()) {
                    return Err(format!(
                        "KEYCHAIN_PLACEHOLDER_REFUSED: Handle '{h}' resolves to a placeholder value; refusing to write to '{rel}'."
                    ));
                }
                z
            };
            key_format_kinds.insert(k.to_string(), desc.shape.format_kind);
            handles_merged.insert(k.to_string(), h.to_string());
            resolved_zeroizing.push((k.to_string(), val_z));
        }

        let rt = core_runtime();
        let canon_ws = workspace_root
            .canonicalize()
            .unwrap_or_else(|_| workspace_root.to_path_buf());
        let target_path = canon_ws.join(rel);
        let existing_env = if target_path.exists() {
            let canon_target = target_path
                .canonicalize()
                .map_err(|e| format!("Failed resolving '{rel}': {e}"))?;
            if !canon_target.starts_with(&canon_ws) {
                return Err("KEYCHAIN_ENV_ESCAPE_DENIED: Target .env escapes workspace root.".to_string());
            }
            rt.read_secret_file_for_blind_ingest(&canon_target)?
        } else {
            String::new()
        };

        let mut updates_map: BTreeMap<String, String> = BTreeMap::new();
        for (k, z) in &resolved_zeroizing {
            updates_map.insert(k.clone(), z.as_str_lossy().into_owned());
        }
        let (merged, summary) =
            merge_env_preserving_comments(&existing_env, &updates_map, allow_overwrite_existing);

        // Zeroize temporary plaintext map immediately!
        for (_, mut v) in updates_map {
            let mut raw = v.into_bytes();
            zeroize_bytes(&mut raw);
            v = String::new();
            let _ = v;
        }
        let merged_z = ZeroizingSecretBytes::from_string(merged);
        let existing_z = ZeroizingSecretBytes::from_string(existing_env);

        if dry_run {
            return Ok(BlindEnvMergeReceipt {
                env_path: rel.to_string(),
                dry_run: true,
                summary,
                backup_id: None,
                env_example_updated: false,
                handles_merged,
                note: "Dry-run preview only. No file was modified and zero plaintext values were decrypted or returned.".to_string(),
            });
        }

        // Seal encrypted backup of the previous `.env` before atomic `0600` overwrite!
        let mut backup_id = None;
        if !existing_z.is_empty() {
            let bid = format!("envbak-{}", now_ms());
            let env_backup_json = self.seal_backup_envelope(&bid, &existing_z)?;
            rt.save_sealed_env_backup(&canon_ws, &bid, &env_backup_json)?;
            backup_id = Some(bid);
        }

        let merged_str = merged_z.as_utf8().map_err(|e| e.to_string())?;
        rt.write_secret_file_atomic_0600(&target_path, merged_str)?;
        drop(merged_z);
        drop(existing_z);

        let mut example_updated = false;
        if update_env_example {
            let ex_path = canon_ws.join(".env.example");
            let existing_ex = if ex_path.is_file() {
                std::fs::read_to_string(&ex_path).unwrap_or_default()
            } else {
                String::new()
            };
            let updated_ex = update_env_example_shapes(&existing_ex, &key_format_kinds);
            if updated_ex != existing_ex {
                let _ = rt.write_secret_file_atomic_0600(&ex_path, &updated_ex);
                example_updated = true;
            }
        }

        self.increment_env_merges_completed();
        Ok(BlindEnvMergeReceipt {
            env_path: rel.to_string(),
            dry_run: false,
            summary,
            backup_id,
            env_example_updated: example_updated,
            handles_merged,
            note: "Merged leased handles into .env atomically (mode 0600). Comments and unrelated keys preserved; previous .env sealed in encrypted backup; zero plaintext exposed.".to_string(),
        })
    }

    /// Restores a previously sealed encrypted `.env` backup atomically (mode `0600`).
    pub fn restore_env_backup(
        &self,
        workspace_root: &Path,
        rel_env_path: &str,
        backup_id: &str,
    ) -> Result<(), String> {
        let rel = if rel_env_path.trim().is_empty() {
            ".env"
        } else {
            rel_env_path.trim()
        };
        if rel.contains("..") || rel.starts_with('/') || rel.starts_with('~') || !is_secret_env_path(rel) {
            return Err("KEYCHAIN_INVALID_ENV_TARGET: Backup restore target must be a workspace-relative .env file.".to_string());
        }
        let rt = core_runtime();
        let raw_json = rt
            .load_sealed_env_backup(workspace_root, backup_id)
            .ok_or_else(|| format!("KEYCHAIN_BACKUP_NOT_FOUND: '{backup_id}'"))?;
        let env: PaddedSecretEnvelope = serde_json::from_str(&raw_json)
            .map_err(|e| format!("KEYCHAIN_BACKUP_CORRUPT: {e}"))?;
        let plain_z = self.unseal_backup_envelope(backup_id, &env)?;
        let content = plain_z.as_utf8().map_err(|e| e.to_string())?;
        let canon_ws = workspace_root
            .canonicalize()
            .unwrap_or_else(|_| workspace_root.to_path_buf());
        rt.write_secret_file_atomic_0600(&canon_ws.join(rel), content)
    }

    fn seal_backup_envelope(&self, backup_id: &str, bytes: &[u8]) -> Result<String, String> {
        let rt = core_runtime();
        let mut nonce_raw = rt.csprng_bytes(16);
        let mut nonce = [0u8; 16];
        nonce.copy_from_slice(&nonce_raw[..16]);
        zeroize_bytes(&mut nonce_raw);
        let mut pad = rt.csprng_bytes(512);
        let slot_aad = format!("env-backup:{backup_id}");
        let master = self.master_key_copy();
        let env = seal_secret_envelope(&master, &slot_aad, bytes, nonce, &pad);
        zeroize_bytes(&mut pad);
        let mut m = master;
        zeroize_bytes(&mut m);
        serde_json::to_string_pretty(&env?).map_err(|e| e.to_string())
    }

    fn unseal_backup_envelope(
        &self,
        backup_id: &str,
        env: &PaddedSecretEnvelope,
    ) -> Result<ZeroizingSecretBytes, String> {
        let slot_aad = format!("env-backup:{backup_id}");
        let mut master = self.master_key_copy();
        let res = unseal_secret_envelope(&master, &slot_aad, env);
        zeroize_bytes(&mut master);
        res
    }
}
