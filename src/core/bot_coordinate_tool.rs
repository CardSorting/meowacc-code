// [LAYER: CORE]
//! Multi-bot coding coordination runtime (`G13`, `G14`, `G16`):
//! - Deadlock-free lexicographically sorted RAII file write guards (`file:<rel_path>`)
//! - Serialized workspace build/VCS shell lock guards (`build:cargo`, `build:swift`, `vcs:git`, `build:node`)
//! - Built-in `bot_coordinate` core tool (`claim_files`, `release_files`, `post_contract`,
//!   `read_blackboard`, `handoff_job`, `kanban_status`, `move_card`, `mark_docs_synced`).

use crate::core::autopilot_ledger::UpdateHandoffScopeRequest;
use crate::core::autopilot_orchestrator::{AutopilotOrchestrator, HireBotRequest, PmHandoffRequest};
use crate::core::bot_dispatcher::BotJobDispatcher;
use crate::domain::interfaces::{IBotJobDispatcher, IJobQueue, IWorkspaceBlackboard};
use crate::domain::types::autopilot_types::EscalationGateKind;
use crate::domain::types::bot_kanban_types::BotKanbanColumn;
use crate::domain::types::bot_types::{BotHierarchyTier, BotJobPayload};
use crate::domain::types::runtime::CancellationToken;
use crate::plumbing::bot_coordination::{canonical_sorted_file_lock_keys, classify_shell_resource_lock};
use serde_json::{json, Map, Value};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

const FILE_WRITE_LOCK_TTL_MS: u64 = 15_000;
const SHELL_BUILD_LOCK_TTL_MS: u64 = 120_000;
const SHELL_BUILD_WAIT_TIMEOUT: Duration = Duration::from_secs(15);
use crate::domain::types::blackboard_types::DOCS_SYNC_LOCK_RESOURCE;

/// RAII guard that deterministically releases all fenced `IJobQueue` resource locks on drop (`G13`, `G14`).
pub struct ScopedResourceLocksGuard {
    queue: Arc<dyn IJobQueue>,
    acquired: Vec<(String, String, String)>,
}

impl ScopedResourceLocksGuard {
    pub fn empty(queue: Arc<dyn IJobQueue>) -> Self {
        Self {
            queue,
            acquired: Vec::new(),
        }
    }

    pub fn acquired_keys(&self) -> Vec<&str> {
        self.acquired.iter().map(|(k, _, _)| k.as_str()).collect()
    }
}

impl Drop for ScopedResourceLocksGuard {
    fn drop(&mut self) {
        for (resource, owner, token) in self.acquired.iter().rev() {
            let _ = self.queue.release_lock(resource, owner, token);
        }
    }
}

/// Normalizes a tool-provided file path into a workspace-relative forward-slash path.
pub fn normalize_rel_path(cwd: &Path, raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let path = Path::new(trimmed);
    let rel = if path.is_absolute() {
        path.strip_prefix(cwd)
            .ok()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| trimmed.to_string())
    } else {
        trimmed.to_string()
    };
    let clean = rel
        .replace('\\', "/")
        .trim_start_matches("./")
        .trim_start_matches('/')
        .to_string();
    if clean.is_empty() || clean.contains("..") {
        None
    } else {
        Some(clean)
    }
}

/// Extracts all workspace-relative target paths touched by a mutating filesystem tool (`G13`).
pub fn extract_mutating_fs_paths(
    tool_name: &str,
    args: &Map<String, Value>,
    cwd: &Path,
) -> Vec<String> {
    let mut out = Vec::new();
    let push_arg = |key: &str, buf: &mut Vec<String>| {
        if let Some(raw) = args.get(key).and_then(Value::as_str) {
            if let Some(rel) = normalize_rel_path(cwd, raw) {
                buf.push(rel);
            }
        }
    };
    match tool_name {
        "write_file"
        | "replace_file_content"
        | "multi_replace_file_content"
        | "edit_file_anchored"
        | "delete_file" => push_arg("path", &mut out),
        "move_file" => {
            push_arg("source", &mut out);
            push_arg("target", &mut out);
            push_arg("from", &mut out);
            push_arg("to", &mut out);
        }
        "apply_unified_diff" => {
            if let Some(diff) = args.get("diff").and_then(Value::as_str) {
                for line in diff.lines() {
                    let candidate = line
                        .strip_prefix("+++ b/")
                        .or_else(|| line.strip_prefix("+++ "))
                        .or_else(|| line.strip_prefix("*** Update File: "))
                        .or_else(|| line.strip_prefix("*** Add File: "))
                        .or_else(|| line.strip_prefix("*** Delete File: "));
                    if let Some(raw) = candidate {
                        let stripped = raw.split('\t').next().unwrap_or(raw).trim();
                        if stripped != "/dev/null" {
                            if let Some(rel) = normalize_rel_path(cwd, stripped) {
                                out.push(rel);
                            }
                        }
                    }
                }
            }
        }
        "batch_replace_regex" => {
            let dry_run = args.get("dryRun").and_then(Value::as_bool).unwrap_or(false);
            if !dry_run {
                let scope = args
                    .get("path")
                    .and_then(Value::as_str)
                    .and_then(|s| normalize_rel_path(cwd, s))
                    .unwrap_or_else(|| "workspace:all".to_string());
                out.push(scope);
            }
        }
        _ => {}
    }
    out.sort();
    out.dedup();
    out
}

