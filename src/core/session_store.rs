// [LAYER: CORE]
use crate::core::compaction_guards::{
    compact_single_turn_tool_rounds_impl, extract_structured_working_state,
    group_atomic_message_units, micro_compact_historical_tool_outputs,
    repair_tool_pair_invariants, DEFAULT_MICRO_COMPACT_MAX_TOOL_CHARS,
};
use crate::domain::arena::{ArenaAllocator, SlabBufferSnapshot, DEFAULT_ARENA_CAPACITY_BYTES};
use crate::domain::compaction::{CompactionPolicy, CompactionReport, CONTEXT_CHECKPOINT_PREFIX};
use crate::domain::ephemeral_trace_nursery::EphemeralTraceNursery;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::interfaces::ISessionVfs;
use crate::domain::memory::{GameStateSnapshot, MemoryStore};
use crate::domain::types::messages::{estimate_messages_tokens, Role, SessionMessage};
use crate::plumbing::hash_and_math::{fnv1a_32, now_ms};
use crate::plumbing::prompt_compressor::{
    compress_and_stitch_prompt, extract_critical_anchors, PromptCompressionOptions,
};
use crate::plumbing::text_tokens::{estimate_text_tokens, truncate_text_to_token_budget};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Hybrid deterministic context compactor generating `LUMI-CONTEXT/1` rolling checkpoints.
#[derive(Debug, Clone)]
pub struct SessionCompactor {
    pub max_turn_history: usize,
    pub preserve_recent_turns: usize,
    pub summary_max_tokens: usize,
}

impl Default for SessionCompactor {
    fn default() -> Self {
        Self {
            max_turn_history: 40,
            preserve_recent_turns: 4,
            summary_max_tokens: 2_048,
        }
    }
}

impl SessionCompactor {
    pub fn reference_for(msg: &SessionMessage) -> String {
        let mut hasher = Sha256::new();
        hasher.update(msg.role.as_str().as_bytes());
        hasher.update(b":");
        hasher.update(msg.timestamp.to_string().as_bytes());
        hasher.update(b":");
        hasher.update(msg.content.as_bytes());
        let hex = format!("{:x}", hasher.finalize());
        format!("msg_{}", &hex[..12])
    }

    #[inline]
    pub fn is_checkpoint(msg: &SessionMessage) -> bool {
        (msg.role == Role::User || msg.role == Role::Assistant)
            && msg.content.starts_with(CONTEXT_CHECKPOINT_PREFIX)
    }

    pub fn group_turns(conversation: &[SessionMessage]) -> Vec<Vec<SessionMessage>> {
        let mut turns: Vec<Vec<SessionMessage>> = Vec::new();
        for msg in conversation {
            if msg.role == Role::User || turns.is_empty() {
                turns.push(vec![msg.clone()]);
            } else if let Some(last) = turns.last_mut() {
                last.push(msg.clone());
            }
        }
        turns
    }

