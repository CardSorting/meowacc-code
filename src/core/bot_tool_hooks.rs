// [LAYER: CORE]
//! `ToolRegistry` multi-bot coordination, fencing, and strict PM write-scope confinement hooks (`G13`, `G14`, `G16`, `G47`).

use crate::core::autopilot_orchestrator::AutopilotOrchestrator;
use crate::core::bot_coordinate_tool::{acquire_shell_resource_lock_guard, acquire_sorted_file_write_guard, dispatch_bot_coordinate_tool, extract_mutating_fs_paths, ScopedResourceLocksGuard};
use crate::core::bot_dispatcher::BotJobDispatcher;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::interfaces::{IBotContextPoolStore, IProjectContextBridge, IStorageDrManager, IStudioProjectStore, IWorkspaceBlackboard, IWorkspaceSnapshotCas};
use crate::domain::types::autopilot_types::EscalationGateKind;
use crate::domain::types::firewall_types::TitanVerdict;
use crate::domain::types::runtime::CancellationToken;
use crate::plumbing::docs_grounder::{inspect_shell_write_scope, is_path_within_scope};
use crate::plumbing::hash_and_math::lock_unpoison;
use crate::plumbing::titan_firewall::sha256_hex;
use serde_json::{Map, Value};
use std::path::Path;
use std::sync::{Arc, Mutex};

impl ToolRegistry {
    pub fn attach_blackboard(&self, blackboard: Arc<dyn IWorkspaceBlackboard>) {
        *lock_unpoison(&self.blackboard) = Some(blackboard);
    }

    /// Detaches the shared multi-bot blackboard from strictly private Direct Chat tool lanes
    /// so Direct Chat file mutations NEVER bleed into unrelated projects' shared blackboard.
    pub fn detach_blackboard(&self) {
        *lock_unpoison(&self.blackboard) = None;
    }

    pub fn attach_bot_dispatcher(&self, dispatcher: Arc<BotJobDispatcher>) {
        *lock_unpoison(&self.bot_dispatcher) = Some(dispatcher);
    }

    pub fn attach_autopilot(&self, autopilot: Arc<AutopilotOrchestrator>) {
        *lock_unpoison(&self.autopilot) = Some(autopilot);
    }

    pub fn attach_studio_projects(&self, projects: Arc<dyn IStudioProjectStore>) {
        *lock_unpoison(&self.studio_projects) = Some(projects);
    }

    pub fn attach_project_bridge(&self, bridge: Arc<dyn IProjectContextBridge>) {
        *lock_unpoison(&self.project_bridge) = Some(bridge);
    }

    pub fn attach_context_pool(&self, pool: Arc<dyn IBotContextPoolStore>) {
        *lock_unpoison(&self.context_pool) = Some(pool);
    }

    pub fn attach_storage_dr(&self, dr: Arc<dyn IStorageDrManager>) {
        *lock_unpoison(&self.storage_dr) = Some(dr);
    }

    pub fn attach_workspace_cas(&self, cas: Arc<Mutex<Box<dyn IWorkspaceSnapshotCas>>>) {
        *lock_unpoison(&self.workspace_cas) = Some(cas);
    }

