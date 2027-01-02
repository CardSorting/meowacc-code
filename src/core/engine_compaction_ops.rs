// [LAYER: CORE]
//! `AgentEngine` 4-Stage Compaction, Live Catalog Context-Budget Resolution, Ephemeral
//! Scope-Anchor Re-Injection, and Anti-Duplicate / Bounded-Context Swarm Bridge (`SPI-201` cycle-free).

use crate::core::compaction_guards::{
    DEFAULT_MICRO_COMPACT_MAX_TOOL_CHARS, MAX_COMPACTIONS_PER_TURN,
};
use crate::core::engine::AgentEngine;
use crate::core::session_store::{SessionCompactor, SessionStore};
use crate::domain::compaction::{CompactionPolicy, CompactionReport, ContextBudgetInfo};
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::swarm::{SwarmAssignment, SwarmItemReport};
use crate::domain::types::context_bridge_types::ContextScope;
use crate::domain::types::context_pool_types::{
    ContextPoolBatchRecord, DEFAULT_CONTEXT_BATCH_TTL_MS,
};
use crate::domain::types::messages::{estimate_messages_tokens, Role, SessionMessage};
use crate::domain::types::runtime::{AgentConfig, EngineTickOutcome};
use crate::plumbing::cua_context_budget::is_cua_wire_tool;
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::prompt_compressor::extract_critical_anchors;
use crate::plumbing::text_tokens::{estimate_text_tokens, truncate_text_to_token_budget};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::Ordering;

impl AgentEngine {
    /// Unified post-compaction anchor re-injector used across pre-turn compaction (`engine.rs`),
    /// mid-turn compaction (`engine_loop.rs`), and emergency overflow recovery (`engine_loop_helpers.rs`).
    /// Preserves strict `ContextScope` isolation, replaces prior anchors in-place (`O(1)` footprint),
    /// syncs bridge/CUA epoch cursors atomically, and persists rolled checkpoints to `context_pool`.
    pub(crate) fn reinject_scope_compaction_anchors(
        &self,
        sess: &mut SessionStore,
        turn_num: u64,
    ) -> bool {
        let mut injected = false;
        match &self.context_scope {
            ContextScope::DirectPrivate { .. } => {}
            ContextScope::ProjectScoped { project_id, .. } => {
                if let Some(anchor) = self.project_bridge.format_compaction_anchor(project_id, 1_500)
                {
                    let cur_ep = self.project_bridge.snapshot_for_project(project_id).epoch;
                    self.last_bridge_epoch.store(cur_ep, Ordering::Relaxed);
                    sess.upsert_ephemeral_anchor(
                        "[PROJECT CONTEXT BRIDGE:",
                        SessionMessage::new(Role::User, anchor),
                    );
                    injected = true;
                }
            }
            ContextScope::WorkspaceGlobal => {
                let ap_snap = self.autopilot.snapshot();
                if let Some(ref mid) = ap_snap.active_mission_id {
                    if let Some(m) = ap_snap.missions.iter().find(|m| m.id == *mid) {
                        let goal_anchor =
                            crate::plumbing::pragmatism_lexicon::format_immutable_goal_anchor(
                                &m.id,
                                &m.objective,
                            );
                        sess.upsert_ephemeral_anchor(
                            "[IMMUTABLE MISSION GOAL",
                            SessionMessage::new(Role::User, goal_anchor),
                        );
                        injected = true;
                    }
                }
                if let Some(anchor) = self.blackboard.format_compaction_anchor(1_500) {
                    sess.upsert_ephemeral_anchor(
                        "[WORKSPACE BLACKBOARD",
                        SessionMessage::new(Role::User, anchor),
                    );
                    injected = true;
                }
            }
        }
        // Re-inject scope-isolated CUA Finality Compaction Anchor atomically with its exact epoch.
        {
            let cua_scope = self.tools.cua_scope_key();
            let anchor_pair = self
                .tools
                .cua_session_bridge
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .format_compaction_anchor_with_epoch(&cua_scope, 900);
            if let Some((cur_ep, anchor)) = anchor_pair {
                self.last_cua_bridge_epoch.store(cur_ep, Ordering::Relaxed);
                sess.upsert_ephemeral_anchor(
                    "[CUA FINALITY COMPACTION ANCHOR]",
                    SessionMessage::new(Role::User, anchor),
                );
                injected = true;
            }
        }
        // Persist rolled LUMI-CONTEXT/1 checkpoint into this bot's unique compressed GLXB v2 shard pool!
        if let Some(ckpt_msg) = sess
            .messages()
            .iter()
            .rev()
            .find(|m| SessionCompactor::is_checkpoint(m))
        {
            let now_ts = now_ms();
            let sha = crate::plumbing::titan_firewall::sha256_hex(ckpt_msg.content.as_bytes());
            let anchors = extract_critical_anchors(&ckpt_msg.content, 24);
            let rec = ContextPoolBatchRecord {
                batch_id: format!("ckpt:{}:{}", &sha[..12], turn_num),
                bot_id: self.bot_id.clone(),
                mission_id: match &self.context_scope {
                    ContextScope::DirectPrivate { .. } => None,
                    ContextScope::ProjectScoped { mission_id, .. } => mission_id.clone(),
                    ContextScope::WorkspaceGlobal => self.autopilot.snapshot().active_mission_id,
                },
                kind: "rolling_checkpoint".to_string(),
                heading: format!("Auto-Rolled Context Checkpoint (turn {turn_num})"),
                start_line: 1,
                end_line: ckpt_msg.content.lines().count().max(1),
                content: ckpt_msg.content.clone(),
                anchors,
                sha256: sha[..16].to_string(),
                token_estimate: estimate_text_tokens(&ckpt_msg.content),
                pinned: false,
                created_at_ms: now_ts,
                last_accessed_ms: now_ts,
                ttl_ms: DEFAULT_CONTEXT_BATCH_TTL_MS,
            };
            let _ = self.context_pool.ingest_batches(&self.bot_id, vec![rec]);
        }
        injected
    }

