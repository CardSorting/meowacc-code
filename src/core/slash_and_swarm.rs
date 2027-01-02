// [LAYER: CORE]
use crate::core::engine::AgentEngine;
use crate::core::request_queue::discover_skills_cached;
use crate::domain::compaction::CompactionPolicy;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::prompt_spec::SystemPromptSpec;
use crate::domain::swarm::{SwarmAssignment, SwarmFormationResult, SwarmItemReport};
use crate::domain::types::messages::{estimate_messages_tokens, Role, SessionMessage};
use crate::domain::types::progress::ToolExecutionRecord;
use crate::domain::types::runtime::{
    CancellationToken, EngineTickInput, EngineTickOutcome, ExecutionAuthorityLevel,
    ExecutionPosture,
};
use crate::domain::types::tool_schedule::ScheduledToolCall;
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::text_tokens::canonical_tool_name;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

pub type SwarmSlashOrchestrator = AgentEngine;

impl AgentEngine {
    pub(crate) async fn execute_turn_tool_batch(
        &self,
        scheduled_calls: &[ScheduledToolCall],
        authority: ExecutionAuthorityLevel,
        cancel_token: Option<&CancellationToken>,
        on_step_complete: Option<crate::core::meow_scheduler::StepCompleteCallback<'_>>,
    ) -> (Vec<ToolExecutionRecord>, usize, usize) {
        if self.forbids_swarm_delegation()
            && scheduled_calls
                .iter()
                .any(|c| canonical_tool_name(&c.name) == "engage_swarm")
        {
            let mut slots: Vec<Option<ToolExecutionRecord>> = vec![None; scheduled_calls.len()];
            let mut allowed_indices = Vec::with_capacity(scheduled_calls.len());
            let mut allowed_calls = Vec::with_capacity(scheduled_calls.len());
            for (idx, call) in scheduled_calls.iter().enumerate() {
                if canonical_tool_name(&call.name) == "engage_swarm" {
                    slots[idx] = Some(ToolExecutionRecord {
                        name: call.name.clone(),
                        call_id: Some(call.id.clone()),
                        args: Some(call.args.clone()),
                        output: Value::Null,
                        success: false,
                        denied: Some(true),
                        output_limited: None,
                        error: Some(
                            "Recursive swarm delegation ('engage_swarm') is forbidden inside a Legion specialist."
                                .to_string(),
                        ),
                        duration_ms: 0,
                    });
                } else {
                    allowed_indices.push(idx);
                    allowed_calls.push(call.clone());
                }
            }
            let (mut max_par, mut coalesced) = (1usize, 0usize);
            if !allowed_calls.is_empty() {
                let (recs, summary) = self
                    .tools()
                    .execute_batch_meow_with_progress(
                        &allowed_calls,
                        self.workspace_root(),
                        authority,
                        cancel_token,
                        on_step_complete,
                    )
                    .await;
                max_par = summary.max_concurrent_observed;
                coalesced = summary.intra_batch_coalesced;
                for (idx, rec) in allowed_indices.into_iter().zip(recs.into_iter()) {
                    slots[idx] = Some(rec);
                }
            }
            (slots.into_iter().flatten().collect(), max_par, coalesced)
        } else {
            let part = {
                let mut sess = self.session.lock().unwrap_or_else(|e| e.into_inner());
                crate::core::ephemeral_pathways::EphemeralPathwayOrchestrator::preflight_batch(
                    &mut sess, scheduled_calls, now_ms(),
                )
            };
            if part.short_circuited > 0 {
                let sc = part.short_circuited;
                if part.live_calls.is_empty() {
                    return (part.merge_live_results(Vec::new()), 1, sc);
                }
                let live_only: Vec<ScheduledToolCall> = part.live_calls.iter().map(|(_, c)| c.clone()).collect();
                let (recs, summary) = self.tools().execute_batch_meow_with_progress(&live_only, self.workspace_root(), authority, cancel_token, on_step_complete).await;
                return (part.merge_live_results(recs), summary.max_concurrent_observed, summary.intra_batch_coalesced.saturating_add(sc));
            }
            let (recs, summary) = self.tools().execute_batch_meow_with_progress(scheduled_calls, self.workspace_root(), authority, cancel_token, on_step_complete).await;
            (recs, summary.max_concurrent_observed, summary.intra_batch_coalesced)
        }
    }

