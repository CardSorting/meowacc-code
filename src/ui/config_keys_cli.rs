// [LAYER: UI]
//! Dead-Key Sweeper & Legacy Key-Conflict Unifier (`heav3ns-micro config sweep-keys`).
//! Pure DIP: accesses the quarantine ledger exclusively through `AgentEngine::key_health_store()`
//! (`IKeyHealthStore`). Never prints, logs, or persists plaintext API keys.

use crate::core::engine::AgentEngine;
use crate::domain::interfaces::IKeyHealthStore;
use crate::domain::types::key_health_types::{DeadKeyEntry, KeyConflict};
use crate::domain::types::provider_registry::lookup_provider_descriptor;
use crate::plumbing::secret_fingerprint::{fingerprint_secret, is_vault_sentinel};
use crate::plumbing::text_tokens::mask_secret_preview;
use crate::ui::cli_presenter::Heav3nsUserConfig;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct KeySweepReport {
    pub applied: bool,
    pub config_changed: bool,
    pub conflicts: Vec<KeyConflict>,
    pub quarantined_in_config: Vec<DeadKeyEntry>,
    pub removed_dead_slots: Vec<String>,
    pub cleared_legacy_api_key: bool,
    pub migrated_legacy_slot: Option<String>,
    pub recommendations: Vec<String>,
}

fn canonical_slot(provider_or_slot: &str) -> String {
    lookup_provider_descriptor(provider_or_slot)
        .map(|d| d.secret_slot.to_string())
        .unwrap_or_else(|| provider_or_slot.trim().to_ascii_lowercase())
}

/// Inspects (and when `apply == true`, mutates `cfg` in place to clean up):
/// 1. Legacy top-level `api_key` vs `provider_keys.<slot>` drift/conflicts
/// 2. Any key in `provider_keys` or legacy `api_key` present in the Dead-Key Quarantine Ledger
/// 3. Actionable provider fallback recommendations (e.g., connected `openai-codex` OAuth).
pub fn sweep_user_config_keys(
    cfg: &mut Heav3nsUserConfig,
    store: &dyn IKeyHealthStore,
    apply: bool,
    codex_oauth_connected: bool,
) -> KeySweepReport {
    let mut report = KeySweepReport {
        applied: apply,
        ..Default::default()
    };

    // Snapshot original `provider_keys` before step 1 removes quarantined entries so a stale
    // legacy `api_key` is NEVER promoted into a slot whose canonical key was just swept dead.
    let original_provider_keys = cfg.provider_keys.clone();

    // 1. Detect and optionally remove quarantined dead keys from `provider_keys`.
    let slots: Vec<String> = cfg.provider_keys.keys().cloned().collect();
    for slot in slots {
        let Some(raw) = cfg.provider_keys.get(&slot).cloned() else {
            continue;
        };
        if let Some(dead) = store.quarantined_entry(&slot, &raw) {
            report.quarantined_in_config.push(dead);
            if apply {
                cfg.provider_keys.remove(&slot);
                report.removed_dead_slots.push(slot);
                report.config_changed = true;
            }
        }
    }

    // 2. Inspect legacy top-level `api_key` against its canonical provider slot.
    if let (Some(prov), Some(legacy_raw)) = (cfg.provider.clone(), cfg.api_key.clone()) {
        let trimmed_legacy = legacy_raw.trim().to_string();
        if !trimmed_legacy.is_empty() {
            let slot = canonical_slot(&prov);
            let legacy_dead = store.quarantined_entry(&slot, &trimmed_legacy);
            let legacy_is_vault = is_vault_sentinel(&trimmed_legacy);
            let legacy_fp = if legacy_is_vault {
                format!("vault:{trimmed_legacy}")
            } else {
                fingerprint_secret(&trimmed_legacy)
            };
            let existing_slot = original_provider_keys.get(&slot).cloned();
            let slot_was_swept_dead = report.removed_dead_slots.contains(&slot);

            if let Some(dead) = legacy_dead {
                report.quarantined_in_config.push(dead);
                if apply {
                    cfg.api_key = None;
                    report.cleared_legacy_api_key = true;
                    report.config_changed = true;
                }
            } else if let Some(slot_raw) = existing_slot {
                let slot_is_vault = is_vault_sentinel(&slot_raw);
                let slot_fp = if slot_is_vault {
                    format!("vault:{slot_raw}")
                } else {
                    fingerprint_secret(&slot_raw)
                };
                if slot_fp != legacy_fp {
                    report.conflicts.push(KeyConflict {
                        slot: slot.clone(),
                        legacy_fingerprint: legacy_fp,
                        legacy_masked: mask_secret_preview(&trimmed_legacy),
                        slot_fingerprint: slot_fp,
                        slot_masked: mask_secret_preview(&slot_raw),
                        resolution: if slot_was_swept_dead {
                            "removed_dead_provider_key_and_cleared_conflicting_legacy_api_key".to_string()
                        } else if apply {
                            "kept_provider_key_cleared_legacy_api_key".to_string()
                        } else {
                            "would_keep_provider_key_and_clear_legacy_api_key".to_string()
                        },
                    });
                }
                if apply {
                    cfg.api_key = None;
                    report.cleared_legacy_api_key = true;
                    report.config_changed = true;
                }
            } else if apply {
                // Unique non-quarantined legacy key: migrate cleanly into `provider_keys.<slot>`.
                cfg.provider_keys.insert(slot.clone(), trimmed_legacy);
                cfg.api_key = None;
                report.migrated_legacy_slot = Some(slot);
                report.cleared_legacy_api_key = true;
                report.config_changed = true;
            } else {
                report.migrated_legacy_slot = Some(slot);
            }
        }
    }

    // 3. Generate concise, actionable remediation guidance.
    let active_is_openai = cfg
        .provider
        .as_deref()
        .is_some_and(|p| canonical_slot(p) == "openai");
    let openai_slot_dead = report
        .quarantined_in_config
        .iter()
        .any(|d| d.slot == "openai");
    let openai_missing_or_dead = !cfg.provider_keys.contains_key("openai") || openai_slot_dead;
    if active_is_openai && openai_missing_or_dead && codex_oauth_connected {
        report.recommendations.push(
            "Connected ChatGPT OAuth ('openai-codex') is available while 'openai' API key is missing or quarantined. Switch with `heav3ns-micro config set provider openai-codex`.".to_string(),
        );
    } else if !report.quarantined_in_config.is_empty() && !apply {
        report.recommendations.push(
            "Run `heav3ns-micro config sweep-keys --apply` to remove quarantined keys and unify legacy api_key drift.".to_string(),
        );
    } else if !report.conflicts.is_empty() && !apply {
        report.recommendations.push(
            "Run `heav3ns-micro config sweep-keys --apply` to clear conflicting legacy `api_key` and keep canonical `provider_keys`.".to_string(),
        );
    }
    report
}

