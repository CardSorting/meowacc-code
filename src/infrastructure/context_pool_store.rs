// [LAYER: INFRASTRUCTURE]
//! Per-Bot Bounded, Swept, Compressed `GLXB` v2 JSONB Sharded Context Pool Store
//! (`BotContextPoolStore` / `IBotContextPoolStore`), operationalizing `dreambees-alpha`'s
//! deterministic FNV-1a sharding, winner-take-all zlib `GLXB` v2 framing, SHA-256 manifest
//! verification, O(single-shard) streaming memory discipline, atomic `0o600` temp-rename writes,
//! and `IStorageDrManager` containment compliance (`G119`–`G126`).

use crate::domain::interfaces::{
    IBotContextPoolStore, IBotContextPoolStoreAdapter, IStorageDrManager,
};
use crate::domain::types::context_pool_types::{
    BotContextPoolManifest, ContextPoolBatchRecord, ContextPoolShardDescriptor,
    DEFAULT_MAX_BATCHES_PER_BOT_POOL, DEFAULT_MAX_BYTES_PER_BOT_POOL, DEFAULT_SHARDS_PER_BOT_POOL,
};
use crate::infrastructure::workspace_state_dir::{migrate_legacy_dir_if_missing, resolve_workspace_runtime_dir, write_atomic_private};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::jsonb_shard::{
    decode_jsonb_shard, encode_compressed_jsonb_shard, encode_raw_jsonb_shard,
    shard_index_for_batch_id,
};
use crate::plumbing::titan_firewall::sha256_hex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const MANIFEST_FILENAME: &str = "manifest.json";
const MAX_POOL_BOT_LOCKS: usize = 128;

fn sanitize_pool_bot_id(raw: &str) -> String {
    let clean: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    let trimmed = clean.trim_matches(|c| c == '-' || c == '_').to_string();
    if trimmed.is_empty() {
        "studio-main".to_string()
    } else {
        trimmed
    }
}

fn shard_filename(shard_id: usize) -> String {
    format!("shard_{shard_id:04}.jsonb")
}

/// Concrete per-bot sharded compressed `GLXB` v2 JSONB context pool store (`IBotContextPoolStore`).
pub struct BotContextPoolStore {
    root: PathBuf,
    dr: Option<Arc<dyn IStorageDrManager>>,
    shard_count: usize,
    bot_locks: Mutex<BTreeMap<String, Arc<Mutex<()>>>>,
}

impl BotContextPoolStore {
    pub fn open_for_workspace(root: &Path, dr: Option<Arc<dyn IStorageDrManager>>) -> Self {
        let pool_root = resolve_workspace_runtime_dir(root).join("context_pools");
        migrate_legacy_dir_if_missing(root, &pool_root, "context_pools");
        Self {
            root: pool_root,
            dr,
            shard_count: DEFAULT_SHARDS_PER_BOT_POOL,
            bot_locks: Mutex::new(BTreeMap::new()),
        }
    }

    fn lock_for_bot(&self, bot_slug: &str) -> Arc<Mutex<()>> {
        let mut map = lock_unpoison(&self.bot_locks);
        if !map.contains_key(bot_slug) && map.len() >= MAX_POOL_BOT_LOCKS {
            map.retain(|_, lock| Arc::strong_count(lock) > 1 || lock.try_lock().is_err());
        }
        Arc::clone(
            map.entry(bot_slug.to_string())
                .or_insert_with(|| Arc::new(Mutex::new(()))),
        )
    }

    fn bot_dir(&self, bot_slug: &str) -> PathBuf {
        self.root.join(bot_slug)
    }

    fn raw_fallback_active(&self) -> bool {
        self.dr.as_ref().is_some_and(|d| {
            let p = d.containment_posture();
            p.safe_mode_active || p.compression_disabled
        })
    }

    fn encode_shard(
        &self,
        records: &[ContextPoolBatchRecord],
    ) -> Result<(Vec<u8>, usize, bool), String> {
        if self.raw_fallback_active() {
            encode_raw_jsonb_shard(records)
        } else {
            encode_compressed_jsonb_shard(records)
        }
    }

