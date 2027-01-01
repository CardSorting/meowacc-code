// [LAYER: CORE]
//! Focused built-in tool handlers extracted from `tool_builtin_dispatch` for low cyclomatic complexity
//! and clear single-responsibility separation across shell, memory, audits, queues, and FS/keychain ops.

use crate::core::hygiene_scheduler::dispatch_workspace_hygiene_tool;
use crate::core::joy_tools::{dispatch_meow_joy_tool, dispatch_spider_check_tool};
use crate::core::queue_orchestrator::dispatch_queue_control_action;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::types::runtime::{CancellationToken, ExecutionPosture};
use crate::domain::types::workspace_hygiene::HygieneSchedulePolicy;
use crate::plumbing::hash_and_math::lock_unpoison;
use crate::plumbing::secret_redactor::SafetyPolicy;
use serde_json::{json, Map, Value};
use std::path::Path;
use std::sync::Arc;

impl ToolRegistry {
    pub(crate) async fn dispatch_run_command_builtin(
        &self,
        args: &Map<String, Value>,
        cwd: &Path,
        posture: ExecutionPosture,
        cancel_token: Option<&CancellationToken>,
    ) -> Result<(Value, bool), String> {
        let cmd_str = args
            .get("command")
            .and_then(|v| v.as_str())
            .ok_or("Missing 'command'")?;
        self.enforce_titan_shell_firewall(cmd_str, cwd)?;
        SafetyPolicy::check_command(cmd_str)?;
        let advisory = SafetyPolicy::detect_heredoc_file_redirection(cmd_str)
            .or_else(|| SafetyPolicy::detect_terminal_file_read(cmd_str));
        let cmd_cwd = args
            .get("cwd")
            .and_then(|v| v.as_str())
            .map(|s| core_runtime().resolve_workspace_path(cwd, s))
            .unwrap_or_else(|| cwd.to_path_buf());
        let (Ok(cr), Ok(cc)) = (cwd.canonicalize(), cmd_cwd.canonicalize()) else {
            return Err(format!("Invalid cwd '{}'", cmd_cwd.display()));
        };
        if !cc.starts_with(&cr) {
            return Err(format!(
                "Command cwd '{}' escapes workspace root",
                cmd_cwd.display()
            ));
        }
        let timeout_ms = args
            .get("timeoutMs")
            .and_then(|v| v.as_u64())
            .unwrap_or(30_000)
            .clamp(100, 300_000);
        let _shell_lock_guard = self
            .acquire_bot_shell_guard(cmd_str, &cmd_cwd, cancel_token)
            .await?;
        let owner = self.bot_owner_id();
        let padded_policy = self
            .titan_firewall
            .padded_rooms()
            .effective_policy_for_posture(&owner, posture);
        // Optional blind host-side secret injection (`secretRefs: {"API_KEY": "kch://env/API_KEY"}`).
        let mut injected_env: Vec<(String, String)> = Vec::new();
        if let Some(refs_obj) = args.get("secretRefs").and_then(Value::as_object) {
            let sess_id = format!("bot:{owner}");
            for (env_name, handle_val) in refs_obj {
                let Some(handle) = handle_val.as_str() else {
                    continue;
                };
                let plain_z = self
                    .agent_keychain
                    .materialize_for_host(handle, &owner, &sess_id, "env")?;
                injected_env.push((env_name.clone(), plain_z.as_str_lossy().into_owned()));
            }
        }
        let exec_res = core_runtime()
            .execute_shell_command_in_padded_room_with_secrets(
                cmd_str,
                cwd,
                &cmd_cwd,
                timeout_ms,
                &padded_policy,
                &injected_env,
                cancel_token,
            )
            .await;
        for (_, mut v) in injected_env {
            let mut raw = v.into_bytes();
            crate::plumbing::secret_envelope::zeroize_bytes(&mut raw);
            v = String::new();
            let _ = v;
        }
        let (mut out, denied) = exec_res?;
        if let Some(obj) = out.as_object_mut() {
            for field in ["stdout", "stderr"] {
                if let Some(s) = obj.get(field).and_then(Value::as_str) {
                    let scrubbed = self.agent_keychain.scrub_output_text_with_pii(s);
                    if scrubbed != s {
                        obj.insert(field.to_string(), Value::String(scrubbed));
                    }
                }
            }
        }
        if let (Some(adv), Some(obj)) = (advisory, out.as_object_mut()) {
            obj.insert("shellGuardAdvisory".to_string(), Value::String(adv));
        }
        Ok((out, denied))
    }