    /// Executes a dependency-ordered multi-agent swarm formation in topological waves.
    pub async fn run_swarm(
        &self,
        objective: impl Into<String>,
        assignments: Vec<SwarmAssignment>,
        cancel_token: Option<CancellationToken>,
        should_defer: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
    ) -> SwarmFormationResult {
        let started_ms = now_ms();
        let objective = objective.into();
        let mut seen_ids = std::collections::BTreeSet::new();
        for a in &assignments {
            if !seen_ids.insert(a.id.clone()) {
                return SwarmFormationResult {
                    objective,
                    outcome: EngineTickOutcome::Failed,
                    waves: 0,
                    reports: vec![SwarmItemReport {
                        id: a.id.clone(),
                        role: a.role.clone(),
                        outcome: EngineTickOutcome::Failed,
                        response: format!("Duplicate SwarmAssignment id '{}'", a.id),
                        duration_ms: 0,
                    }],
                    duration_ms: now_ms().saturating_sub(started_ms),
                };
            }
        }
        let mut pending: BTreeMap<String, SwarmAssignment> =
            assignments.into_iter().map(|a| (a.id.clone(), a)).collect();
        let mut completed: BTreeMap<String, SwarmItemReport> = BTreeMap::new();
        let mut formation_claimed_sigs: std::collections::BTreeSet<String> =
            std::collections::BTreeSet::new();
        let mut formation_claimed_files: std::collections::BTreeSet<String> =
            std::collections::BTreeSet::new();
        let mut reports = Vec::new();
        let mut waves = 0usize;

        while !pending.is_empty() {
            if cancel_token
                .as_ref()
                .map(|t| t.is_cancelled())
                .unwrap_or(false)
            {
                return SwarmFormationResult {
                    objective,
                    outcome: EngineTickOutcome::Cancelled,
                    waves,
                    reports,
                    duration_ms: now_ms().saturating_sub(started_ms),
                };
            }
            if should_defer.as_ref().map(|f| f()).unwrap_or(false) {
                return SwarmFormationResult {
                    objective,
                    outcome: EngineTickOutcome::Deferred,
                    waves,
                    reports,
                    duration_ms: now_ms().saturating_sub(started_ms),
                };
            }

            let ready_ids: Vec<String> = pending
                .values()
                .filter(|a| a.depends_on.iter().all(|dep| completed.contains_key(dep)))
                .map(|a| a.id.clone())
                .collect();

            if ready_ids.is_empty() {
                for (_, a) in pending {
                    reports.push(SwarmItemReport {
                        id: a.id,
                        role: a.role,
                        outcome: EngineTickOutcome::Failed,
                        response: format!("Unresolvable dependency: {:?}", a.depends_on),
                        duration_ms: 0,
                    });
                }
                return SwarmFormationResult {
                    objective,
                    outcome: EngineTickOutcome::Failed,
                    waves,
                    reports,
                    duration_ms: now_ms().saturating_sub(started_ms),
                };
            }

            waves += 1;
            let swarm_facts = core_runtime().probe_workspace_cached(self.workspace_root());
            let swarm_skills = discover_skills_cached(self.workspace_root());
            let mut wave_futs = Vec::with_capacity(ready_ids.len());
            let mut wave_dedup_reports: Vec<SwarmItemReport> = Vec::new();
            for id in ready_ids {
                let Some(assign) = pending.remove(&id) else {
                    continue;
                };
                let fenced_claim = match self.claim_swarm_assignment_or_dedup(
                    &assign,
                    &mut formation_claimed_sigs,
                    &mut formation_claimed_files,
                ) {
                    Ok(c) => c,
                    Err(dedup_rep) => {
                        wave_dedup_reports.push(dedup_rep);
                        continue;
                    }
                };
                let dep_context =
                    Self::format_bounded_swarm_dep_context(&assign.depends_on, &completed);

                let mut child_cfg = self.config_snapshot();
                let parent_profile = self.active_profile();
                let mut spec = SystemPromptSpec::for_specialist(
                    &assign.role,
                    &objective,
                    assign.assigned_files.clone(),
                );
                spec.active_profile = Some(parent_profile.clone());
                spec.profile_explicitly_selected = self
                    .profile_explicitly_selected
                    .load(std::sync::atomic::Ordering::SeqCst);
                child_cfg.profile_id = Some(parent_profile.id.clone());
                child_cfg.system_prompt = spec.render(
                    &child_cfg,
                    self.workspace_root(),
                    &swarm_facts,
                    &swarm_skills,
                );

                let parent_posture = self.current_posture();
                let child_tools = Arc::new(
                    self.tools()
                        .fork_for_swarm_specialist(&assign.id, &self.tools().cua_scope_key()),
                );
                let mut child_engine = self
                    .fork_for_swarm_specialist(&assign.id, child_cfg, child_tools)
                    .without_swarm_delegation();
                if self.has_custom_ci_gate {
                    child_engine =
                        child_engine.with_ci_gate_runner(Arc::clone(&self.ci_gate_runner));
                }
                child_engine.set_posture(parent_posture);

                let prompt =
                    SystemPromptSpec::format_swarm_task_prompt(&assign.objective, &dep_context);
                let tok = cancel_token.clone();
                let def = should_defer.clone();
                wave_futs.push(async move {
                    let item_start = now_ms();
                    let mut input = EngineTickInput::new(prompt);
                    input.posture = Some(parent_posture);
                    if matches!(
                        parent_posture,
                        ExecutionPosture::AutoReview | ExecutionPosture::FullAccess
                    ) {
                        input.execution_authority = Some(ExecutionAuthorityLevel::Autonomous);
                    }
                    input.cancel_token = tok;
                    input.should_defer = def;
                    let res = child_engine.tick(input).await;
                    let _ = self.sync_promoted_route_from(&child_engine);
                    let turn_id = res.receipt.as_ref().map(|rc| rc.turn_id.clone());
                    let mut hashes = BTreeMap::new();
                    if let Some(ref rc) = res.receipt {
                        for f in &rc.file_changes {
                            hashes.insert(f.path.clone(), f.after_hash.clone());
                        }
                    }
                    let rep = SwarmItemReport {
                        id: assign.id.clone(),
                        role: assign.role.clone(),
                        outcome: res.outcome,
                        response: res.response,
                        duration_ms: now_ms().saturating_sub(item_start),
                    };
                    self.settle_swarm_specialist_to_project_bridge(
                        &assign,
                        &rep,
                        fenced_claim,
                        turn_id.as_deref(),
                        hashes,
                    );
                    rep
                });
            }

            let mut wave_results = wave_dedup_reports;
            wave_results.extend(futures::future::join_all(wave_futs).await);
            self.tools()
                .cache
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clear();
            self.tools()
                .read_tracker
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .reset_stamps();
            let mut any_failed = false;
            for rep in wave_results {
                if rep.outcome != EngineTickOutcome::Completed {
                    any_failed = true;
                }
                completed.insert(rep.id.clone(), rep.clone());
                reports.push(rep);
            }
            if any_failed {
                let final_outcome = reports
                    .iter()
                    .find(|r| r.outcome != EngineTickOutcome::Completed)
                    .map(|r| r.outcome)
                    .unwrap_or(EngineTickOutcome::Failed);
                return SwarmFormationResult {
                    objective,
                    outcome: final_outcome,
                    waves,
                    reports,
                    duration_ms: now_ms().saturating_sub(started_ms),
                };
            }
        }

        SwarmFormationResult {
            objective,
            outcome: EngineTickOutcome::Completed,
            waves,
            reports,
            duration_ms: now_ms().saturating_sub(started_ms),
        }
    }

