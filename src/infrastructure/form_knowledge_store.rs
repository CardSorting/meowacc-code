// [LAYER: INFRASTRUCTURE]
//! Durable, Touchless Two-Plane (`ADR-0029`) Form Knowledge Pool store (`form_knowledge.jsonb`).
//!
//! Stores reusable NON-SENSITIVE workspace & user-profile form facts in compressed, checksummed
//! binary `.jsonb` strictly outside user repos with `stat()` `mtime`-cached in-memory reads:
//! - Workspace scope: `<state_root>/workspace-state/<sha256_prefix_24>/form_knowledge.jsonb`
//! - Global profile scope: `<state_root>/profile_knowledge.jsonb`
//!
//! (Automatically reads legacy `.json` files seamlessly and upgrades to `.jsonb` on next write.)
//!
//! Fail-closed privacy invariant: refuses to store any secret or PII value in plaintext knowledge
//! storage (callers must route `SecretVault` / `PiiVault` items to `AgentKeychain`).

use crate::domain::types::cua_form_types::{FieldSensitivity, StoredFormFact};
use crate::infrastructure::workspace_state_dir::{
    external_state_namespace_root, resolve_workspace_runtime_dir, write_atomic_private,
};
use crate::plumbing::form_field_classifier::classify_field_sensitivity;
use crate::plumbing::hash_and_math::lock_unpoison;
use meow_joy::plumbing::jsonb::{decode_jsonb_or_json, encode_jsonb_document};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

const MAX_KB_CACHE_ENTRIES: usize = 32;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedFormKnowledgeFile {
    version: u32,
    facts: BTreeMap<String, StoredFormFact>,
}

fn workspace_kb_path(workspace_root: &Path) -> PathBuf {
    resolve_workspace_runtime_dir(workspace_root).join("form_knowledge.jsonb")
}

fn global_profile_kb_path() -> PathBuf {
    let ns = external_state_namespace_root();
    ns.parent()
        .map(|p| p.join("profile_knowledge.jsonb"))
        .unwrap_or_else(|| ns.join("profile_knowledge.jsonb"))
}

fn legacy_json_sibling(jsonb_path: &Path) -> PathBuf {
    jsonb_path.with_extension("json")
}

type FormKbCacheEntry = (SystemTime, Arc<PersistedFormKnowledgeFile>);

fn kb_cache() -> &'static Mutex<HashMap<PathBuf, FormKbCacheEntry>> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, FormKbCacheEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn load_file_cached(jsonb_path: &Path) -> Arc<PersistedFormKnowledgeFile> {
    let target = if jsonb_path.is_file() {
        jsonb_path.to_path_buf()
    } else {
        let leg = legacy_json_sibling(jsonb_path);
        if leg.is_file() { leg } else { return Arc::new(PersistedFormKnowledgeFile { version: 1, facts: BTreeMap::new() }); }
    };
    let Ok(mtime) = fs::metadata(&target).and_then(|m| m.modified()) else {
        return Arc::new(PersistedFormKnowledgeFile { version: 1, facts: BTreeMap::new() });
    };
    {
        let g = lock_unpoison(kb_cache());
        if let Some((cached_mt, doc)) = g.get(&target) {
            if *cached_mt == mtime {
                return Arc::clone(doc);
            }
        }
    }
    let decoded = fs::read(&target)
        .ok()
        .and_then(|bytes| decode_jsonb_or_json::<PersistedFormKnowledgeFile>(&bytes).ok())
        .unwrap_or_else(|| PersistedFormKnowledgeFile { version: 1, facts: BTreeMap::new() });
    let arc = Arc::new(decoded);
    let mut g = lock_unpoison(kb_cache());
    if g.len() >= MAX_KB_CACHE_ENTRIES {
        g.clear();
    }
    g.insert(target, (mtime, Arc::clone(&arc)));
    arc
}

fn save_file_jsonb(jsonb_path: &Path, doc: &PersistedFormKnowledgeFile) -> Result<(), String> {
    let (bytes, _) = encode_jsonb_document(doc)
        .map_err(|e| format!("form_knowledge jsonb encode error: {e}"))?;
    write_atomic_private(jsonb_path, &bytes)?;
    let leg = legacy_json_sibling(jsonb_path);
    if leg.is_file() && !fs::symlink_metadata(&leg).is_ok_and(|m| m.file_type().is_symlink()) {
        let _ = fs::remove_file(&leg);
    }
    if let Ok(mtime) = fs::metadata(jsonb_path).and_then(|m| m.modified()) {
        let mut g = lock_unpoison(kb_cache());
        g.remove(&leg);
        g.insert(jsonb_path.to_path_buf(), (mtime, Arc::new(doc.clone())));
    }
    Ok(())
}

fn scoped_lookup_key(domain: &str, canonical_key: &str) -> String {
    let d = domain.trim().to_ascii_lowercase();
    if d.is_empty() {
        canonical_key.to_string()
    } else {
        format!("{d}::{canonical_key}")
    }
}