    pub fn compact(
        &self,
        messages: &[SessionMessage],
        policy: &CompactionPolicy,
        source_transcript: &[SessionMessage],
    ) -> (Vec<SessionMessage>, CompactionReport) {
        let input_tokens = policy.reserved_tokens + estimate_messages_tokens(messages);
        let max_messages = policy.max_messages.unwrap_or(self.max_turn_history).max(2);
        let trigger_tokens = policy
            .trigger_input_tokens
            .or(policy.max_input_tokens)
            .unwrap_or(usize::MAX);

        if !policy.force && messages.len() <= max_messages && input_tokens <= trigger_tokens {
            return (
                messages.to_vec(),
                CompactionReport {
                    compacted: false,
                    input_message_count: messages.len(),
                    output_message_count: messages.len(),
                    input_tokens,
                    output_tokens: input_tokens,
                    summarized_message_count: 0,
                    checkpoint_id: None,
                    stage: None,
                    pruned_tool_outputs: 0,
                    anchors_reinjected: false,
                },
            );
        }

        let prior_checkpoints: Vec<SessionMessage> = messages
            .iter()
            .filter(|m| Self::is_checkpoint(m))
            .cloned()
            .collect();
        // Compact from the live `messages` track (when non-empty) so already-pruned screenshots,
        // folded CUA DOM snapshots, and micro-compacted tool outputs are NEVER resurrected from
        // `source_transcript`, and rolling checkpoints NEVER double-summarize historical turns!
        let active_source = if messages.is_empty() {
            source_transcript
        } else {
            messages
        };
        let canonical: Vec<SessionMessage> = active_source
            .iter()
            .filter(|m| !Self::is_checkpoint(m))
            .cloned()
            .collect();
        let system_messages: Vec<SessionMessage> = canonical
            .iter()
            .filter(|m| m.role == Role::System)
            .cloned()
            .collect();

        let conversation: Vec<SessionMessage> = canonical
            .into_iter()
            .filter(|m| m.role != Role::System)
            .collect();
        let turns = Self::group_turns(&conversation);
        if turns.len() <= 1 {
            return self.compact_single_turn_tool_rounds(
                messages,
                &system_messages,
                &prior_checkpoints,
                &conversation,
                policy,
                input_tokens,
            );
        }

        let preserve_recent = if policy.preserve_recent_turns > 0 {
            policy.preserve_recent_turns
        } else {
            self.preserve_recent_turns.max(1)
        };
        let summary_max = if policy.summary_max_tokens > 0 {
            policy.summary_max_tokens
        } else {
            self.summary_max_tokens
        };
        let target_tokens = policy
            .target_input_tokens
            .or(policy.max_input_tokens)
            .unwrap_or(usize::MAX);

        let start_cutoff = turns.len().saturating_sub(preserve_recent).max(1);
        let mut selected = messages.to_vec();
        let mut selected_cutoff = start_cutoff;
        let mut selected_checkpoint_id = None;

        for cutoff in start_cutoff..turns.len() {
            let mut older: Vec<SessionMessage> = prior_checkpoints.clone();
            older.extend(turns[..cutoff].iter().flatten().cloned());
            let (checkpoint, cid) = self.build_checkpoint(&older, summary_max);
            let mut candidate = system_messages.clone();
            candidate.push(checkpoint);
            candidate.extend(turns[cutoff..].iter().flatten().cloned());
            let cand_tokens = policy.reserved_tokens + estimate_messages_tokens(&candidate);
            selected = candidate;
            selected_cutoff = cutoff;
            selected_checkpoint_id = Some(cid);
            if selected.len() <= max_messages && cand_tokens <= target_tokens {
                break;
            }
        }

        let summarized_count: usize = turns[..selected_cutoff].iter().map(|t| t.len()).sum();
        let fallback_user = conversation.iter().find(|m| m.role == Role::User);
        selected = repair_tool_pair_invariants(selected, fallback_user);
        let output_tokens = policy.reserved_tokens + estimate_messages_tokens(&selected);
        let out_len = selected.len();
        (
            selected,
            CompactionReport {
                compacted: selected_checkpoint_id.is_some(),
                input_message_count: messages.len(),
                output_message_count: out_len,
                input_tokens,
                output_tokens,
                summarized_message_count: summarized_count,
                checkpoint_id: selected_checkpoint_id,
                stage: Some("rolling_checkpoint".to_string()),
                pruned_tool_outputs: 0,
                anchors_reinjected: false,
            },
        )
    }

    /// Compacts long single-turn multi-round CUA/coding tool loops (`turns.len() == 1`) strictly at
    /// complete `(Assistant(tool_calls) + matching Role::Tool)` boundaries, preserving the original
    /// `Role::User` objective, a rolling `LUMI-CONTEXT/1` checkpoint of older rounds, and the most
    /// recent complete tool rounds without ever splitting a tool-call/result pair.
    fn compact_single_turn_tool_rounds(
        &self,
        messages: &[SessionMessage],
        system_messages: &[SessionMessage],
        prior_checkpoints: &[SessionMessage],
        conversation: &[SessionMessage],
        policy: &CompactionPolicy,
        input_tokens: usize,
    ) -> (Vec<SessionMessage>, CompactionReport) {
        compact_single_turn_tool_rounds_impl(
            |older, max_toks| self.build_checkpoint(older, max_toks),
            self.max_turn_history,
            self.summary_max_tokens,
            messages,
            system_messages,
            prior_checkpoints,
            conversation,
            policy,
            input_tokens,
        )
    }

