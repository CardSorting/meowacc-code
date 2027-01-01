// [LAYER: CORE]
//! Sovereign Agent Keychain (`AgentKeychain`):
//! - Zero-config secret custody for non-technical users: auto-provisions master key via `ICoreRuntime`
//!   (OS Keychain when available, POSIX `0600` file in headless/CI/test mode)
//! - Stores secrets exclusively as isolated compressed, fixed-bucket CSPRNG-padded, Encrypt-then-MAC
//!   [`PaddedSecretEnvelope`] blobs (zero plaintext at rest on disk or in LLM context)
//! - Exposes blind shape-only inspection ([`SecretShapeDescriptor`]) without decrypting payloads
//! - Enforces ephemeral per-agent / per-session [`AgentSecretLease`] access; expiring or revoking a
//!   lease (or ending a session / quarantining a bot) revokes ONLY the agent's access while keeping
//!   the master secret completely intact and unchanged
//! - Auto-vaults user-pasted secrets and `.env` files seamlessly
//! - Scrubs raw, base64, hex, URL-encoded, and reversed reflections from tool outputs.

use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::types::autofill_grant_types::DelegatedFillGrant;
use crate::domain::types::keychain_types::{
    AgentSecretLease, KeychainStatusSnapshot, SecretLeaseState, SecretShapeDescriptor,
    DEFAULT_SECRET_LEASE_MAX_USES, DEFAULT_SECRET_LEASE_TTL_MS, MAX_KEYCHAIN_SLOTS,
    MAX_SECRET_LEASE_TTL_MS,
};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::pii_and_env_merge::{scan_pii_spans, scrub_high_confidence_pii, scrub_reflections_borrowed};
use crate::plumbing::secret_envelope::{
    bytes_to_hex, compute_secret_shape, parse_env_secret_entries, scan_pasted_secrets,
    seal_secret_envelope, unseal_secret_envelope, zeroize_bytes,
    PaddedSecretEnvelope, RawSecretShape, ZeroizingSecretBytes,
};
use crate::plumbing::titan_firewall::hmac_sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredSlot {
    slot_id: String,
    handle: String,
    name: String,
    source_kind: String,
    envelope: PaddedSecretEnvelope,
    shape: RawSecretShape,
    created_at_ms: u64,
    updated_at_ms: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedVaultFile {
    version: u8,
    slots: Vec<StoredSlot>,
}

struct KeychainInner {
    master_key: [u8; 32],
    shape_mac_key: [u8; 32],
    backend_mode: String,
    workspace_root: Option<PathBuf>,
    slots: HashMap<String, StoredSlot>, // keyed by handle
    leases: HashMap<String, AgentSecretLease>, // keyed by lease_id
    grants: HashMap<String, DelegatedFillGrant>, // keyed by grant_id
    seq: u64,
    pasted_secrets_auto_vaulted: u64,
    pii_auto_vaulted: u64,
    env_files_blind_ingested: u64,
    env_merges_completed: u64,
    reflection_scrubs_applied: u64,
    high_confidence_pii_scrubs: u64,
    host_materializations: u64,
    denied_lease_attempts: u64,
}

impl Drop for KeychainInner {
    fn drop(&mut self) {
        zeroize_bytes(&mut self.master_key);
        zeroize_bytes(&mut self.shape_mac_key);
    }
}

/// Thread-safe Sovereign Agent Keychain shared across an `AgentEngine` and its bot forks.
/// Master secrets are shared in sealed form; **leases are strictly scoped per `(bot_id, session_id)`**.
pub struct AgentKeychain {
    inner: Mutex<KeychainInner>,
}

impl Default for AgentKeychain {
    fn default() -> Self {
        Self::new_ephemeral()
    }
}

impl AgentKeychain {
    /// Creates an in-memory ephemeral keychain (used by unit tests / standalone registries).
    pub fn new_ephemeral() -> Self {
        let rt = core_runtime();
        let mut raw = rt.csprng_bytes(32);
        let mut master = [0u8; 32];
        master.copy_from_slice(&raw[..32]);
        zeroize_bytes(&mut raw);
        let shape_mac_key = derive_shape_mac_key(&master);
        Self {
            inner: Mutex::new(KeychainInner {
                master_key: master,
                shape_mac_key,
                backend_mode: "ephemeral_memory".to_string(),
                workspace_root: None,
                slots: HashMap::new(),
                leases: HashMap::new(),
                grants: HashMap::new(),
                seq: 0,
                pasted_secrets_auto_vaulted: 0,
                pii_auto_vaulted: 0,
                env_files_blind_ingested: 0,
                env_merges_completed: 0,
                reflection_scrubs_applied: 0,
                high_confidence_pii_scrubs: 0,
                host_materializations: 0,
                denied_lease_attempts: 0,
            }),
        }
    }

    /// Attaches a workspace directory, loading (or transparently initializing) the master key
    /// and any previously persisted `PaddedSecretEnvelope` slots (zero plaintext on disk).
    pub fn attach_workspace(&self, workspace_root: &Path) -> Result<(), String> {
        let rt = core_runtime();
        let (master, backend) = rt.load_or_create_keychain_master_key(workspace_root)?;
        let shape_mac_key = derive_shape_mac_key(&master);
        let persisted = rt
            .load_sealed_keychain(workspace_root)
            .and_then(|json| serde_json::from_str::<PersistedVaultFile>(&json).ok());
        let mut st = lock_unpoison(&self.inner);
        zeroize_bytes(&mut st.master_key);
        zeroize_bytes(&mut st.shape_mac_key);
        st.master_key = master;
        st.shape_mac_key = shape_mac_key;
        st.backend_mode = backend;
        st.workspace_root = Some(workspace_root.to_path_buf());
        if let Some(vf) = persisted {
            for slot in vf.slots {
                st.slots.insert(slot.handle.clone(), slot);
            }
        }
        Ok(())
    }

    /// Seals a secret into the permanent keychain and grants an initial temporary session lease.
    /// Returns **only** the blind [`SecretShapeDescriptor`] (never plaintext).
    #[allow(clippy::too_many_arguments)]
    pub fn store_secret(
        &self,
        name: &str,
        source_kind: &str,
        plaintext: &str,
        bot_id: &str,
        session_id: &str,
        ttl_ms: Option<u64>,
        max_uses: Option<u32>,
    ) -> Result<(SecretShapeDescriptor, AgentSecretLease), String> {
        let clean_name = sanitize_secret_name(name);
        let handle = format!("kch://{source_kind}/{clean_name}");
        let z_plain = ZeroizingSecretBytes::new(plaintext.as_bytes().to_vec());
        if z_plain.is_empty() {
            return Err("KEYCHAIN_EMPTY_SECRET: Secret value must be non-empty".to_string());
        }

        let rt = core_runtime();
        let mut nonce_raw = rt.csprng_bytes(16);
        let mut nonce = [0u8; 16];
        nonce.copy_from_slice(&nonce_raw[..16]);
        zeroize_bytes(&mut nonce_raw);
        let mut pad_bytes = rt.csprng_bytes(512);

        let now = now_ms();
        let mut st = lock_unpoison(&self.inner);
        if !st.slots.contains_key(&handle) && st.slots.len() >= MAX_KEYCHAIN_SLOTS {
            zeroize_bytes(&mut pad_bytes);
            return Err("KEYCHAIN_CAPACITY_FULL: Maximum secret slot count reached".to_string());
        }

        let slot_id = st
            .slots
            .get(&handle)
            .map(|s| s.slot_id.clone())
            .unwrap_or_else(|| {
                st.seq += 1;
                let tag = &hmac_sha256_hex(&st.shape_mac_key, format!("{handle}:{}", st.seq).as_bytes())[..12];
                format!("sl-{tag}")
            });

        let envelope = seal_secret_envelope(&st.master_key, &slot_id, &z_plain, nonce, &pad_bytes)?;
        zeroize_bytes(&mut pad_bytes);

        let mut shape = compute_secret_shape(
            z_plain.as_str_lossy().as_ref(),
            &st.shape_mac_key,
            envelope.bucket_size,
        );
        // Elevate generic opaque shapes with checksum-validated PII detection so SSNs, cards,
        // IBANs, and ABA routing numbers are ALWAYS strongly typed for field-confusion defense!
        if shape.format_kind == "opaque_secret" {
            let (pii_kind, pii_mask) =
                crate::plumbing::pii_and_env_merge::classify_pii_shape(z_plain.as_str_lossy().as_ref());
            if pii_kind != "pii_value" {
                shape.format_kind = pii_kind.to_string();
                shape.pattern_mask = pii_mask;
            }
        }
        let created_at_ms = st
            .slots
            .get(&handle)
            .map(|s| s.created_at_ms)
            .unwrap_or(now);

        st.slots.insert(
            handle.clone(),
            StoredSlot {
                slot_id: slot_id.clone(),
                handle: handle.clone(),
                name: clean_name,
                source_kind: source_kind.to_string(),
                envelope,
                shape,
                created_at_ms,
                updated_at_ms: now,
            },
        );
        Self::persist_locked(&st);

        let lease = Self::insert_lease_locked(
            &mut st,
            &handle,
            &slot_id,
            bot_id,
            session_id,
            ttl_ms,
            max_uses,
            vec!["env".to_string(), "host".to_string()],
            now,
        );
        let desc = Self::descriptor_locked(&st, &handle, now)
            .ok_or_else(|| "KEYCHAIN_INTERNAL_MISSING_SLOT".to_string())?;
        Ok((desc, lease))
    }

    /// Seamlessly detects any pasted secrets OR PII inside a user prompt, vaults each into the
    /// permanent keychain with a temporary session lease, and replaces it inline with its shape-only handle.
    /// Never treats a user paste as an exposure error or security incident!
    pub fn vault_pasted_secrets(
        &self,
        prompt: &str,
        bot_id: &str,
        session_id: &str,
    ) -> (String, Vec<SecretShapeDescriptor>) {
        // Collect both secret detections and PII detections, merging non-overlapping spans.
        let mut items: Vec<(usize, usize, String, String, &'static str)> = Vec::new();
        for d in scan_pasted_secrets(prompt) {
            items.push((d.start, d.end, d.suggested_name, d.value, "paste"));
        }
        for p in scan_pii_spans(prompt) {
            let overlaps = items.iter().any(|(s, e, _, _, _)| p.start < *e && p.end > *s);
            if !overlaps {
                items.push((p.start, p.end, p.kind.to_ascii_uppercase(), p.value, "pii"));
            }
        }
        if items.is_empty() {
            return (prompt.to_string(), Vec::new());
        }
        items.sort_by_key(|(s, _, _, _, _)| *s);

        let mut out = String::with_capacity(prompt.len());
        let mut cursor = 0usize;
        let mut vaulted = Vec::new();
        for (idx, (start, end, name, value, source_kind)) in items.into_iter().enumerate() {
            if start < cursor || end > prompt.len() {
                continue;
            }
            out.push_str(&prompt[cursor..start]);
            let slot_name = format!("{name}_{}", idx + 1);
            match self.store_secret(
                &slot_name,
                source_kind,
                &value,
                bot_id,
                session_id,
                Some(DEFAULT_SECRET_LEASE_TTL_MS),
                Some(DEFAULT_SECRET_LEASE_MAX_USES),
            ) {
                Ok((desc, lease)) => {
                    let mut st = lock_unpoison(&self.inner);
                    if source_kind == "pii" {
                        st.pii_auto_vaulted += 1;
                    } else {
                        st.pasted_secrets_auto_vaulted += 1;
                    }
                    drop(st);
                    let tag = if source_kind == "pii" {
                        "VAULTED_PII"
                    } else {
                        "VAULTED"
                    };
                    out.push_str(&format!(
                        "[{tag}: {} shape={} len={} lease_expires_ms={} — safely vaulted, unchanged in your keychain; this agent only holds a temporary session lease]",
                        desc.handle, desc.shape.format_kind, desc.shape.length, lease.expires_at_ms
                    ));
                    vaulted.push(desc);
                }
                Err(_) => {
                    out.push_str("[VAULTED_REDACTED: sensitive value omitted]");
                }
            }
            cursor = end;
        }
        out.push_str(&prompt[cursor..]);
        (out, vaulted)
    }

    /// Blindly ingests `.env` file contents into permanent sealed keychain slots and returns
    /// shape-only descriptors (original `.env` remains completely untouched on disk).
    pub fn ingest_env_content(
        &self,
        env_content: &str,
        bot_id: &str,
        session_id: &str,
    ) -> Vec<SecretShapeDescriptor> {
        let entries = parse_env_secret_entries(env_content);
        let mut descriptors = Vec::new();
        for (k, v) in entries {
            if let Ok((desc, _lease)) = self.store_secret(
                &k,
                "env",
                &v,
                bot_id,
                session_id,
                Some(DEFAULT_SECRET_LEASE_TTL_MS),
                Some(DEFAULT_SECRET_LEASE_MAX_USES),
            ) {
                descriptors.push(desc);
            }
        }
        if !descriptors.is_empty() {
            lock_unpoison(&self.inner).env_files_blind_ingested += 1;
        }
        descriptors
    }

    /// Returns the shape-only metadata for `handle_or_name` without decrypting the secret payload.
    pub fn inspect_shape(&self, handle_or_name: &str) -> Option<SecretShapeDescriptor> {
        let now = now_ms();
        let mut st = lock_unpoison(&self.inner);
        Self::expire_stale_leases_locked(&mut st, now);
        if st.slots.contains_key(handle_or_name) {
            return Self::descriptor_locked(&st, handle_or_name, now);
        }
        let clean = sanitize_secret_name(handle_or_name);
        let matched = st
            .slots
            .values()
            .find(|s| s.name == clean || s.slot_id == handle_or_name)
            .map(|s| s.handle.clone())?;
        Self::descriptor_locked(&st, &matched, now)
    }

    /// Lists all shape-only descriptors across the keychain (never decrypts payloads).
    pub fn list_shapes(&self) -> Vec<SecretShapeDescriptor> {
        let now = now_ms();
        let mut st = lock_unpoison(&self.inner);
        Self::expire_stale_leases_locked(&mut st, now);
        let handles: Vec<String> = st.slots.keys().cloned().collect();
        let mut out: Vec<SecretShapeDescriptor> = handles
            .iter()
            .filter_map(|h| Self::descriptor_locked(&st, h, now))
            .collect();
        out.sort_by(|a, b| a.handle.cmp(&b.handle));
        out
    }

    /// Returns true iff `(bot_id, session_id)` (or `bot:<bot_id>`) holds an active host/env lease for `handle`.
    pub fn has_active_host_lease(&self, handle: &str, bot_id: &str, session_id: &str) -> bool {
        let (now, fb) = (now_ms(), format!("bot:{bot_id}"));
        let mut st = lock_unpoison(&self.inner);
        Self::expire_stale_leases_locked(&mut st, now);
        st.leases.values().any(|l| {
            l.handle == handle && l.bot_id == bot_id && (l.session_id == session_id || l.session_id == fb)
                && l.state == SecretLeaseState::Active && l.remaining_uses > 0
                && l.allowed_targets.iter().any(|t| t == "host" || t == "env" || t == "*")
        })
    }

    /// Grants a short-lived `host`-only autofill lease strictly for persisted `kch://profile/*` slots
    /// explicitly stored by the user for cross-job/cross-restart form reuse (never for paste/env/pii).
    pub fn ensure_profile_autofill_lease(&self, handle: &str, bot_id: &str, session_id: &str) -> Result<AgentSecretLease, String> {
        if bot_id.trim().is_empty() { return Err("KEYCHAIN_LEASE_DENIED: bot_id required".to_string()); }
        let now = now_ms();
        let mut st = lock_unpoison(&self.inner);
        Self::expire_stale_leases_locked(&mut st, now);
        let Some(slot) = st.slots.get(handle) else { return Err(format!("KEYCHAIN_SLOT_NOT_FOUND: Unknown handle '{handle}'")); };
        if slot.source_kind != "profile" { return Err(format!("KEYCHAIN_PROFILE_SCOPE_REQUIRED: '{handle}' is not a reusable profile slot")); }
        let slot_id = slot.slot_id.clone();
        Ok(Self::insert_lease_locked(&mut st, handle, &slot_id, bot_id, session_id, None, None, vec!["host".to_string()], now))
    }

    /// Grants a new temporary session-bound lease for an existing unchanged master secret.
    pub fn grant_lease(
        &self,
        handle: &str,
        bot_id: &str,
        session_id: &str,
        ttl_ms: Option<u64>,
        max_uses: Option<u32>,
        allowed_targets: Vec<String>,
    ) -> Result<AgentSecretLease, String> {
        let now = now_ms();
        let mut st = lock_unpoison(&self.inner);
        let Some(slot) = st.slots.get(handle) else {
            return Err(format!("KEYCHAIN_SLOT_NOT_FOUND: Unknown handle '{handle}'"));
        };
        let slot_id = slot.slot_id.clone();
        Ok(Self::insert_lease_locked(
            &mut st,
            handle,
            &slot_id,
            bot_id,
            session_id,
            ttl_ms,
            max_uses,
            if allowed_targets.is_empty() {
                vec!["env".to_string(), "host".to_string()]
            } else {
                allowed_targets
            },
            now,
        ))
    }

    /// Host-only JIT decompression & decryption of a secret into a [`ZeroizingSecretBytes`] buffer.
    /// Verifies active, unexpired, agent+session+target-bound lease and decrements `remaining_uses`.
    /// Callers MUST NEVER pass the returned bytes to LLM context, session history, or tool JSON.
    pub fn materialize_for_host(
        &self,
        handle: &str,
        bot_id: &str,
        session_id: &str,
        target: &str,
    ) -> Result<ZeroizingSecretBytes, String> {
        let now = now_ms();
        let mut st = lock_unpoison(&self.inner);
        Self::expire_stale_leases_locked(&mut st, now);
        let lease_id = st
            .leases
            .values()
            .filter(|l| {
                l.handle == handle
                    && l.bot_id == bot_id
                    && l.session_id == session_id
                    && l.state == SecretLeaseState::Active
                    && (l.allowed_targets.iter().any(|t| t == target || t == "*"))
            })
            .max_by_key(|l| l.expires_at_ms)
            .map(|l| l.lease_id.clone());

        let Some(lid) = lease_id else {
            st.denied_lease_attempts += 1;
            return Err(format!(
                "KEYCHAIN_LEASE_EXPIRED_OR_DENIED: Bot '{bot_id}' in session '{session_id}' has no active lease for '{handle}' (target='{target}'). Master secret remains intact and unchanged."
            ));
        };
        let Some(slot) = st.slots.get(handle) else {
            st.denied_lease_attempts += 1;
            return Err(format!("KEYCHAIN_SLOT_NOT_FOUND: '{handle}'"));
        };
        let plain = unseal_secret_envelope(&st.master_key, &slot.slot_id, &slot.envelope)?;
        if let Some(l) = st.leases.get_mut(&lid) {
            l.remaining_uses = l.remaining_uses.saturating_sub(1);
            if l.remaining_uses == 0 {
                l.state = SecretLeaseState::Exhausted;
            }
        }
        st.host_materializations += 1;
        Ok(plain)
    }

    /// Expires ALL active leases AND delegated autofill grants for `session_id` without touching
    /// or modifying any master secret or stored user document!
    pub fn expire_session_leases(&self, session_id: &str) -> usize {
        let mut st = lock_unpoison(&self.inner);
        let mut count = 0usize;
        for l in st.leases.values_mut() {
            if l.session_id == session_id && l.state == SecretLeaseState::Active {
                l.state = SecretLeaseState::Expired;
                l.revoked_reason = Some("Session ended; master secret unchanged".to_string());
                count += 1;
            }
        }
        for g in st.grants.values_mut() {
            if g.session_id == session_id && g.state == SecretLeaseState::Active {
                g.state = SecretLeaseState::Expired;
                g.revoked_reason = Some("Session ended; master secrets unchanged".to_string());
                count += 1;
            }
        }
        count
    }

    /// Instantaneously revokes ALL active leases AND autofill grants held by `bot_id`
    /// (called on Titan quarantine/freeze). Master secrets remain completely intact and unchanged!
    pub fn revoke_leases_for_bot(&self, bot_id: &str, reason: &str) -> usize {
        let mut st = lock_unpoison(&self.inner);
        let mut count = 0usize;
        for l in st.leases.values_mut() {
            if l.bot_id == bot_id && l.state == SecretLeaseState::Active {
                l.state = SecretLeaseState::Revoked;
                l.revoked_reason = Some(reason.to_string());
                count += 1;
            }
        }
        for g in st.grants.values_mut() {
            if g.bot_id == bot_id && g.state == SecretLeaseState::Active {
                g.state = SecretLeaseState::Revoked;
                g.revoked_reason = Some(reason.to_string());
                count += 1;
            }
        }
        count
    }

    /// Explicitly revokes one lease by ID.
    pub fn revoke_lease(&self, lease_id: &str, reason: &str) -> bool {
        let mut st = lock_unpoison(&self.inner);
        if let Some(l) = st.leases.get_mut(lease_id) {
            if l.state == SecretLeaseState::Active {
                l.state = SecretLeaseState::Revoked;
                l.revoked_reason = Some(reason.to_string());
                return true;
            }
        }
        false
    }

    /// Explicitly deletes a permanent master secret (human-only action via `keychain.deleteSecret`).
    pub fn delete_master_secret(&self, handle: &str) -> bool {
        let mut st = lock_unpoison(&self.inner);
        let removed = st.slots.remove(handle).is_some();
        if removed {
            for l in st.leases.values_mut() {
                if l.handle == handle && l.state == SecretLeaseState::Active {
                    l.state = SecretLeaseState::Revoked;
                    l.revoked_reason = Some("Master secret deleted by human".to_string());
                }
            }
            Self::persist_locked(&st);
        }
        removed
    }

    /// Zero-copy-secret scrubber: unseals into `ZeroizingSecretBytes` and borrows `&str` directly
    /// (zero unzeroized heap `String` copies of secrets!) while scrubbing raw, base64, base64url,
    /// hex (lower/upper), URL-encoded, and reversed reflections.
    pub fn scrub_output_text(&self, text: &str) -> String {
        self.scrub_output_inner(text, false)
    }

    /// Scrubs all vaulted secret/PII reflections PLUS high-confidence unvaulted PII (Luhn cards,
    /// valid SSNs, mod-97 IBANs) from untrusted command stdout/stderr.
    pub fn scrub_output_text_with_pii(&self, text: &str) -> String {
        self.scrub_output_inner(text, true)
    }

    fn scrub_output_inner(&self, text: &str, also_scrub_pii: bool) -> String {
        if text.is_empty() {
            return String::new();
        }
        let mut st = lock_unpoison(&self.inner);
        let mut out = if !st.slots.is_empty() {
            let mut secrets_for_scrub: Vec<(String, String, ZeroizingSecretBytes)> =
                Vec::with_capacity(st.slots.len());
            for slot in st.slots.values() {
                // Mathematical invariant: raw, reversed, hex, base64, and URL-encoded forms of a secret
                // of length L all have byte length >= L, so shorter outputs can skip decryption safely!
                if text.len() < slot.shape.length {
                    continue;
                }
                if let Ok(plain) = unseal_secret_envelope(&st.master_key, &slot.slot_id, &slot.envelope) {
                    secrets_for_scrub.push((
                        slot.handle.clone(),
                        slot.shape.format_kind.clone(),
                        plain,
                    ));
                }
            }
            let borrowed: Vec<(&str, &str, &str)> = secrets_for_scrub
                .iter()
                .filter_map(|(h, k, z)| z.as_utf8().ok().map(|s| (h.as_str(), k.as_str(), s)))
                .collect();
            let scrubbed = scrub_reflections_borrowed(text, &borrowed);
            if scrubbed != text {
                st.reflection_scrubs_applied += 1;
            }
            scrubbed
        } else {
            text.to_string()
        };
        if also_scrub_pii {
            let (pii_scrubbed, count) = scrub_high_confidence_pii(&out);
            if count > 0 {
                st.high_confidence_pii_scrubs += count as u64;
                out = pii_scrubbed;
            }
        }
        out
    }

    pub(crate) fn master_key_copy(&self) -> [u8; 32] {
        lock_unpoison(&self.inner).master_key
    }

    pub(crate) fn increment_env_merges_completed(&self) {
        lock_unpoison(&self.inner).env_merges_completed += 1;
    }

    pub(crate) fn set_slot_format_kind(&self, handle: &str, format_kind: &str) {
        let mut st = lock_unpoison(&self.inner);
        if let Some(slot) = st.slots.get_mut(handle) {
            slot.shape.format_kind = format_kind.to_string();
            slot.shape.pattern_mask = format!("<{format_kind}; {} chars>", slot.shape.length);
            Self::persist_locked(&st);
        }
    }

    pub(crate) fn workspace_root_copy(&self) -> Option<PathBuf> {
        lock_unpoison(&self.inner).workspace_root.clone()
    }

    pub(crate) fn with_grants_mut<R>(
        &self,
        f: impl FnOnce(&mut HashMap<String, DelegatedFillGrant>, &mut u64) -> R,
    ) -> R {
        let mut st = lock_unpoison(&self.inner);
        let KeychainInner { grants, seq, .. } = &mut *st;
        f(grants, seq)
    }

    pub fn list_leases(&self, bot_filter: Option<&str>) -> Vec<AgentSecretLease> {
        let now = now_ms();
        let mut st = lock_unpoison(&self.inner);
        Self::expire_stale_leases_locked(&mut st, now);
        let mut out: Vec<AgentSecretLease> = st
            .leases
            .values()
            .filter(|l| bot_filter.is_none_or(|b| l.bot_id == b))
            .cloned()
            .collect();
        out.sort_by(|a, b| b.granted_at_ms.cmp(&a.granted_at_ms));
        out
    }

    pub fn status(&self) -> KeychainStatusSnapshot {
        let now = now_ms();
        let mut st = lock_unpoison(&self.inner);
        Self::expire_stale_leases_locked(&mut st, now);
        let active_lease_count = st
            .leases
            .values()
            .filter(|l| l.state == SecretLeaseState::Active)
            .count();
        let expired_or_revoked_leases = st.leases.len().saturating_sub(active_lease_count);
        KeychainStatusSnapshot {
            master_secret_count: st.slots.len(),
            active_lease_count,
            expired_or_revoked_leases,
            pasted_secrets_auto_vaulted: st.pasted_secrets_auto_vaulted,
            pii_auto_vaulted: st.pii_auto_vaulted,
            env_files_blind_ingested: st.env_files_blind_ingested,
            env_merges_completed: st.env_merges_completed,
            reflection_scrubs_applied: st.reflection_scrubs_applied,
            high_confidence_pii_scrubs: st.high_confidence_pii_scrubs,
            host_materializations: st.host_materializations,
            denied_lease_attempts: st.denied_lease_attempts,
            backend_mode: st.backend_mode.clone(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn insert_lease_locked(
        st: &mut KeychainInner,
        handle: &str,
        slot_id: &str,
        bot_id: &str,
        session_id: &str,
        ttl_ms: Option<u64>,
        max_uses: Option<u32>,
        allowed_targets: Vec<String>,
        now: u64,
    ) -> AgentSecretLease {
        st.seq += 1;
        let ttl = ttl_ms
            .unwrap_or(DEFAULT_SECRET_LEASE_TTL_MS)
            .clamp(1_000, MAX_SECRET_LEASE_TTL_MS);
        let cap = max_uses.unwrap_or(DEFAULT_SECRET_LEASE_MAX_USES).max(1);
        let lease_id = format!("lse-{}", st.seq);
        let lease = AgentSecretLease {
            lease_id: lease_id.clone(),
            handle: handle.to_string(),
            slot_id: slot_id.to_string(),
            bot_id: bot_id.to_string(),
            session_id: session_id.to_string(),
            state: SecretLeaseState::Active,
            remaining_uses: cap,
            max_uses: cap,
            allowed_targets,
            granted_at_ms: now,
            expires_at_ms: now.saturating_add(ttl),
            revoked_reason: None,
        };
        st.leases.insert(lease_id, lease.clone());
        lease
    }

    fn expire_stale_leases_locked(st: &mut KeychainInner, now: u64) {
        for l in st.leases.values_mut() {
            if l.state == SecretLeaseState::Active && now >= l.expires_at_ms {
                l.state = SecretLeaseState::Expired;
                l.revoked_reason = Some("Lease TTL elapsed; master secret unchanged".to_string());
            }
        }
    }

    fn descriptor_locked(st: &KeychainInner, handle: &str, now: u64) -> Option<SecretShapeDescriptor> {
        let s = st.slots.get(handle)?;
        let active_lease_count = st
            .leases
            .values()
            .filter(|l| {
                l.handle == handle && l.state == SecretLeaseState::Active && now < l.expires_at_ms
            })
            .count();
        Some(SecretShapeDescriptor {
            handle: s.handle.clone(),
            slot_id: s.slot_id.clone(),
            name: s.name.clone(),
            source_kind: s.source_kind.clone(),
            shape: s.shape.clone(),
            master_persisted: st.workspace_root.is_some(),
            active_lease_count,
            created_at_ms: s.created_at_ms,
            updated_at_ms: s.updated_at_ms,
        })
    }

    fn persist_locked(st: &KeychainInner) {
        let Some(ref root) = st.workspace_root else {
            return;
        };
        let mut slots: Vec<StoredSlot> = st.slots.values().cloned().collect();
        slots.sort_by(|a, b| a.handle.cmp(&b.handle));
        let vf = PersistedVaultFile { version: 1, slots };
        if let Ok(json) = serde_json::to_string_pretty(&vf) {
            let _ = core_runtime().save_sealed_keychain(root, &json);
        }
    }
}

fn derive_shape_mac_key(master: &[u8; 32]) -> [u8; 32] {
    let hex = hmac_sha256_hex(master, b"heav3ns-kch-shape-fp-v1");
    let mut out = [0u8; 32];
    for (i, pair) in hex.as_bytes().chunks(2).take(32).enumerate() {
        let s = std::str::from_utf8(pair).unwrap_or("00");
        out[i] = u8::from_str_radix(s, 16).unwrap_or(0);
    }
    out
}

fn sanitize_secret_name(raw: &str) -> String {
    let clean: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    if clean.is_empty() {
        "SECRET".to_string()
    } else {
        clean
    }
}

/// Convenience helper for generating a deterministic hex fingerprint label without leaking secrets.
pub fn redact_handle_preview(handle: &str, len: usize) -> String {
    let _ = bytes_to_hex;
    format!("[VAULTED: {handle} len={len}]")
}
