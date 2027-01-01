// [LAYER: INFRASTRUCTURE]
//! Durable JSONB-backed Bot Roster & Persistent Thread Store (`BotRosterStore` / `IBotRosterStore`)
//! stored in the external workspace runtime directory with atomic `0o600` temp-rename writes and
//! `IStorageDrManager` containment compliance (`G8`, `G10`).

use crate::domain::interfaces::{IBotRosterStore, IBotRosterStoreAdapter, IStorageDrManager};
use crate::domain::types::bot_types::{
    BotProfile, BotRoutineSpec, MAX_BOT_ROSTER_ENTRIES, MAX_BOT_ROUTINES_PER_BOT,
};
use crate::domain::types::messages::SessionMessage;
use crate::infrastructure::user_deliverables_dir::prune_excess_quarantine_files;
use crate::infrastructure::workspace_state_dir::{migrate_legacy_dir_if_missing, migrate_legacy_file_if_missing, resolve_workspace_runtime_dir, write_atomic_private};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use meow_joy::plumbing::jsonb::{decode_jsonb_or_json, encode_jsonb_document};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const MAX_PERSISTED_THREAD_MESSAGES: usize = 128;
const MAX_PERSISTED_THREAD_BYTES: usize = 128 * 1024;
const MIN_PERSISTED_RECENT_MESSAGES: usize = 4;
const ROSTER_FILENAME: &str = "roster.jsonb";