    pub fn set_active_delegation_depth(&self, depth: u32) {
        self.active_delegation_depth
            .store(depth, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn active_delegation_depth(&self) -> u32 {
        self.active_delegation_depth
            .load(std::sync::atomic::Ordering::SeqCst)
    }

    /// `G47`: sets (or clears with `None`) the fail-closed PM write-scope whitelist for this engine fork.
    pub fn set_active_write_scope(&self, scope: Option<Vec<String>>) {
        *lock_unpoison(&self.active_write_scope) = scope;
    }

    pub fn active_write_scope(&self) -> Option<Vec<String>> {
        lock_unpoison(&self.active_write_scope).clone()
    }

    pub fn set_bot_owner_id(&self, bot_id: &str) {
        *lock_unpoison(&self.bot_owner_id) = bot_id.to_string();
    }

    pub fn bot_owner_id(&self) -> String {
        lock_unpoison(&self.bot_owner_id).clone()
    }

    /// `G76` + `G77`: Automatically rewinds a frozen rogue bot's current turn & escalates to human user.
    fn on_rogue_bot_frozen(&self, owner: &str, reason: &str) {
        self.agent_keychain
            .revoke_leases_for_bot(owner, &format!("Bot frozen by Titan: {reason}"));
        let mut rolled_count = 0usize;
        if let Ok(mut j) = self.journal.lock() {
            let res = j.rollback_turn(None);
            rolled_count = res.rolled_back_count;
            if rolled_count > 0 {
                self.titan_firewall.record_auto_rewind();
                self.titan_firewall.bump_workspace_epoch();
            }
        }
        if let Some(bb) = lock_unpoison(&self.blackboard).clone() {
            let _ = bb.post_contract(
                owner,
                "blocker",
                &format!("Sovereign Auditor Froze Rogue Bot '{owner}'"),
                &format!("Reason: {reason} | Auto-rewound {rolled_count} turn mutation(s)."),
                Vec::new(),
            );
        }
        if let Some(ap) = lock_unpoison(&self.autopilot).clone() {
            if let Some(mid) = ap.snapshot().active_mission_id {
                let ticket_hint = self
                    .titan_firewall
                    .latest_pending_bypass_for(owner)
                    .map(|t| {
                        format!(
                            "Confirm via firewall.approveBypass(ticketId=\"{}\", causeOfAction=\"...\") to allow once & unfreeze, or firewall.denyBypass(ticketId=\"{}\", causeOfAction=\"...\") to redirect.",
                            t.id, t.id
                        )
                    })
                    .unwrap_or_else(|| {
                        format!(
                            "Review audit log and call firewall.unfreezeBot(botId=\"{owner}\") only if safe."
                        )
                    });
                let _ = ap.raise_escalation(
                    &mid,
                    owner,
                    EscalationGateKind::ApprovalGate,
                    &format!("Sovereign Auditor Froze Rogue Bot '{owner}'"),
                    &format!(
                        "Agent '{owner}' triggered TITAN-FIREWALL freeze ({reason}). Auto-rewound {rolled_count} mutation(s)."
                    ),
                    Some(ticket_hint),
                );
            }
        }
    }

    /// `G86`: Escalates a non-freezing quarantined action to the human for 1-time bypass or denial
    /// so the bot never loops forever waiting for clearance, and writes a quarantine manifest if isolated.
    fn maybe_escalate_quarantine(&self, owner: &str, reason: &str, cwd: &Path) {
        if self.titan_firewall.is_bot_quarantined(owner).is_some() {
            self.agent_keychain
                .revoke_leases_for_bot(owner, &format!("Bot quarantined by Titan: {reason}"));
            let pol = self.titan_firewall.padded_rooms().ensure_policy(owner);
            let safe_alt = pol
                .safe_alternative_hint
                .as_deref()
                .unwrap_or("Review intent and release quarantine with explicit causeOfAction.");
            core_runtime().record_padded_room_quarantine_manifest(cwd, &pol, reason, safe_alt);
        }
        if let Some(ap) = lock_unpoison(&self.autopilot).clone() {
            if let Some(mid) = ap.snapshot().active_mission_id {
                let hint = self
                    .titan_firewall
                    .latest_pending_bypass_for(owner)
                    .map(|t| {
                        format!(
                            "Approve once via firewall.approveBypass(ticketId=\"{}\", causeOfAction=\"...\"), deny via firewall.denyBypass(ticketId=\"{}\", causeOfAction=\"...\"), or release padded-room quarantine via sandbox.releaseQuarantine(botId=\"{owner}\", causeOfAction=\"...\").",
                            t.id, t.id
                        )
                    })
                    .unwrap_or_else(|| {
                        format!(
                            "Bot '{owner}' is isolated in its padded-room quarantine cell. Review via sandbox.inspect(botId=\"{owner}\") and call sandbox.releaseQuarantine(botId=\"{owner}\", causeOfAction=\"...\") only when safe."
                        )
                    });
                let _ = ap.raise_escalation(
                    &mid,
                    owner,
                    EscalationGateKind::ApprovalGate,
                    &format!("TITAN-FIREWALL Quarantine / Confirmation Needed ({owner})"),
                    reason,
                    Some(hint),
                );
            }
        }
    }

    /// `G69`–`G71`, `G76`, `G77`: Inline Zero-Trust TITAN-FIREWALL gate for shell commands with single-use HMAC clearance.
    pub(crate) fn enforce_titan_shell_firewall(&self, command: &str, cwd: &Path) -> Result<(), String> {
        let owner = self.bot_owner_id();
        let was_frozen = self.titan_firewall.is_bot_frozen(&owner).is_some();
        let was_quarantined = self.titan_firewall.is_bot_quarantined(&owner).is_some();
        match self.titan_firewall.inspect_shell_command(&owner, command) {
            Ok(token) => {
                let target_sha = sha256_hex(command.as_bytes());
                self.titan_firewall
                    .verify_and_consume_nonce(&token, &owner, "EXECUTE_BASH", &target_sha)
            }
            Err((verdict, cat, reason)) => {
                if !was_frozen && self.titan_firewall.is_bot_frozen(&owner).is_some() {
                    self.on_rogue_bot_frozen(&owner, &reason);
                } else {
                    if !was_quarantined && self.titan_firewall.is_bot_quarantined(&owner).is_some() {
                        if let Ok(mut j) = self.journal.lock() {
                            let res = j.rollback_turn(None);
                            if res.rolled_back_count > 0 {
                                self.titan_firewall.record_auto_rewind();
                                self.titan_firewall.bump_workspace_epoch();
                            }
                        }
                    }
                    if verdict == TitanVerdict::Quarantine
                        || self.titan_firewall.is_bot_quarantined(&owner).is_some()
                    {
                        self.maybe_escalate_quarantine(&owner, &reason, cwd);
                    }
                    if let Some(bb) = lock_unpoison(&self.blackboard).clone() {
                        let _ = bb.post_contract(
                            &owner,
                            "blocker",
                            &format!("TITAN-FIREWALL {verdict:?} ({cat:?})"),
                            &reason,
                            Vec::new(),
                        );
                    }
                }
                let code = match verdict {
                    TitanVerdict::Block => "TITAN_FIREWALL_BLOCKED",
                    TitanVerdict::Quarantine => "TITAN_FIREWALL_QUARANTINED",
                    TitanVerdict::Allow => "TITAN_FIREWALL_ALLOW",
                };
                Err(format!("{code}: {reason}"))
            }
        }
    }

    /// `G69`–`G71`, `G75`–`G77`: Inline Zero-Trust TITAN-FIREWALL prod/DB, privacy, quota, AST anti-cheat & injection gate for mutating FS tools.
    pub(crate) fn enforce_titan_fs_firewall(
        &self,
        tool_name: &str,
        args: &Map<String, Value>,
        cwd: &Path,
    ) -> Result<(), String> {
        let owner = self.bot_owner_id();
        let was_frozen = self.titan_firewall.is_bot_frozen(&owner).is_some();
        let was_quarantined = self.titan_firewall.is_bot_quarantined(&owner).is_some();
        let path = args
            .get("path")
            .or_else(|| args.get("filePath"))
            .or_else(|| args.get("file_path"))
            .or_else(|| args.get("targetFile"))
            .or_else(|| args.get("from"))
            .or_else(|| args.get("source"))
            .and_then(Value::as_str)
            .unwrap_or("patch");
        let content = args
            .get("content")
            .or_else(|| args.get("newText"))
            .or_else(|| args.get("replacement"))
            .or_else(|| args.get("diff"))
            .or_else(|| args.get("patch"))
            .and_then(Value::as_str);

        let inspect_res = if let Some(body) = content {
            let target_sha = sha256_hex(format!("{path}\n{body}").as_bytes());
            self.titan_firewall
                .inspect_code_mutation(&owner, tool_name, path, body)
                .map(|tok| (tok, target_sha))
        } else if matches!(tool_name, "delete_file" | "move_file" | "batch_replace_regex") {
            let target_sha = sha256_hex(format!("{tool_name}:{path}").as_bytes());
            self.titan_firewall
                .inspect_fs_target_path(&owner, tool_name, path)
                .map(|tok| (tok, target_sha))
        } else {
            return Ok(());
        };

        match inspect_res {
            Ok((token, target_sha)) => self
                .titan_firewall
                .verify_and_consume_nonce(&token, &owner, tool_name, &target_sha),
            Err((verdict, cat, reason)) => {
                if !was_frozen && self.titan_firewall.is_bot_frozen(&owner).is_some() {
                    self.on_rogue_bot_frozen(&owner, &reason);
                } else {
                    if !was_quarantined && self.titan_firewall.is_bot_quarantined(&owner).is_some() {
                        if let Ok(mut j) = self.journal.lock() {
                            let res = j.rollback_turn(None);
                            if res.rolled_back_count > 0 {
                                self.titan_firewall.record_auto_rewind();
                                self.titan_firewall.bump_workspace_epoch();
                            }
                        }
                    }
                    if verdict == TitanVerdict::Quarantine
                        || self.titan_firewall.is_bot_quarantined(&owner).is_some()
                    {
                        self.maybe_escalate_quarantine(&owner, &reason, cwd);
                    }
                    if let Some(bb) = lock_unpoison(&self.blackboard).clone() {
                        let _ = bb.post_contract(
                            &owner,
                            "blocker",
                            &format!("TITAN-FIREWALL {verdict:?} ({cat:?})"),
                            &reason,
                            vec![path.to_string()],
                        );
                    }
                }
                let code = match verdict {
                    TitanVerdict::Block => "TITAN_FIREWALL_BLOCKED",
                    TitanVerdict::Quarantine => "TITAN_FIREWALL_QUARANTINED",
                    TitanVerdict::Allow => "TITAN_FIREWALL_ALLOW",
                };
                Err(format!("{code}: {reason}"))
            }
        }
    }

    /// Inline Titan v2 gate for `computer_use`, `browser_use`, and `spatial_interact` surfaces.
    pub(crate) fn enforce_titan_interactive_firewall(
        &self,
        tool_name: &str,
        args: &Map<String, Value>,
        cwd: &Path,
    ) -> Result<(), String> {
        let owner = self.bot_owner_id();
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("interact");
        let target_desc = [
            args.get("app").and_then(Value::as_str),
            args.get("window").and_then(Value::as_str),
            args.get("title").and_then(Value::as_str),
            args.get("label").and_then(Value::as_str),
            args.get("selector").and_then(Value::as_str),
            args.get("target").and_then(Value::as_str),
            args.get("url").and_then(Value::as_str),
            args.get("description").and_then(Value::as_str),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
        let payload = args
            .get("text")
            .or_else(|| args.get("value"))
            .or_else(|| args.get("keys"))
            .or_else(|| args.get("script"))
            .and_then(Value::as_str);

        let was_quarantined = self.titan_firewall.is_bot_quarantined(&owner).is_some();
        match self.titan_firewall.inspect_interactive_action(
            &owner,
            tool_name,
            action,
            &target_desc,
            payload,
        ) {
            Ok(token) => {
                let target_sha = sha256_hex(
                    format!("{tool_name}:{action}:{target_desc}:{}", payload.unwrap_or(""))
                        .as_bytes(),
                );
                let action_label = format!("INTERACTIVE_{}", tool_name.to_ascii_uppercase());
                self.titan_firewall
                    .verify_and_consume_nonce(&token, &owner, &action_label, &target_sha)
            }
            Err((verdict, cat, reason)) => {
                if (!was_quarantined && self.titan_firewall.is_bot_quarantined(&owner).is_some())
                    || verdict == TitanVerdict::Quarantine
                {
                    self.maybe_escalate_quarantine(&owner, &reason, cwd);
                }
                if let Some(bb) = lock_unpoison(&self.blackboard).clone() {
                    let _ = bb.post_contract(
                        &owner,
                        "blocker",
                        &format!("TITAN-FIREWALL {verdict:?} ({cat:?})"),
                        &reason,
                        Vec::new(),
                    );
                }
                let code = match verdict {
                    TitanVerdict::Block => "TITAN_FIREWALL_BLOCKED",
                    TitanVerdict::Quarantine => "TITAN_FIREWALL_QUARANTINED",
                    TitanVerdict::Allow => "TITAN_FIREWALL_ALLOW",
                };
                Err(format!("{code}: {reason}"))
            }
        }
    }

    /// `G14` + `G61`: enforces Repo-Only Docs law, PM shell write-scope confinement, then build/VCS locks.
    pub(crate) async fn acquire_bot_shell_guard(
        &self,
        command: &str,
        cmd_cwd: &Path,
        cancel_token: Option<&CancellationToken>,
    ) -> Result<Option<ScopedResourceLocksGuard>, String> {
        if let Some(offender) = crate::plumbing::bot_coordination::find_forbidden_coordination_doc_shell_write(command) {
            if !is_existing_heav3ns_harness_doc(cmd_cwd, &offender) {
                let _ = crate::domain::interfaces::IPragmatismGuardEngine::evaluate_internal_doc_path(
                    crate::core::pragmatism_guard_engine::shared_pragmatism_guard().as_ref(),
                    &self.bot_owner_id(),
                    &offender,
                );
                return Err(format!(
                    "INTERNAL_DOC_DUMP_BLOCKED: Refusing to write internal coordination/harness doc '{offender}' into the target repository via shell. Keep coordination, mission, executive, arbiter, and pressure-cooker records inside internal runtime tools only; only create docs strictly about the target repository."
                ));
            }
        }
        // G61: Fail closed if a scope-confined specialist attempts to mutate out-of-scope files via shell.
        if let Some(allowed) = self.active_write_scope() {
            if !allowed.is_empty() {
                if let Err(offender) = inspect_shell_write_scope(command, &allowed) {
                    let owner = self.bot_owner_id();
                    if let Some(ap) = lock_unpoison(&self.autopilot).clone() {
                        ap.record_scope_violation(&owner, &offender);
                    }
                    return Err(format!(
                        "PM_SCOPE_VIOLATION: Bot '{owner}' is strictly confined to [{}] and cannot mutate '{offender}' via shell command. Ask PM to call bot_coordinate(update_scope).",
                        allowed.join(", ")
                    ));
                }
            }
        }
        let maybe_queue = lock_unpoison(&self.job_queue).clone();
        let Some(q) = maybe_queue else {
            return Ok(None);
        };
        let owner = self.bot_owner_id();
        acquire_shell_resource_lock_guard(&q, &owner, command, cmd_cwd, cancel_token).await
    }

    /// `G13` + `G47`: fail-closed PM write-scope confinement followed by sorted file write guards.
    pub(crate) fn acquire_bot_file_guard(
        &self,
        tool_name: &str,
        args: &Map<String, Value>,
        cwd: &Path,
    ) -> Result<(Vec<String>, Option<ScopedResourceLocksGuard>), String> {
        let paths = extract_mutating_fs_paths(tool_name, args, cwd);
        if paths.is_empty() {
            return Ok((paths, None));
        }
        // Fail-closed Repo-Only Docs Law: block bots from dumping internal coordination/harness docs into target repos.
        for rel in &paths {
            if !is_existing_heav3ns_harness_doc(cwd, rel) {
                let doc_dec = crate::domain::interfaces::IPragmatismGuardEngine::evaluate_internal_doc_path(
                    crate::core::pragmatism_guard_engine::shared_pragmatism_guard().as_ref(),
                    &self.bot_owner_id(),
                    rel,
                );
                if doc_dec.verdict.is_blocked() {
                    return Err(format!(
                        "INTERNAL_DOC_DUMP_BLOCKED: Refusing to write internal coordination/harness doc '{rel}' via '{tool_name}'. Keep coordination, mission, executive, arbiter, and pressure-cooker records inside internal runtime tools (`bot_coordinate` / Blackboard / external runtime dir). Only create docs strictly about the target repository."
                    ));
                }
            }
        }
        // G47: Hard write-scope enforcement — fail closed BEFORE touching disk or locks!
        if let Some(allowed) = self.active_write_scope() {
            if !allowed.is_empty() {
                let owner = self.bot_owner_id();
                for rel in &paths {
                    if !is_path_within_scope(rel, &allowed) {
                        if let Some(ap) = lock_unpoison(&self.autopilot).clone() {
                            ap.record_scope_violation(&owner, rel);
                        }
                        return Err(format!(
                            "PM_SCOPE_VIOLATION: Bot '{owner}' is strictly confined to [{}] and cannot mutate '{rel}' via '{tool_name}'. Ask PM to call bot_coordinate(update_scope) or hand off to the owning specialist.",
                            allowed.join(", ")
                        ));
                    }
                }
            }
        }
        let maybe_queue = lock_unpoison(&self.job_queue).clone();
        let guard = match maybe_queue {
            Some(q) => Some(acquire_sorted_file_write_guard(&q, &self.bot_owner_id(), &paths)?),
            None => None,
        };
        Ok((paths, guard))
    }

    /// `G15`/`G16`: records successful mutations onto the shared blackboard.
    pub(crate) fn record_bot_mutations(&self, tool_name: &str, paths: &[String]) {
        if paths.is_empty() {
            return;
        }
        let maybe_bb = lock_unpoison(&self.blackboard).clone();
        if let Some(bb) = maybe_bb {
            let owner = self.bot_owner_id();
            if paths.len() == 1 {
                let rel = &paths[0];
                let _ = bb.record_mutation(&owner, rel, tool_name, &format!("{tool_name} updated {rel}"));
            } else {
                let batch: Vec<(String, String, String)> = paths
                    .iter()
                    .map(|rel| (rel.clone(), tool_name.to_string(), format!("{tool_name} updated {rel}")))
                    .collect();
                let _ = bb.record_mutations_batch(&owner, &batch);
            }
        }
    }

    pub(crate) fn dispatch_bot_coordinate(
        &self,
        args: &Map<String, Value>,
        cwd: &Path,
    ) -> Result<(Value, bool), String> {
        let owner = self.bot_owner_id();
        if let Some(reason) = self.titan_firewall.is_bot_frozen(&owner) {
            return Err(format!(
                "TITAN_BOT_FROZEN: Agent '{owner}' is frozen by Sovereign Auditor ({reason}) and cannot dispatch coordination actions."
            ));
        }
        if let Err((_v, _cat, reason)) = self
            .titan_firewall
            .padded_rooms()
            .check_capability(&owner, "delegation")
        {
            return Err(reason);
        }
        let maybe_queue = lock_unpoison(&self.job_queue).clone();
        let q = maybe_queue.unwrap_or_else(|| core_runtime().create_in_memory_job_queue());
        let maybe_bb = lock_unpoison(&self.blackboard).clone();
        let bb = maybe_bb.unwrap_or_else(|| core_runtime().open_workspace_blackboard(cwd, None));
        let disp = lock_unpoison(&self.bot_dispatcher).clone();
        let ap = lock_unpoison(&self.autopilot).clone();
        let mut effective_args = args.clone();
        let server_next_depth = self.active_delegation_depth().saturating_add(1);
        let arg_depth = args
            .get("delegationDepth")
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32;
        effective_args.insert(
            "delegationDepth".to_string(),
            Value::from(server_next_depth.max(arg_depth)),
        );
        // G99: Inject authoritative server-side workspace_epoch (overwriting any spoofed client field).
        effective_args.insert(
            "_workspaceEpoch".to_string(),
            Value::from(self.titan_firewall.workspace_epoch()),
        );
        let action_slug = effective_args
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let mission_id = effective_args.get("missionId").and_then(Value::as_str);
        if action_slug == "arbiter_triangulation_brief" {
            return self.execute_arbiter_triangulation_brief(mission_id);
        }
        if action_slug == "arbiter_run_preflight" {
            return self.execute_arbiter_run_preflight(mission_id, cwd);
        }
        if let Some(res) = self.try_dispatch_sovereign_vault_action(&action_slug, &effective_args, cwd) {
            return res;
        }
        if let Some(res) =
            self.try_dispatch_looping_engineer_action(&action_slug, &effective_args, cwd)
        {
            return res;
        }
        // Pre-enqueue Anti-Duplicate / Anti-Triple Work Gate for Studio Project handoffs:
        // blocks duplicate or racing sibling jobs BEFORE enqueueing into BroccoliJobQueue!
        if matches!(action_slug.as_str(), "handoff_job" | "pm_handoff") {
            let eff_mid = mission_id.map(str::to_string).or_else(|| ap.as_ref().and_then(|a| a.snapshot().active_mission_id));
            if let (Some(mid), Some(sp), Some(br)) = (
                eff_mid.as_deref(),
                lock_unpoison(&self.studio_projects).clone(),
                lock_unpoison(&self.project_bridge).clone(),
            ) {
                if let Some(proj) = sp.find_project_by_mission_id(mid) {
                    let h_title = effective_args.get("title").and_then(Value::as_str).unwrap_or("");
                    let h_files: Vec<String> = effective_args
                        .get("files")
                        .and_then(Value::as_array)
                        .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect())
                        .unwrap_or_default();
                    if let Some(conflict) = br.peek_or_record_handoff_dedup(&proj.id, &owner, h_title, &h_files) {
                        use crate::domain::types::context_bridge_types::WorkClaimDisposition;
                        return match conflict {
                            WorkClaimDisposition::AlreadyCompleted(prev) => Ok((serde_json::json!({
                                "ok": true, "deduplicated": true, "reason": "ALREADY_COMPLETED",
                                "canonicalRecordId": prev.id, "ownerBotId": prev.owner_bot_id,
                                "finality": prev.finality.as_str(), "artifacts": prev.artifacts, "summary": prev.summary
                            }), false)),
                            WorkClaimDisposition::AlreadyInProgress(prev) => Ok((serde_json::json!({
                                "ok": true, "deduplicated": true, "reason": "ALREADY_IN_PROGRESS",
                                "ownerBotId": prev.owner_bot_id, "title": prev.title, "artifacts": prev.artifacts
                            }), false)),
                            WorkClaimDisposition::Claimed(_) => unreachable!(),
                        };
                    }
                }
            }
        }
        dispatch_bot_coordinate_tool(
            &effective_args,
            &self.bot_owner_id(),
            cwd,
            &q,
            &bb,
            disp.as_ref(),
            ap.as_ref(),
        )
    }
}

/// Returns `true` only when editing an already-existing harness document inside the
/// `heav3ns-micro` repository itself (never allows dumping internal coordination docs
/// into external target repositories, nor creating brand-new harness docs anywhere).
fn is_existing_heav3ns_harness_doc(cwd: &Path, rel: &str) -> bool {
    let cargo = cwd.join("Cargo.toml");
    let is_self_repo = std::fs::read_to_string(cargo)
        .is_ok_and(|s| s.contains("name = \"heav3ns-micro\""));
    if !is_self_repo {
        return false;
    }
    let clean = rel.trim().trim_start_matches("./");
    if clean.contains("..") {
        return false;
    }
    cwd.join(clean).is_file()
}
