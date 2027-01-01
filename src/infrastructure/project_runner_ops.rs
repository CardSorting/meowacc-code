// [LAYER: INFRASTRUCTURE]
use crate::infrastructure::project_runner_discovery::CustomRunTarget;
use crate::infrastructure::project_runner_process::{drain_utf8_stream, generate_launch_uuid};
use crate::infrastructure::project_runner_static::{
    start_static_preview_server, StaticServerHandle,
};
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::project_run_diagnostics::{
    extract_local_preview_url, extract_url_port, strip_ansi_sequences,
};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::net::TcpStream;

const MAX_RUN_OUTPUT_BYTES: usize = 256 * 1024;
const OUTPUT_EVENT_THROTTLE_MS: u64 = 120;

pub(crate) type StateListener = Arc<dyn Fn(Value) + Send + Sync>;

pub(crate) struct ProjectRunState {
    pub(crate) state: String,
    pub(crate) output: String,
    pub(crate) output_limited: bool,
    pub(crate) exit_code: Option<i32>,
    pub(crate) revision: u64,
    pub(crate) launch_id: String,
    pub(crate) child_pid: Option<u32>,
    pub(crate) static_server: Option<StaticServerHandle>,
    pub(crate) active_target: Option<Value>,
    pub(crate) active_preview: Option<String>,
    pub(crate) preview_ready: bool,
    pub(crate) active_port: Option<u16>,
    pub(crate) port_reassigned_from: Option<u16>,
    pub(crate) failure_detail: Option<Value>,
    pub(crate) custom_target: Option<CustomRunTarget>,
    pub(crate) healing_enabled: bool,
    pub(crate) healing_phase: String,
    pub(crate) conversation: Option<String>,
    pub(crate) repair: Option<Value>,
    pub(crate) state_listener: Option<StateListener>,
    pub(crate) last_output_emit_ms: u64,
}

impl std::fmt::Debug for ProjectRunState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProjectRunState")
            .field("state", &self.state)
            .field("revision", &self.revision)
            .field("launch_id", &self.launch_id)
            .field("child_pid", &self.child_pid)
            .field("active_preview", &self.active_preview)
            .field("preview_ready", &self.preview_ready)
            .finish()
    }
}

impl Default for ProjectRunState {
    fn default() -> Self {
        Self {
            state: "idle".to_string(),
            output: String::new(),
            output_limited: false,
            exit_code: None,
            revision: 1,
            launch_id: String::new(),
            child_pid: None,
            static_server: None,
            active_target: None,
            active_preview: None,
            preview_ready: false,
            active_port: None,
            port_reassigned_from: None,
            failure_detail: None,
            custom_target: None,
            healing_enabled: true,
            healing_phase: "watching".to_string(),
            conversation: None,
            repair: None,
            state_listener: None,
            last_output_emit_ms: 0,
        }
    }
}

pub(crate) fn status_json(st: &ProjectRunState) -> Value {
    let public_state = if st.state == "starting" {
        "running"
    } else {
        st.state.as_str()
    };
    let mut obj = json!({
        "state": public_state,
        "output": st.output,
        "outputLimited": st.output_limited,
        "revision": st.revision,
        "launch": st.launch_id,
        "previewReady": st.preview_ready,
        "healing": {
            "enabled": st.healing_enabled,
            "phase": st.healing_phase
        }
    });
    if let Some(code) = st.exit_code {
        obj["exitCode"] = json!(code);
    }
    if let Some(ref target) = st.active_target {
        obj["target"] = target.clone();
    }
    if let Some(ref preview) = st.active_preview {
        obj["preview"] = json!(preview);
    }
    if let Some(port) = st.active_port {
        obj["port"] = json!(port);
    }
    if let Some(prev_port) = st.port_reassigned_from {
        obj["reassignedFromPort"] = json!(prev_port);
    }
    if let Some(ref failure) = st.failure_detail {
        obj["failure"] = failure.clone();
    }
    if let Some(ref conv) = st.conversation {
        obj["conversation"] = json!(conv);
    }
    if let Some(ref repair) = st.repair {
        obj["repair"] = repair.clone();
    }
    obj
}

pub(crate) fn emit_snapshot_if_subscribed(inner: &Arc<Mutex<ProjectRunState>>, force: bool) {
    let payload_and_cb = {
        let mut st = lock_unpoison(inner);
        let Some(cb) = st.state_listener.clone() else {
            return;
        };
        let now = now_ms();
        if !force && now.saturating_sub(st.last_output_emit_ms) < OUTPUT_EVENT_THROTTLE_MS {
            return;
        }
        st.last_output_emit_ms = now;
        (status_json(&st), cb)
    };
    (payload_and_cb.1)(payload_and_cb.0);
}