fn trim_thread_to_bounds(messages: &[SessionMessage]) -> Vec<SessionMessage> {
    let start = messages.len().saturating_sub(MAX_PERSISTED_THREAD_MESSAGES);
    let mut bounded = messages[start..].to_vec();
    let mut total_bytes: usize = bounded.iter().map(|m| m.content.len()).sum();
    while bounded.len() > MIN_PERSISTED_RECENT_MESSAGES && total_bytes > MAX_PERSISTED_THREAD_BYTES {
        let removed = bounded.remove(0);
        total_bytes = total_bytes.saturating_sub(removed.content.len());
    }
    bounded
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedBotRoster {
    version: u32,
    bots: Vec<BotProfile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedBotThread {
    version: u32,
    bot_id: String,
    messages: Vec<SessionMessage>,
}

fn sanitize_bot_id(raw: &str) -> Result<String, String> {
    let clean: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .take(64)
        .collect();
    let trimmed = clean.trim_matches('-').to_string();
    if trimmed.is_empty() {
        return Err("BOT_ID_INVALID: bot id must contain alphanumeric characters".to_string());
    }
    Ok(trimmed)
}

/// Concrete persistent Bot Roster and per-bot conversation thread adapter (`IBotRosterStore`).
pub struct BotRosterStore {
    root: PathBuf,
    dr: Option<Arc<dyn IStorageDrManager>>,
    bots: Mutex<BTreeMap<String, BotProfile>>,
    threads: Mutex<BTreeMap<String, Vec<SessionMessage>>>,
    thread_write_lock: Mutex<()>,
}

impl BotRosterStore {
    pub fn open_for_workspace(root: &Path, dr: Option<Arc<dyn IStorageDrManager>>) -> Self {
        let bots_dir = resolve_workspace_runtime_dir(root).join("bots");
        migrate_legacy_file_if_missing(root, &bots_dir.join(ROSTER_FILENAME), "bots/roster.jsonb");
        migrate_legacy_dir_if_missing(root, &bots_dir.join("threads"), "bots/threads");
        let store = Self {
            root: bots_dir,
            dr,
            bots: Mutex::new(BTreeMap::new()),
            threads: Mutex::new(BTreeMap::new()),
            thread_write_lock: Mutex::new(()),
        };
        store.load_or_seed();
        store
    }

    fn load_or_seed(&self) {
        let path = self.root.join(ROSTER_FILENAME);
        let mut map = lock_unpoison(&self.bots);
        if let Ok(bytes) = fs::read(&path) {
            if let Ok(doc) = decode_jsonb_or_json::<PersistedBotRoster>(&bytes) {
                for bot in doc.bots.into_iter().take(MAX_BOT_ROSTER_ENTRIES) {
                    map.insert(bot.id.clone(), bot);
                }
            }
        }
        let now = now_ms();
        let mut dirty = false;
        for default_bot in BotProfile::default_roster(now) {
            if let Some(existing) = map.get_mut(&default_bot.id) {
                let stale_ceo = existing.built_in
                    && existing.id == "ceo-parent"
                    && (existing.name == "Parent CEO"
                        || existing.system_prompt.contains("Executor of the World"));
                let stale_pm = existing.built_in
                    && existing.id == "project-manager"
                    && existing.system_prompt.contains("Creator of Laws through Documentation");
                let stale_desktop = existing.built_in
                    && existing.id == "desktop-automator"
                    && (!existing.system_prompt.contains("request_field")
                        || !existing.system_prompt.contains("collect_download")
                        || !existing.system_prompt.contains("a11y_diff")
                        || !existing.system_prompt.contains("require_cdp")
                        || !existing.system_prompt.contains("observe_after"));
                let stale_game_dir = existing.built_in
                    && existing.id == "game-director"
                    && !existing.system_prompt.contains("game_director_audit");
                let stale_game_asset = existing.built_in
                    && existing.id == "game-asset-creator"
                    && !existing.system_prompt.contains("game_asset_audit");
                if stale_ceo || stale_pm || stale_desktop || stale_game_dir || stale_game_asset {
                    existing.name = default_bot.name;
                    existing.role = default_bot.role;
                    existing.system_prompt = default_bot.system_prompt;
                    existing.updated_at_ms = now;
                    dirty = true;
                }
            } else {
                map.insert(default_bot.id.clone(), default_bot);
                dirty = true;
            }
        }
        if dirty {
            let snapshot: Vec<BotProfile> = map.values().cloned().collect();
            drop(map);
            let _ = self.persist_roster_vec(&snapshot);
        }
    }

    fn encode_doc<T: Serialize>(&self, doc: &T) -> Result<Vec<u8>, String> {
        let raw_fallback = self.dr.as_ref().is_some_and(|d| {
            let p = d.containment_posture();
            p.safe_mode_active || p.compression_disabled
        });
        if raw_fallback {
            serde_json::to_vec(doc).map_err(|e| format!("bot store JSON encode failed: {e}"))
        } else {
            encode_jsonb_document(doc).map(|(b, _)| b)
        }
    }

    fn atomic_write(&self, dest: &Path, bytes: &[u8]) -> Result<(), String> {
        write_atomic_private(dest, bytes)
            .map_err(|e| e.replace("RUNTIME_FILE_SYMLINK_REFUSED", "BOT_STORE_SYMLINK_REFUSED"))
    }

    fn persist_roster_vec(&self, bots: &[BotProfile]) -> Result<(), String> {
        let doc = PersistedBotRoster {
            version: 1,
            bots: bots.to_vec(),
        };
        let bytes = self.encode_doc(&doc)?;
        self.atomic_write(&self.root.join(ROSTER_FILENAME), &bytes)
    }

    fn thread_path(&self, clean_bot_id: &str) -> PathBuf {
        self.root
            .join("threads")
            .join(format!("{clean_bot_id}.jsonb"))
    }
}

impl IBotRosterStore for BotRosterStore {
    fn list_bots(&self) -> Vec<BotProfile> {
        let map = lock_unpoison(&self.bots);
        let mut out: Vec<BotProfile> = map.values().cloned().collect();
        out.sort_by(|a, b| {
            b.built_in
                .cmp(&a.built_in)
                .then_with(|| a.created_at_ms.cmp(&b.created_at_ms))
                .then_with(|| a.id.cmp(&b.id))
        });
        out
    }

    fn get_bot(&self, bot_id: &str) -> Option<BotProfile> {
        let clean = sanitize_bot_id(bot_id).ok()?;
        lock_unpoison(&self.bots).get(&clean).cloned()
    }

    fn upsert_bot(&self, mut bot: BotProfile) -> Result<BotProfile, String> {
        let clean = sanitize_bot_id(&bot.id)?;
        bot.id = clean.clone();
        if bot.name.trim().is_empty() {
            return Err("BOT_NAME_REQUIRED: bot name cannot be empty".to_string());
        }
        bot.name = bot.name.chars().take(80).collect();
        bot.role = bot.role.chars().take(240).collect();
        bot.routines.truncate(MAX_BOT_ROUTINES_PER_BOT);
        let now = now_ms();
        if bot.created_at_ms == 0 {
            bot.created_at_ms = now;
        }
        bot.updated_at_ms = now;

        let snapshot = {
            let mut map = lock_unpoison(&self.bots);
            if !map.contains_key(&clean) && map.len() >= MAX_BOT_ROSTER_ENTRIES {
                return Err(format!(
                    "BOT_ROSTER_FULL: maximum {MAX_BOT_ROSTER_ENTRIES} bots reached"
                ));
            }
            map.insert(clean, bot.clone());
            map.values().cloned().collect::<Vec<_>>()
        };
        self.persist_roster_vec(&snapshot)?;
        Ok(bot)
    }

    fn delete_bot(&self, bot_id: &str) -> Result<bool, String> {
        let clean = sanitize_bot_id(bot_id)?;
        let (removed, snapshot) = {
            let mut map = lock_unpoison(&self.bots);
            if map.get(&clean).is_some_and(|b| b.built_in) {
                return Err(format!(
                    "BUILTIN_BOT_PROTECTED: cannot delete built-in bot '{clean}'"
                ));
            }
            let existed = map.remove(&clean).is_some();
            (existed, map.values().cloned().collect::<Vec<_>>())
        };
        if removed {
            self.persist_roster_vec(&snapshot)?;
            lock_unpoison(&self.threads).remove(&clean);
            let _ = fs::remove_file(self.thread_path(&clean));
        }
        Ok(removed)
    }

    fn upsert_routine(&self, mut routine: BotRoutineSpec) -> Result<BotRoutineSpec, String> {
        let clean_bot = sanitize_bot_id(&routine.bot_id)?;
        routine.bot_id = clean_bot.clone();
        if routine.interval_ms < 5_000 {
            return Err("ROUTINE_INTERVAL_TOO_SHORT: minimum interval is 5000ms".to_string());
        }
        let snapshot = {
            let mut map = lock_unpoison(&self.bots);
            let bot = map
                .get_mut(&clean_bot)
                .ok_or_else(|| format!("BOT_NOT_FOUND: '{clean_bot}'"))?;
            if let Some(existing) = bot.routines.iter_mut().find(|r| r.id == routine.id) {
                *existing = routine.clone();
            } else {
                if bot.routines.len() >= MAX_BOT_ROUTINES_PER_BOT {
                    return Err(format!(
                        "BOT_ROUTINES_FULL: maximum {MAX_BOT_ROUTINES_PER_BOT} routines per bot"
                    ));
                }
                bot.routines.push(routine.clone());
            }
            bot.updated_at_ms = now_ms();
            map.values().cloned().collect::<Vec<_>>()
        };
        self.persist_roster_vec(&snapshot)?;
        Ok(routine)
    }

    fn record_routine_outcome(
        &self,
        bot_id: &str,
        routine_id: &str,
        succeeded: bool,
        next_run_at_ms: Option<u64>,
        error: Option<String>,
    ) -> Result<Option<BotRoutineSpec>, String> {
        let clean_bot = sanitize_bot_id(bot_id)?;
        let (updated, snapshot) = {
            let mut map = lock_unpoison(&self.bots);
            let Some(bot) = map.get_mut(&clean_bot) else {
                return Ok(None);
            };
            let Some(r) = bot.routines.iter_mut().find(|r| r.id == routine_id) else {
                return Ok(None);
            };
            r.run_sequence = r.run_sequence.saturating_add(1);
            if succeeded {
                r.consecutive_failures = 0;
                r.last_error = None;
                r.next_run_at_ms = next_run_at_ms;
            } else {
                r.consecutive_failures = r.consecutive_failures.saturating_add(1);
                r.last_error = error.map(|e| e.chars().take(240).collect());
                if r.consecutive_failures >= r.max_consecutive_failures.max(1) {
                    r.paused = true;
                    r.next_run_at_ms = None;
                } else {
                    r.next_run_at_ms = next_run_at_ms;
                }
            }
            bot.updated_at_ms = now_ms();
            (Some(r.clone()), map.values().cloned().collect::<Vec<_>>())
        };
        if updated.is_some() {
            self.persist_roster_vec(&snapshot)?;
        }
        Ok(updated)
    }

    fn load_thread(&self, bot_id: &str) -> Vec<SessionMessage> {
        let Ok(clean) = sanitize_bot_id(bot_id) else {
            return Vec::new();
        };
        {
            let cache = lock_unpoison(&self.threads);
            if let Some(msgs) = cache.get(&clean) {
                return msgs.clone();
            }
        }
        let path = self.thread_path(&clean);
        // G177: Verify persisted tenant ownership (`doc.bot_id == clean`) and forensically
        // quarantine corrupt or cross-tenant-tampered thread files instead of silently ingesting!
        let loaded = match fs::read(&path) {
            Ok(bytes) => match decode_jsonb_or_json::<PersistedBotThread>(&bytes) {
                Ok(doc) if doc.bot_id == clean => doc.messages,
                _ => {
                    let quarantine = path.with_extension(format!("jsonb.corrupt.{}", now_ms()));
                    let _ = fs::rename(&path, &quarantine);
                    Vec::new()
                }
            },
            Err(_) => Vec::new(),
        };
        let mut cache = lock_unpoison(&self.threads);
        if cache.len() >= MAX_BOT_ROSTER_ENTRIES {
            cache.clear();
        }
        cache.insert(clean, loaded.clone());
        loaded
    }

    fn append_thread_message(&self, bot_id: &str, message: SessionMessage) -> Result<(), String> {
        let _guard = lock_unpoison(&self.thread_write_lock);
        let mut msgs = self.load_thread(bot_id);
        msgs.push(message);
        let bounded = trim_thread_to_bounds(&msgs);
        self.replace_thread(bot_id, &bounded)
    }

    fn replace_thread(&self, bot_id: &str, messages: &[SessionMessage]) -> Result<(), String> {
        let clean = sanitize_bot_id(bot_id)?;
        let bounded = trim_thread_to_bounds(messages);
        let doc = PersistedBotThread {
            version: 1,
            bot_id: clean.clone(),
            messages: bounded.clone(),
        };
        let bytes = self.encode_doc(&doc)?;
        self.atomic_write(&self.thread_path(&clean), &bytes)?;
        let mut cache = lock_unpoison(&self.threads);
        if cache.len() >= MAX_BOT_ROSTER_ENTRIES && !cache.contains_key(&clean) {
            cache.clear();
        }
        cache.insert(clean, bounded);
        Ok(())
    }

    fn delete_thread(&self, bot_id: &str) -> Result<bool, String> {
        let _guard = lock_unpoison(&self.thread_write_lock);
        let clean = sanitize_bot_id(bot_id)?;
        lock_unpoison(&self.threads).remove(&clean);
        let path = self.thread_path(&clean);
        if path.is_file() {
            fs::remove_file(&path).map_err(|e| format!("Failed deleting thread '{clean}': {e}"))?;
            return Ok(true);
        }
        Ok(false)
    }

    fn sweep_orphaned_session_threads(
        &self,
        retained_thread_keys: &std::collections::BTreeSet<String>,
    ) -> (usize, usize) {
        let _guard = lock_unpoison(&self.thread_write_lock);
        let threads_dir = self.root.join("threads");
        let quarantine_pruned = prune_excess_quarantine_files(&threads_dir, 8);
        let mut orphan_threads_removed = 0usize;
        if let Ok(entries) = fs::read_dir(&threads_dir) {
            let mut cache = lock_unpoison(&self.threads);
            for entry in entries.take(1024).flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let Some(fname) = entry.file_name().to_str().map(str::to_string) else {
                    continue;
                };
                let Some(stem) = fname.strip_suffix(".jsonb") else {
                    continue;
                };
                // Only sweep touchless session threads (`direct-*` / `project-*`); NEVER touch built-in bots!
                if !(stem.starts_with("direct-") || stem.starts_with("project-")) {
                    continue;
                }
                if !retained_thread_keys.contains(stem) && fs::remove_file(&path).is_ok() {
                    cache.remove(stem);
                    orphan_threads_removed += 1;
                }
            }
        }
        (orphan_threads_removed, quarantine_pruned)
    }
}

impl IBotRosterStoreAdapter for BotRosterStore {}

#[cfg(test)]
mod protection_tests {
    use super::*;
    #[test]
    fn protects_builtin_executive_triad_from_deletion() {
        let dir = std::env::temp_dir().join(format!("bot-protect-{}", now_ms()));
        let store = BotRosterStore::open_for_workspace(&dir, None);
        for id in ["ceo-parent", "project-manager", "arbiter"] {
            let err = store.delete_bot(id).unwrap_err();
            assert!(err.contains("BUILTIN_BOT_PROTECTED"), "expected protection for {id}, got {err}");
        }
        let mut custom = store.get_bot("code-architect").unwrap();
        custom.id = "custom-qa-bot".to_string();
        custom.built_in = false;
        store.upsert_bot(custom).unwrap();
        assert!(store.delete_bot("custom-qa-bot").unwrap());
        let _ = fs::remove_dir_all(&dir);
    }
}
