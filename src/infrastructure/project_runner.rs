// [LAYER: INFRASTRUCTURE]
use crate::domain::interfaces::IProjectRunner;
use crate::infrastructure::project_runner_discovery::{
    discover_workspace_targets, reclaim_port_listener, save_persisted_custom_target,
    CustomRunTarget,
};
use crate::infrastructure::project_runner_ops::{
    drain_stream, emit_snapshot_if_subscribed, spawn_preview_readiness_probe,
    start_static_target_inner, status_json, ProjectRunState, StateListener,
};
#[cfg(unix)]
use crate::infrastructure::project_runner_process::libc_setpgid;
use crate::infrastructure::project_runner_process::{
    build_failure_forensics_json, enrich_project_runner_path, extract_exit_and_signal_note,
    generate_launch_uuid, is_process_group_alive, resolve_command_port_plan,
    resolve_safe_cwd, signal_process_group_posix,
};
use crate::plumbing::hash_and_math::lock_unpoison;
use crate::plumbing::project_run_diagnostics::extract_url_port;
use crate::plumbing::secret_redactor::SafetyPolicy;
use serde_json::{json, Value};
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use tokio::process::Command;

/// Sovereign project target discovery, built-in zero-collision static preview server,
/// dynamic port allocation, live URL detection, bounded ANSI-clean streaming, and POSIX process-group lifecycle manager.
#[derive(Debug, Default)]
pub struct ProjectRunner {
    inner: Arc<Mutex<ProjectRunState>>,
}

impl Drop for ProjectRunner {
    fn drop(&mut self) {
        let (pid, static_srv) = {
            let mut st = lock_unpoison(&self.inner);
            (st.child_pid.take(), st.static_server.take())
        };
        if let Some(srv) = static_srv {
            srv.shutdown();
        }
        if let Some(pid) = pid {
            signal_process_group_posix(pid, 15);
            signal_process_group_posix(pid, 9);
        }
    }
}

impl ProjectRunner {
    pub fn create_runner() -> Self {
        Self::default()
    }

    fn build_targets(&self, workspace_root: &Path) -> Vec<Value> {
        let custom = lock_unpoison(&self.inner).custom_target.clone();
        discover_workspace_targets(workspace_root, custom.as_ref())
    }
}

impl IProjectRunner for ProjectRunner {
    fn discover(&self, workspace_root: &Path) -> Value {
        json!({ "targets": self.build_targets(workspace_root) })
    }

    fn start(
        &self,
        workspace_root: &Path,
        target_id: &str,
        expected_revision: Option<&str>,
    ) -> Result<Value, String> {
        self.start_with_options(workspace_root, target_id, expected_revision, &json!({}))
    }