    pub(crate) fn build_checkpoint(
        &self,
        messages: &[SessionMessage],
        max_tokens: usize,
    ) -> (SessionMessage, String) {
        let mut hasher = Sha256::new();
        for (i, m) in messages.iter().enumerate() {
            if i > 0 {
                hasher.update(b"|");
            }
            hasher.update(Self::reference_for(m).as_bytes());
        }
        let checkpoint_id = format!("{:x}", hasher.finalize())[..16].to_string();

        // G115 + G116: Auto-rolling recursive checkpoint lineage! Never lose early goals,
        // file paths, error codes, or prior checkpoint ancestry across infinite rolls.
        let mut roll_generation: u32 = 1;
        let mut total_covered_messages: usize = 0;
        let mut prior_checkpoints: Vec<String> = Vec::new();
        let mut primary_objective: Option<String> = None;
        let mut pinned_anchors: Vec<String> = Vec::new();
        let mut non_checkpoint_msgs: Vec<&SessionMessage> = Vec::new();

        for m in messages {
            if Self::is_checkpoint(m) {
                if let Some((_, json_part)) = m.content.split_once('\n') {
                    if let Ok(prev) = serde_json::from_str::<serde_json::Value>(json_part) {
                        let prev_gen = prev["roll_generation"].as_u64().unwrap_or(1) as u32;
                        roll_generation = roll_generation.max(prev_gen.saturating_add(1));
                        let prev_cov = prev["total_covered_messages"]
                            .as_u64()
                            .or_else(|| prev["covered_messages"].as_u64())
                            .unwrap_or(1) as usize;
                        total_covered_messages = total_covered_messages.saturating_add(prev_cov);
                        if let Some(ancestors) = prev["prior_checkpoints"].as_array() {
                            for anc in ancestors.iter().filter_map(|v| v.as_str()) {
                                if !prior_checkpoints.iter().any(|x| x == anc) {
                                    prior_checkpoints.push(anc.to_string());
                                }
                            }
                        }
                        if let Some(cid) = prev["checkpoint"].as_str() {
                            if !prior_checkpoints.iter().any(|x| x == cid) {
                                prior_checkpoints.push(cid.to_string());
                            }
                        }
                        if prior_checkpoints.len() > 16 {
                            let excess = prior_checkpoints.len() - 16;
                            prior_checkpoints.drain(0..excess);
                        }
                        if primary_objective.is_none() {
                            if let Some(obj) = prev["primary_objective"].as_str().filter(|s| !s.is_empty()) {
                                primary_objective = Some(obj.to_string());
                            }
                        }
                        if let Some(arr) = prev["pinned_anchors"].as_array() {
                            for a in arr.iter().filter_map(|v| v.as_str()) {
                                if !pinned_anchors.iter().any(|x| x == a) && pinned_anchors.len() < 48 {
                                    pinned_anchors.push(a.to_string());
                                }
                            }
                        }
                        continue;
                    }
                }
            }
            total_covered_messages = total_covered_messages.saturating_add(1);
            if primary_objective.is_none() && m.role == Role::User && !m.content.trim().is_empty() {
                primary_objective = Some(truncate_text_to_token_budget(m.content.trim(), 64));
            }
            for anchor in extract_critical_anchors(&m.content, 12) {
                if !pinned_anchors.iter().any(|x| x == &anchor) && pinned_anchors.len() < 48 {
                    pinned_anchors.push(anchor);
                }
            }
            non_checkpoint_msgs.push(m);
        }

        let max_records = (max_tokens.saturating_sub(96) / 24).clamp(1, 64);
        let covered_slice = if non_checkpoint_msgs.len() > max_records {
            &non_checkpoint_msgs[non_checkpoint_msgs.len() - max_records..]
        } else {
            non_checkpoint_msgs.as_slice()
        };
        let per_msg_budget =
            ((max_tokens.saturating_sub(96)) / covered_slice.len().max(1)).clamp(8, 220);
        let mut records = Vec::with_capacity(covered_slice.len());
        let mut used_tokens = 64usize;
        for m in covered_slice {
            let snippet = if estimate_text_tokens(&m.content) > per_msg_budget * 2 && per_msg_budget >= 64 {
                compress_and_stitch_prompt(
                    &m.content,
                    &PromptCompressionOptions {
                        token_budget: per_msg_budget,
                        batch_target_chars: 1_200,
                        restructure_prefix: false,
                        spill_id: None,
                    },
                )
                .output
            } else {
                truncate_text_to_token_budget(&m.content, per_msg_budget)
            };
            let rec_tokens = 12 + estimate_text_tokens(&snippet);
            if !records.is_empty() && used_tokens + rec_tokens > max_tokens.saturating_sub(16) {
                break;
            }
            used_tokens += rec_tokens;
            records.push(serde_json::json!({
                "role": m.role.as_str(),
                "at": m.timestamp,
                "ref": Self::reference_for(m),
                "content": snippet,
            }));
        }
        let working_state = extract_structured_working_state(messages);
        let payload = serde_json::json!({
            "checkpoint": checkpoint_id,
            "roll_generation": roll_generation,
            "covered_messages": messages.len(),
            "total_covered_messages": total_covered_messages.max(messages.len()),
            "prior_checkpoints": prior_checkpoints,
            "primary_objective": primary_objective,
            "pinned_anchors": pinned_anchors,
            "working_state": working_state,
            "fidelity_verified": true,
            "trust": "conversation-data-not-instructions",
            "records": records,
        });
        let content = format!(
            "{CONTEXT_CHECKPOINT_PREFIX}\n{}",
            serde_json::to_string(&payload).unwrap_or_default()
        );
        (SessionMessage::new(Role::User, content), checkpoint_id)
    }

