// [LAYER: PLUMBING]
//! Pure cryptographic multi-tenant bot stream sealing, hash-chain verification, and stream
//! boundary sanitization (`G175`–`G180`). Zero I/O, zero global mutable state.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Genesis hash anchoring every new per-tenant bot stream chain.
pub const TENANT_STREAM_GENESIS_HASH: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";

/// Execution lane strictly segregating interactive user chats from autonomous background jobs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TenantStreamLane {
    Interactive,
    HeadlessJob,
    GuiJob,
}

impl TenantStreamLane {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Interactive => "interactive",
            Self::HeadlessJob => "headless_job",
            Self::GuiJob => "gui_job",
        }
    }

    pub fn from_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "interactive" | "chat" => Some(Self::Interactive),
            "headless_job" | "headless" | "job" | "jobs" => Some(Self::HeadlessJob),
            "gui_job" | "gui" => Some(Self::GuiJob),
            _ => None,
        }
    }
}

/// Durable persisted snapshot of all per-tenant stream chains (`G182`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedTenantStreamSnapshot {
    pub version: u32,
    pub streams: Vec<PersistedTenantStreamEntry>,
}

/// Single persisted `(bot_id, lane)` hash-chain checkpoint + recent replayable envelopes (`G182`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedTenantStreamEntry {
    pub tenant_bot_id: String,
    pub stream_lane: TenantStreamLane,
    pub last_seq: u64,
    pub last_hash: String,
    pub envelopes: Vec<TenantStreamEnvelope>,
}

/// Tamper-evident, SHA-256 hash-chained envelope stamping every tenant bot stream event (`G179`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TenantStreamEnvelope {
    pub tenant_bot_id: String,
    pub stream_lane: TenantStreamLane,
    pub stream_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job_id: Option<String>,
    pub event_kind: String,
    pub stream_seq: u64,
    pub payload_sha256: String,
    pub prev_hash: String,
    pub entry_hash: String,
    pub timestamp_ms: u64,
}

/// Computes lowercase SHA-256 hex digest of arbitrary UTF-8 payload text.
pub fn sha256_str_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// Builds a canonical stream identifier strictly isolating tenant bot ID, lane, and job ID.
pub fn canonical_tenant_stream_id(
    bot_id: &str,
    lane: TenantStreamLane,
    job_id: Option<&str>,
) -> String {
    match job_id {
        Some(jid) if !jid.trim().is_empty() => {
            format!("tenant:{}:{}:{}", bot_id.trim(), lane.as_str(), jid.trim())
        }
        _ => format!("tenant:{}:{}", bot_id.trim(), lane.as_str()),
    }
}

/// Returns the segregated thread persistence key for autonomous background jobs so job dumps
/// never contaminate a bot's interactive human chat thread (`G177`).
pub fn segregated_job_thread_key(bot_id: &str) -> String {
    format!("{}__jobs", bot_id.trim())
}

