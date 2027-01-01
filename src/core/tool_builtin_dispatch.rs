// [LAYER: CORE]
//! Built-in tool execution dispatch, target resource extraction, and dependency wave partitioning
//! for [`ToolRegistry`](crate::core::tool_registry::ToolRegistry).

use crate::core::tool_governor::normalize_tracker_key;
use crate::core::tool_registry::ToolRegistry;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::swarm::classify_task_for_legion;
use crate::domain::types::progress::ToolExecutionRecord;
use crate::domain::types::runtime::{CancellationToken, ExecutionAuthorityLevel, ExecutionPosture};
use crate::domain::types::tool_schedule::ScheduledToolCall;
use crate::plumbing::fuzzy_patch::DeterministicPatchEngine;
use crate::plumbing::text_tokens::canonical_tool_name;
use crate::plumbing::vision_and_dom::{decode_image_metadata, generate_synthetic_bmp, generate_synthetic_svg};
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

impl ToolRegistry {
    pub fn extract_target_resources_from_map(
        &self,
        canonical: &str,
        obj: &Map<String, Value>,
        cwd: &Path,
    ) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        for key in [
            "path",
            "filePath",
            "file_path",
            "source",
            "sourcePath",
            "source_path",
            "src",
            "target",
            "target_file",
            "target_path",
            "cwd",
            "file",
            "targetFile",
            "targetPath",
            "filename",
            "from",
            "to",
            "dest",
            "destination",
            "inputPath",
            "outputPath",
            "directory",
            "dir",
            "subpath",
        ] {
            if let Some(Value::String(s)) = obj.get(key) {
                if !s.trim().is_empty() && !s.contains('\n') {
                    let p = normalize_tracker_key(&core_runtime().resolve_workspace_path(cwd, s));
                    if !paths.contains(&p) {
                        paths.push(p);
                    }
                }
            }
        }
        if canonical == "apply_unified_diff" {
            if let Some(diff_txt) = obj
                .get("diff")
                .or_else(|| obj.get("patch"))
                .and_then(Value::as_str)
            {
                for op in DeterministicPatchEngine::parse(diff_txt) {
                    let p = normalize_tracker_key(
                        &core_runtime().resolve_workspace_path(cwd, &op.file_path),
                    );
                    if !paths.contains(&p) {
                        paths.push(p);
                    }
                }
            }
        }
        paths
    }

    pub fn extract_target_resources(&self, call: &ScheduledToolCall, cwd: &Path) -> Vec<PathBuf> {
        let canonical = canonical_tool_name(&call.name);
        if let Some(obj) = call.args.as_object() {
            return self.extract_target_resources_from_map(canonical, obj, cwd);
        }
        if let Some(s) = call.args.as_str() {
            if let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(s) {
                return self.extract_target_resources_from_map(canonical, &obj, cwd);
            }
        }
        Vec::new()
    }

    pub fn partition_waves(
        &self,
        calls: &[ScheduledToolCall],
        cwd: &Path,
    ) -> Vec<Vec<ScheduledToolCall>> {
        if calls.len() <= 1 {
            return if calls.is_empty() {
                Vec::new()
            } else {
                vec![calls.to_vec()]
            };
        }
        let (mut waves, mut current_wave, mut current_resources, mut current_has_mutations) =
            (Vec::new(), Vec::new(), HashSet::new(), false);

        let overlaps = |cur: &HashSet<PathBuf>, res: &[PathBuf]| {
            res.iter().any(|r| {
                cur.iter()
                    .any(|cr| r == cr || r.starts_with(cr) || cr.starts_with(r))
            })
        };
        for call in calls {
            let canonical = canonical_tool_name(&call.name);
            let is_mutating = self
                .get_spec(canonical)
                .map(|s| s.is_mutating)
                .unwrap_or(true);
            let is_global = matches!(
                canonical,
                "run_command"
                    | "execute_tools"
                    | "rollback_last_mutation"
                    | "apply_unified_diff"
                    | "batch_replace_regex"
            );
            let resources = self.extract_target_resources(call, cwd);

            if !is_mutating {
                let conflict = current_has_mutations
                    && (resources.is_empty() || overlaps(&current_resources, &resources));
                if (conflict || current_wave.len() >= self.max_concurrency)
                    && !current_wave.is_empty()
                {
                    waves.push(std::mem::take(&mut current_wave));
                    current_resources.clear();
                    current_has_mutations = false;
                }
                current_resources.extend(resources);
                current_wave.push(call.clone());
            } else {
                if !current_wave.is_empty() && !current_has_mutations {
                    waves.push(std::mem::take(&mut current_wave));
                    current_resources.clear();
                }
                let isolate = is_global || resources.is_empty();
                let conflict = isolate || overlaps(&current_resources, &resources);
                if (conflict || current_wave.len() >= self.max_concurrency)
                    && !current_wave.is_empty()
                {
                    waves.push(std::mem::take(&mut current_wave));
                    current_resources.clear();
                }
                current_resources.extend(resources);
                current_wave.push(call.clone());
                current_has_mutations = true;
                if isolate {
                    waves.push(std::mem::take(&mut current_wave));
                    current_resources.clear();
                    current_has_mutations = false;
                }
            }
        }
        if !current_wave.is_empty() {
            waves.push(current_wave);
        }
        waves
    }

    pub(crate) fn failed_record(
        call: &ScheduledToolCall,
        args: Value,
        err_msg: String,
        denied: Option<bool>,
        started: Instant,
    ) -> ToolExecutionRecord {
        ToolExecutionRecord {
            name: call.name.clone(),
            call_id: Some(call.id.clone()),
            args: Some(args),
            output: json!({ "error": err_msg }),
            success: false,
            denied,
            output_limited: None,
            error: Some(err_msg),
            duration_ms: started.elapsed().as_millis() as u64,
        }
    }

    pub(crate) async fn dispatch_builtin(
        &self,
        canonical: &str,
        args: &Map<String, Value>,
        cwd: &Path,
        authority: ExecutionAuthorityLevel,
        posture: ExecutionPosture,
        cancel_token: Option<&CancellationToken>,
    ) -> Result<(Value, bool), String> {
        match canonical {
            "tool_search" => {
                let query = args.get("query").and_then(Value::as_str).unwrap_or("");
                let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(4) as usize;
                let forbid = self.forbid_swarm.load(std::sync::atomic::Ordering::Relaxed);
                Ok((self.search_and_unlock_tools(query, limit, forbid), false))
            }
            "execute_tools" => {
                let calls = args.get("calls").ok_or("Missing 'calls' array")?;
                let stop_on_error = args
                    .get("stopOnError")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                self.execute_declarative_batch(calls, stop_on_error, cwd, authority, cancel_token)
                    .await
            }
            "get_workspace_diff" => {
                let turn_id = args.get("turnId").and_then(|v| v.as_str());
                let report = self
                    .journal
                    .lock()
                    .map_err(|_| "Journal lock poisoned")?
                    .generate_session_diff(cwd, turn_id);
                Ok((report, false))
            }
            "run_command" => {
                self.dispatch_run_command_builtin(args, cwd, posture, cancel_token).await
            }
            "rollback_last_mutation" | "save_memory" | "search_memory" | "retrieve_spill_content" => {
                self.dispatch_memory_or_spill_builtin(canonical, args)
            }
            "computer_use" => {
                self.enforce_titan_interactive_firewall("computer_use", args, cwd)?;
                let (owner, sess_id) = (self.bot_owner_id(), self.active_session_id());
                let (eff, mats) = crate::core::blind_desktop_delivery::prepare_blind_keychain_args_for_host(&self.agent_keychain, &owner, &sess_id, args)?;
                match self.dispatch_computer_use_tool(&eff, cancel_token).await {
                    Ok((mut out, denied)) => {
                        if !mats.is_empty() { crate::core::blind_desktop_delivery::scrub_blind_delivery_output(&self.agent_keychain, &mut out, &mats); }
                        Ok((out, denied))
                    }
                    Err(e) => Err(crate::core::blind_desktop_delivery::scrub_blind_delivery_error(&e, &mats)),
                }
            }
            "browser_use" => {
                self.enforce_titan_interactive_firewall("browser_use", args, cwd)?;
                self.dispatch_browser_use_unified(args, cwd, cancel_token).await
            }
            "spatial_interact" => {
                self.enforce_titan_interactive_firewall("spatial_interact", args, cwd)?;
                self.dispatch_spatial_tool(args)
            }
            "vision_inspect" => {
                let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("inspect");
                let w = args.get("width").and_then(|v| v.as_u64()).unwrap_or(800) as u32;
                let h = args.get("height").and_then(|v| v.as_u64()).unwrap_or(600) as u32;
                match action {
                    "generate_svg" => {
                        let title = args.get("title").and_then(|v| v.as_str()).unwrap_or("HEAV3NS-MICRO");
                        let svg = generate_synthetic_svg(w, h, title);
                        let meta = decode_image_metadata(svg.as_bytes())?;
                        Ok((json!({ "svg": svg, "metadata": meta }), false))
                    }
                    "generate_bmp" => {
                        let bmp = generate_synthetic_bmp(w, h, 15, 23, 42);
                        let meta = decode_image_metadata(&bmp)?;
                        Ok((json!({ "byteLength": bmp.len(), "metadata": meta }), false))
                    }
                    _ => {
                        let path = args.get("path").and_then(|v| v.as_str()).ok_or("Missing 'path' for vision_inspect")?;
                        Ok((core_runtime().inspect_workspace_image(cwd, path)?, false))
                    }
                }
            }
            "skill_forge" => self.dispatch_skill_forge_tool(args, cwd),
            "engage_swarm" => {
                let objective = args.get("objective").and_then(|v| v.as_str()).unwrap_or("Execute complex objective");
                let strategy = args.get("strategy").and_then(|v| v.as_str());
                let max_spec = args.get("maxSpecialists").and_then(|v| v.as_u64()).unwrap_or(5) as usize;
                Ok((classify_task_for_legion(objective, &[], strategy, max_spec), false))
            }
            "heav3ns_pass"
            | "editorial_audit"
            | "game_asset_audit"
            | "game_director_audit"
            | "workspace_hygiene"
            | "spider_check"
            | "meow_joy" => self.dispatch_audit_or_joy_builtin(canonical, args, cwd).await,
            "queue_control" => self.dispatch_queue_control_builtin(args, cwd),
            "bot_coordinate" => self.dispatch_bot_coordinate(args, cwd),
            "xai_native" => {
                let active_model =
                    crate::core::xai_tools::resolve_session_active_model(&self.active_session_id());
                crate::core::xai_tools::dispatch_xai_native_tool(args, cwd, &active_model, cancel_token).await
            }
            other => self.dispatch_fs_or_blind_env_builtin(other, args, cwd, cancel_token).await,
        }
    }
}