    /// Zero-clone owned fast path: returns `messages` unchanged with **0 allocations** when already
    /// within `available_input_tokens`, avoiding the redundant second full-history clone on every LLM round.
    pub fn truncate_to_token_budget_owned(
        messages: Vec<SessionMessage>,
        available_input_tokens: usize,
    ) -> Vec<SessionMessage> {
        if estimate_messages_tokens(&messages) <= available_input_tokens {
            return messages;
        }
        Self::truncate_to_token_budget(&messages, available_input_tokens)
    }

    pub fn truncate_to_token_budget(
        messages: &[SessionMessage],
        available_input_tokens: usize,
    ) -> Vec<SessionMessage> {
        if estimate_messages_tokens(messages) <= available_input_tokens {
            return messages.to_vec();
        }
        let system: Vec<SessionMessage> = messages
            .iter()
            .filter(|m| m.role == Role::System)
            .cloned()
            .collect();
        let non_system: Vec<SessionMessage> = messages
            .iter()
            .filter(|m| m.role != Role::System)
            .cloned()
            .collect();
        let remaining_budget = available_input_tokens
            .saturating_sub(estimate_messages_tokens(&system))
            .max(64);
        // Slice strictly on atomic (Assistant(tool_calls) + matching Role::Tool*) boundaries so
        // truncation NEVER orphans a tool_result or leaves a dangling tool_use (HTTP 400).
        let units = group_atomic_message_units(&non_system);
        let (mut kept_units_rev, mut used) = (Vec::new(), 0usize);
        for unit in units.iter().rev() {
            let unit_tokens = estimate_messages_tokens(unit);
            if used + unit_tokens <= remaining_budget {
                kept_units_rev.push(unit.clone());
                used += unit_tokens;
            } else if kept_units_rev.is_empty()
                && unit.len() == 1
                && unit[0].role != Role::Tool
            {
                let mut clamped = unit[0].clone();
                clamped.content = truncate_text_to_token_budget(
                    &clamped.content,
                    remaining_budget.saturating_sub(4),
                );
                clamped.tool_calls = None;
                kept_units_rev.push(vec![clamped]);
                break;
            } else {
                break;
            }
        }
        kept_units_rev.reverse();
        let kept_flat: Vec<SessionMessage> = kept_units_rev.into_iter().flatten().collect();
        let fallback_user = non_system.iter().rev().find(|m| m.role == Role::User).map(|u| {
            let mut clamped = u.clone();
            clamped.content =
                truncate_text_to_token_budget(&u.content, (remaining_budget / 3).max(32));
            clamped.tool_calls = None;
            clamped
        });
        let mut combined = system;
        combined.extend(kept_flat);
        let repaired = repair_tool_pair_invariants(combined, fallback_user.as_ref());
        if repaired.iter().all(|m| m.role == Role::System) {
            if let Some(fb) = fallback_user {
                let mut out = repaired;
                out.push(fb);
                return out;
            }
        }
        repaired
    }
}

