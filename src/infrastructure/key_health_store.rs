// [LAYER: INFRASTRUCTURE]
//! Atomic, owner-only (`0o600`), symlink-safe Dead-Key Quarantine Ledger (`~/.heav3ns/key_health.json`).
//! Never stores plaintext API keys — persists SHA-256 fingerprints and masked previews only.

use crate::domain::interfaces::IKeyHealthStore;
use crate::domain::types::key_health_types::{DeadKeyEntry, KeyHealthLedgerData};
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::secret_fingerprint::{fingerprint_secret, is_vault_sentinel};
use crate::plumbing::text_tokens::mask_secret_preview;
use std::env;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const MAX_DEAD_KEY_ENTRIES: usize = 64;
const MAX_KEY_HEALTH_FILE_BYTES: usize = 2 * 1024 * 1024;

static KEY_HEALTH_IO_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn key_health_lock() -> &'static Mutex<()> {
    KEY_HEALTH_IO_LOCK.get_or_init(|| Mutex::new(()))
}

/// Concrete file-backed adapter implementing [`IKeyHealthStore`].
#[derive(Debug, Clone)]
pub struct KeyHealthStore {
    path: PathBuf,
}

impl KeyHealthStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn default_store() -> Self {
        if let Ok(explicit) = env::var("HEAV3NS_KEY_HEALTH_PATH") {
            let trimmed = explicit.trim();
            if !trimmed.is_empty() {
                return Self::new(PathBuf::from(trimmed));
            }
        }
        let dir = env::var("HOME")
            .ok()
            .filter(|h| !h.trim().is_empty())
            .map(|h| PathBuf::from(h).join(".heav3ns"))
            .unwrap_or_else(|| env::temp_dir().join("heav3ns-state"));
        Self::new(dir.join("key_health.json"))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn save_data(&self, data: &KeyHealthLedgerData) -> io::Result<()> {
        let body = serde_json::to_string_pretty(data)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        crate::infrastructure::workspace_state_dir::write_atomic_private(
            &self.path,
            body.as_bytes(),
        )
        .map_err(|e| {
            if e.contains("SYMLINK") {
                io::Error::new(io::ErrorKind::InvalidInput, e)
            } else {
                io::Error::other(e)
            }
        })
    }
}