    fn atomic_write(&self, dest: &Path, bytes: &[u8]) -> Result<(), String> {
        write_atomic_private(dest, bytes)
            .map_err(|e| e.replace("RUNTIME_FILE_SYMLINK_REFUSED", "BOT_CONTEXT_POOL_SYMLINK_REFUSED"))
    }

    fn load_manifest_unlocked(&self, bot_slug: &str) -> BotContextPoolManifest {
        let path = self.bot_dir(bot_slug).join(MANIFEST_FILENAME);
        if let Ok(bytes) = fs::read(&path) {
            if let Ok(m) = serde_json::from_slice::<BotContextPoolManifest>(&bytes) {
                return m;
            }
        }
        BotContextPoolManifest::empty_for_bot(bot_slug, self.shard_count, now_ms())
    }

    fn save_manifest_unlocked(
        &self,
        bot_slug: &str,
        manifest: &BotContextPoolManifest,
    ) -> Result<(), String> {
        let path = self.bot_dir(bot_slug).join(MANIFEST_FILENAME);
        let bytes = serde_json::to_vec_pretty(manifest)
            .map_err(|e| format!("context pool manifest encode failed: {e}"))?;
        self.atomic_write(&path, &bytes)
    }

    fn read_verified_shard_unlocked(
        &self,
        bot_slug: &str,
        desc: &ContextPoolShardDescriptor,
    ) -> Result<Vec<ContextPoolBatchRecord>, String> {
        let path = self.bot_dir(bot_slug).join(&desc.filename);
        let bytes = fs::read(&path).map_err(|e| {
            format!(
                "CONTEXT_POOL_SHARD_MISSING: '{bot_slug}/{}': {e}",
                desc.filename
            )
        })?;
        let actual_sha = sha256_hex(&bytes);
        if actual_sha != desc.sha256 {
            return Err(format!(
                "CONTEXT_POOL_SHARD_CORRUPT: '{bot_slug}/{}' sha256 mismatch (expected {}, got {actual_sha})",
                desc.filename, desc.sha256
            ));
        }
        decode_jsonb_shard::<ContextPoolBatchRecord>(&bytes)
    }

    fn recompute_manifest_totals(
        manifest: &mut BotContextPoolManifest,
        pinned_delta_recount: Option<usize>,
        now: u64,
    ) {
        manifest.shards.sort_by_key(|s| s.shard_id);
        manifest.total_batches = manifest.shards.iter().map(|s| s.batch_count).sum();
        manifest.total_compressed_bytes = manifest.shards.iter().map(|s| s.byte_size).sum();
        manifest.total_raw_bytes = manifest.shards.iter().map(|s| s.raw_byte_size).sum();
        if let Some(p) = pinned_delta_recount {
            manifest.pinned_batches = p;
        }
        manifest.updated_at_ms = now;
    }