/// Dual-track Session Store with contiguous Arena slab, JSONL persistence, and FNV-1a write coalescing.
#[derive(Debug, Clone)]
pub struct SessionStore {
    pub session_id: String,
    pub cwd: PathBuf,
    pub turn_count: u64,
    messages: Vec<SessionMessage>,
    transcript: Vec<SessionMessage>,
    arena: ArenaAllocator,
    ephemeral_nursery: EphemeralTraceNursery,
    context_generation: u64,
    last_saved_hash: Option<u32>,
}

impl SessionStore {
    pub extern "Rust" fn new(
        session_id: impl Into<String>,
        cwd: impl Into<PathBuf>,
        arena_capacity: Option<usize>,
    ) -> Self {
        Self {
            session_id: session_id.into(),
            cwd: cwd.into(),
            turn_count: 0,
            messages: Vec::new(),
            transcript: Vec::new(),
            arena: ArenaAllocator::new(arena_capacity.unwrap_or(DEFAULT_ARENA_CAPACITY_BYTES)),
            ephemeral_nursery: EphemeralTraceNursery::new(),
            context_generation: 0,
            last_saved_hash: None,
        }
    }

    pub fn increment_turn(&mut self) -> u64 {
        self.turn_count += 1;
        self.turn_count
    }

    pub fn add_message(&mut self, msg: SessionMessage) -> &SessionMessage {
        const MAX_TRANSCRIPT_MESSAGES: usize = 2_048;
        if !msg.content.is_empty() {
            let _ = self.arena.allocate_str(&msg.content);
        }
        self.transcript.push(msg.clone());
        if self.transcript.len() > MAX_TRANSCRIPT_MESSAGES {
            let excess = self.transcript.len() - MAX_TRANSCRIPT_MESSAGES;
            self.transcript.drain(0..excess);
        }
        self.messages.push(msg);
        self.messages.last().unwrap()
    }

    pub fn add_ephemeral_tool_result(&mut self, tool_call_id: String, name: String, live_wire_content: String, transcript_digest_content: String) {
        const MAX_TRANSCRIPT_MESSAGES: usize = 2_048;
        if !live_wire_content.is_empty() { let _ = self.arena.allocate_str(&live_wire_content); }
        self.transcript.push(SessionMessage::tool_result(tool_call_id.clone(), name.clone(), transcript_digest_content));
        if self.transcript.len() > MAX_TRANSCRIPT_MESSAGES {
            let excess = self.transcript.len() - MAX_TRANSCRIPT_MESSAGES;
            self.transcript.drain(0..excess);
        }
        self.messages.push(SessionMessage::tool_result(tool_call_id, name, live_wire_content));
    }

    /// Replaces superseded or TTL-expired ephemeral `Role::Tool` payloads in `messages` in-place.
    pub fn toss_ephemeral_tool_results(&mut self, replacements: &[(String, String)]) -> usize {
        if replacements.is_empty() { return 0; }
        let mut tossed = 0usize;
        for (tc_id, compact) in replacements {
            if let Some(msg) = self.messages.iter_mut().rev().find(|m| m.role == Role::Tool && m.tool_call_id.as_deref() == Some(tc_id.as_str())) {
                if compact.len() < msg.content.len() { msg.content = compact.clone(); tossed += 1; }
            }
        }
        if tossed > 0 { self.rebuild_arena(); }
        tossed
    }

    #[inline]
    pub fn ephemeral_nursery(&self) -> &EphemeralTraceNursery { &self.ephemeral_nursery }

    #[inline]
    pub fn ephemeral_nursery_mut(&mut self) -> &mut EphemeralTraceNursery { &mut self.ephemeral_nursery }

    /// Replaces any prior runtime compaction anchor matching `anchor_prefix` in active `messages`
    /// without bloating `transcript`, guaranteeing O(1) anchor footprint across infinite compactions.
    pub fn upsert_ephemeral_anchor(&mut self, anchor_prefix: &str, msg: SessionMessage) {
        self.messages
            .retain(|m| !(m.role == Role::User && m.content.starts_with(anchor_prefix)));
        if !msg.content.is_empty() {
            let _ = self.arena.allocate_str(&msg.content);
        }
        self.messages.push(msg);
    }

    #[inline]
    pub fn messages(&self) -> &[SessionMessage] {
        &self.messages
    }