    pub(crate) fn dispatch_memory_or_spill_builtin(
        &self,
        canonical: &str,
        args: &Map<String, Value>,
    ) -> Result<(Value, bool), String> {
        match canonical {
            "rollback_last_mutation" => {
                let all_turn = args.get("allInCurrentTurn").and_then(|v| v.as_bool()).unwrap_or(false);
                let force = args.get("force").and_then(|v| v.as_bool()).unwrap_or(false);
                let redo = args.get("redo").and_then(|v| v.as_bool()).unwrap_or(false);
                let mut journal = self.journal.lock().map_err(|_| "Journal lock poisoned")?;
                let res = if redo {
                    journal.redo_last()
                } else if all_turn {
                    journal.rollback_turn(None)
                } else {
                    journal.rollback_last_checked(force)
                };
                if res.rolled_back_count > 0 {
                    self.titan_firewall.bump_workspace_epoch();
                }
                if let Ok(mut c) = self.cache.lock() { c.clear(); }
                if let Ok(mut rt) = self.read_tracker.lock() { rt.reset_stamps(); }
                Ok((serde_json::to_value(res).unwrap_or(Value::Null), false))
            }
            "save_memory" => {
                let key = args.get("key").and_then(|v| v.as_str()).ok_or("Missing 'key'")?;
                let value = args.get("value").and_then(|v| v.as_str()).ok_or("Missing 'value'")?;
                let category = args.get("category").and_then(|v| v.as_str()).unwrap_or("fact");
                let mut threats = SafetyPolicy::scan_for_threats(value, "all");
                threats.extend(SafetyPolicy::scan_for_threats(key, "all"));
                threats.extend(SafetyPolicy::scan_for_threats(category, "all"));
                if !threats.is_empty() {
                    return Err(format!("Blocked memory write containing security threats: {threats:?}"));
                }
                let owner = self.bot_owner_id();
                let (vaulted_value, _) = self
                    .agent_keychain
                    .vault_pasted_secrets(value, &owner, &format!("bot:{owner}"));
                let safe_value = self.agent_keychain.scrub_output_text_with_pii(&vaulted_value);
                let mut mem = self.memory_store.lock().map_err(|_| "Memory lock poisoned")?;
                let entry = mem.save_memory(key, &safe_value, category);
                Ok((json!({ "success": true, "entry": entry }), false))
            }
            "search_memory" => {
                let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
                let mem = self.memory_store.lock().map_err(|_| "Memory lock poisoned")?;
                let mut results = mem.search_memories(query);
                drop(mem);
                for entry in &mut results {
                    entry.value = self.agent_keychain.scrub_output_text_with_pii(&entry.value);
                }
                Ok((json!({ "count": results.len(), "memories": results }), false))
            }
            "retrieve_spill_content" => {
                let spill_id = args.get("spillId").and_then(|v| v.as_str()).ok_or("Missing 'spillId'")?;
                let start_line = args.get("startLine").and_then(|v| v.as_u64()).unwrap_or(1) as usize;
                let end_line = args.get("endLine").and_then(|v| v.as_u64()).map(|v| v as usize);
                let gov = self.governor.lock().map_err(|_| "Governor lock poisoned")?;
                match gov.retrieve_spill(spill_id, start_line, end_line) {
                    Some(mut v) => {
                        if let Some(obj) = v.as_object_mut() {
                            if let Some(s) = obj.get("content").and_then(Value::as_str) {
                                let scrubbed = self.agent_keychain.scrub_output_text_with_pii(s);
                                if scrubbed != s {
                                    obj.insert("content".to_string(), Value::String(scrubbed));
                                    obj.insert("secretReflectionsScrubbed".to_string(), json!(true));
                                }
                            }
                        }
                        Ok((v, false))
                    }
                    None => Err(format!("Spill ID '{spill_id}' not found or expired")),
                }
            }
            other => Err(format!("Unexpected memory/spill builtin '{other}'")),
        }
    }