/// Acquires deadlock-free lexicographically sorted fenced file locks (`file:<rel>`) for `bot_id` (`G13`).
/// - If a file is already explicitly leased by `bot:<bot_id>` via `bot_coordinate(claim_files)`,
///   reuses that lease without dropping it on guard exit.
/// - If any target file is leased by ANOTHER bot, rolls back partial acquisitions and fails closed
///   with `FILE_LEASE_HELD_BY_BOT`.
pub fn acquire_sorted_file_write_guard(
    queue: &Arc<dyn IJobQueue>,
    bot_id: &str,
    rel_paths: &[String],
) -> Result<ScopedResourceLocksGuard, String> {
    let keys = canonical_sorted_file_lock_keys(rel_paths);
    let mut guard = ScopedResourceLocksGuard::empty(Arc::clone(queue));
    if keys.is_empty() {
        return Ok(guard);
    }
    let explicit_owner = format!("bot:{bot_id}");
    let write_owner = format!("bot:{bot_id}:write");
    let active_locks = queue.list_locks();

    for key in keys {
        if let Some(existing) = active_locks.iter().find(|l| l.resource == key) {
            if existing.owner == explicit_owner {
                // Close the TOCTOU window: atomically extend our own explicit lease so it cannot
                // expire mid-write. If renewal fails (expired just now), fall through to acquire.
                let now = crate::plumbing::hash_and_math::now_ms();
                let remaining = existing.expires_at_ms.saturating_sub(now);
                let ttl = remaining.max(FILE_WRITE_LOCK_TTL_MS);
                if queue.heartbeat_lock(&key, &explicit_owner, &existing.token, ttl)? {
                    continue;
                }
            }
            if existing.owner != write_owner && existing.owner != explicit_owner {
                return Err(format!(
                    "FILE_LEASE_HELD_BY_BOT: '{}' is currently leased by '{}' until {}ms. Read the blackboard or wait for release before editing.",
                    key.trim_start_matches("file:"),
                    existing.owner,
                    existing.expires_at_ms
                ));
            }
        }
        match queue.acquire_lock(&key, &write_owner, FILE_WRITE_LOCK_TTL_MS)? {
            Some(lock) => guard.acquired.push((key, lock.owner, lock.token)),
            None => {
                let holder = queue
                    .list_locks()
                    .into_iter()
                    .find(|l| l.resource == key)
                    .map(|l| l.owner)
                    .unwrap_or_else(|| "another-bot".to_string());
                return Err(format!(
                    "FILE_LEASE_HELD_BY_BOT: '{}' is currently leased by '{}'. Coordinate via bot_coordinate(read_blackboard).",
                    key.trim_start_matches("file:"),
                    holder
                ));
            }
        }
    }
    Ok(guard)
}

/// Non-blocking single-attempt shell resource lock acquisition (`G14`).
pub fn try_acquire_shell_resource_lock_now(
    queue: &Arc<dyn IJobQueue>,
    bot_id: &str,
    command: &str,
    cwd: &Path,
) -> Result<Option<(String, Option<ScopedResourceLocksGuard>)>, String> {
    let Some((_kind, lock_key)) = classify_shell_resource_lock(command, &cwd.to_string_lossy())
    else {
        return Ok(None);
    };
    let owner = format!("bot:{bot_id}:shell");
    if let Some(lock) = queue.acquire_lock(&lock_key, &owner, SHELL_BUILD_LOCK_TTL_MS)? {
        let mut guard = ScopedResourceLocksGuard::empty(Arc::clone(queue));
        guard.acquired.push((lock_key.clone(), lock.owner, lock.token));
        return Ok(Some((lock_key, Some(guard))));
    }
    Ok(Some((lock_key, None)))
}