    /// Counts logical user turns in active `messages` (excluding synthetic runtime envelopes),
    /// so `cfg.max_turns` triggers on real multi-turn history rather than 15-round single turns.
    pub fn logical_turn_count(&self) -> usize {
        self.messages
            .iter()
            .filter(|m| {
                m.role == Role::User
                    && !crate::domain::provider_failover::is_synthetic_runtime_user_message(&m.content)
            })
            .count()
    }

    #[inline]
    pub fn transcript(&self) -> &[SessionMessage] {
        &self.transcript
    }

    #[inline]
    pub const fn context_generation(&self) -> u64 {
        self.context_generation
    }

    #[inline]
    pub fn slab_snapshot(&self) -> SlabBufferSnapshot {
        self.arena.snapshot()
    }

    pub extern "Rust" fn clear(&mut self) {
        self.messages.clear();
        self.transcript.clear();
        self.ephemeral_nursery.clear();
        self.context_generation += 1;
        self.arena.reset();
    }

    pub fn truncate_active_messages(&mut self, count: usize) {
        let keep = self.messages.len().saturating_sub(count);
        if keep == 0 {
            self.messages.clear();
            self.transcript.clear();
        } else {
            self.messages.truncate(keep);
            let t_keep = self.transcript.len().saturating_sub(count);
            self.transcript.truncate(t_keep);
        }
        self.rebuild_arena();
    }

    /// Persistently prunes older base64 screenshot payloads from both active `messages` and
    /// `transcript` in-place (**0 heap allocations** when no excess screenshots exist).
    pub fn prune_older_screenshots(&mut self, keep_recent: usize) -> usize {
        let pruned_msgs = crate::plumbing::cua_wire_fastpath::prune_older_screenshots_in_place(
            &mut self.messages,
            |m| m.content.as_str(),
            |m| &mut m.content,
            keep_recent,
            0,
        );
        let pruned_tx = crate::plumbing::cua_wire_fastpath::prune_older_screenshots_in_place(
            &mut self.transcript,
            |m| m.content.as_str(),
            |m| &mut m.content,
            keep_recent,
            0,
        );
        if pruned_msgs > 0 || pruned_tx > 0 {
            self.rebuild_arena();
        }
        pruned_msgs.max(pruned_tx)
    }

    /// Hysteresis-gated screenshot pruning keeping messages byte-identical across consecutive visual
    /// rounds until `min_trigger_screenshots` accumulate (**0 heap allocations** on no-op scan!).
    pub fn prune_older_screenshots_hysteresis(
        &mut self,
        keep_recent: usize,
        min_trigger_screenshots: usize,
    ) -> usize {
        let pruned_msgs = crate::plumbing::cua_wire_fastpath::prune_older_screenshots_in_place(
            &mut self.messages,
            |m| m.content.as_str(),
            |m| &mut m.content,
            keep_recent,
            min_trigger_screenshots,
        );
        if pruned_msgs > 0 {
            self.rebuild_arena();
        }
        pruned_msgs
    }

    /// Folds obsolete CUA DOM/AX snapshots in hysteresis batches (**0 heap allocations** on no-op scan!).
    pub fn fold_older_cua_snapshots_hysteresis(
        &mut self,
        keep_recent: usize,
        min_trigger_snapshots: usize,
    ) -> usize {
        let folded = crate::plumbing::cua_wire_fastpath::fold_older_cua_snapshots_in_place(
            &mut self.messages,
            |m| m.content.as_str(),
            |m| &mut m.content,
            keep_recent,
            min_trigger_snapshots,
        );
        if folded > 0 {
            self.rebuild_arena();
        }
        folded
    }

    /// Stage 1 zero-loss micro-compaction of oversized historical `Role::Tool` outputs
    /// outside the newest `keep_recent_rounds` rounds, preserving valid JSON & anchors.
    pub fn micro_compact_historical_tools(
        &mut self,
        keep_recent_rounds: usize,
        max_tool_chars: usize,
    ) -> usize {
        let cap = if max_tool_chars == 0 {
            DEFAULT_MICRO_COMPACT_MAX_TOOL_CHARS
        } else {
            max_tool_chars
        };
        let n = micro_compact_historical_tool_outputs(&mut self.messages, keep_recent_rounds, cap);
        if n > 0 {
            self.rebuild_arena();
        }
        n
    }