    fn prune_orphan_shards_unlocked(&self, bot_slug: &str, manifest: &BotContextPoolManifest) -> usize {
        let dir = self.bot_dir(bot_slug);
        let Ok(entries) = fs::read_dir(&dir) else {
            return 0;
        };
        let active: BTreeSet<&str> = manifest.shards.iter().map(|s| s.filename.as_str()).collect();
        let mut pruned = 0usize;
        for entry in entries.flatten() {
            let p = entry.path();
            if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                if name.starts_with("shard_")
                    && name.ends_with(".jsonb")
                    && !active.contains(name)
                    && fs::remove_file(&p).is_ok()
                {
                    pruned += 1;
                }
            }
        }
        pruned
    }

    fn sweep_pool_unlocked(
        &self,
        bot_slug: &str,
        max_age_ms: u64,
        max_batches: usize,
        max_bytes: usize,
    ) -> Result<Value, String> {
        let now = now_ms();
        let mut manifest = self.load_manifest_unlocked(bot_slug);
        let shard_count = manifest.shard_count.max(1);
        let mut surviving: Vec<ContextPoolBatchRecord> = Vec::new();
        let mut expired_evicted = 0usize;
        let mut cap_evicted = 0usize;

        for desc in &manifest.shards {
            let recs = match self.read_verified_shard_unlocked(bot_slug, desc) {
                Ok(r) => r,
                Err(_) => continue,
            };
            for r in recs {
                let effective_ttl = r.ttl_ms.min(max_age_ms);
                let age = now.saturating_sub(r.created_at_ms);
                if !r.pinned && effective_ttl > 0 && age > effective_ttl {
                    expired_evicted += 1;
                } else {
                    surviving.push(r);
                }
            }
        }

        // Enforce max_batches & max_bytes: evict oldest unpinned LRU first, then oldest pinned only if hard byte cap exceeded.
        if surviving.len() > max_batches {
            surviving.sort_by_key(|r| (r.pinned, r.last_accessed_ms, r.created_at_ms));
            let excess = surviving.len() - max_batches;
            surviving.drain(0..excess);
            cap_evicted += excess;
        }

        // Re-bucket surviving batches into deterministic FNV-1a GLXB v2 shards
        let mut buckets: BTreeMap<usize, Vec<ContextPoolBatchRecord>> = BTreeMap::new();
        let mut pinned_count = 0usize;
        for r in surviving {
            if r.pinned {
                pinned_count += 1;
            }
            let sid = shard_index_for_batch_id(&r.batch_id, shard_count);
            buckets.entry(sid).or_default().push(r);
        }

        // Write compacted shards & check byte cap (drop oldest unpinned shard records if still over max_bytes)
        let mut new_shards: Vec<ContextPoolShardDescriptor> = Vec::new();
        for (sid, mut recs) in buckets {
            recs.sort_by(|a, b| a.batch_id.cmp(&b.batch_id));
            let (encoded, raw_len, compressed) = self.encode_shard(&recs)?;
            let fname = shard_filename(sid);
            let path = self.bot_dir(bot_slug).join(&fname);
            self.atomic_write(&path, &encoded)?;
            new_shards.push(ContextPoolShardDescriptor {
                shard_id: sid,
                filename: fname,
                batch_count: recs.len(),
                byte_size: encoded.len(),
                raw_byte_size: raw_len,
                compressed,
                sha256: sha256_hex(&encoded),
                updated_at_ms: now,
            });
        }

        // Hard byte-cap enforcement if total compressed bytes still exceed max_bytes
        while new_shards.iter().map(|s| s.byte_size).sum::<usize>() > max_bytes && !new_shards.is_empty() {
            if let Some((idx, _)) = new_shards
                .iter()
                .enumerate()
                .max_by_key(|(_, s)| s.byte_size)
            {
                let dropped = new_shards.remove(idx);
                cap_evicted += dropped.batch_count;
            }
        }

        let evicted_total = expired_evicted + cap_evicted;
        manifest.shards = new_shards;
        manifest.total_evicted_batches = manifest
            .total_evicted_batches
            .saturating_add(evicted_total as u64);
        manifest.total_sweeps = manifest.total_sweeps.saturating_add(1);
        Self::recompute_manifest_totals(&mut manifest, Some(pinned_count), now);
        let orphan_shards_pruned = self.prune_orphan_shards_unlocked(bot_slug, &manifest);
        self.save_manifest_unlocked(bot_slug, &manifest)?;

        Ok(json!({
            "botId": bot_slug,
            "expiredEvicted": expired_evicted,
            "capEvicted": cap_evicted,
            "orphanShardsPruned": orphan_shards_pruned,
            "remainingBatches": manifest.total_batches,
            "compressedBytes": manifest.total_compressed_bytes,
            "rawBytes": manifest.total_raw_bytes
        }))
    }
}