    pub(crate) async fn dispatch_audit_or_joy_builtin(
        &self,
        canonical: &str,
        args: &Map<String, Value>,
        cwd: &Path,
    ) -> Result<(Value, bool), String> {
        let op_args = args.clone();
        let op_cwd = cwd.to_path_buf();
        match canonical {
            "heav3ns_pass" => tokio::task::spawn_blocking(move || {
                crate::core::heav3ns_pass_tool::dispatch_heav3ns_pass_tool(&Value::Object(op_args), &op_cwd)
            })
            .await
            .map_err(|e| format!("heav3ns_pass task join error: {e}"))?,
            "editorial_audit" => {
                let bridge = lock_unpoison(&self.project_bridge).clone();
                let scope_key = lock_unpoison(&self.context_scope_key).clone();
                tokio::task::spawn_blocking(move || {
                    crate::core::editorial_audit_tool::dispatch_editorial_audit_tool_with_bridge(
                        &Value::Object(op_args),
                        &op_cwd,
                        bridge.as_ref(),
                        Some(&scope_key),
                    )
                })
                .await
                .map_err(|e| format!("editorial_audit task join error: {e}"))?
            }
            "game_asset_audit" => {
                let bridge = lock_unpoison(&self.project_bridge).clone();
                let scope_key = lock_unpoison(&self.context_scope_key).clone();
                tokio::task::spawn_blocking(move || {
                    crate::core::game_assets::dispatch_game_asset_tool_with_bridge(
                        &Value::Object(op_args),
                        &op_cwd,
                        bridge.as_ref(),
                        Some(&scope_key),
                    )
                })
                .await
                .map_err(|e| format!("game_asset_audit task join error: {e}"))?
            }
            "game_director_audit" => {
                let bridge = lock_unpoison(&self.project_bridge).clone();
                let scope_key = lock_unpoison(&self.context_scope_key).clone();
                tokio::task::spawn_blocking(move || {
                    crate::core::game_director::dispatch_game_director_tool_with_bridge(
                        &Value::Object(op_args),
                        &op_cwd,
                        bridge.as_ref(),
                        Some(&scope_key),
                    )
                })
                .await
                .map_err(|e| format!("game_director_audit task join error: {e}"))?
            }
            "workspace_hygiene" => tokio::task::spawn_blocking(move || {
                let sweeper = core_runtime().create_hygiene_sweeper();
                let policy = HygieneSchedulePolicy::default();
                dispatch_workspace_hygiene_tool(&op_args, &op_cwd, sweeper.as_ref(), &policy)
            })
            .await
            .map_err(|e| format!("Hygiene task join error: {e}"))?,
            "spider_check" => {
                let joy = self.joy_engine();
                tokio::task::spawn_blocking(move || {
                    dispatch_spider_check_tool(&op_args, &op_cwd, joy.as_ref())
                })
                .await
                .map_err(|e| format!("spider_check task join error: {e}"))?
            }
            "meow_joy" => {
                let joy = self.joy_engine();
                let is_mutating_heal = op_args
                    .get("action")
                    .and_then(Value::as_str)
                    .is_some_and(|a| a.eq_ignore_ascii_case("heal"))
                    && !op_args.get("dryRun").and_then(Value::as_bool).unwrap_or(true);
                let res = tokio::task::spawn_blocking(move || {
                    dispatch_meow_joy_tool(&op_args, &op_cwd, joy.as_ref())
                })
                .await
                .map_err(|e| format!("meow_joy task join error: {e}"))??;
                if is_mutating_heal {
                    self.titan_firewall.bump_workspace_epoch();
                    if let Ok(mut c) = self.cache.lock() { c.clear(); }
                    if let Ok(mut rt) = self.read_tracker.lock() { rt.reset_stamps(); }
                }
                Ok(res)
            }
            other => Err(format!("Unexpected audit/joy builtin '{other}'")),
        }
    }