    /// Computes the live, catalog-resolved `ContextBudgetInfo` for the currently active
    /// `(provider, model)` — NEVER hard-clamping 200K/400K/1M/2M catalog models to `140K` tokens.
    pub(crate) fn effective_context_budget(
        &self,
        cfg: &AgentConfig,
        active_provider: &str,
        active_model: &str,
        reasoning_effort: Option<&str>,
        session_has_cua_activity: bool,
    ) -> ContextBudgetInfo {
        let catalog = core_runtime().pricing_snapshot_catalog();
        let economic_cliff =
            session_has_cua_activity || cfg.max_session_spend_usd.is_some_and(|c| c > 0.0);
        ContextBudgetInfo::calculate_for_model(
            active_provider,
            active_model,
            cfg.context_window_tokens,
            cfg.max_output_tokens,
            reasoning_effort,
            Some(&catalog),
            economic_cliff,
        )
    }

    /// Mid-turn 4-stage resilient compaction with circuit breaker (`MAX_COMPACTIONS_PER_TURN`):
    /// Stage 1: fold older CUA snapshots + micro-compact oversized historical tool outputs.
    /// Stage 2: structured rolling checkpoint compaction against live model-resolved window.
    /// Stage 3: re-inject scope-isolated Project/CUA/Autopilot anchors so mid-turn compaction
    /// NEVER causes agent amnesia or duplicate work!
    pub(crate) fn maybe_compact_mid_turn(
        &self,
        cfg: &AgentConfig,
        active_provider: &str,
        active_model: &str,
        turn_num: u64,
        compactions_this_turn: &mut usize,
    ) -> Option<CompactionReport> {
        if *compactions_this_turn >= MAX_COMPACTIONS_PER_TURN {
            return None;
        }
        let mut sess = self.session.lock().unwrap_or_else(|e| e.into_inner());
        let has_cua = sess
            .messages()
            .iter()
            .any(|m| m.role == Role::Tool && m.name.as_deref().is_some_and(is_cua_wire_tool));
        let budget = self.effective_context_budget(
            cfg,
            active_provider,
            active_model,
            cfg.reasoning_effort.as_deref(),
            has_cua,
        );
        let cur_tokens = self
            .failover_state
            .calibrate_tokens(estimate_messages_tokens(sess.messages()));
        let is_cua_operator = self.active_profile().id == "computer-use-operator";
        // For CUA-heavy sessions, proactively run zero-loss Stage 1 DOM/tool folding at 24K tokens
        // (and Stage 2 rolling compaction at 48K tokens for dedicated CUA operators).
        // For coding sessions on giant 200K–1M windows, keep turns 100% append-only (preserving
        // >=95% provider KV-cache hits) until 64K tokens (Stage 1 micro-compaction, gated on
        // meaningful >=12KB reclaimable tool bloat) and cap Stage 2 rolling compaction at 128K -> 64K.
        const CUA_STAGE1_SOFT_TRIGGER_TOKENS: usize = 24_000;
        const CUA_OPERATOR_STAGE2_TRIGGER_TOKENS: usize = 48_000;
        const CUA_OPERATOR_STAGE2_TARGET_TOKENS: usize = 26_000;
        const CODING_STAGE1_SOFT_TRIGGER_TOKENS: usize = 64_000;
        const CODING_STAGE2_SOFT_TRIGGER_TOKENS: usize = 128_000;
        const CODING_STAGE2_SOFT_TARGET_TOKENS: usize = 64_000;
        const MIN_CODING_RECLAIMABLE_TOOL_BYTES: usize = 12_000;
        let stage1_trigger = if has_cua {
            budget.compaction_trigger_tokens.min(CUA_STAGE1_SOFT_TRIGGER_TOKENS)
        } else {
            budget.compaction_trigger_tokens.min(CODING_STAGE1_SOFT_TRIGGER_TOKENS)
        };
        let stage2_trigger = if has_cua && is_cua_operator {
            budget.compaction_trigger_tokens.min(CUA_OPERATOR_STAGE2_TRIGGER_TOKENS)
        } else if !has_cua {
            budget.compaction_trigger_tokens.min(CODING_STAGE2_SOFT_TRIGGER_TOKENS)
        } else {
            budget.compaction_trigger_tokens
        };
        let stage2_target = if has_cua && is_cua_operator {
            budget.target_input_tokens.min(CUA_OPERATOR_STAGE2_TARGET_TOKENS)
        } else if !has_cua {
            budget.target_input_tokens.min(CODING_STAGE2_SOFT_TARGET_TOKENS)
        } else {
            budget.target_input_tokens
        };
        if cur_tokens <= stage1_trigger {
            return None;
        }
        // KV-cache hysteresis gate for coding Stage 1: only rewrite old tool outputs if there is
        // >= 12 KiB of reclaimable bloat outside the newest 4 tool rounds (or we exceeded Stage 2).
        if !has_cua && cur_tokens <= stage2_trigger {
            let keep_recent = 4usize;
            let mut round_bytes: Vec<usize> = Vec::new();
            let mut in_run = false;
            for m in sess.messages() {
                if m.role == Role::Tool {
                    if !in_run {
                        round_bytes.push(0);
                        in_run = true;
                    }
                    if let Some(last) = round_bytes.last_mut() {
                        *last = last.saturating_add(
                            m.content.len().saturating_sub(DEFAULT_MICRO_COMPACT_MAX_TOOL_CHARS),
                        );
                    }
                } else {
                    in_run = false;
                }
            }
            let reclaimable: usize = round_bytes
                .iter()
                .take(round_bytes.len().saturating_sub(keep_recent))
                .sum();
            if reclaimable < MIN_CODING_RECLAIMABLE_TOOL_BYTES {
                return None;
            }
        }
        // Stage 1: zero-loss CUA snapshot folding + historical tool-output micro-compaction.
        let folded_snaps = sess.fold_older_cua_snapshots_hysteresis(1, 0);
        let stage1_char_cap = if has_cua { 1_800 } else { DEFAULT_MICRO_COMPACT_MAX_TOOL_CHARS };
        let keep_recent_tools = if has_cua { 2 } else { 4 };
        let pruned_tools = sess.micro_compact_historical_tools(keep_recent_tools, stage1_char_cap);
        let after_stage1 = self
            .failover_state
            .calibrate_tokens(estimate_messages_tokens(sess.messages()));
        if after_stage1 <= stage2_trigger {
            if (pruned_tools > 0 || folded_snaps > 0) && after_stage1 < cur_tokens {
                *compactions_this_turn += 1;
                return Some(CompactionReport {
                    compacted: true,
                    input_message_count: sess.messages().len(),
                    output_message_count: sess.messages().len(),
                    input_tokens: cur_tokens,
                    output_tokens: after_stage1,
                    summarized_message_count: 0,
                    checkpoint_id: None,
                    stage: Some("micro_compact_tool_outputs".to_string()),
                    pruned_tool_outputs: pruned_tools.saturating_add(folded_snaps),
                    anchors_reinjected: false,
                });
            }
            return None;
        }
        // Stage 2: structured rolling checkpoint compaction using real model-resolved budgets.
        let max_msg_cap = cfg.max_turns.saturating_mul(6).max(160);
        let mut report = sess.compact_session(
            &self.compactor,
            &CompactionPolicy {
                max_messages: Some(max_msg_cap),
                max_input_tokens: Some(budget.available_input_tokens),
                trigger_input_tokens: Some(stage2_trigger),
                target_input_tokens: Some(stage2_target),
                preserve_recent_turns: if is_cua_operator { 2 } else { 4 },
                ..Default::default()
            },
        );
        if report.compacted {
            report.pruned_tool_outputs = report.pruned_tool_outputs.saturating_add(pruned_tools);
            report.anchors_reinjected = self.reinject_scope_compaction_anchors(&mut sess, turn_num);
            *compactions_this_turn += 1;
            return Some(report);
        }
        None
    }