    /// Updates the synced MEOW/ACC tier permissions enforced by slash commands and posture gates,
    /// immediately clamping the active posture if a plan downgrade restricts it.
    pub fn set_entitled_permissions(
        &self,
        perms: Option<crate::domain::types::meowacc_types::NativeClientPermissions>,
    ) {
        if let Some(ref p) = perms {
            let cur = self.current_posture();
            let clamped = p.clamp_posture(cur);
            if clamped != cur {
                self.set_posture(clamped);
            }
        }
        if let Ok(mut guard) = self.entitled_permissions.lock() {
            *guard = perms;
        }
    }

    pub fn entitled_permissions(
        &self,
    ) -> Option<crate::domain::types::meowacc_types::NativeClientPermissions> {
        self.entitled_permissions
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
    }

    pub(crate) fn handle_slash_command(&self, raw: &str) -> Option<String> {
        let trimmed = raw.trim();
        if !trimmed.starts_with('/') {
            return None;
        }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let cmd = parts.next().unwrap_or("").to_ascii_lowercase();
        let arg = parts.next().unwrap_or("").trim();

        let reply = match cmd.as_str() {
            "/plan" | "/tier" => {
                if let Some(perms) = self.entitled_permissions() {
                    let swarm_state = if perms.agent_swarm_enabled {
                        "Agent Swarm + Projects/Bots/Overlay + Critical Review"
                    } else {
                        "Read-Only Finance Seat"
                    };
                    format!(
                        "Active MEOW/ACC access: {} · {} seat(s) · {} concurrent workspace(s) · {} · Allowed postures: {}",
                        perms.tier_label,
                        perms.seat_limit,
                        perms.max_concurrent_workspaces,
                        swarm_state,
                        perms.allowed_postures.join(", ")
                    )
                } else {
                    "Running in Open Access local/CLI mode (all postures and capabilities unlocked).".to_string()
                }
            }
            "/mode" | "/posture" => {
                let perms = self.entitled_permissions();
                if arg.is_empty() {
                    let cur = self.current_posture();
                    format!(
                        "Active posture: {} ({}) — sandbox={:?} (cycle with `Shift+Tab` or `/mode next`)",
                        cur.display_label(),
                        cur.slug(),
                        cur.sandbox_mode()
                    )
                } else if arg.eq_ignore_ascii_case("next") || arg.eq_ignore_ascii_case("step") {
                    let next = if let Some(p) = perms.as_ref() {
                        let allowed_next = p.next_allowed_posture(self.current_posture());
                        self.set_posture(allowed_next);
                        allowed_next
                    } else {
                        self.step_posture()
                    };
                    format!(
                        "Stepped posture -> {} ({}) [KV-cache tool schemas remain pinned]",
                        next.display_label(),
                        next.slug()
                    )
                } else if let Some(parsed) = ExecutionPosture::parse_label(arg) {
                    if let Some(p) = perms.as_ref() {
                        if !p.allows_posture(parsed) {
                            format!(
                                "Posture '{}' is restricted for your read-only seat role. Staying on {}.",
                                parsed.display_label(),
                                self.current_posture().display_label()
                            )
                        } else {
                            self.set_posture(parsed);
                            format!(
                                "Switched posture to: {} ({}) — sandbox={:?}",
                                parsed.display_label(),
                                parsed.slug(),
                                parsed.sandbox_mode()
                            )
                        }
                    } else {
                        self.set_posture(parsed);
                        format!(
                            "Switched posture to: {} ({}) — sandbox={:?}",
                            parsed.display_label(),
                            parsed.slug(),
                            parsed.sandbox_mode()
                        )
                    }
                } else {
                    "Unknown posture. Valid stops: ask | accept-edits | plan | auto-review | full-access | next".to_string()
                }
            }
            "/preview-request" | "/preview" => self.render_request_manifest(arg),
            "/receipts" => {
                let list = self.receipts_snapshot();
                let want_json = arg.split_whitespace().any(|t| t == "json" || t == "--json");
                let want_last = arg.split_whitespace().any(|t| t == "last" || t == "--last");
                if list.is_empty() {
                    if want_json {
                        "[]".to_string()
                    } else {
                        "No turn receipts recorded yet in this workspace.".to_string()
                    }
                } else if want_last && want_json {
                    list.last()
                        .and_then(|r| serde_json::to_string_pretty(r).ok())
                        .unwrap_or_default()
                } else if want_json {
                    serde_json::to_string_pretty(&list).unwrap_or_default()
                } else if want_last {
                    list.last()
                        .map(|r| r.render_human_readable())
                        .unwrap_or_default()
                } else {
                    list.iter()
                        .rev()
                        .take(5)
                        .map(|r| r.render_human_readable())
                        .collect::<Vec<_>>()
                        .join("\n\n")
                }
            }
            "/turn" => {
                let sub = arg.to_ascii_lowercase();
                if sub == "undo" || sub.starts_with("undo ") {
                    let force = sub.contains("--force") || sub.contains("force");
                    match self.undo_last_turn(force) {
                        Ok(v) => serde_json::to_string_pretty(&v).unwrap_or_default(),
                        Err(e) => format!("Turn undo blocked: {e}"),
                    }
                } else if let Some(last) = self.latest_receipt() {
                    format!(
                        "{}\n\n{}",
                        last.render_human_readable(),
                        self.render_request_manifest("")
                    )
                } else {
                    self.render_request_manifest("")
                }
            }
            "/restore" => {
                if arg.is_empty() {
                    let snaps = self
                        .cas
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .snapshots()
                        .to_vec();
                    json!({ "availableCasSnapshots": snaps }).to_string()
                } else {
                    let res = self
                        .cas
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .restore_full_snapshot(arg);
                    match res {
                        Ok(v) => {
                            self.reset_state_after_full_cas_restore();
                            serde_json::to_string_pretty(&json!({ "restored": v }))
                                .unwrap_or_default()
                        }
                        Err(e) => format!("CAS snapshot restore error: {e}"),
                    }
                }
            }
            "/context" => self.render_context_hud(arg),
            "/prompt" => self.render_prompt_inspector(arg),
            "/stats" => {
                // Canonical non-inverted lock acquisition order (Gate J): session -> vfs -> memory, then independent leaf scopes.
                let (msg_len, tr_len, tok, slab) = {
                    let s = self.session().lock().unwrap_or_else(|e| e.into_inner());
                    (
                        s.messages().len(),
                        s.transcript().len(),
                        estimate_messages_tokens(s.messages()),
                        s.slab_snapshot(),
                    )
                };
                let vfs_staged = self
                    .vfs()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .export_staged()
                    .len();
                let mem_len = self
                    .memory()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .list_memories()
                    .len();
                let (c_hits, c_miss) = {
                    let c = self.tools().cache.lock().unwrap_or_else(|e| e.into_inner());
                    (c.hits, c.misses)
                };
                let j_len = self
                    .tools()
                    .journal
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .history()
                    .len();
                let r_len = self
                    .turn_receipts
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .len();
                json!({
                    "messages": msg_len, "transcript": tr_len, "tokens": tok, "posture": self.current_posture().slug(),
                    "arenaAllocatedBytes": slab.allocated_bytes, "arenaCapacityBytes": slab.capacity_bytes, "arenaResets": slab.reset_count,
                    "memories": mem_len, "vfsStaged": vfs_staged, "cacheHits": c_hits, "cacheMisses": c_miss,
                    "journalMutations": j_len, "turnReceipts": r_len,
                })
                .to_string()
            }
            "/vfs" => {
                let vfs = self.vfs().lock().unwrap_or_else(|e| e.into_inner());
                let staged = vfs.export_staged();
                json!({ "count": staged.len(), "staged": staged }).to_string()
            }
            "/diff" => {
                let staged_diff = {
                    let vfs = self.vfs().lock().unwrap_or_else(|e| e.into_inner());
                    let staged = vfs.export_staged();
                    if staged.is_empty() {
                        None
                    } else {
                        Some(
                            staged
                                .iter()
                                .filter_map(|ov| vfs.generate_diff_in(self.workspace_root(), &ov.path))
                                .collect::<Vec<_>>()
                                .join("\n"),
                        )
                    }
                };
                if let Some(d) = staged_diff {
                    d
                } else if let Some(last) = self.latest_receipt() {
                    if let (Some(b), Some(a)) = (&last.snapshot_before, &last.snapshot_after) {
                        if let Ok((changes, diff_txt)) = self
                            .cas
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .diff_between(b, Some(a.as_str()))
                        {
                            if !changes.is_empty() {
                                return Some(diff_txt);
                            }
                        }
                    }
                    let j_diff = self
                        .tools()
                        .journal
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .generate_session_diff(self.workspace_root(), None);
                    serde_json::to_string_pretty(&j_diff)
                        .unwrap_or_else(|_| "No staged VFS or session changes.".to_string())
                } else {
                    let j_diff = self
                        .tools()
                        .journal
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .generate_session_diff(self.workspace_root(), None);
                    serde_json::to_string_pretty(&j_diff)
                        .unwrap_or_else(|_| "No staged VFS or session changes.".to_string())
                }
            }
            "/commit" => {
                let mut vfs = self.vfs().lock().unwrap_or_else(|e| e.into_inner());
                let res = self
                    .cas
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .commit_vfs_under_exclusive_lock(&mut **vfs, self.workspace_root());
                drop(vfs);
                match res {
                    Ok(paths) => {
                        let path_bufs: Vec<std::path::PathBuf> = paths
                            .iter()
                            .map(|p| self.workspace_root().join(p))
                            .collect();
                        self.tools()
                            .cache
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .invalidate_paths(&path_bufs);
                        self.tools()
                            .read_tracker
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .reset_stamps();
                        format!("Committed {} staged file(s): {:?}", paths.len(), paths)
                    }
                    Err(e) => format!("VFS commit failed: {e}"),
                }
            }
            "/discard" => {
                self.vfs().lock().unwrap_or_else(|e| e.into_inner()).clear();
                "Discarded all staged VFS changes.".to_string()
            }
            "/tools" => self.render_tools_status(),
            "/xai-tools" => crate::core::xai_tools::render_xai_tools_slash_summary(),
            "/xai-usage" => "Run `xai_native` with action='usage' (or click 'Usage' in Model & Provider / Overlay Settings) to inspect live xAI OAuth subscription credits and reset window.".to_string(),
            "/compact" => {
                let mut sess = self.session().lock().unwrap_or_else(|e| e.into_inner());
                let policy = CompactionPolicy {
                    force: true,
                    preserve_recent_turns: 2,
                    ..Default::default()
                };
                serde_json::to_string(&sess.compact_session(self.compactor(), &policy))
                    .unwrap_or_default()
            }
            "/model" => self.inspect_or_switch_model(arg),
            "/provider" => self.inspect_or_switch_provider(arg),
            "/providers" => {
                self.inspect_or_switch_provider(if arg.is_empty() { "list" } else { arg })
            }
            "/reasoning" | "/effort" => self.inspect_or_switch_reasoning(arg),
            "/snapshot" => {
                let snap = self.create_snapshot();
                format!(
                    "Created snapshot #{} ({}) at frame {}",
                    self.snapshot_count().saturating_sub(1),
                    snap.snapshot_id,
                    snap.frame_index
                )
            }
            "/snapshots" => self.format_snapshots_list(),
            "/rewind" => {
                let normalized = arg.trim_start_matches('#').trim_start_matches("snap-");
                let parsed_idx = normalized.parse::<usize>().ok();
                if let Some(n) = parsed_idx {
                    if self.snapshot_count() > 0 && n < self.snapshot_count() {
                        return Some(match self.rewind_to_snapshot(n) {
                            Ok(s) => format!(
                                "Rewound session and workspace to snapshot #{n} ({}).",
                                s.snapshot_id
                            ),
                            Err(e) => e,
                        });
                    }
                }
                if arg.starts_with("snap-") || arg.starts_with("snap_") {
                    let res = self
                        .cas
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .restore_full_snapshot(arg);
                    match res {
                        Ok(v) => {
                            self.reset_state_after_full_cas_restore();
                            return Some(format!("Restored workspace CAS snapshot {arg}: {v:?}"));
                        }
                        Err(e) => return Some(format!("Snapshot '{arg}' not found: {e}")),
                    }
                }
                let count = parsed_idx.unwrap_or(2).max(2);
                self.session()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .truncate_active_messages(count);
                format!("Truncated last {count} message(s) from active session.")
            }
            "/undo" => {
                let force = arg.contains("--force") || arg.contains("force");
                match self.undo_last_turn(force) {
                    Ok(v) => serde_json::to_string(&v).unwrap_or_default(),
                    Err(e) => {
                        json!({ "restoredCount": 0, "errors": [e], "wouldBlock": true }).to_string()
                    }
                }
            }
            "/clear" => {
                let cfg = self.config_snapshot();
                let mut sess = self.session().lock().unwrap_or_else(|e| e.into_inner());
                sess.clear();
                sess.add_message(SessionMessage::new(Role::System, cfg.system_prompt));
                *self
                    .pinned_system_prompt
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = None;
                self.rotate_session_cache_key();
                self.prefix_tracker
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .declare_repin("session_clear");
                self.tools().end_task();
                "Session cleared and arena reset to offset 0.".to_string()
            }
            "/health" => {
                let q = self.queue().snapshot();
                let prof = self.active_profile();
                json!({
                    "status": "ok",
                    "provider": self.provider_arc().provider_name(),
                    "posture": self.current_posture().slug(),
                    "profile": prof.id,
                    "methodology": prof.methodology,
                    "ciGateEnabled": prof.ci_gate.enabled,
                    "prefixStatus": *self.last_prefix_status.lock().unwrap_or_else(|e| e.into_inner()),
                    "workspaceRevision": core_runtime().workspace_revision(self.workspace_root()),
                    "queueActive": q.active,
                    "queuePending": q.pending_count,
                    "queueBytes": q.pending_bytes,
                })
                .to_string()
            }
            _ => return self.handle_extended_slash_command(cmd.as_str(), arg),
        };
        Some(reply)
    }

    pub(crate) fn reset_state_after_full_cas_restore(&self) {
        self.vfs().lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.tools()
            .journal
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.tools()
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.tools()
            .read_tracker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .reset_stamps();
        self.turn_receipts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.cas
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .rewrite_turn_receipts(&[]);
    }
}