/// Resolves a reusable non-sensitive form fact with deterministic priority (`~0.01ms` mtime-cached):
/// 1. Workspace + domain-specific key
/// 2. Workspace general key
/// 3. Global user profile + domain-specific key
/// 4. Global user profile general key
pub fn load_form_knowledge_fact(
    workspace_root: &Path,
    domain: &str,
    canonical_key: &str,
) -> Option<StoredFormFact> {
    let domain_key = scoped_lookup_key(domain, canonical_key);
    let ws = load_file_cached(&workspace_kb_path(workspace_root));
    if let Some(hit) = ws.facts.get(&domain_key).or_else(|| ws.facts.get(canonical_key)) {
        return Some(hit.clone());
    }
    let global = load_file_cached(&global_profile_kb_path());
    global
        .facts
        .get(&domain_key)
        .or_else(|| global.facts.get(canonical_key))
        .cloned()
}

/// Persists a verified non-sensitive fact atomically (`0o600` binary `.jsonb`) outside the user repo.
/// Rejects secrets & PII fail-closed so sensitive values are ALWAYS stored in `AgentKeychain`.
pub fn save_form_knowledge_fact(
    workspace_root: &Path,
    fact: &StoredFormFact,
    global_scope: bool,
) -> Result<(), String> {
    let sens = classify_field_sensitivity(&fact.label, "", Some(&fact.value));
    if sens != FieldSensitivity::KnowledgePool {
        return Err(format!(
            "FORM_KB_SENSITIVE_REFUSED: Field '{}' classified as {:?}; must be stored encrypted in AgentKeychain, not plain FormKnowledgeStore.",
            fact.canonical_key, sens
        ));
    }
    let path = if global_scope {
        global_profile_kb_path()
    } else {
        workspace_kb_path(workspace_root)
    };
    let mut doc = (*load_file_cached(&path)).clone();
    doc.version = 1;
    let key = if fact.domain_scope.trim().is_empty() {
        fact.canonical_key.clone()
    } else {
        scoped_lookup_key(&fact.domain_scope, &fact.canonical_key)
    };
    doc.facts.insert(key, fact.clone());
    if !global_scope && !fact.domain_scope.trim().is_empty() {
        doc.facts
            .entry(fact.canonical_key.clone())
            .or_insert_with(|| fact.clone());
    }
    save_file_jsonb(&path, &doc)
}

/// Lists all stored non-sensitive facts visible for `workspace_root` (workspace + global profile).
pub fn list_form_knowledge_facts(workspace_root: &Path) -> Vec<StoredFormFact> {
    let mut merged = BTreeMap::new();
    for (k, v) in &load_file_cached(&global_profile_kb_path()).facts {
        merged.insert(k.clone(), v.clone());
    }
    for (k, v) in &load_file_cached(&workspace_kb_path(workspace_root)).facts {
        merged.insert(k.clone(), v.clone());
    }
    merged.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plumbing::hash_and_math::now_ms;
    use meow_joy::plumbing::jsonb::is_jsonb_magic;

    #[test]
    fn stores_non_sensitive_facts_as_jsonb_outside_workspace_and_rejects_pii_secrets() {
        let ws = std::env::temp_dir().join(format!("heav3ns_form_kb_{}", now_ms()));
        let _ = fs::remove_dir_all(&ws);
        fs::create_dir_all(&ws).unwrap();

        let fact = StoredFormFact {
            canonical_key: "website_url".into(),
            label: "Website".into(),
            value: "https://play.onjoysword.top".into(),
            domain_scope: "play.google.com".into(),
            updated_at_ms: now_ms(),
        };
        save_form_knowledge_fact(&ws, &fact, false).expect("non-sensitive fact saved");
        assert!(!ws.join(".heav3ns").exists(), "FormKnowledgeStore must never pollute workspace repo");
        let kb_file = workspace_kb_path(&ws);
        let raw_bytes = fs::read(&kb_file).expect("form_knowledge.jsonb written");
        assert!(is_jsonb_magic(&raw_bytes), "form_knowledge must be encoded with binary .jsonb magic header");

        let loaded = load_form_knowledge_fact(&ws, "play.google.com", "website_url").expect("fact loaded");
        assert_eq!(loaded.value, "https://play.onjoysword.top");

        // PII must be refused fail-closed!
        let pii = StoredFormFact {
            canonical_key: "contact_email".into(),
            label: "Email address".into(),
            value: "founder@heav3ns.dev".into(),
            domain_scope: "play.google.com".into(),
            updated_at_ms: now_ms(),
        };
        let err = save_form_knowledge_fact(&ws, &pii, false).unwrap_err();
        assert!(err.contains("FORM_KB_SENSITIVE_REFUSED"), "got: {err}");
        let _ = fs::remove_dir_all(&ws);
    }
}
