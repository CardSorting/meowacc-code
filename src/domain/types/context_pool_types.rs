// [LAYER: DOMAIN]
//! Pure domain DTOs for Per-Bot Bounded, Swept, Compressed `GLXB` v2 JSONB Sharded Context Pools
//! operationalized from `dreambees-alpha` (`<= 3` structs per file, 0% I/O, `G119`–`G126`).

use serde::{Deserialize, Serialize};

pub const DEFAULT_SHARDS_PER_BOT_POOL: usize = 8;
pub const MAX_SHARDS_PER_BOT_POOL: usize = 32;
pub const DEFAULT_MAX_BATCHES_PER_BOT_POOL: usize = 256;
pub const DEFAULT_MAX_BYTES_PER_BOT_POOL: usize = 8 * 1024 * 1024;
pub const DEFAULT_CONTEXT_BATCH_TTL_MS: u64 = 24 * 3_600 * 1_000;

/// One compressed, provenance-stamped context batch stored inside a bot's unique JSONB shard pool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextPoolBatchRecord {
    pub batch_id: String,
    pub bot_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mission_id: Option<String>,
    pub kind: String,
    pub heading: String,
    pub start_line: usize,
    pub end_line: usize,
    pub content: String,
    #[serde(default)]
    pub anchors: Vec<String>,
    pub sha256: String,
    pub token_estimate: usize,
    #[serde(default)]
    pub pinned: bool,
    pub created_at_ms: u64,
    pub last_accessed_ms: u64,
    pub ttl_ms: u64,
}

/// SHA-256 verified descriptor for a single `GLXB` v2 compressed JSONB shard file (`dreambees-alpha`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextPoolShardDescriptor {
    pub shard_id: usize,
    pub filename: String,
    pub batch_count: usize,
    pub byte_size: usize,
    pub raw_byte_size: usize,
    pub compressed: bool,
    pub sha256: String,
    pub updated_at_ms: u64,
}

/// Persistent per-bot sharded context pool manifest (stored in external app-data runtime dir, never inside user repos).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BotContextPoolManifest {
    pub schema_version: u32,
    pub bot_id: String,
    pub shard_count: usize,
    pub total_batches: usize,
    pub pinned_batches: usize,
    pub total_compressed_bytes: usize,
    pub total_raw_bytes: usize,
    pub total_evicted_batches: u64,
    pub total_sweeps: u64,
    pub updated_at_ms: u64,
    #[serde(default)]
    pub shards: Vec<ContextPoolShardDescriptor>,
}

impl BotContextPoolManifest {
    pub fn empty_for_bot(bot_id: &str, shard_count: usize, now_ms: u64) -> Self {
        Self {
            schema_version: 2,
            bot_id: bot_id.to_string(),
            shard_count: shard_count.clamp(1, MAX_SHARDS_PER_BOT_POOL),
            total_batches: 0,
            pinned_batches: 0,
            total_compressed_bytes: 0,
            total_raw_bytes: 0,
            total_evicted_batches: 0,
            total_sweeps: 0,
            updated_at_ms: now_ms,
            shards: Vec::new(),
        }
    }
}