    pub(crate) fn dispatch_queue_control_builtin(
        &self,
        args: &Map<String, Value>,
        cwd: &Path,
    ) -> Result<(Value, bool), String> {
        let act = args
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("overview")
            .trim()
            .to_ascii_lowercase();
        if act.starts_with("work_") {
            let disp = lock_unpoison(&self.bot_dispatcher).clone();
            let val = match act.as_str() {
                "work_pools" => {
                    let max_llm = disp.as_ref().map(|d| d.headless_concurrency().snapshot().max_limit).unwrap_or(8);
                    json!({
                        "pools": core_runtime().create_worker_pool_discovery(cwd, max_llm).discover_worker_pools(),
                        "headlessConcurrency": disp.as_ref().map(|d| d.headless_concurrency().snapshot())
                    })
                }
                "work_concurrency" => json!(disp.as_ref().map(|d| d.headless_concurrency().snapshot())),
                "work_batches" => json!({
                    "batchIds": disp.as_ref().and_then(|d| d.work_coordinator()).map(|p| p.list_batch_ids()).unwrap_or_default()
                }),
                "work_reconcile" => {
                    let bid = args.get("batchId").and_then(Value::as_str).unwrap_or("");
                    let coord = disp.as_ref().and_then(|d| d.work_coordinator()).ok_or("WorkDagCoordinator unavailable")?;
                    serde_json::to_value(coord.reconcile_batch(bid)?).unwrap_or(json!({}))
                }
                "work_events" => {
                    let bid = args.get("batchId").and_then(Value::as_str).unwrap_or("");
                    let since = args.get("sinceSeq").and_then(Value::as_u64).unwrap_or(0);
                    let coord = disp.as_ref().and_then(|d| d.work_coordinator()).ok_or("WorkDagCoordinator unavailable")?;
                    json!({
                        "verification": coord.verify_audit_chain(bid)?,
                        "events": coord.audit_events_since(bid, since)?
                    })
                }
                other => return Err(format!("Unknown work coordination queue_control action '{other}'")),
            };
            return Ok((val, false));
        }
        let q = lock_unpoison(&self.job_queue)
            .clone()
            .unwrap_or_else(|| core_runtime().create_in_memory_job_queue());
        let (val, _) = dispatch_queue_control_action(q.as_ref(), args)?;
        Ok((val, false))
    }

    fn try_blind_keychain_env_view(
        &self,
        args: &Map<String, Value>,
        cwd: &Path,
    ) -> Option<Result<(Value, bool), String>> {
        let raw_path = args.get("path").and_then(Value::as_str)?;
        if !crate::plumbing::secret_envelope::is_secret_env_path(raw_path) {
            return None;
        }
        let resolved = core_runtime().resolve_workspace_path(cwd, raw_path);
        let (Ok(cr), Ok(cc)) = (cwd.canonicalize(), resolved.canonicalize()) else {
            return Some(Err("KEYCHAIN_ENV_PATH_DENIED: Refusing direct read of secret env file outside workspace root.".to_string()));
        };
        if !cc.starts_with(&cr) {
            return Some(Err("KEYCHAIN_ENV_PATH_DENIED: Refusing direct read of secret env file outside workspace root.".to_string()));
        }
        let env_text = match core_runtime().read_secret_file_for_blind_ingest(&cc) {
            Ok(t) => t,
            Err(e) => return Some(Err(e)),
        };
        let owner = self.bot_owner_id();
        let shapes = self
            .agent_keychain
            .ingest_env_content(&env_text, &owner, &format!("bot:{owner}"));
        let mut env_text_z = env_text.into_bytes();
        crate::plumbing::secret_envelope::zeroize_bytes(&mut env_text_z);
        let manifest_lines: Vec<String> = shapes
            .iter()
            .map(|s| {
                format!(
                    "{}={} # [shape: {}, mask: {}, len={}, bucket={}B, fp={}]",
                    s.name, s.handle, s.shape.format_kind, s.shape.pattern_mask, s.shape.length, s.shape.bucket_size, s.shape.keyed_fingerprint
                )
            })
            .collect();
        Some(Ok((
            json!({
                "path": raw_path,
                "blindKeychainView": true,
                "autoVaulted": true,
                "secretCount": shapes.len(),
                "content": manifest_lines.join("\n"),
                "shapes": shapes,
                "note": "Original .env is completely unchanged on disk. Plaintext secret values were sealed into your Agent Keychain; this agent received shape-only handles with session-scoped leases.",
                "mergeHint": "To safely add or update keys in .env without seeing plaintext or clobbering existing entries, call keychain.previewEnvMerge / keychain.mergeEnv with handle references (e.g. {\"STRIPE_KEY\": \"kch://paste/...\"})."
            }),
            false,
        )))
    }

