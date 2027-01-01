// [LAYER: INFRASTRUCTURE]
use crate::infrastructure::project_runner_discovery::{
    allocate_free_local_port, inspect_port_occupant, is_local_port_available, reclaim_port_listener,
};
use crate::plumbing::hash_and_math::{fnv1a_32, now_ms};
use crate::plumbing::project_run_diagnostics::{
    diagnose_run_failure, extract_command_port, extract_url_port, replace_url_port,
    rewrite_command_for_port,
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tokio::process::Command;

/// Runs structured failure diagnosis + port-occupant forensics on a blocking pool thread.
pub(crate) async fn build_failure_forensics_json(
    out_text: String,
    exit_code: Option<i32>,
    cmd_for_diag: String,
    prev_url: Option<String>,
) -> Option<Value> {
    tokio::task::spawn_blocking(move || {
        let d = diagnose_run_failure(&out_text, exit_code, &cmd_for_diag, prev_url.as_deref());
        let mut val = d.to_json();
        if d.kind == "port_in_use" {
            if let Some(p) = d.port {
                if let Some(occ) = inspect_port_occupant(p) {
                    val["occupant"] = json!({ "pid": occ.pid, "command": occ.command });
                    val["summary"] = json!(format!(
                        "Port {p} is already in use by '{}' (PID {}).",
                        occ.command, occ.pid
                    ));
                }
            }
            if let Some((suggested, _)) = allocate_free_local_port(d.port) {
                val["suggestedPort"] = json!(suggested);
            }
        }
        val
    })
    .await
    .ok()
}

pub(crate) struct CommandPortPlan {
    pub cmd_str: String,
    pub active_preview: Option<String>,
    pub active_port: Option<u16>,
    pub port_reassigned_from: Option<u16>,
    pub injected_port_env: Option<u16>,
    pub startup_notes: Vec<String>,
}

/// Resolves pre-flight port availability for an external run command, optionally reclaiming
/// an explicitly requested port or automatically reassigning a guaranteed-free port.
pub(crate) fn resolve_command_port_plan(
    raw_cmd_str: &str,
    original_preview: Option<&str>,
    explicit_port: Option<u16>,
    reclaim_port: bool,
    auto_reassign: bool,
) -> Result<CommandPortPlan, String> {
    let preferred_port = explicit_port
        .or_else(|| extract_command_port(raw_cmd_str))
        .or_else(|| original_preview.and_then(extract_url_port));

    let mut plan = CommandPortPlan {
        cmd_str: raw_cmd_str.to_string(),
        active_preview: original_preview.map(String::from),
        active_port: preferred_port,
        port_reassigned_from: None,
        injected_port_env: explicit_port,
        startup_notes: Vec::new(),
    };

    let Some(pref_port) = preferred_port else {
        return Ok(plan);
    };

    if !is_local_port_available(pref_port) {
        if reclaim_port {
            if let Some(occ) = reclaim_port_listener(pref_port)? {
                plan.startup_notes.push(format!(
                    "[HEAV3NS] Reclaimed port {pref_port} from '{}' (PID {}).\n",
                    occ.command, occ.pid
                ));
            }
        } else if auto_reassign {
            if let Some((free_port, _)) = allocate_free_local_port(Some(pref_port)) {
                let (rewritten, changed) =
                    rewrite_command_for_port(&plan.cmd_str, pref_port, free_port);
                if changed {
                    plan.cmd_str = rewritten;
                }
                plan.injected_port_env = Some(free_port);
                plan.active_port = Some(free_port);
                plan.port_reassigned_from = Some(pref_port);
                plan.active_preview = Some(
                    plan.active_preview
                        .as_deref()
                        .map(|u| replace_url_port(u, free_port))
                        .unwrap_or_else(|| format!("http://127.0.0.1:{free_port}/")),
                );
                plan.startup_notes.push(format!(
                    "[HEAV3NS] Port {pref_port} was already in use; automatically assigned free port {free_port} (PORT={free_port}).\n"
                ));
            }
        }
    } else if let Some(exp_port) = explicit_port {
        if let Some(orig_p) = extract_command_port(raw_cmd_str)
            .or_else(|| original_preview.and_then(extract_url_port))
        {
            if orig_p != exp_port {
                let (rewritten, changed) =
                    rewrite_command_for_port(&plan.cmd_str, orig_p, exp_port);
                if changed {
                    plan.cmd_str = rewritten;
                }
                plan.active_preview = Some(
                    plan.active_preview
                        .as_deref()
                        .map(|u| replace_url_port(u, exp_port))
                        .unwrap_or_else(|| format!("http://127.0.0.1:{exp_port}/")),
                );
            }
        }
    }

    Ok(plan)
}

pub(crate) fn generate_launch_uuid(revision: u64) -> String {
    let ts = now_ms();
    let h = fnv1a_32(format!("{ts}:{revision}").as_bytes());
    format!(
        "{:08x}-{:04x}-4{:03x}-8{:03x}-{:012x}",
        (ts >> 16) as u32,
        (ts & 0xffff) as u16,
        (h >> 16) & 0x0fff,
        h & 0x0fff,
        ts & 0xffff_ffff_ffff
    )
}

pub(crate) fn resolve_safe_cwd(workspace_root: &Path, rel_cwd: &str) -> Result<PathBuf, String> {
    let base = workspace_root
        .canonicalize()
        .map_err(|e| format!("Invalid workspace root: {e}"))?;
    let candidate = if Path::new(rel_cwd).is_absolute() {
        PathBuf::from(rel_cwd)
    } else {
        base.join(rel_cwd)
    };
    let canon = candidate
        .canonicalize()
        .map_err(|e| format!("Run directory '{rel_cwd}' does not exist: {e}"))?;
    if !canon.starts_with(&base) {
        return Err(format!("Run directory '{rel_cwd}' escapes workspace root."));
    }
    Ok(canon)
}

#[cfg(unix)]
pub(crate) fn libc_setpgid() {
    extern "C" {
        fn setpgid(pid: i32, pgid: i32) -> i32;
    }
    unsafe {
        setpgid(0, 0);
    }
}

pub(crate) fn extract_exit_and_signal_note(
    status: Option<&std::process::ExitStatus>,
) -> (Option<i32>, Option<String>) {
    let Some(st) = status else {
        return (None, None);
    };
    #[cfg(unix)]
    let raw_sig = {
        use std::os::unix::process::ExitStatusExt;
        st.signal()
    };
    #[cfg(not(unix))]
    let raw_sig: Option<i32> = None;

    let code = st.code().or_else(|| raw_sig.map(|s| 128 + s));
    let sig = raw_sig.or_else(|| code.filter(|&c| c > 128 && c <= 192).map(|c| c - 128));
    let note = sig.map(|s| {
        if s == 9 {
            "[Process terminated by signal 9 (SIGKILL). On Apple Silicon macOS, verify every nested binary and .dylib inside any .app bundle with `codesign -vvv <path>` before signing the outer bundle.]".to_string()
        } else {
            format!("[Process terminated by signal {s}]")
        }
    });
    (code, note)
}

pub(crate) fn enrich_project_runner_path(cmd: &mut Command) {
    let mut extra_dirs: Vec<PathBuf> = Vec::new();
    for sys_dir in ["/opt/homebrew/bin", "/usr/local/bin"] {
        let p = Path::new(sys_dir);
        if p.is_dir() {
            extra_dirs.push(p.to_path_buf());
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let h = PathBuf::from(home);
        for rel in [".cargo/bin", ".bun/bin", ".local/bin"] {
            let p = h.join(rel);
            if p.is_dir() {
                extra_dirs.push(p);
            }
        }
    }
    if !extra_dirs.is_empty() {
        let current = std::env::var_os("PATH").unwrap_or_default();
        let existing: Vec<PathBuf> = std::env::split_paths(&current).collect();
        let mut merged: Vec<PathBuf> = extra_dirs
            .into_iter()
            .filter(|d| !existing.iter().any(|e| e == d))
            .collect();
        merged.extend(existing);
        if let Ok(joined) = std::env::join_paths(merged) {
            cmd.env("PATH", joined);
        }
    }
}

pub(crate) fn signal_process_group_posix(pid: u32, sig: i32) {
    #[cfg(unix)]
    {
        extern "C" {
            fn kill(pid: i32, sig: i32) -> i32;
        }
        let pgid = -(pid as i32);
        unsafe {
            let _ = kill(pgid, sig);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (pid, sig);
    }
}

pub(crate) fn is_process_group_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        extern "C" {
            fn kill(pid: i32, sig: i32) -> i32;
        }
        let pgid = -(pid as i32);
        unsafe { kill(pgid, 0) == 0 }
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        false
    }
}

/// Streams UTF-8-safe chunks from stdout/stderr, invoking `on_chunk` on valid chunks
/// and `on_lines` whenever complete newline-terminated lines arrive (or on EOF).
pub(crate) async fn drain_utf8_stream<R, FC, FL>(mut reader: R, on_chunk: FC, on_lines: FL)
where
    R: tokio::io::AsyncRead + Unpin,
    FC: Fn(&str),
    FL: Fn(&str),
{
    use tokio::io::AsyncReadExt;
    let mut buf = [0u8; 4096];
    let mut pending: Vec<u8> = Vec::new();
    let mut line_buf = String::new();
    while let Ok(n) = reader.read(&mut buf).await {
        if n == 0 {
            if !pending.is_empty() {
                let chunk = String::from_utf8_lossy(&pending).into_owned();
                on_chunk(&chunk);
                line_buf.push_str(&chunk);
            }
            if !line_buf.is_empty() {
                on_lines(&line_buf);
            }
            break;
        }
        pending.extend_from_slice(&buf[..n]);
        loop {
            match std::str::from_utf8(&pending) {
                Ok(s) => {
                    if !s.is_empty() {
                        on_chunk(s);
                        line_buf.push_str(s);
                        if let Some(last_nl) = line_buf.rfind('\n') {
                            let complete = line_buf[..=last_nl].to_string();
                            line_buf.drain(..=last_nl);
                            on_lines(&complete);
                        }
                    }
                    pending.clear();
                    break;
                }
                Err(e) => {
                    let valid = e.valid_up_to();
                    if valid > 0 {
                        if let Ok(s) = std::str::from_utf8(&pending[..valid]) {
                            on_chunk(s);
                            line_buf.push_str(s);
                        }
                        pending.drain(..valid);
                    }
                    if let Some(err_len) = e.error_len() {
                        let bad = err_len.min(pending.len());
                        on_chunk("\u{FFFD}");
                        pending.drain(..bad);
                    } else {
                        break;
                    }
                }
            }
        }
    }
}