impl IKeyHealthStore for KeyHealthStore {
    fn load_ledger(&self) -> KeyHealthLedgerData {
        let mut opts = fs::OpenOptions::new();
        opts.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.custom_flags(libc::O_NOFOLLOW);
        }
        let Ok(file) = opts.open(&self.path) else {
            return KeyHealthLedgerData::default();
        };
        let mut buf = Vec::new();
        if file
            .take(MAX_KEY_HEALTH_FILE_BYTES as u64 + 1)
            .read_to_end(&mut buf)
            .is_err()
            || buf.len() > MAX_KEY_HEALTH_FILE_BYTES
        {
            return KeyHealthLedgerData::default();
        }
        serde_json::from_slice(&buf).unwrap_or_default()
    }

    fn record_dead_key(
        &self,
        slot: &str,
        raw_key: &str,
        reason: &str,
        http_status: Option<u16>,
    ) -> Result<Option<DeadKeyEntry>, String> {
        let _guard = key_health_lock().lock().unwrap_or_else(|e| e.into_inner());
        let clean_slot = slot.trim().to_ascii_lowercase();
        let trimmed = raw_key.trim();
        if clean_slot.is_empty() || trimmed.is_empty() || is_vault_sentinel(trimmed) {
            return Ok(None);
        }
        let fp = fingerprint_secret(trimmed);
        if fp.is_empty() {
            return Ok(None);
        }
        let now = now_ms();
        let mut ledger = self.load_ledger();
        let safe_reason: String = crate::plumbing::secret_redactor::DeterministicSecretRedactor::redact(reason)
            .chars()
            .take(240)
            .collect();
        let saved = if let Some(entry) = ledger
            .dead_keys
            .iter_mut()
            .find(|e| e.slot == clean_slot && e.fingerprint == fp)
        {
            entry.last_failed_at_ms = now;
            entry.fail_count = entry.fail_count.saturating_add(1);
            entry.reason = safe_reason;
            if http_status.is_some() {
                entry.http_status = http_status;
            }
            entry.clone()
        } else {
            let entry = DeadKeyEntry {
                slot: clean_slot,
                fingerprint: fp,
                masked_preview: mask_secret_preview(trimmed),
                reason: safe_reason,
                http_status,
                first_failed_at_ms: now,
                last_failed_at_ms: now,
                fail_count: 1,
            };
            ledger.dead_keys.push(entry.clone());
            if ledger.dead_keys.len() > MAX_DEAD_KEY_ENTRIES {
                let drop_n = ledger.dead_keys.len() - MAX_DEAD_KEY_ENTRIES;
                ledger.dead_keys.drain(0..drop_n);
            }
            entry
        };
        ledger.updated_at_ms = now;
        self.save_data(&ledger).map_err(|e| e.to_string())?;
        Ok(Some(saved))
    }

    fn quarantined_entry(&self, slot: &str, raw_key: &str) -> Option<DeadKeyEntry> {
        let clean_slot = slot.trim().to_ascii_lowercase();
        let trimmed = raw_key.trim();
        if clean_slot.is_empty() || trimmed.is_empty() || is_vault_sentinel(trimmed) {
            return None;
        }
        let fp = fingerprint_secret(trimmed);
        self.load_ledger()
            .dead_keys
            .into_iter()
            .find(|e| e.slot == clean_slot && e.fingerprint == fp)
    }

    fn clear_slot(&self, slot: &str) -> Result<usize, String> {
        let _guard = key_health_lock().lock().unwrap_or_else(|e| e.into_inner());
        let clean_slot = slot.trim().to_ascii_lowercase();
        let mut ledger = self.load_ledger();
        let before = ledger.dead_keys.len();
        ledger.dead_keys.retain(|e| e.slot != clean_slot);
        let removed = before.saturating_sub(ledger.dead_keys.len());
        if removed > 0 {
            ledger.updated_at_ms = now_ms();
            self.save_data(&ledger).map_err(|e| e.to_string())?;
        }
        Ok(removed)
    }

    fn clear_fingerprint(&self, slot: &str, fingerprint: &str) -> Result<bool, String> {
        let _guard = key_health_lock().lock().unwrap_or_else(|e| e.into_inner());
        let clean_slot = slot.trim().to_ascii_lowercase();
        let mut ledger = self.load_ledger();
        let before = ledger.dead_keys.len();
        ledger
            .dead_keys
            .retain(|e| !(e.slot == clean_slot && e.fingerprint == fingerprint));
        let changed = ledger.dead_keys.len() < before;
        if changed {
            ledger.updated_at_ms = now_ms();
            self.save_data(&ledger).map_err(|e| e.to_string())?;
        }
        Ok(changed)
    }

    fn prune_older_than(&self, max_age_ms: u64) -> Result<usize, String> {
        let _guard = key_health_lock().lock().unwrap_or_else(|e| e.into_inner());
        let now = now_ms();
        let mut ledger = self.load_ledger();
        let before = ledger.dead_keys.len();
        ledger
            .dead_keys
            .retain(|e| now.saturating_sub(e.last_failed_at_ms) <= max_age_ms);
        let removed = before.saturating_sub(ledger.dead_keys.len());
        if removed > 0 {
            ledger.updated_at_ms = now;
            self.save_data(&ledger).map_err(|e| e.to_string())?;
        }
        Ok(removed)
    }

    fn record_budget_cooldown(
        &self,
        slot: &str,
        raw_key: &str,
        until_ms: u64,
    ) -> Result<(), String> {
        let _guard = key_health_lock().lock().unwrap_or_else(|e| e.into_inner());
        let clean_slot = slot.trim().to_ascii_lowercase();
        let trimmed = raw_key.trim();
        if clean_slot.is_empty() || trimmed.is_empty() || is_vault_sentinel(trimmed) {
            return Ok(());
        }
        let fp = fingerprint_secret(trimmed);
        if fp.is_empty() {
            return Ok(());
        }
        let now = now_ms();
        let mut ledger = self.load_ledger();
        ledger.budget_cooldowns.retain(|_, &mut u| u > now);
        ledger
            .budget_cooldowns
            .insert(format!("{clean_slot}:{fp}"), until_ms);
        while ledger.budget_cooldowns.len() > MAX_DEAD_KEY_ENTRIES {
            if let Some(oldest) = ledger
                .budget_cooldowns
                .iter()
                .min_by_key(|(_, &u)| u)
                .map(|(k, _)| k.clone())
            {
                ledger.budget_cooldowns.remove(&oldest);
            } else {
                break;
            }
        }
        ledger.updated_at_ms = now;
        self.save_data(&ledger).map_err(|e| e.to_string())
    }

    fn budget_cooldown_until(&self, slot: &str, raw_key: &str, now: u64) -> Option<u64> {
        let clean_slot = slot.trim().to_ascii_lowercase();
        let trimmed = raw_key.trim();
        if clean_slot.is_empty() || trimmed.is_empty() || is_vault_sentinel(trimmed) {
            return None;
        }
        let fp = fingerprint_secret(trimmed);
        if fp.is_empty() {
            return None;
        }
        let key = format!("{clean_slot}:{fp}");
        self.load_ledger()
            .budget_cooldowns
            .get(&key)
            .copied()
            .filter(|&until| until > now)
    }

    fn clear_budget_cooldown(&self, slot: &str, raw_key: &str) -> Result<bool, String> {
        let _guard = key_health_lock().lock().unwrap_or_else(|e| e.into_inner());
        let clean_slot = slot.trim().to_ascii_lowercase();
        let trimmed = raw_key.trim();
        let mut ledger = self.load_ledger();
        let before = ledger.budget_cooldowns.len();
        if trimmed.is_empty() || is_vault_sentinel(trimmed) {
            let prefix = format!("{clean_slot}:");
            ledger.budget_cooldowns.retain(|k, _| !k.starts_with(&prefix));
        } else {
            let fp = fingerprint_secret(trimmed);
            ledger
                .budget_cooldowns
                .remove(&format!("{clean_slot}:{fp}"));
        }
        let changed = ledger.budget_cooldowns.len() < before;
        if changed {
            ledger.updated_at_ms = now_ms();
            self.save_data(&ledger).map_err(|e| e.to_string())?;
        }
        Ok(changed)
    }
}