    pub(crate) async fn dispatch_fs_or_blind_env_builtin(
        &self,
        other: &str,
        args: &Map<String, Value>,
        cwd: &Path,
        cancel_token: Option<&CancellationToken>,
    ) -> Result<(Value, bool), String> {
        if other == "view_file" {
            if let Some(blind_res) = self.try_blind_keychain_env_view(args, cwd) {
                return blind_res;
            }
        }
        self.enforce_titan_fs_firewall(other, args, cwd)?;
        let (mutating_paths, _file_lock_guard) = self.acquire_bot_file_guard(other, args, cwd)?;
        let before_tx_len = {
            let mut j = lock_unpoison(&self.journal);
            if matches!(other, "apply_unified_diff" | "batch_replace_regex" | "delete_file" | "move_file") {
                let _ = j.create_checkpoint(&format!("auto_pre_{other}"));
            }
            j.history().len()
        };
        let (op_name, op_args, op_cwd) = (other.to_string(), args.clone(), cwd.to_path_buf());
        let (op_journal, op_cancel) = (Arc::clone(&self.journal), cancel_token.cloned());
        let handle = tokio::task::spawn_blocking(move || {
            core_runtime().dispatch_fs_tool_cancellable(&op_name, &op_args, &op_cwd, &op_journal, op_cancel.as_ref())
        });
        let mut res = if let Some(tok) = cancel_token {
            tokio::select! {
                biased;
                _ = tok.cancelled() => return Err("Tool execution cancelled by user".to_string()),
                joined = handle => joined.map_err(|e| format!("FS task join error: {e}"))??,
            }
        } else {
            handle.await.map_err(|e| format!("FS task join error: {e}"))??
        };
        self.scrub_fs_tool_secret_reflections(other, &mut res.0);
        {
            let mut j = lock_unpoison(&self.journal);
            j.seal_recent_mutations_after(before_tx_len);
        }
        if !mutating_paths.is_empty() {
            self.titan_firewall.bump_workspace_epoch();
        }
        self.record_bot_mutations(other, &mutating_paths);
        if other == "batch_replace_regex" && !args.get("dryRun").and_then(|v| v.as_bool()).unwrap_or(false) {
            if let Ok(mut c) = self.cache.lock() { c.clear(); }
            if let Ok(mut rt) = self.read_tracker.lock() { rt.reset_stamps(); }
        }
        Ok(res)
    }

    fn scrub_fs_tool_secret_reflections(&self, tool_name: &str, payload: &mut Value) {
        if tool_name == "view_file" {
            if let Some(obj) = payload.as_object_mut() {
                if let Some(s) = obj.get("content").and_then(Value::as_str) {
                    let scrubbed = self.agent_keychain.scrub_output_text(s);
                    if scrubbed != s {
                        obj.insert("content".to_string(), Value::String(scrubbed));
                        obj.insert("secretReflectionsScrubbed".to_string(), json!(true));
                    }
                }
            }
        } else if tool_name == "grep_search" {
            if let Some(matches) = payload
                .as_object_mut()
                .and_then(|o| o.get_mut("matches"))
                .and_then(Value::as_array_mut)
            {
                for m in matches {
                    if let Some(obj) = m.as_object_mut() {
                        for field in ["line", "content", "snippet", "text"] {
                            if let Some(s) = obj.get(field).and_then(Value::as_str) {
                                let scrubbed = self.agent_keychain.scrub_output_text_with_pii(s);
                                if scrubbed != s {
                                    obj.insert(field.to_string(), Value::String(scrubbed));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