    /// Turn-exit compaction gated strictly on logical user turn count (`cfg.max_turns`) or an
    /// extreme hard message ceiling (`max_turns * 6`), so a 15-round Turn 1 never falsely
    /// triggers compaction and busts 100% of Turn 2's KV prefix.
    pub(crate) fn maybe_compact_turn_exit(
        &self,
        cfg: &AgentConfig,
        turn_num: u64,
    ) -> Option<CompactionReport> {
        let mut sess = self.session.lock().unwrap_or_else(|e| e.into_inner());
        let max_msg_cap = cfg.max_turns.saturating_mul(6).max(160);
        let logical_turns = sess.logical_turn_count();
        if logical_turns <= cfg.max_turns && sess.messages().len() <= max_msg_cap {
            return None;
        }
        let mut report = sess.compact_session(
            &self.compactor,
            &CompactionPolicy {
                max_messages: Some(max_msg_cap),
                preserve_recent_turns: 4,
                force: logical_turns > cfg.max_turns,
                ..Default::default()
            },
        );
        if report.compacted {
            report.anchors_reinjected = self.reinject_scope_compaction_anchors(&mut sess, turn_num);
            return Some(report);
        }
        None
    }

    /// Atomically deduplicates AND claims a swarm specialist assignment BEFORE wave launch:
    /// - Blocks intra-formation duplicate work signatures or overlapping normalized `assigned_files`.
    /// - In `ProjectScoped` mode, acquires a fenced `IProjectContextBridge` `InProgress` claim
    ///   (`claim_or_dedup_work`) BEFORE launching the specialist so concurrent Kanban bots or
    ///   sibling swarm waves cannot race and duplicate the same deliverable (eliminating TOCTOU!).
    ///
    /// Returns `Ok(Option<(project_id, record_id, fencing_epoch)>)` when admitted, or
    /// `Err(SwarmItemReport)` when short-circuited as duplicate/in-progress work.
    pub(crate) fn claim_swarm_assignment_or_dedup(
        &self,
        assign: &SwarmAssignment,
        formation_claimed_sigs: &mut BTreeSet<String>,
        formation_claimed_files: &mut BTreeSet<String>,
    ) -> Result<Option<(String, String, u64)>, SwarmItemReport> {
        let sig = crate::domain::types::context_bridge_types::normalize_work_signature(
            &assign.objective,
            &assign.assigned_files,
        );
        if !formation_claimed_sigs.insert(sig) {
            return Err(SwarmItemReport {
                id: assign.id.clone(),
                role: assign.role.clone(),
                outcome: EngineTickOutcome::Completed,
                response: "DEDUP_SWARM_BRIDGE_HIT: Duplicate/overlapping specialist assignment short-circuited across swarm formation.".to_string(),
                duration_ms: 0,
            });
        }
        let norm_files: Vec<String> = assign
            .assigned_files
            .iter()
            .map(|f| crate::domain::types::context_bridge_types::normalize_artifact_key(f))
            .filter(|f| !f.is_empty())
            .collect();
        if let Some(conflict_file) = norm_files.iter().find(|f| formation_claimed_files.contains(*f)) {
            return Err(SwarmItemReport {
                id: assign.id.clone(),
                role: assign.role.clone(),
                outcome: EngineTickOutcome::Completed,
                response: format!(
                    "DEDUP_SWARM_BRIDGE_HIT: File '{conflict_file}' is already owned/completed by an earlier specialist in this swarm formation."
                ),
                duration_ms: 0,
            });
        }
        let mut fenced_claim = None;
        if let ContextScope::ProjectScoped { ref project_id, .. } = self.context_scope {
            use crate::domain::types::context_bridge_types::WorkClaimDisposition;
            match self.project_bridge.claim_or_dedup_work(
                project_id,
                &format!("swarm:{}", assign.id),
                &assign.objective,
                assign.assigned_files.clone(),
            ) {
                Ok(WorkClaimDisposition::Claimed(rec)) => {
                    fenced_claim = Some((project_id.clone(), rec.id, rec.fencing_epoch));
                }
                Ok(WorkClaimDisposition::AlreadyCompleted(hit)) => {
                    return Err(SwarmItemReport {
                        id: assign.id.clone(),
                        role: assign.role.clone(),
                        outcome: EngineTickOutcome::Completed,
                        response: format!("DEDUP_SWARM_BRIDGE_HIT: Project bridge already completed '{}' (by {}, finality={}).", hit.title, hit.owner_bot_id, hit.finality.as_str()),
                        duration_ms: 0,
                    });
                }
                Ok(WorkClaimDisposition::AlreadyInProgress(hit)) => {
                    return Err(SwarmItemReport {
                        id: assign.id.clone(),
                        role: assign.role.clone(),
                        outcome: EngineTickOutcome::Completed,
                        response: format!("DEDUP_SWARM_BRIDGE_HIT: Project bridge already has active claim '{}' owned by '{}'.", hit.title, hit.owner_bot_id),
                        duration_ms: 0,
                    });
                }
                Err(_) => {}
            }
        }
        for nf in norm_files {
            formation_claimed_files.insert(nf);
        }
        Ok(fenced_claim)
    }