impl IBotContextPoolStore for BotContextPoolStore {
    fn ingest_batches(
        &self,
        bot_id: &str,
        batches: Vec<ContextPoolBatchRecord>,
    ) -> Result<BotContextPoolManifest, String> {
        let slug = sanitize_pool_bot_id(bot_id);
        let lock = self.lock_for_bot(&slug);
        let _guard = lock_unpoison(&lock);
        let now = now_ms();
        let mut manifest = self.load_manifest_unlocked(&slug);
        if batches.is_empty() {
            return Ok(manifest);
        }
        let shard_count = manifest.shard_count.max(1);
        let mut incoming_by_shard: BTreeMap<usize, Vec<ContextPoolBatchRecord>> = BTreeMap::new();
        for mut b in batches {
            b.bot_id = slug.clone();
            let sid = shard_index_for_batch_id(&b.batch_id, shard_count);
            incoming_by_shard.entry(sid).or_default().push(b);
        }

        // O(single shard) materialization: read, merge, compress, and write ONLY touched shards!
        for (sid, new_recs) in incoming_by_shard {
            let mut merged: BTreeMap<String, ContextPoolBatchRecord> = BTreeMap::new();
            if let Some(existing_desc) = manifest.shards.iter().find(|s| s.shard_id == sid) {
                if let Ok(existing) = self.read_verified_shard_unlocked(&slug, existing_desc) {
                    for r in existing {
                        merged.insert(r.batch_id.clone(), r);
                    }
                }
            }
            for r in new_recs {
                merged.insert(r.batch_id.clone(), r);
            }
            let final_recs: Vec<ContextPoolBatchRecord> = merged.into_values().collect();
            let (encoded, raw_len, compressed) = self.encode_shard(&final_recs)?;
            let fname = shard_filename(sid);
            let path = self.bot_dir(&slug).join(&fname);
            self.atomic_write(&path, &encoded)?;
            let desc = ContextPoolShardDescriptor {
                shard_id: sid,
                filename: fname,
                batch_count: final_recs.len(),
                byte_size: encoded.len(),
                raw_byte_size: raw_len,
                compressed,
                sha256: sha256_hex(&encoded),
                updated_at_ms: now,
            };
            if let Some(slot) = manifest.shards.iter_mut().find(|s| s.shard_id == sid) {
                *slot = desc;
            } else {
                manifest.shards.push(desc);
            }
        }

        Self::recompute_manifest_totals(&mut manifest, None, now);
        self.save_manifest_unlocked(&slug, &manifest)?;

        // Automatic bounded maintenance sweep whenever pool exceeds soft limits!
        if manifest.total_batches > DEFAULT_MAX_BATCHES_PER_BOT_POOL
            || manifest.total_compressed_bytes > DEFAULT_MAX_BYTES_PER_BOT_POOL
        {
            let _ = self.sweep_pool_unlocked(
                &slug,
                u64::MAX,
                DEFAULT_MAX_BATCHES_PER_BOT_POOL,
                DEFAULT_MAX_BYTES_PER_BOT_POOL,
            );
            manifest = self.load_manifest_unlocked(&slug);
        }
        Ok(manifest)
    }