pub(crate) fn start_static_target_inner(
    inner: &Arc<Mutex<ProjectRunState>>,
    resolved_cwd: PathBuf,
    mut target: Value,
    preferred_port: Option<u16>,
) -> Result<Value, String> {
    let inner_log = Arc::clone(inner);
    let (handle, reassigned) =
        start_static_preview_server(resolved_cwd.clone(), preferred_port, move |line| {
            append_output_sync(&inner_log, &line);
            emit_snapshot_if_subscribed(&inner_log, false);
        })?;

    let bound_port = handle.addr.port();
    let preview_url = format!("http://127.0.0.1:{bound_port}/");
    target["preview"] = json!(preview_url);

    let snap = {
        let mut st = lock_unpoison(inner);
        if st.state == "stopping" {
            handle.shutdown();
            st.state = "stopped".to_string();
            st.revision = st.revision.saturating_add(1);
            return Err("Project start aborted by stop request".to_string());
        }
        st.state = "running".to_string();
        st.output.clear();
        st.output_limited = false;
        st.exit_code = None;
        st.failure_detail = None;
        st.repair = None;
        st.revision = st.revision.saturating_add(1);
        st.launch_id = generate_launch_uuid(st.revision);
        st.child_pid = None;
        st.static_server = Some(handle);
        st.active_target = Some(target);
        st.active_preview = Some(preview_url.clone());
        st.preview_ready = true;
        st.active_port = Some(bound_port);
        st.port_reassigned_from = if reassigned { preferred_port } else { None };

        let banner = if reassigned {
            if let Some(old_p) = preferred_port {
                format!(
                    "[HEAV3NS] Port {old_p} was already in use; started built-in static preview at {preview_url} (root: {})\n",
                    resolved_cwd.display()
                )
            } else {
                format!(
                    "[HEAV3NS] Built-in static preview ready at {preview_url} (root: {})\n",
                    resolved_cwd.display()
                )
            }
        } else {
            format!(
                "[HEAV3NS] Built-in static preview ready at {preview_url} (root: {})\n",
                resolved_cwd.display()
            )
        };
        st.output.push_str(&banner);
        status_json(&st)
    };
    emit_snapshot_if_subscribed(inner, true);
    Ok(snap)
}

pub(crate) fn append_output_sync(inner: &Arc<Mutex<ProjectRunState>>, chunk: &str) {
    let clean = strip_ansi_sequences(chunk);
    if clean.is_empty() {
        return;
    }
    let mut st = lock_unpoison(inner);
    st.output.push_str(&clean);
    if st.output.len() > MAX_RUN_OUTPUT_BYTES {
        let excess = st.output.len() - MAX_RUN_OUTPUT_BYTES;
        let mut cut = excess;
        while cut < st.output.len() && !st.output.is_char_boundary(cut) {
            cut += 1;
        }
        st.output.drain(..cut);
        st.output_limited = true;
    }
    st.revision = st.revision.saturating_add(1);
}

pub(crate) fn spawn_preview_readiness_probe(
    inner: Arc<Mutex<ProjectRunState>>,
    launch_id: String,
    preview_url: String,
) {
    let Some(port) = extract_url_port(&preview_url) else {
        return;
    };
    tokio::spawn(async move {
        let mut delay_ms = 80u64;
        for _ in 0..80 {
            {
                let st = lock_unpoison(&inner);
                if st.state != "running"
                    || st.launch_id != launch_id
                    || st.active_preview.as_deref() != Some(preview_url.as_str())
                    || st.preview_ready
                {
                    return;
                }
            }
            let addr = format!("127.0.0.1:{port}");
            let connected = tokio::time::timeout(
                std::time::Duration::from_millis(250),
                TcpStream::connect(&addr),
            )
            .await
            .is_ok_and(|res| res.is_ok());

            if connected {
                let updated = {
                    let mut st = lock_unpoison(&inner);
                    if st.state == "running"
                        && st.launch_id == launch_id
                        && st.active_preview.as_deref() == Some(preview_url.as_str())
                        && !st.preview_ready
                    {
                        st.preview_ready = true;
                        st.revision = st.revision.saturating_add(1);
                        true
                    } else {
                        false
                    }
                };
                if updated {
                    emit_snapshot_if_subscribed(&inner, true);
                }
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
            delay_ms = (delay_ms + 80).min(750);
        }
    });
}

fn inspect_lines_for_live_preview(
    inner: &Arc<Mutex<ProjectRunState>>,
    launch_id: &str,
    text: &str,
) {
    for line in text.lines() {
        if let Some(detected_url) = extract_local_preview_url(line) {
            let changed = {
                let mut st = lock_unpoison(inner);
                if st.state != "running" || st.launch_id != launch_id {
                    return;
                }
                if st.active_preview.as_deref() != Some(detected_url.as_str()) {
                    st.active_preview = Some(detected_url.clone());
                    st.active_port = extract_url_port(&detected_url);
                    st.preview_ready = false;
                    if let Some(ref mut t) = st.active_target {
                        t["preview"] = json!(detected_url);
                    }
                    st.revision = st.revision.saturating_add(1);
                    true
                } else {
                    false
                }
            };
            if changed {
                emit_snapshot_if_subscribed(inner, true);
                spawn_preview_readiness_probe(
                    Arc::clone(inner),
                    launch_id.to_string(),
                    detected_url,
                );
            }
        }
    }
}

pub(crate) async fn drain_stream<R: tokio::io::AsyncRead + Unpin>(
    reader: R,
    inner: Arc<Mutex<ProjectRunState>>,
    launch_id: String,
) {
    let inner_c = Arc::clone(&inner);
    let inner_l = Arc::clone(&inner);
    drain_utf8_stream(
        reader,
        move |chunk| {
            append_output_sync(&inner_c, chunk);
            emit_snapshot_if_subscribed(&inner_c, false);
        },
        move |lines| {
            inspect_lines_for_live_preview(&inner_l, &launch_id, lines);
        },
    )
    .await;
    emit_snapshot_if_subscribed(&inner, false);
}