/// Acquires an exclusive workspace build/VCS lock for mutating shell commands (`cargo`, `swift`,
/// `git commit/merge`, `npm install`), waiting cleanly with cancellation awareness (`G14`).
pub async fn acquire_shell_resource_lock_guard(
    queue: &Arc<dyn IJobQueue>,
    bot_id: &str,
    command: &str,
    cwd: &Path,
    cancel_token: Option<&CancellationToken>,
) -> Result<Option<ScopedResourceLocksGuard>, String> {
    let started = Instant::now();
    loop {
        if cancel_token.is_some_and(CancellationToken::is_cancelled) {
            return Err("Tool execution cancelled while waiting for build/VCS lock".to_string());
        }
        match try_acquire_shell_resource_lock_now(queue, bot_id, command, cwd)? {
            None => return Ok(None),
            Some((_key, Some(guard))) => return Ok(Some(guard)),
            Some((lock_key, None)) => {
                if started.elapsed() >= SHELL_BUILD_WAIT_TIMEOUT {
                    let holder = queue
                        .list_locks()
                        .into_iter()
                        .find(|l| l.resource == lock_key)
                        .map(|l| l.owner)
                        .unwrap_or_else(|| "another-bot".to_string());
                    return Err(format!(
                        "BUILD_LOCK_BUSY: Workspace resource lock '{lock_key}' is still held by '{holder}'. Retry shortly."
                    ));
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    }
}

/// Dispatches the built-in `bot_coordinate` core tool (`G13`, `G15`, `G16`).
pub fn dispatch_bot_coordinate_tool(
    args: &Map<String, Value>,
    bot_id: &str,
    cwd: &Path,
    queue: &Arc<dyn IJobQueue>,
    blackboard: &Arc<dyn IWorkspaceBlackboard>,
    dispatcher: Option<&Arc<BotJobDispatcher>>,
    autopilot: Option<&Arc<AutopilotOrchestrator>>,
) -> Result<(Value, bool), String> {
    let action = args
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("read_blackboard")
        .trim()
        .to_ascii_lowercase();
    let owner = format!("bot:{bot_id}");

    match action.as_str() {
        "claim_files" => {
            let raw_files = extract_string_array(args, "files");
            let norm: Vec<String> = raw_files
                .iter()
                .filter_map(|p| normalize_rel_path(cwd, p))
                .collect();
            let keys = canonical_sorted_file_lock_keys(&norm);
            if keys.is_empty() {
                return Err("claim_files requires a non-empty 'files' array".to_string());
            }
            let ttl_ms = args
                .get("ttlMs")
                .and_then(Value::as_u64)
                .unwrap_or(120_000)
                .clamp(5_000, 600_000);
            let mut acquired: Vec<(String, String)> = Vec::new();
            let mut tokens_map = Map::new();
            for key in &keys {
                if let Some(existing) = queue.list_locks().into_iter().find(|l| l.resource == *key) {
                    if existing.owner == owner {
                        let _ = queue.heartbeat_lock(key, &owner, &existing.token, ttl_ms);
                        tokens_map.insert(key.clone(), Value::String(existing.token));
                        continue;
                    }
                }
                match queue.acquire_lock(key, &owner, ttl_ms)? {
                    Some(lock) => {
                        tokens_map.insert(key.clone(), Value::String(lock.token.clone()));
                        acquired.push((key.clone(), lock.token));
                    }
                    None => {
                        for (k, tok) in acquired.iter().rev() {
                            let _ = queue.release_lock(k, &owner, tok);
                        }
                        let holder = queue
                            .list_locks()
                            .into_iter()
                            .find(|l| l.resource == *key)
                            .map(|l| l.owner)
                            .unwrap_or_else(|| "another-bot".to_string());
                        return Err(format!(
                            "FILE_LEASE_HELD_BY_BOT: Cannot claim '{}' (currently held by '{}').",
                            key.trim_start_matches("file:"),
                            holder
                        ));
                    }
                }
            }
            Ok((
                json!({ "ok": true, "owner": owner, "claimed": keys, "tokens": tokens_map, "ttlMs": ttl_ms }),
                false,
            ))
        }
        "release_files" => {
            let raw_files = extract_string_array(args, "files");
            let norm: Vec<String> = raw_files
                .iter()
                .filter_map(|p| normalize_rel_path(cwd, p))
                .collect();
            let filter_keys = canonical_sorted_file_lock_keys(&norm);
            let mut released = Vec::new();
            for lock in queue.list_locks() {
                if lock.owner != owner
                    || !(lock.resource.starts_with("file:") || lock.resource.starts_with("file#"))
                {
                    continue;
                }
                if !filter_keys.is_empty() && !filter_keys.contains(&lock.resource) {
                    continue;
                }
                if queue.release_lock(&lock.resource, &owner, &lock.token)? {
                    released.push(lock.resource);
                }
            }
            Ok((json!({ "ok": true, "owner": owner, "released": released }), false))
        }
        "post_contract" => {
            let category = args
                .get("category")
                .and_then(Value::as_str)
                .unwrap_or("api");
            let title = args
                .get("title")
                .and_then(Value::as_str)
                .ok_or("post_contract requires 'title'")?;
            let summary = args
                .get("summary")
                .and_then(Value::as_str)
                .ok_or("post_contract requires 'summary'")?;
            let files: Vec<String> = extract_string_array(args, "files")
                .iter()
                .filter_map(|p| normalize_rel_path(cwd, p))
                .collect();
            let prag = crate::domain::interfaces::IPragmatismGuardEngine::evaluate_blackboard_contract(
                crate::core::pragmatism_guard_engine::shared_pragmatism_guard().as_ref(),
                bot_id, category, title, summary,
            );
            if prag.verdict.is_blocked() { return Err(format!("{}: {}", prag.code, prag.reason)); }
            let contract = blackboard.post_contract(bot_id, category, title, summary, files)?;
            Ok((json!({ "ok": true, "contract": contract }), false))
        }
        "resolve_contract" => {
            let target = args
                .get("title")
                .or_else(|| args.get("lawId"))
                .or_else(|| args.get("handoffId"))
                .and_then(Value::as_str)
                .ok_or("resolve_contract requires 'title' (or contract ID)")?;
            let resolution = args
                .get("summary")
                .or_else(|| args.get("reason"))
                .and_then(Value::as_str)
                .unwrap_or("Resolved");
            let contract = blackboard.resolve_contract(target, bot_id, resolution)?;
            Ok((json!({ "ok": true, "contract": contract }), false))
        }
        "read_blackboard" => {
            let snap = blackboard.snapshot();
            let open_blockers = snap
                .contracts
                .iter()
                .filter(|c| !c.resolved && c.category.eq_ignore_ascii_case("blocker"))
                .count();
            let unresolved = snap.contracts.iter().filter(|c| !c.resolved).count();
            let locks: Vec<Value> = queue
                .list_locks()
                .into_iter()
                .map(|l| {
                    json!({
                        "resource": l.resource,
                        "owner": l.owner,
                        "expiresAtMs": l.expires_at_ms
                    })
                })
                .collect();
            Ok((
                json!({
                    "blackboard": snap,
                    "unresolvedContracts": unresolved,
                    "openBlockers": open_blockers,
                    "activeLocks": locks
                }),
                false,
            ))
        }
        "handoff_job" => {
            let disp = dispatcher.ok_or("BotJobDispatcher is not attached to this engine")?;
            let target_bot = args
                .get("targetBotId")
                .and_then(Value::as_str)
                .ok_or("handoff_job requires 'targetBotId'")?;
            let title = args
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("Handoff coding task");
            let raw_prompt = args
                .get("prompt")
                .and_then(Value::as_str)
                .ok_or("handoff_job requires 'prompt'")?;
            let requires_gui = matches!(
                args.get("lane").and_then(Value::as_str).unwrap_or("headless"),
                "gui" | "computer_gui" | "computerGui"
            );
            let priority = args.get("priority").and_then(Value::as_i64).unwrap_or(5) as i32;
            let delegation_depth =
                args.get("delegationDepth").and_then(Value::as_u64).unwrap_or(1) as u32;
            let owned_files: Vec<String> = extract_string_array(args, "files")
                .iter()
                .filter_map(|p| normalize_rel_path(cwd, p))
                .collect();
            let depends_on = extract_string_array(args, "dependsOnJobIds");
            // G161–G162 & GEN-3 Executive Authority gate before enqueueing.
            let mission_id_opt = args.get("missionId").and_then(Value::as_str).map(str::to_string);
            let executive_lineage = match (autopilot, mission_id_opt.as_deref()) {
                (Some(ap), Some(mid)) => ap.check_handoff_job_executive_gate(mid)?,
                _ => None,
            };
            let structured_brief = disp.governor().admit_kanban_brief_handoff(
                crate::core::orchestration_governor::HandoffAdmissionRequest {
                    from_bot: bot_id,
                    target_bot,
                    title,
                    raw_prompt,
                    delegation_depth,
                    owned_files: &owned_files,
                    depends_on_job_ids: &depends_on,
                    current_live_jobs: disp.live_jobs_count(),
                },
            )?;
            let payload = BotJobPayload {
                bot_id: target_bot.to_string(),
                title: title.to_string(),
                prompt: structured_brief,
                thread_id: format!("bot:{target_bot}"),
                requires_gui,
                workspace_path: Some(cwd.to_string_lossy().into_owned()),
                tags: vec!["handoff".to_string(), "kanban-brief".to_string()],
                routine_id: None,
                repeat_interval_ms: None,
                handed_off_from_bot_id: Some(bot_id.to_string()),
                mission_id: mission_id_opt,
                delegation_depth,
                is_ceo_closeout: false,
                owned_files,
                depends_on_job_ids: depends_on,
                executive_lineage,
                ..Default::default()
            };
            let rec = disp.enqueue_bot_job(payload, priority, 0, 2, None)?;
            Ok((json!({ "ok": true, "job": rec }), false))
        }
        "governor_status" => {
            let disp = dispatcher.ok_or("BotJobDispatcher is not attached to this engine")?;
            let mut snap = disp.governor().snapshot();
            if let Some(obj) = snap.as_object_mut() {
                obj.insert(
                    "tenantStreams".to_string(),
                    disp.stream_guard().verify_all_streams(),
                );
            }
            Ok((snap, false))
        }
        "governor_sweep" => {
            let disp = dispatcher.ok_or("BotJobDispatcher is not attached to this engine")?;
            let report = disp
                .governor()
                .sweep_zombies_and_runaways(queue.as_ref(), blackboard.as_ref());
            let stale_reviews = disp.prune_stale_reviews();
            Ok((
                json!({
                    "ok": true,
                    "sweep": report,
                    "staleReviewsPruned": stale_reviews,
                }),
                false,
            ))
        }
        "kanban_status" => {
            let disp = dispatcher.ok_or("BotJobDispatcher is not attached to this engine")?;
            let bot_filter = args.get("botId").and_then(Value::as_str);
            let snap = disp.kanban_snapshot(bot_filter, 0, 50, disp.is_human_override_active());
            Ok((serde_json::to_value(snap).unwrap_or(Value::Null), false))
        }
        "move_card" => {
            let disp = dispatcher.ok_or("BotJobDispatcher is not attached to this engine")?;
            let job_id = args
                .get("jobId")
                .and_then(Value::as_str)
                .ok_or("move_card requires 'jobId'")?;
            let col_str = args
                .get("column")
                .and_then(Value::as_str)
                .ok_or("move_card requires 'column'")?;
            // G180: Enforce cross-tenant card ownership before mutating another bot's Kanban card.
            if let Some(job_rec) = queue.get_job(job_id) {
                if let Some(owner_bot) = job_rec.data.get("botId").and_then(Value::as_str) {
                    disp.stream_guard().assert_card_ownership(bot_id, owner_bot)?;
                }
            }
            let col = BotKanbanColumn::from_slug(col_str)
                .ok_or_else(|| format!("Invalid Kanban column '{col_str}'"))?;
            let moved = disp.move_kanban_card(job_id, col)?;
            Ok((json!({ "ok": true, "moved": moved, "jobId": job_id, "column": col }), false))
        }
        "mark_docs_synced" => {
            let summary = args
                .get("summary")
                .and_then(Value::as_str)
                .unwrap_or("Documentation & CHANGELOG synchronized");
            let lock = queue
                .acquire_lock(DOCS_SYNC_LOCK_RESOURCE, &owner, 30_000)?
                .ok_or("DOCS_SYNC_LOCK_BUSY: Another bot is currently synchronizing documentation.")?;
            let result = blackboard.mark_docs_synced(bot_id, summary);
            let _ = queue.release_lock(DOCS_SYNC_LOCK_RESOURCE, &lock.owner, &lock.token);
            let snap = result?;
            Ok((json!({ "ok": true, "blackboard": snap }), false))
        }
        "hire_bot" => {
            let ap = autopilot.ok_or("AutopilotOrchestrator is not attached to this engine")?;
            let name = args
                .get("name")
                .and_then(Value::as_str)
                .ok_or("hire_bot requires 'name'")?;
            let role = args
                .get("role")
                .and_then(Value::as_str)
                .ok_or("hire_bot requires 'role'")?;
            let tier = args
                .get("tier")
                .and_then(Value::as_str)
                .map(BotHierarchyTier::from_slug)
                .unwrap_or(BotHierarchyTier::Specialist);
            let skills = extract_string_array(args, "skills");
            let owned_files = extract_string_array(args, "files");
            let allow_gui_control = args
                .get("allowGui")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let mission_id = args
                .get("missionId")
                .and_then(Value::as_str)
                .map(str::to_string);
            let hired = ap.hire_bot(
                bot_id,
                HireBotRequest {
                    name: name.to_string(),
                    role: role.to_string(),
                    tier,
                    skills,
                    owned_files,
                    allow_gui_control,
                    mission_id,
                    workspace_path: Some(cwd.to_string_lossy().into_owned()),
                },
            )?;
            Ok((json!({ "ok": true, "bot": hired }), false))
        }
        "pm_handoff" => {
            let ap = autopilot.ok_or("AutopilotOrchestrator is not attached to this engine")?;
            let target_bot_id = args
                .get("targetBotId")
                .and_then(Value::as_str)
                .ok_or("pm_handoff requires 'targetBotId'")?
                .to_string();
            let title = args
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("PM Sovereign Handoff")
                .to_string();
            let prompt = args
                .get("prompt")
                .and_then(Value::as_str)
                .ok_or("pm_handoff requires 'prompt'")?
                .to_string();
            let owned_files = extract_string_array(args, "files");
            let non_goals = extract_string_array(args, "nonGoals");
            let acceptance_criteria = extract_string_array(args, "acceptanceCriteria");
            let max_context_tokens = args
                .get("maxContextTokens")
                .and_then(Value::as_u64)
                .map(|n| n as usize);
            let phase_id = args.get("phaseId").and_then(Value::as_str).map(str::to_string);
            let milestone_id = args.get("milestoneId").and_then(Value::as_str).map(str::to_string);
            let requires_gui = matches!(
                args.get("lane").and_then(Value::as_str).unwrap_or("headless"),
                "gui" | "computer_gui" | "computerGui"
            );
            let priority = args.get("priority").and_then(Value::as_i64).unwrap_or(5) as i32;
            let delegation_depth = args
                .get("delegationDepth")
                .and_then(Value::as_u64)
                .unwrap_or(1) as u32;
            let mission_id = args
                .get("missionId")
                .and_then(Value::as_str)
                .map(str::to_string);
            let job = ap.pm_handoff(
                bot_id,
                PmHandoffRequest {
                    target_bot_id,
                    title,
                    prompt,
                    owned_files,
                    non_goals,
                    acceptance_criteria,
                    max_context_tokens,
                    phase_id,
                    milestone_id,
                    requires_gui,
                    priority,
                    mission_id,
                    delegation_depth,
                    workspace_path: Some(cwd.to_string_lossy().into_owned()),
                },
            )?;
            Ok((json!({ "ok": true, "job": job }), false))
        }
        "raise_escalation" => {
            let ap = autopilot.ok_or("AutopilotOrchestrator is not attached to this engine")?;
            let mission_id = args
                .get("missionId")
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| ap.snapshot().active_mission_id)
                .unwrap_or_else(|| "standalone".to_string());
            let gate_kind = args
                .get("gateKind")
                .and_then(Value::as_str)
                .map(EscalationGateKind::from_slug)
                .unwrap_or(EscalationGateKind::AmbiguousRequirement);
            let title = args
                .get("title")
                .and_then(Value::as_str)
                .ok_or("raise_escalation requires 'title'")?;
            let detail = args
                .get("detail")
                .or_else(|| args.get("summary"))
                .and_then(Value::as_str)
                .ok_or("raise_escalation requires 'detail'")?;
            let suggested_action = args
                .get("suggestedAction")
                .and_then(Value::as_str)
                .map(str::to_string);
            let esc = ap.raise_escalation(
                &mission_id,
                bot_id,
                gate_kind,
                title,
                detail,
                suggested_action,
            )?;
            Ok((json!({ "ok": true, "escalation": esc }), false))
        }
        "docs_brief" => {
            let ap = autopilot.ok_or("AutopilotOrchestrator is not attached to this engine")?;
            let role = args
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or("Software Engineer");
            let skills = extract_string_array(args, "skills");
            let files = extract_string_array(args, "files");
            let brief = ap.docs_brief(role, &skills, &files);
            Ok((
                json!({
                    "ok": true,
                    "digest": brief.digest,
                    "requiredDocsCount": brief.required_docs_count,
                    "allowedZones": brief.allowed_zones,
                    "wikiChapters": brief.wiki_chapters,
                    "adrs": brief.adrs,
                    "playbooks": brief.playbooks,
                    "kbSymptoms": brief.kb_symptoms,
                    "constitutionalLaws": brief.constitutional_laws,
                    "postmortems": brief.postmortems,
                    "matchedDocs": brief.matched_docs,
                    "activeRoadmapItems": brief.active_roadmap_items,
                    "verificationCommands": brief.verification_commands,
                    "renderedMarkdown": brief.rendered_markdown
                }),
                false,
            ))
        }
        "ledger_status" => {
            let ap = autopilot.ok_or("AutopilotOrchestrator is not attached to this engine")?;
            let mission_id = args.get("missionId").and_then(Value::as_str);
            let snap = ap.ledger_snapshot(mission_id);
            Ok((serde_json::to_value(snap).unwrap_or(Value::Null), false))
        }
        "update_scope" => {
            let ap = autopilot.ok_or("AutopilotOrchestrator is not attached to this engine")?;
            let handoff_id = args
                .get("handoffId")
                .and_then(Value::as_str)
                .ok_or("update_scope requires 'handoffId'")?
                .to_string();
            let owned_files = extract_string_array(args, "files");
            let non_goals = extract_string_array(args, "nonGoals");
            let acceptance_criteria = extract_string_array(args, "acceptanceCriteria");
            let max_context_tokens = args
                .get("maxContextTokens")
                .and_then(Value::as_u64)
                .map(|n| n as usize);
            let reason = args
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("PM scope adjustment")
                .to_string();
            let updated = ap.update_handoff_scope(
                bot_id,
                UpdateHandoffScopeRequest {
                    handoff_id,
                    owned_files,
                    non_goals,
                    acceptance_criteria,
                    max_context_tokens,
                    reason,
                },
            )?;
            Ok((json!({ "ok": true, "entry": updated }), false))
        }
        "phase_status" | "plan_phases" | "update_milestone" | "verify_phase_gate" => {
            let ap = autopilot.ok_or("AutopilotOrchestrator is not attached to this engine")?;
            ap.dispatch_phase_coordinate_action(bot_id, action.as_str(), args)
        }
        "arbiter_status" | "arbiter_signoff" | "arbiter_request_remediation" => {
            let ap = autopilot.ok_or("AutopilotOrchestrator is not attached to this engine")?;
            ap.dispatch_arbiter_coordinate_action(bot_id, action.as_str(), args)
        }
        other => {
            if let Some(ap) = autopilot {
                if let Some(res) = ap.dispatch_executive_coordinate_action(bot_id, other, args) {
                    return res;
                }
            }
            Err(format!(
                "Unknown bot_coordinate action '{other}'. Expected claim_files | release_files | post_contract | read_blackboard | handoff_job | kanban_status | move_card | mark_docs_synced | hire_bot | pm_handoff | raise_escalation | docs_brief | ledger_status | update_scope | phase_status | plan_phases | update_milestone | verify_phase_gate | arbiter_status | arbiter_signoff | arbiter_request_remediation | executive_status | executive_audit | ceo_inspect_directives | ceo_deliberate | issue_executive_order | amend_executive_order | issue_commission | amend_commission | issue_mandate | pm_submit_operational_plan | ceo_review_operational_plan | submit_executive_assessment."
            ))
        }
    }
}

fn extract_string_array(args: &Map<String, Value>, key: &str) -> Vec<String> {
    args.get(key)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.to_string())
                .collect()
        })
        .unwrap_or_default()
}