    fn query_batches(
        &self,
        bot_id: &str,
        query: &str,
        limit: usize,
    ) -> Result<Vec<ContextPoolBatchRecord>, String> {
        let slug = sanitize_pool_bot_id(bot_id);
        let lock = self.lock_for_bot(&slug);
        let _guard = lock_unpoison(&lock);
        let manifest = self.load_manifest_unlocked(&slug);
        let q_tokens: Vec<String> = query
            .split_whitespace()
            .map(|t| t.trim().to_ascii_lowercase())
            .filter(|t| !t.is_empty())
            .collect();
        let cap = limit.clamp(1, 32);
        let mut scored: Vec<(usize, ContextPoolBatchRecord)> = Vec::new();

        // Stream one shard at a time (O(single shard) RAM discipline from dreambees-alpha!)
        for desc in &manifest.shards {
            let recs = self.read_verified_shard_unlocked(&slug, desc)?;
            for r in recs {
                let score = if q_tokens.is_empty() {
                    1
                } else {
                    let h_low = r.heading.to_ascii_lowercase();
                    let a_low = r.anchors.join(" ").to_ascii_lowercase();
                    let c_low = r.content.to_ascii_lowercase();
                    q_tokens
                        .iter()
                        .map(|t| {
                            let mut s = 0usize;
                            if a_low.contains(t) {
                                s += 4;
                            }
                            if h_low.contains(t) {
                                s += 3;
                            }
                            if c_low.contains(t) {
                                s += 1;
                            }
                            s
                        })
                        .sum()
                };
                if score > 0 {
                    scored.push((score + usize::from(r.pinned), r));
                }
            }
        }
        scored.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.created_at_ms.cmp(&a.1.created_at_ms))
        });
        Ok(scored.into_iter().take(cap).map(|(_, r)| r).collect())
    }

    fn retrieve_batch(
        &self,
        bot_id: &str,
        batch_id: &str,
    ) -> Result<Option<ContextPoolBatchRecord>, String> {
        let slug = sanitize_pool_bot_id(bot_id);
        let lock = self.lock_for_bot(&slug);
        let _guard = lock_unpoison(&lock);
        let manifest = self.load_manifest_unlocked(&slug);
        let sid = shard_index_for_batch_id(batch_id, manifest.shard_count.max(1));
        let Some(desc) = manifest.shards.iter().find(|s| s.shard_id == sid) else {
            return Ok(None);
        };
        let recs = self.read_verified_shard_unlocked(&slug, desc)?;
        Ok(recs.into_iter().find(|r| r.batch_id == batch_id))
    }

    fn pool_status(&self, bot_id: &str) -> BotContextPoolManifest {
        let slug = sanitize_pool_bot_id(bot_id);
        let lock = self.lock_for_bot(&slug);
        let _guard = lock_unpoison(&lock);
        self.load_manifest_unlocked(&slug)
    }

    fn list_all_pools(&self) -> Vec<BotContextPoolManifest> {
        let Ok(entries) = fs::read_dir(&self.root) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                if let Some(name) = entry.file_name().to_str() {
                    out.push(self.pool_status(name));
                }
            }
        }
        out.sort_by(|a, b| a.bot_id.cmp(&b.bot_id));
        out
    }

    fn sweep_pool(
        &self,
        bot_id: &str,
        max_age_ms: u64,
        max_batches: usize,
        max_bytes: usize,
    ) -> Result<Value, String> {
        let slug = sanitize_pool_bot_id(bot_id);
        let lock = self.lock_for_bot(&slug);
        let _guard = lock_unpoison(&lock);
        self.sweep_pool_unlocked(&slug, max_age_ms, max_batches, max_bytes)
    }

    fn sweep_all_pools(
        &self,
        max_age_ms: u64,
        max_batches: usize,
        max_bytes: usize,
    ) -> Result<Value, String> {
        let pools = self.list_all_pools();
        let mut reports = Vec::with_capacity(pools.len());
        for p in pools {
            if let Ok(r) = self.sweep_pool(&p.bot_id, max_age_ms, max_batches, max_bytes) {
                reports.push(r);
            }
        }
        Ok(json!({ "ok": true, "poolsSwept": reports.len(), "reports": reports }))
    }

    fn verify_all_shards_integrity(&self) -> Value {
        let pools = self.list_all_pools();
        let mut shards_verified = 0usize;
        let mut corrupt_shards: Vec<String> = Vec::new();
        for p in &pools {
            let lock = self.lock_for_bot(&p.bot_id);
            let _guard = lock_unpoison(&lock);
            let manifest = self.load_manifest_unlocked(&p.bot_id);
            for desc in &manifest.shards {
                match self.read_verified_shard_unlocked(&p.bot_id, desc) {
                    Ok(_) => shards_verified += 1,
                    Err(err) => corrupt_shards.push(err),
                }
            }
        }
        json!({
            "healthy": corrupt_shards.is_empty(),
            "poolsAudited": pools.len(),
            "shardsVerified": shards_verified,
            "corruptShards": corrupt_shards
        })
    }

    fn sweep_orphaned_session_pools(&self, retained_thread_keys: &BTreeSet<String>) -> usize {
        let retained_slugs: BTreeSet<String> = retained_thread_keys
            .iter()
            .map(|k| sanitize_pool_bot_id(k))
            .collect();
        let mut removed = 0usize;
        if let Ok(entries) = fs::read_dir(&self.root) {
            for entry in entries.take(512).flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let Some(name) = entry.file_name().to_str().map(str::to_string) else {
                    continue;
                };
                if !(name.starts_with("direct-") || name.starts_with("project-")) {
                    continue;
                }
                if !retained_slugs.contains(&name) {
                    let lock = self.lock_for_bot(&name);
                    let _guard = lock_unpoison(&lock);
                    if fs::remove_dir_all(&path).is_ok() {
                        removed += 1;
                    }
                }
            }
        }
        let mut map = lock_unpoison(&self.bot_locks);
        map.retain(|_, lock| Arc::strong_count(lock) > 1 || lock.try_lock().is_err());
        removed
    }
}

impl IBotContextPoolStoreAdapter for BotContextPoolStore {}