    /// Settles a fenced `ProjectScoped` swarm specialist claim into `IProjectContextBridge` with
    /// CAS/receipt-verified file hashes on completion, or releases the aborted claim on failure!
    pub(crate) fn settle_swarm_specialist_to_project_bridge(
        &self,
        assign: &SwarmAssignment,
        rep: &SwarmItemReport,
        fenced_claim: Option<(String, String, u64)>,
        turn_receipt_id: Option<&str>,
        verified_hashes: BTreeMap<String, String>,
    ) {
        if rep.response.contains("DEDUP_SWARM_BRIDGE_HIT") {
            return;
        }
        if rep.outcome != EngineTickOutcome::Completed {
            if let Some((pid, rid, _)) = fenced_claim {
                let _ = self.project_bridge.release_aborted_claim(&pid, &rid);
            }
            return;
        }
        let (pid, rid, fence) = match fenced_claim {
            Some((p, r, f)) => (p, r, Some(f)),
            None => match &self.context_scope {
                ContextScope::ProjectScoped { project_id, .. } => {
                    (project_id.clone(), format!("swarm-{}-{}", assign.id, now_ms()), None)
                }
                _ => return,
            },
        };
        let ws = self.workspace_root.to_str();
        let summary = format!("Swarm specialist '{}' ({}): {}", assign.id, assign.role, assign.objective);
        let _ = self.project_bridge.complete_work_verified(
            &pid,
            &rid,
            &format!("swarm:{}", assign.id),
            fence,
            turn_receipt_id,
            ws,
            &summary,
            assign.assigned_files.clone(),
            verified_hashes,
        );
    }

    /// Formats dependency outputs for a downstream swarm wave with strict per-dependency token
    /// capping (`<= 900t`) so multi-wave fan-outs never cause `O(W * N)` runaway context leaks.
    pub(crate) fn format_bounded_swarm_dep_context(
        depends_on: &[String],
        completed: &BTreeMap<String, SwarmItemReport>,
    ) -> Vec<String> {
        depends_on
            .iter()
            .filter_map(|d| {
                completed.get(d).map(|r| {
                    let bounded = truncate_text_to_token_budget(&r.response, 750);
                    let artifact_hash =
                        heav3ns_shield::blake3_hex(r.response.as_bytes())[..12].to_string();
                    let raw = format!("- [{} ({}) | hash={artifact_hash}]: {bounded}", r.id, r.role);
                    heav3ns_shield::wrap_with_epistemic_fence(
                        &format!("swarm_dep:{}", r.id),
                        heav3ns_shield::EpistemicProvenanceTier::ReportedInPriorWork,
                        &["workspace_disk_truth".to_string()],
                        &raw,
                    )
                })
            })
            .collect()
    }
}