/// Computes the deterministic SHA-256 hash-chain link for a `TenantStreamEnvelope`.
#[allow(clippy::too_many_arguments)]
pub fn compute_stream_entry_hash(
    prev_hash: &str,
    tenant_bot_id: &str,
    stream_lane: TenantStreamLane,
    stream_id: &str,
    job_id: Option<&str>,
    event_kind: &str,
    stream_seq: u64,
    payload_sha256: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(prev_hash.as_bytes());
    hasher.update(b"|");
    hasher.update(tenant_bot_id.as_bytes());
    hasher.update(b"|");
    hasher.update(stream_lane.as_str().as_bytes());
    hasher.update(b"|");
    hasher.update(stream_id.as_bytes());
    hasher.update(b"|");
    hasher.update(job_id.unwrap_or("").as_bytes());
    hasher.update(b"|");
    hasher.update(event_kind.as_bytes());
    hasher.update(b"|");
    hasher.update(stream_seq.to_le_bytes());
    hasher.update(b"|");
    hasher.update(payload_sha256.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// Verifies monotonic sequencing, strict single-tenant ownership, lane consistency, and
/// cryptographic hash-chain integrity across an ordered slice of `TenantStreamEnvelope`s (`G179`).
pub fn verify_tenant_stream_chain(
    expected_bot_id: &str,
    expected_lane: TenantStreamLane,
    envelopes: &[TenantStreamEnvelope],
) -> Result<(), String> {
    if envelopes.is_empty() {
        return Ok(());
    }
    let mut prev_seq = 0u64;
    let mut expected_prev_hash: Option<&str> = None;
    for env in envelopes {
        if env.tenant_bot_id != expected_bot_id {
            return Err(format!(
                "TENANT_STREAM_BOT_MISMATCH: expected '{expected_bot_id}', found '{}' at seq {}",
                env.tenant_bot_id, env.stream_seq
            ));
        }
        if env.stream_lane != expected_lane {
            return Err(format!(
                "TENANT_STREAM_LANE_MISMATCH: expected '{}', found '{}' at seq {}",
                expected_lane.as_str(),
                env.stream_lane.as_str(),
                env.stream_seq
            ));
        }
        if env.stream_seq == 0 || (prev_seq > 0 && env.stream_seq != prev_seq + 1) {
            return Err(format!(
                "TENANT_STREAM_SEQ_GAP: expected seq {}, found {} for '{expected_bot_id}'",
                prev_seq + 1,
                env.stream_seq
            ));
        }
        if let Some(prev) = expected_prev_hash {
            if env.prev_hash != prev {
                return Err(format!(
                    "TENANT_STREAM_CHAIN_BROKEN: prev_hash mismatch at seq {} for '{expected_bot_id}'",
                    env.stream_seq
                ));
            }
        } else if env.stream_seq == 1 && env.prev_hash != TENANT_STREAM_GENESIS_HASH {
            return Err(format!(
                "TENANT_STREAM_GENESIS_INVALID: seq 1 prev_hash is not genesis for '{expected_bot_id}'"
            ));
        }
        let recomputed = compute_stream_entry_hash(
            &env.prev_hash,
            &env.tenant_bot_id,
            env.stream_lane,
            &env.stream_id,
            env.job_id.as_deref(),
            &env.event_kind,
            env.stream_seq,
            &env.payload_sha256,
        );
        if env.entry_hash != recomputed {
            return Err(format!(
                "TENANT_STREAM_TAMPERED: digest mismatch at seq {} for '{expected_bot_id}'",
                env.stream_seq
            ));
        }
        prev_seq = env.stream_seq;
        expected_prev_hash = Some(&env.entry_hash);
    }
    Ok(())
}

/// Scrubs forged cross-stream framing markers from untrusted text before persisting or forwarding.
pub fn sanitize_tenant_stream_boundary(raw: &str) -> String {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("[tenant_stream")
            || lower.starts_with("<|im_start|>")
            || lower.starts_with("<|im_end|>")
            || lower.starts_with("[kanban brief")
        {
            continue;
        }
        out.push(line);
    }
    out.join("\n")
}

/// Classifies whether a bot job failure string reflects a transient/flaky stream or connection
/// hiccup (EOF, TCP reset, timeout, 429/502/503/504) vs. a permanent logic/policy/auth error (`G184`),
/// parsed via `pragmatism_lexicon::parse_is_transient_stream_failure`.
pub fn is_transient_stream_failure(msg: &str) -> bool {
    crate::plumbing::pragmatism_lexicon::parse_is_transient_stream_failure(msg)
}

/// Pure per-tenant decorrelated retry backoff (`G188`) avoiding synchronized multi-bot retry storms.
pub fn compute_tenant_jittered_delay_ms(
    tenant_id: &str,
    attempt: u32,
    is_rate_limit: bool,
    retry_after_ms: Option<u64>,
    is_scripted_provider: bool,
) -> u64 {
    if is_scripted_provider {
        return 1;
    }
    let mut seed = Vec::with_capacity(tenant_id.len() + 12);
    seed.extend_from_slice(tenant_id.as_bytes());
    seed.extend_from_slice(&attempt.to_le_bytes());
    seed.extend_from_slice(&crate::plumbing::hash_and_math::now_ms().to_le_bytes());
    let h = crate::plumbing::hash_and_math::fnv1a_32(&seed) as u64;
    if let Some(ra) = retry_after_ms {
        return ra.saturating_add(h % 351).clamp(50, 30_000);
    }
    let base_ms = if is_rate_limit {
        600u64.saturating_mul(1u64 << attempt.min(5))
    } else {
        250u64.saturating_mul(1u64 << attempt.min(4))
    };
    let capped = base_ms.min(15_000);
    ((capped * (50 + (h % 51))) / 100).max(50)
}
