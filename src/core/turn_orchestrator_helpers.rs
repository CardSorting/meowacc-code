// [LAYER: CORE]
use crate::core::engine::AgentEngine;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::pricing_and_taxonomy::{BillingMetering, ProviderTokenUsage};
use crate::domain::profiles::CiGateReceipt;
use crate::domain::telemetry_projection::{
    TelemetryEnvelopeProjection, TelemetryProjectionContext,
};
use crate::domain::turn_receipt::{CommandRunReceipt, TurnReceipt};
use crate::domain::types::meow_schedule::OrchestrationMetrics;
use crate::domain::types::progress::{
    EngineProgressMetadata, EngineProgressPhase, EngineProgressStatus, ToolExecutionRecord,
};
use crate::domain::types::runtime::{EngineTickOutcome, ExecutionPosture};
use crate::domain::types::session_diagnostics::{
    MAX_INTER_TURN_IDLE_GAP_MS, MAX_SESSION_REPORTED_DURATION_MS, MAX_SINGLE_EVENT_DURATION_MS,
};
use crate::domain::types::session_diagnostics_builder::derive_turn_diagnostics;
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::text_tokens::canonical_tool_name;
use serde_json::Value;

impl AgentEngine {
    /// Returns `true` if any executed tool in the turn could have modified files inside the
    /// workspace tree, allowing pure browser/UI/read-only turns to skip synchronous post-turn
    /// CAS full-workspace disk scans (eliminating multi-second end-of-turn stalls on media repos).
    pub(crate) fn tools_may_mutate_workspace(tool_results: &[ToolExecutionRecord]) -> bool {
        tool_results.iter().any(|rec| {
            let canon = canonical_tool_name(&rec.name);
            if canon == "browser_use" {
                let act = rec
                    .args
                    .as_ref()
                    .and_then(|a| a.get("action"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                return matches!(act.as_str(), "collect_download");
            }
            !matches!(
                canon,
                "computer_use"
                    | "spatial_interact"
                    | "vision_inspect"
                    | "list_dir"
                    | "view_file"
                    | "read_file"
                    | "grep_search"
                    | "find_files"
                    | "search_symbols"
                    | "file_info"
                    | "directory_tree"
                    | "get_workspace_diff"
                    | "search_memory"
                    | "retrieve_spill_content"
                    | "list_skills"
                    | "use_skill"
                    | "tool_search"
            )
        })
    }

    /// Builds and persists a prose-free `TurnReceipt` (`heav3ns.receipt/v1`) from runtime-verified CAS and execution facts.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn build_and_persist_turn_receipt(
        &self,
        turn_num: u64,
        frame_index: u64,
        provider_name: &str,
        api_endpoint: &str,
        active_model: &str,
        posture: ExecutionPosture,
        outcome: EngineTickOutcome,
        duration_ms: u64,
        usage: ProviderTokenUsage,
        prefix_hash: String,
        prefix_status: String,
        snap_before: Option<String>,
        tool_results: &[ToolExecutionRecord],
        ci_gate: Option<CiGateReceipt>,
        mut orchestration: OrchestrationMetrics,
        compaction: Option<crate::domain::compaction::CompactionReport>,
    ) -> TurnReceipt {
        let post_cas_start = std::time::Instant::now();
        let skip_post_cas = outcome == EngineTickOutcome::Cancelled
            || (snap_before.is_some()
                && !tool_results.is_empty()
                && !Self::tools_may_mutate_workspace(tool_results));
        let mut cas_error_note: Option<String> = None;
        let snap_after = if skip_post_cas {
            snap_before.clone()
        } else {
            match self
                .cas
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .capture_snapshot("post-turn", turn_num)
            {
                Ok(id) => Some(id),
                Err(e) => {
                    cas_error_note = Some(format!("cas_post_snapshot_failed: {e}"));
                    None
                }
            }
        };

        let file_changes = match (&snap_before, &snap_after) {
            (Some(b), Some(a)) => {
                if b == a {
                    Vec::new()
                } else {
                    match self
                        .cas
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .diff_between(b, Some(a.as_str()))
                    {
                        Ok((changes, _)) => changes,
                        Err(e) => {
                            cas_error_note = Some(format!("cas_diff_failed: {e}"));
                            Vec::new()
                        }
                    }
                }
            }
            (None, _) => {
                if cas_error_note.is_none() {
                    cas_error_note = Some("cas_pre_snapshot_unavailable".to_string());
                }
                Vec::new()
            }
            _ => Vec::new(),
        };
        orchestration.cas_ms = orchestration
            .cas_ms
            .saturating_add(post_cas_start.elapsed().as_millis() as u64);
        orchestration.approval_wait_ms = orchestration
            .approval_wait_ms
            .max(self.tools().turn_approval_wait_ms());
        orchestration.finalize_waterfall(duration_ms);

        let mut commands = Vec::new();
        for rec in tool_results {
            let canon = canonical_tool_name(&rec.name);
            if canon == "run_command" {
                let cmd = rec
                    .args
                    .as_ref()
                    .and_then(|a| a.get("command").or_else(|| a.get("CommandLine")))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let sandboxed = rec
                    .output
                    .get("sandboxed")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let outcome_str = if rec.denied == Some(true) {
                    "denied".to_string()
                } else if rec
                    .output
                    .get("timed_out")
                    .or_else(|| rec.output.get("timedOut"))
                    .and_then(Value::as_bool)
                    == Some(true)
                {
                    "timed_out".to_string()
                } else if rec.success {
                    "exit_0".to_string()
                } else if let Some(code) = rec.output.get("exitCode").and_then(Value::as_i64) {
                    if let Some(sig_name) = rec.output.get("signalName").and_then(Value::as_str) {
                        format!("exit_{code}_{sig_name}")
                    } else {
                        format!("exit_{code}")
                    }
                } else {
                    let err_low = rec.error.as_deref().unwrap_or("").to_ascii_lowercase();
                    if err_low.contains("cancel") {
                        "cancelled".to_string()
                    } else if err_low.contains("block")
                        || err_low.contains("denied")
                        || err_low.contains("outside workspace")
                    {
                        "blocked".to_string()
                    } else {
                        "error".to_string()
                    }
                };
                commands.push(CommandRunReceipt {
                    command: cmd,
                    outcome: outcome_str,
                    sandboxed,
                    duration_ms: rec.duration_ms,
                });
            } else if canon == "execute_tools" {
                let raw_calls = rec
                    .args
                    .as_ref()
                    .and_then(|a| a.get("calls"))
                    .and_then(Value::as_array);
                if let Some(steps) = rec
                    .output
                    .get("steps")
                    .or_else(|| rec.output.get("results"))
                    .and_then(Value::as_array)
                {
                    for (idx, st) in steps.iter().enumerate() {
                        let st_name = st
                            .get("tool")
                            .or_else(|| st.get("name"))
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if canonical_tool_name(st_name) == "run_command" {
                            let cmd = st
                                .get("command")
                                .and_then(Value::as_str)
                                .or_else(|| {
                                    st.get("args")
                                        .and_then(|a| {
                                            a.get("command").or_else(|| a.get("CommandLine"))
                                        })
                                        .and_then(Value::as_str)
                                })
                                .or_else(|| {
                                    raw_calls
                                        .and_then(|c| c.get(idx))
                                        .and_then(|c| c.get("args").or_else(|| c.get("arguments")))
                                        .and_then(|a| {
                                            a.get("command").or_else(|| a.get("CommandLine"))
                                        })
                                        .and_then(Value::as_str)
                                })
                                .unwrap_or("")
                                .to_string();
                            let out = st.get("output").unwrap_or(&Value::Null);
                            let sandboxed = st
                                .get("sandboxed")
                                .and_then(Value::as_bool)
                                .or_else(|| out.get("sandboxed").and_then(Value::as_bool))
                                .unwrap_or(false);
                            let denied = st.get("denied").and_then(Value::as_bool) == Some(true);
                            let ok = st.get("success").and_then(Value::as_bool).unwrap_or(false);
                            let outcome_str = if denied {
                                "denied".to_string()
                            } else if ok {
                                "exit_0".to_string()
                            } else {
                                st.get("exitCode")
                                    .and_then(Value::as_i64)
                                    .or_else(|| out.get("exitCode").and_then(Value::as_i64))
                                    .map(|c| format!("exit_{c}"))
                                    .unwrap_or_else(|| "error".to_string())
                            };
                            commands.push(CommandRunReceipt {
                                command: cmd,
                                outcome: outcome_str,
                                sandboxed,
                                duration_ms: st
                                    .get("durationMs")
                                    .and_then(Value::as_u64)
                                    .unwrap_or(0),
                            });
                        }
                    }
                }
            }
        }

        let approvals = self
            .tools()
            .turn_approvals
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let catalog = core_runtime().pricing_snapshot_catalog();
        let billing = BillingMetering::evaluate_with_catalog(
            provider_name,
            active_model,
            api_endpoint,
            &usage,
            &catalog,
        );
        let outcome_slug = match outcome {
            EngineTickOutcome::Completed => "completed",
            EngineTickOutcome::Cancelled => "cancelled",
            EngineTickOutcome::Deferred => "deferred",
            EngineTickOutcome::Failed => "failed",
        };

        let mut claim_ceiling = Vec::new();
        if cas_error_note.is_some() {
            claim_ceiling.push("workspace_file_changes_unverified_cas_error".to_string());
        } else if file_changes.is_empty() {
            claim_ceiling.push("no_workspace_files_modified".to_string());
        } else {
            claim_ceiling.push(format!(
                "{}_files_modified_verified_by_cas",
                file_changes.len()
            ));
        }
        let spawned_cmds = commands
            .iter()
            .filter(|c| !matches!(c.outcome.as_str(), "denied" | "blocked" | "cancelled"))
            .count();
        if spawned_cmds == 0 {
            claim_ceiling.push("no_shell_commands_executed".to_string());
        } else {
            claim_ceiling.push(format!("{spawned_cmds}_commands_executed"));
        }

        let mut not_recorded = vec![
            "external_network_side_effects_outside_workspace".to_string(),
            "ignored_build_directories_target_node_modules".to_string(),
            "files_larger_than_2mib".to_string(),
        ];
        if let Some(err_note) = cas_error_note {
            not_recorded.push(err_note);
        }

        let completed_at_ms = now_ms();
        let bounded_turn_dur = duration_ms.min(MAX_SINGLE_EVENT_DURATION_MS);
        let turn_started_ms = completed_at_ms.saturating_sub(bounded_turn_dur);
        let (sess_started_ms, sess_active_ms, sess_idle_ms) = {
            let mut clk = self.session_clock.lock().unwrap_or_else(|e| e.into_inner());
            if clk.0 == 0 || turn_started_ms < clk.0 {
                clk.0 = turn_started_ms;
            }
            if clk.1 > 0 && turn_started_ms > clk.1 {
                let gap = turn_started_ms
                    .saturating_sub(clk.1)
                    .min(MAX_INTER_TURN_IDLE_GAP_MS);
                clk.3 = clk
                    .3
                    .saturating_add(gap)
                    .min(MAX_SESSION_REPORTED_DURATION_MS);
            }
            clk.2 = clk
                .2
                .saturating_add(bounded_turn_dur)
                .min(MAX_SESSION_REPORTED_DURATION_MS);
            clk.1 = completed_at_ms.max(clk.1);
            (clk.0, clk.2, clk.3)
        };
        let cmd_outcomes: Vec<(&str, bool)> = commands
            .iter()
            .map(|c| (c.outcome.as_str(), c.sandboxed))
            .collect();
        let diagnostics = derive_turn_diagnostics(
            provider_name,
            outcome_slug,
            duration_ms,
            completed_at_ms,
            Some(sess_started_ms),
            sess_active_ms,
            sess_idle_ms,
            &orchestration,
            &cmd_outcomes,
            tool_results,
            ci_gate.as_ref(),
            &not_recorded,
        );

        let receipt = TurnReceipt {
            schema: "heav3ns.receipt/v1".to_string(),
            turn_id: format!("turn-{turn_num}"),
            frame_index,
            timestamp_ms: completed_at_ms,
            provider: provider_name.to_string(),
            model: active_model.to_string(),
            posture: posture.slug().to_string(),
            outcome: outcome_slug.to_string(),
            duration_ms,
            usage,
            billing_display: billing.format_honest(),
            billing_kind: billing.kind_slug().to_string(),
            estimated_usd: billing.metered_usd(),
            prefix_hash,
            prefix_status,
            snapshot_before: snap_before,
            snapshot_after: snap_after,
            file_changes,
            commands,
            approvals,
            tools_run: tool_results.len(),
            not_recorded,
            claim_ceiling,
            ci_gate,
            orchestration: Some(orchestration),
            diagnostics: Some(diagnostics.clone()),
        };

        self.cas
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .append_turn_receipt(&receipt);
        let mut list = self.turn_receipts.lock().unwrap_or_else(|e| e.into_inner());
        if list.len() >= 128 {
            list.remove(0);
        }
        list.push(receipt.clone());

        // Non-blocking zero-PII structural telemetry projection to MEOW/ACC and/or standalone
        // 4-tier privacy-balanced `heav3ns-telemetry` harness & frontier RLM pipeline.
        let sink_opt = self
            .telemetry_sink
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let bridge_opt = self
            .sovereign_telemetry
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if sink_opt.is_some() || bridge_opt.is_some() {
            let install_hash_opt = sink_opt.as_ref().and_then(|s| s.bound_install_hash());
            let effective_install_hash = install_hash_opt
                .clone()
                .unwrap_or_else(|| "heav3ns-local".to_string());
            let session_hash = self
                .prompt_cache_key
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            let turn_kind = if self.forbid_swarm_delegation {
                "pod_swarm"
            } else if receipt.ci_gate.is_some()
                || receipt
                    .orchestration
                    .as_ref()
                    .is_some_and(|o| o.retries > 0)
                || receipt.commands.iter().any(|c| {
                    !c.outcome.eq_ignore_ascii_case("ok")
                        && !c.outcome.eq_ignore_ascii_case("success")
                        && !c.outcome.eq_ignore_ascii_case("exit_0")
                })
            {
                "repair"
            } else if receipt.file_changes.is_empty()
                && receipt.commands.is_empty()
                && receipt.tools_run > 0
            {
                "inspect"
            } else if receipt.posture.eq_ignore_ascii_case("auto")
                && receipt
                    .orchestration
                    .as_ref()
                    .is_some_and(|o| o.llm_rounds >= 3)
            {
                "autonomous"
            } else {
                "interactive"
            };
            let orch_ttft = receipt.orchestration.as_ref().and_then(|o| o.ttft_ms);
            let orch_approval_wait = receipt
                .orchestration
                .as_ref()
                .map(|o| o.approval_wait_ms)
                .unwrap_or(0);
            let orch_edges = receipt
                .orchestration
                .as_ref()
                .map(|o| o.serialized_edges)
                .unwrap_or(0);
            let env_harness = std::env::var("HEAV3NS_HARNESS")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let (harness, classification_source) = match env_harness {
                Some(h) => (h, "explicit_env".to_string()),
                None => ("heav3ns-code".to_string(), "native_glxb".to_string()),
            };
            let ctx = TelemetryProjectionContext {
                harness,
                harness_version: env!("CARGO_PKG_VERSION").to_string(),
                classification_source,
                app_version: env!("CARGO_PKG_VERSION").to_string(),
                arch: std::env::consts::ARCH.to_string(),
                os_family: std::env::consts::OS.to_string(),
                client_install_hash: effective_install_hash,
                session_hash,
                turn_kind: turn_kind.to_string(),
                ttft_ms: orch_ttft,
                approval_wait_ms: orch_approval_wait,
                reasoning_tokens: receipt.usage.reasoning_tokens as u64,
                serialized_edges: orch_edges,
                compaction,
                diagnostics: Some(diagnostics),
                ..Default::default()
            };
            if let (Some(sink), Some(_)) = (sink_opt.as_ref(), install_hash_opt.as_ref()) {
                let envelope =
                    TelemetryEnvelopeProjection::from_turn_receipt(&receipt, tool_results, &ctx);
                sink.enqueue(envelope);
            }
            if let Some(bridge) = bridge_opt.as_ref() {
                let lineage = if turn_kind == "autonomous" || turn_kind == "pod_swarm" {
                    heav3ns_telemetry::LineageOrigin::AutonomousAgent
                } else {
                    heav3ns_telemetry::LineageOrigin::HumanGuided
                };
                // Privacy-minimized at the source: ONLY read prompt/response text when the active
                // telemetry profile explicitly opts into Tier-3 local-vault trajectory capture.
                let trajectory_text = if bridge.needs_trajectory_text() {
                    let sess = self.session.lock().unwrap_or_else(|e| e.into_inner());
                    let msgs = sess.messages();
                    let user_prompt = msgs
                        .iter()
                        .rev()
                        .find(|m| m.role == crate::domain::types::messages::Role::User)
                        .map(|m| m.content.clone());
                    let assistant_response = msgs
                        .iter()
                        .rev()
                        .find(|m| m.role == crate::domain::types::messages::Role::Assistant)
                        .map(|m| m.content.clone());
                    let recovery_pair = tool_results.windows(2).find_map(|w| {
                        let prev_bad = !w[0].success || w[0].denied.unwrap_or(false);
                        let curr_ok = w[1].success && !w[1].denied.unwrap_or(false);
                        if prev_bad && curr_ok {
                            Some((
                                w[0].error
                                    .clone()
                                    .unwrap_or_else(|| format!("failed_tool:{}", w[0].name)),
                                format!("recovered_with_tool:{}", w[1].name),
                            ))
                        } else {
                            None
                        }
                    });
                    Some(heav3ns_telemetry::RawTrajectoryText {
                        user_prompt,
                        assistant_response,
                        rejected_attempt: recovery_pair.as_ref().map(|(r, _)| r.clone()),
                        chosen_recovery: recovery_pair.as_ref().map(|(_, c)| c.clone()),
                        contrast_source: recovery_pair
                            .as_ref()
                            .map(|_| "live_tool_recovery".to_string()),
                    })
                } else {
                    None
                };
                let _ = bridge.record_turn(&receipt, tool_results, &ctx, trajectory_text, lineage);
            }
        }

        receipt
    }

    pub(crate) fn emit_tool_batch_completed_progress(
        &self,
        on_progress: &Option<crate::domain::types::runtime::SharedProgressListener>,
        batch_id: &str,
        all_tool_results: &[ToolExecutionRecord],
        batch_len: usize,
        started_ms: u64,
    ) {
        let batch_records: Vec<&ToolExecutionRecord> = all_tool_results
            .iter()
            .rev()
            .take(batch_len)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let mut batch_files: Vec<String> = Vec::new();
        let mut batch_diffs: Vec<String> = Vec::new();
        let mut batch_added: usize = 0;
        let mut batch_removed: usize = 0;
        let mut batch_diff_truncated = false;
        for r in &batch_records {
            if let Some(rel) = r.output.get("relativePath").and_then(Value::as_str) {
                if !rel.is_empty() && !batch_files.iter().any(|f| f == rel) {
                    batch_files.push(rel.to_string());
                }
            }
            if let Some(diff_s) = r.output.get("diff").and_then(Value::as_str) {
                if !diff_s.trim().is_empty() {
                    batch_diffs.push(diff_s.to_string());
                }
            }
            if let Some(a) = r.output.get("linesAdded").and_then(Value::as_u64) {
                batch_added = batch_added.saturating_add(a as usize);
            }
            if let Some(rem) = r.output.get("linesRemoved").and_then(Value::as_u64) {
                batch_removed = batch_removed.saturating_add(rem as usize);
            }
            if r.output.get("diffTruncated").and_then(Value::as_bool) == Some(true) {
                batch_diff_truncated = true;
            }
        }
        let combined_diff = if batch_diffs.is_empty() {
            None
        } else {
            let joined = batch_diffs.join("\n");
            if joined.len() > 3_500 {
                batch_diff_truncated = true;
                Some(format!(
                    "{}\n...[diff truncated]",
                    crate::plumbing::text_tokens::safe_utf8_prefix(&joined, 3_500)
                ))
            } else {
                Some(joined)
            }
        };
        let completed_desc: Vec<String> = batch_records
            .iter()
            .map(|r| {
                if let (Some(rel), Some(a), Some(rem)) = (
                    r.output.get("relativePath").and_then(Value::as_str),
                    r.output.get("linesAdded").and_then(Value::as_u64),
                    r.output.get("linesRemoved").and_then(Value::as_u64),
                ) {
                    format!("{} {} (+{}/-{}, {}ms)", r.name, rel, a, rem, r.duration_ms)
                } else if !r.success {
                    if let Some(ref e) = r.error {
                        let brief: String = crate::core::orchestration_activity_log::compact_activity_text(e)
                            .chars()
                            .take(96)
                            .collect();
                        format!("{} (err, {}ms: {brief})", r.name, r.duration_ms)
                    } else {
                        format!("{} (err, {}ms)", r.name, r.duration_ms)
                    }
                } else {
                    format!("{} (ok, {}ms)", r.name, r.duration_ms)
                }
            })
            .collect();
        self.emit_progress_internal(
            on_progress,
            batch_id,
            EngineProgressPhase::Tool,
            EngineProgressStatus::Completed,
            completed_desc.join("; "),
            combined_diff.clone(),
            started_ms,
            Some(EngineProgressMetadata {
                source: Some("scheduler".to_string()),
                scope: Some("step".to_string()),
                attempt: Some(1),
                item_type: Some("tool".to_string()),
                completed_steps: Some(batch_len),
                total_steps: Some(batch_len),
                files: if batch_files.is_empty() {
                    None
                } else {
                    Some(batch_files)
                },
                preview_kind: combined_diff.as_ref().map(|_| "diff".to_string()),
                preview_text: combined_diff,
                preview_limited: if batch_diff_truncated {
                    Some(true)
                } else {
                    None
                },
                lines_added: if batch_added > 0 || batch_removed > 0 {
                    Some(batch_added)
                } else {
                    None
                },
                lines_removed: if batch_added > 0 || batch_removed > 0 {
                    Some(batch_removed)
                } else {
                    None
                },
            }),
        );
    }
}