    fn start_with_options(
        &self,
        workspace_root: &Path,
        target_id: &str,
        expected_revision: Option<&str>,
        options: &Value,
    ) -> Result<Value, String> {
        let targets = self.build_targets(workspace_root);
        let mut target = targets
            .into_iter()
            .find(|t| t.get("id").and_then(Value::as_str) == Some(target_id))
            .ok_or_else(|| {
                format!("PROJECT_CHANGED: Run target '{target_id}' is no longer available.")
            })?;

        if let Some(exp) = expected_revision.filter(|s| !s.is_empty()) {
            let actual = target.get("revision").and_then(Value::as_str).unwrap_or("");
            if actual != exp {
                return Err(
                    "PROJECT_CHANGED: Target configuration changed; review and retry.".to_string(),
                );
            }
        }

        let target_kind = target
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("command")
            .to_string();
        let rel_cwd = target
            .get("cwd")
            .and_then(Value::as_str)
            .unwrap_or(".")
            .to_string();
        let resolved_cwd = resolve_safe_cwd(workspace_root, &rel_cwd)?;

        let explicit_port = options
            .get("port")
            .and_then(Value::as_u64)
            .and_then(|p| u16::try_from(p).ok())
            .filter(|&p| p >= 1024);
        let reclaim_port = options
            .get("reclaimPort")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let auto_reassign = options
            .get("autoReassignPort")
            .and_then(Value::as_bool)
            .unwrap_or(true);

        {
            let mut st = lock_unpoison(&self.inner);
            if matches!(st.state.as_str(), "starting" | "running" | "stopping") {
                return Err(
                    "Project is already running. Stop it before starting another run.".to_string(),
                );
            }
            st.state = "starting".to_string();
        }

        // Built-in sovereign static preview path (zero Python dependency, zero EADDRINUSE).
        if target_kind == "static" {
            let preferred = explicit_port.or_else(|| {
                target
                    .get("preview")
                    .and_then(Value::as_str)
                    .and_then(extract_url_port)
            });
            if reclaim_port {
                if let Some(p) = preferred {
                    let _ = reclaim_port_listener(p);
                }
            }
            match start_static_target_inner(&self.inner, resolved_cwd, target, preferred) {
                Ok(snap) => return Ok(snap),
                Err(e) => {
                    let mut st = lock_unpoison(&self.inner);
                    st.state = "failed".to_string();
                    st.revision = st.revision.saturating_add(1);
                    return Err(e);
                }
            }
        }

        let raw_cmd_str = target
            .get("command")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                let mut st = lock_unpoison(&self.inner);
                st.state = "idle".to_string();
                "Run target has an empty command.".to_string()
            })?
            .to_string();

        let original_preview = target
            .get("preview")
            .and_then(Value::as_str)
            .map(String::from);
        let port_plan = match resolve_command_port_plan(
            &raw_cmd_str,
            original_preview.as_deref(),
            explicit_port,
            reclaim_port,
            auto_reassign,
        ) {
            Ok(p) => p,
            Err(err) => {
                let mut st = lock_unpoison(&self.inner);
                st.state = "failed".to_string();
                st.revision = st.revision.saturating_add(1);
                return Err(err);
            }
        };
        let cmd_str = port_plan.cmd_str;
        let active_preview = port_plan.active_preview;
        let active_port = port_plan.active_port;
        let port_reassigned_from = port_plan.port_reassigned_from;
        let startup_notes = port_plan.startup_notes;
        let injected_port_env = port_plan.injected_port_env;

        if let Some(ref p) = active_preview {
            target["preview"] = json!(p);
        }
        target["command"] = json!(cmd_str);

        let mut cmd = Command::new("/bin/sh");
        cmd.arg("-c")
            .arg(&cmd_str)
            .current_dir(&resolved_cwd)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for key in SafetyPolicy::sensitive_env_vars() {
            cmd.env_remove(key);
        }
        if let Some(p) = injected_port_env {
            cmd.env("PORT", p.to_string());
        }
        cmd.env("FORCE_COLOR", "0");
        cmd.env("NO_COLOR", "1");
        cmd.env("BROWSER", "none");
        enrich_project_runner_path(&mut cmd);
        #[cfg(unix)]
        unsafe {
            cmd.pre_exec(|| {
                libc_setpgid();
                Ok(())
            });
        }

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let mut st = lock_unpoison(&self.inner);
                st.state = "failed".to_string();
                st.revision = st.revision.saturating_add(1);
                return Err(format!("Failed to start '{cmd_str}': {e}"));
            }
        };
        let pid = child.id();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let (launch_id, snap) = {
            let mut st = lock_unpoison(&self.inner);
            if st.state == "stopping" {
                if let Some(p) = pid {
                    signal_process_group_posix(p, 9);
                }
                let _ = child.start_kill();
                tokio::spawn(async move {
                    let _ = child.wait().await;
                });
                st.child_pid = None;
                st.state = "stopped".to_string();
                st.revision = st.revision.saturating_add(1);
                return Err("Project start aborted by stop request".to_string());
            }
            st.state = "running".to_string();
            st.output.clear();
            for note in &startup_notes {
                st.output.push_str(note);
            }
            st.output_limited = false;
            st.exit_code = None;
            st.failure_detail = None;
            st.repair = None;
            st.revision = st.revision.saturating_add(1);
            st.launch_id = generate_launch_uuid(st.revision);
            st.child_pid = pid;
            st.active_target = Some(target);
            st.active_preview = active_preview.clone();
            st.preview_ready = false;
            st.active_port = active_port;
            st.port_reassigned_from = port_reassigned_from;
            (st.launch_id.clone(), status_json(&st))
        };
        emit_snapshot_if_subscribed(&self.inner, true);

        if let Some(ref preview_url) = active_preview {
            spawn_preview_readiness_probe(
                Arc::clone(&self.inner),
                launch_id.clone(),
                preview_url.clone(),
            );
        }

        let inner_out = Arc::clone(&self.inner);
        let launch_out = launch_id.clone();
        let out_handle = stdout.map(|s| {
            tokio::spawn(async move {
                drain_stream(s, inner_out, launch_out).await;
            })
        });
        let inner_err = Arc::clone(&self.inner);
        let launch_err = launch_id.clone();
        let err_handle = stderr.map(|s| {
            tokio::spawn(async move {
                drain_stream(s, inner_err, launch_err).await;
            })
        });

        let inner_wait = Arc::clone(&self.inner);
        let cmd_for_diag = cmd_str.clone();
        tokio::spawn(async move {
            let status = child.wait().await;
            lock_unpoison(&inner_wait).child_pid = None;
            if let Some(h) = out_handle {
                let _ = h.await;
            }
            if let Some(h) = err_handle {
                let _ = h.await;
            }
            let (was_stopping, succeeded, exit_code, diag_inputs) = {
                let mut st = lock_unpoison(&inner_wait);
                let was_stopping = st.state == "stopping";
                let (exit_code, sig_note) = extract_exit_and_signal_note(status.as_ref().ok());
                st.exit_code = exit_code;
                st.preview_ready = false;
                if !was_stopping {
                    if let Some(note) = sig_note {
                        if !st.output.is_empty() && !st.output.ends_with('\n') {
                            st.output.push('\n');
                        }
                        st.output.push_str(&note);
                        st.output.push('\n');
                    }
                }
                let succeeded = status.as_ref().is_ok_and(|s| s.success());
                let diag_inputs = if !was_stopping && !succeeded {
                    Some((st.output.clone(), st.active_preview.clone()))
                } else {
                    None
                };
                (was_stopping, succeeded, exit_code, diag_inputs)
            };

            let failure_json = if let Some((out_text, prev_url)) = diag_inputs {
                build_failure_forensics_json(out_text, exit_code, cmd_for_diag, prev_url).await
            } else {
                None
            };

            {
                let mut st = lock_unpoison(&inner_wait);
                st.failure_detail = failure_json;
                st.state = if was_stopping {
                    "stopped".to_string()
                } else if succeeded {
                    "completed".to_string()
                } else {
                    "failed".to_string()
                };
                st.revision = st.revision.saturating_add(1);
            }
            emit_snapshot_if_subscribed(&inner_wait, true);
        });

        Ok(snap)
    }

    fn stop(&self) -> Value {
        let (pid, static_srv) = {
            let mut st = lock_unpoison(&self.inner);
            let srv = st.static_server.take();
            if srv.is_some() {
                st.state = "stopped".to_string();
                st.preview_ready = false;
                st.active_port = None;
                st.revision = st.revision.saturating_add(1);
            } else if matches!(st.state.as_str(), "running" | "starting") {
                st.state = "stopping".to_string();
                st.preview_ready = false;
                st.revision = st.revision.saturating_add(1);
            }
            (st.child_pid, srv)
        };
        if let Some(srv) = static_srv {
            srv.shutdown();
            emit_snapshot_if_subscribed(&self.inner, true);
            return self.status();
        }
        if let Some(pid) = pid {
            signal_process_group_posix(pid, 15);
            let inner = Arc::clone(&self.inner);
            tokio::spawn(async move {
                for _ in 0..40 {
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                    let still_same = lock_unpoison(&inner).child_pid == Some(pid);
                    if !still_same || !is_process_group_alive(pid) {
                        return;
                    }
                }
                if lock_unpoison(&inner).child_pid == Some(pid) {
                    signal_process_group_posix(pid, 9);
                }
            });
        }
        emit_snapshot_if_subscribed(&self.inner, true);
        self.status()
    }

    fn status(&self) -> Value {
        let st = lock_unpoison(&self.inner);
        status_json(&st)
    }

    fn configure(
        &self,
        workspace_root: &Path,
        command: &str,
        cwd: &str,
        preview: Option<&str>,
    ) -> Result<Value, String> {
        let trimmed = command.trim();
        if trimmed.is_empty() {
            return Err("Run command cannot be empty.".to_string());
        }
        let clean_cwd = if cwd.trim().is_empty() {
            "."
        } else {
            cwd.trim()
        };
        let _ = resolve_safe_cwd(workspace_root, clean_cwd)?;
        let custom = CustomRunTarget {
            command: trimmed.to_string(),
            cwd: clean_cwd.to_string(),
            preview: preview
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from),
        };
        save_persisted_custom_target(workspace_root, &custom);
        let mut st = lock_unpoison(&self.inner);
        st.custom_target = Some(custom);
        st.revision = st.revision.saturating_add(1);
        Ok(json!({ "configured": true, "id": "custom" }))
    }

    fn set_healing(&self, enabled: bool) -> Value {
        {
            let mut st = lock_unpoison(&self.inner);
            st.healing_enabled = enabled;
            st.healing_phase = if enabled { "watching" } else { "paused" }.to_string();
            st.revision = st.revision.saturating_add(1);
        }
        emit_snapshot_if_subscribed(&self.inner, true);
        self.status()
    }

    fn clear_output(&self) -> Value {
        {
            let mut st = lock_unpoison(&self.inner);
            st.output.clear();
            st.output_limited = false;
            st.revision = st.revision.saturating_add(1);
        }
        emit_snapshot_if_subscribed(&self.inner, true);
        self.status()
    }

    fn record_repair(
        &self,
        launch_id: Option<&str>,
        conversation: &str,
        run_id: &str,
        state: &str,
    ) -> Value {
        {
            let mut st = lock_unpoison(&self.inner);
            let matches_launch = launch_id.is_none_or(|l| l.is_empty() || l == st.launch_id);
            if matches_launch {
                st.conversation = Some(conversation.to_string());
                st.repair = Some(json!({ "run": run_id, "state": state }));
                st.revision = st.revision.saturating_add(1);
            }
        }
        emit_snapshot_if_subscribed(&self.inner, true);
        self.status()
    }

    fn set_state_listener(&self, listener: Option<StateListener>) {
        lock_unpoison(&self.inner).state_listener = listener;
    }
}