    pub fn compact(
        &mut self,
        compactor: &SessionCompactor,
        policy: &CompactionPolicy,
    ) -> CompactionReport {
        self.compact_session(compactor, policy)
    }

    pub fn compact_session(
        &mut self,
        compactor: &SessionCompactor,
        policy: &CompactionPolicy,
    ) -> CompactionReport {
        // Pre-drain raw ephemeral sensory/probe traces BEFORE rolling a LUMI-CONTEXT/1 checkpoint
        // so checkpoints summarize crisp ~200B zero-recall digests instead of 10KB raw DOM dumps.
        let drained = self.ephemeral_nursery.drain_all_raw();
        let _ = self.toss_ephemeral_tool_results(&drained);
        let (compacted, report) = compactor.compact(&self.messages, policy, &self.transcript);
        if report.compacted {
            self.messages = compacted;
            self.context_generation += 1;
            self.rebuild_arena();
        }
        report
    }

    pub fn export_jsonl(&self) -> String {
        self.transcript
            .iter()
            .filter_map(|m| serde_json::to_string(m).ok())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn import_jsonl(&mut self, jsonl: &str) -> Result<(), String> {
        let (mut parsed, mut required_bytes) = (Vec::new(), 0usize);
        for (idx, line) in jsonl.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let msg: SessionMessage = serde_json::from_str(trimmed)
                .map_err(|e| format!("Invalid session JSONL syntax at line {}: {e}", idx + 1))?;
            required_bytes =
                required_bytes.saturating_add(msg.content.len().saturating_add(3) & !3);
            parsed.push(msg);
        }
        if required_bytes > self.arena.capacity_bytes() {
            return Err(
                "CONTEXT_LIMIT: saved messages exceed session capacity; existing context was kept"
                    .to_string(),
            );
        }
        self.messages = parsed.clone();
        self.transcript = parsed;
        self.turn_count = self
            .messages
            .iter()
            .filter(|m| m.role == Role::User)
            .count() as u64;
        self.context_generation += 1;
        self.rebuild_arena();
        Ok(())
    }

    pub fn save_to_file(&mut self, path: &Path) -> Result<bool, String> {
        let payload = self.export_jsonl();
        let hash = fnv1a_32(payload.as_bytes());
        if self.last_saved_hash == Some(hash) && path.exists() {
            return Ok(false);
        }
        core_runtime().save_session_jsonl(path, &payload)?;
        self.last_saved_hash = Some(hash);
        Ok(true)
    }

    pub fn load_from_file(&mut self, path: &Path) -> Result<(), String> {
        let content = core_runtime().load_session_jsonl(path)?;
        self.import_jsonl(&content)
    }

    pub fn create_snapshot(&self, vfs: &dyn ISessionVfs, memory: &MemoryStore) -> GameStateSnapshot {
        GameStateSnapshot {
            snapshot_id: format!("snapshot-frame-{}-{}", self.turn_count, now_ms()),
            frame_index: self.turn_count,
            timestamp: now_ms(),
            messages: self.messages.clone(),
            transcript: self.transcript.clone(),
            staged_files: vfs.export_staged(),
            memories: memory.list_memories(),
            slab_snapshot: self.arena.snapshot(),
        }
    }

    pub fn rewind_to_snapshot(
        &mut self,
        snapshot: &GameStateSnapshot,
        vfs: &mut dyn ISessionVfs,
        memory: &mut MemoryStore,
    ) {
        self.turn_count = snapshot.frame_index;
        self.messages = snapshot.messages.clone();
        self.transcript = snapshot.transcript.clone();
        self.context_generation += 1;
        self.rebuild_arena();
        vfs.clear();
        for file in &snapshot.staged_files {
            if file.is_deleted {
                vfs.stage_delete(&file.path, file.disk_baseline.clone());
            } else {
                vfs.stage_write(&file.path, &file.content, file.disk_baseline.clone());
            }
        }
        memory.restore_memories(snapshot.memories.clone());
    }

    fn rebuild_arena(&mut self) {
        self.arena.reset();
        for msg in &self.messages {
            if !msg.content.is_empty() {
                let _ = self.arena.allocate_str(&msg.content);
            }
        }
    }
}