/// Compact read-only key-health summary for MCP `heav3ns_models` / `heav3ns_status`.
pub fn key_health_summary_json(cfg: &Heav3nsUserConfig) -> Value {
    let mut scratch = cfg.clone();
    let store = AgentEngine::key_health_store();
    let codex_ok = AgentEngine::default_account_store().has_active_account();
    let xai_ok = AgentEngine::default_xai_account_store().has_active_account();
    let report = sweep_user_config_keys(&mut scratch, store.as_ref(), false, codex_ok);
    let ledger = store.load_ledger();
    json!({
        "deadKeysCount": ledger.dead_keys.len(),
        "quarantinedInConfig": report.quarantined_in_config.len(),
        "conflicts": report.conflicts,
        "legacyApiKeyPresent": cfg.api_key.as_deref().is_some_and(|s| !s.trim().is_empty()),
        "codexOAuthConnected": codex_ok,
        "xaiOAuthConnected": xai_ok,
        "recommendations": report.recommendations,
    })
}

/// CLI entrypoint for `heav3ns-micro config sweep-keys [--dry-run|--apply|--json]`.
pub fn run_config_sweep_keys_cli(apply: bool, as_json: bool) {
    let Some(mut cfg) = Heav3nsUserConfig::load() else {
        if as_json {
            println!("{}", json!({ "error": "No configuration file found", "path": Heav3nsUserConfig::config_path().display().to_string() }));
        } else {
            println!("No configuration file found at {}", Heav3nsUserConfig::config_path().display());
        }
        return;
    };
    let store = AgentEngine::key_health_store();
    let codex_ok = AgentEngine::default_account_store().has_active_account();
    let report = sweep_user_config_keys(&mut cfg, store.as_ref(), apply, codex_ok);
    if apply && report.config_changed {
        if let Err(e) = cfg.save() {
            eprintln!("Failed to save swept config: {e}");
            std::process::exit(1);
        }
    }
    if as_json {
        println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
        return;
    }
    println!(
        "Dead-Key Sweeper ({}): {} conflict(s), {} quarantined key(s) in config, removed=[{}], legacy_cleared={}, migrated={:?}",
        if apply { "apply" } else { "dry-run" },
        report.conflicts.len(),
        report.quarantined_in_config.len(),
        report.removed_dead_slots.join(", "),
        report.cleared_legacy_api_key,
        report.migrated_legacy_slot
    );
    for c in &report.conflicts {
        println!(
            "  conflict [{}]: legacy {} ({}) vs provider_keys {} ({}) -> {}",
            c.slot, c.legacy_masked, c.legacy_fingerprint, c.slot_masked, c.slot_fingerprint, c.resolution
        );
    }
    for d in &report.quarantined_in_config {
        println!(
            "  quarantined [{}]: {} ({}) status={:?} fails={} reason={}",
            d.slot, d.masked_preview, d.fingerprint, d.http_status, d.fail_count, d.reason
        );
    }
    for r in &report.recommendations {
        println!("  next: {r}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::types::key_health_types::KeyHealthLedgerData;
    use crate::plumbing::hash_and_math::lock_unpoison;
    use std::sync::Mutex;

    #[derive(Default)]
    struct MemKeyHealthStore {
        data: Mutex<KeyHealthLedgerData>,
    }

    impl IKeyHealthStore for MemKeyHealthStore {
        fn load_ledger(&self) -> KeyHealthLedgerData {
            lock_unpoison(&self.data).clone()
        }

        fn record_dead_key(
            &self,
            slot: &str,
            raw_key: &str,
            reason: &str,
            http_status: Option<u16>,
        ) -> Result<Option<DeadKeyEntry>, String> {
            let fp = fingerprint_secret(raw_key);
            if fp.is_empty() || is_vault_sentinel(raw_key) {
                return Ok(None);
            }
            let entry = DeadKeyEntry {
                slot: slot.trim().to_ascii_lowercase(),
                fingerprint: fp,
                masked_preview: mask_secret_preview(raw_key),
                reason: reason.to_string(),
                http_status,
                first_failed_at_ms: 1,
                last_failed_at_ms: 1,
                fail_count: 1,
            };
            lock_unpoison(&self.data).dead_keys.push(entry.clone());
            Ok(Some(entry))
        }

        fn quarantined_entry(&self, slot: &str, raw_key: &str) -> Option<DeadKeyEntry> {
            let fp = fingerprint_secret(raw_key);
            lock_unpoison(&self.data)
                .dead_keys
                .iter()
                .find(|e| e.slot == slot && e.fingerprint == fp)
                .cloned()
        }

        fn clear_slot(&self, slot: &str) -> Result<usize, String> {
            let mut g = lock_unpoison(&self.data);
            let before = g.dead_keys.len();
            g.dead_keys.retain(|e| e.slot != slot);
            Ok(before - g.dead_keys.len())
        }

        fn clear_fingerprint(&self, slot: &str, fingerprint: &str) -> Result<bool, String> {
            let mut g = lock_unpoison(&self.data);
            let before = g.dead_keys.len();
            g.dead_keys
                .retain(|e| !(e.slot == slot && e.fingerprint == fingerprint));
            Ok(g.dead_keys.len() < before)
        }

        fn prune_older_than(&self, _max_age_ms: u64) -> Result<usize, String> {
            Ok(0)
        }
    }

    #[test]
    fn sweeper_detects_conflict_removes_dead_keys_and_recommends_codex_oauth() {
        let store = MemKeyHealthStore::default();
        let dead_slot_key = "sk-proj-dead-slot-99999999999999";
        let dead_legacy_key = "sk-proj-dead-legacy-88888888888888";
        let _ = store.record_dead_key("openai", dead_slot_key, "401 Unauthorized", Some(401));
        let mut cfg = Heav3nsUserConfig {
            provider: Some("openai".to_string()),
            api_key: Some(dead_legacy_key.to_string()),
            ..Default::default()
        };
        cfg.provider_keys
            .insert("openai".to_string(), dead_slot_key.to_string());

        let dry = sweep_user_config_keys(&mut cfg, &store, false, true);
        assert_eq!(dry.conflicts.len(), 1);
        assert_eq!(dry.quarantined_in_config.len(), 1);
        assert!(!dry.config_changed);
        assert!(dry.recommendations.iter().any(|r| r.contains("openai-codex")));

        let applied = sweep_user_config_keys(&mut cfg, &store, true, true);
        assert!(applied.config_changed);
        assert_eq!(applied.removed_dead_slots, vec!["openai".to_string()]);
        assert!(applied.cleared_legacy_api_key);
        assert!(cfg.api_key.is_none());
        assert!(!cfg.provider_keys.contains_key("openai"));
        let serialized = serde_json::to_string(&applied).unwrap();
        assert!(!serialized.contains(dead_slot_key));
        assert!(!serialized.contains(dead_legacy_key));
    }

    #[test]
    fn sweeper_migrates_unique_legacy_key_and_set_provider_key_clears_legacy() {
        let store = MemKeyHealthStore::default();
        let legacy = "sk-unique-legacy-1234567890";
        let mut cfg = Heav3nsUserConfig {
            provider: Some("openai".to_string()),
            api_key: Some(legacy.to_string()),
            ..Default::default()
        };
        let report = sweep_user_config_keys(&mut cfg, &store, true, false);
        assert!(report.config_changed);
        assert_eq!(report.migrated_legacy_slot.as_deref(), Some("openai"));
        assert!(cfg.api_key.is_none());
        assert_eq!(cfg.provider_keys.get("openai").map(String::as_str), Some(legacy));

        cfg.api_key = Some("sk-stale-legacy-0000".to_string());
        cfg.set_provider_key("openai", "sk-new-valid-1111".to_string());
        assert!(cfg.api_key.is_none());
        assert_eq!(
            cfg.provider_keys.get("openai").map(String::as_str),
            Some("sk-new-valid-1111")
        );
    }

    #[test]
    fn effective_keys_skip_quarantined_and_engine_evicts_dead_key_in_memory() {
        struct NoopVault;
        impl crate::domain::interfaces::ISecretVault for NoopVault {
            fn backend_name(&self) -> &'static str { "noop" }
            fn store_secret(&self, _: &str, _: &str) -> Result<(), String> { Ok(()) }
            fn get_secret(&self, _: &str) -> Result<Option<String>, String> { Ok(None) }
            fn delete_secret(&self, _: &str) -> Result<bool, String> { Ok(false) }
        }

        let store = MemKeyHealthStore::default();
        let dead_openai = "sk-proj-expired-loop-9999999999";
        let live_anthropic = "sk-ant-valid-111111111111";
        let _ = store.record_dead_key("openai", dead_openai, "expired", Some(401));

        let mut cfg = Heav3nsUserConfig {
            provider: Some("openai".to_string()),
            api_key: Some(dead_openai.to_string()),
            ..Default::default()
        };
        cfg.provider_keys.insert("openai".to_string(), dead_openai.to_string());
        cfg.provider_keys.insert("anthropic".to_string(), live_anthropic.to_string());

        let effective = cfg.effective_provider_keys_with_stores(&NoopVault, Some(&store));
        assert!(!effective.contains_key("openai"), "quarantined dead openai key must be skipped");
        assert_eq!(effective.get("anthropic").map(String::as_str), Some(live_anthropic));

        let dir = std::env::temp_dir().join(format!("heav3ns-dead-evict-{}", crate::plumbing::hash_and_math::now_ms()));
        let _ = std::fs::create_dir_all(&dir);
        let engine = AgentEngine::with_defaults(&dir);
        let mut acfg = engine.config_snapshot();
        acfg.provider = "openai".to_string();
        acfg.api_key = Some(dead_openai.to_string());
        acfg.provider_keys.insert("openai".to_string(), dead_openai.to_string());
        acfg.provider_keys.insert("anthropic".to_string(), live_anthropic.to_string());
        engine.swap_provider_and_config(acfg, crate::core::engine::AgentEngine::with_defaults(&dir).provider_arc());
        assert!(engine.evict_dead_key_in_memory("openai", dead_openai));
        let after = engine.config_snapshot();
        assert!(after.api_key.is_none());
        assert!(!after.provider_keys.contains_key("openai"));
        assert_eq!(after.provider_keys.get("anthropic").map(String::as_str), Some(live_anthropic));
        assert!(!engine.evict_dead_key_in_memory("openai", dead_openai), "second eviction must be idempotent no-op");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
