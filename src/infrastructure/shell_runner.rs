// [LAYER: INFRASTRUCTURE]
use crate::domain::types::runtime::CancellationToken;
use crate::plumbing::seatbelt_profile::{build_macos_seatbelt_invocation, SeatbeltInvocation, SeatbeltSandboxMode};
use crate::plumbing::secret_redactor::SafetyPolicy;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

const MAX_PIPE_CAPTURE_BYTES: usize = 4 * 1024 * 1024;

pub(crate) fn is_macos_seatbelt_available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        if !cfg!(target_os = "macos") {
            return false;
        }
        std::process::Command::new("/usr/bin/sandbox-exec")
            .args(["-p", "(version 1)(allow default)", "--", "/usr/bin/true"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    })
}

/// Ensures child shells inherit bundled runtime binaries (`node`), Homebrew paths, and `JOY_HOME`
/// even when launched from a minimal macOS GUI app environment.
fn enrich_shell_environment(cmd: &mut Command) {
    let mut extra_dirs: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            extra_dirs.push(parent.to_path_buf());
            if std::env::var_os("MEOW_JOY_HOME").is_none_or(|v| v.is_empty()) {
                let bundled_meow_joy = parent.join("meow-joy-home");
                let bundled_joy = parent.join("joy");
                if bundled_meow_joy.is_dir() {
                    cmd.env("MEOW_JOY_HOME", &bundled_meow_joy);
                } else if bundled_joy.is_dir() {
                    cmd.env("MEOW_JOY_HOME", &bundled_joy);
                }
            }
        }
    }
    for sys_dir in ["/opt/homebrew/bin", "/usr/local/bin"] {
        let p = Path::new(sys_dir);
        if p.is_dir() {
            extra_dirs.push(p.to_path_buf());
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

async fn kill_process_tree(pid: Option<u32>) {
    #[cfg(unix)]
    if let Some(p) = pid {
        let _ = tokio::process::Command::new("/bin/kill")
            .args(["-TERM", "--", &format!("-{p}")])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
        tokio::time::sleep(Duration::from_millis(40)).await;
        let _ = tokio::process::Command::new("/bin/kill")
            .args(["-KILL", "--", &format!("-{p}")])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
    #[cfg(not(unix))]
    let _ = pid;
}

async fn drain_pipe_into_shared<R: tokio::io::AsyncRead + Unpin>(
    mut pipe: Option<R>,
    buf: Arc<Mutex<Vec<u8>>>,
    max_bytes: usize,
) {
    let Some(ref mut reader) = pipe else {
        return;
    };
    let mut chunk = [0u8; 8192];
    loop {
        match reader.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let mut guard = buf.lock().unwrap_or_else(|e| e.into_inner());
                if guard.len() < max_bytes {
                    let keep = (max_bytes - guard.len()).min(n);
                    guard.extend_from_slice(&chunk[..keep]);
                }
            }
        }
    }
}

async fn flush_pipe_tasks(
    out_h: &mut tokio::task::JoinHandle<()>,
    err_h: &mut tokio::task::JoinHandle<()>,
) {
    if tokio::time::timeout(Duration::from_millis(250), async {
        let _ = tokio::join!(&mut *out_h, &mut *err_h);
    })
    .await
    .is_err()
    {
        out_h.abort();
        err_h.abort();
    }
}

fn decode_unix_signal(status: &std::process::ExitStatus) -> Option<i32> {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            return Some(sig);
        }
    }
    status
        .code()
        .filter(|&c| c > 128 && c <= 192)
        .map(|c| c - 128)
}

pub(crate) fn unix_signal_name(sig: i32) -> &'static str {
    match sig {
        1 => "SIGHUP",
        2 => "SIGINT",
        3 => "SIGQUIT",
        4 => "SIGILL",
        5 => "SIGTRAP",
        6 => "SIGABRT",
        7 | 10 => "SIGBUS",
        8 => "SIGFPE",
        9 => "SIGKILL",
        11 => "SIGSEGV",
        13 => "SIGPIPE",
        14 => "SIGALRM",
        15 => "SIGTERM",
        _ => "SIGNAL",
    }
}

/// Executes a child shell command with concurrent pipe draining, process-group kill-tree cleanup,
/// cooperative cancellation, and optional macOS Seatbelt (`sandbox-exec`) confinement.
pub async fn execute_shell_command_sandboxed(
    cmd_str: &str,
    cwd: &Path,
    timeout_ms: u64,
    sandbox_mode: SeatbeltSandboxMode,
    cancel_token: Option<&CancellationToken>,
) -> Result<(Value, bool), String> {
    let home_dir = std::env::var("HOME").ok().map(PathBuf::from);
    let seatbelt = if is_macos_seatbelt_available() {
        build_macos_seatbelt_invocation(sandbox_mode, cwd, home_dir.as_deref())
    } else {
        if sandbox_mode != SeatbeltSandboxMode::Unrestricted {
            return Err("OS sandbox isolation is unavailable; refusing to run sandboxed command unsandboxed".to_string());
        }
        None
    };

    execute_shell_command_with_invocation(cmd_str, cwd, timeout_ms, seatbelt, &[], cancel_token)
        .await
}

/// Shared execution engine supporting custom parameterized Seatbelt SBPL invocations
/// and isolated pseudo-Docker padded-room environment overrides.
pub(crate) async fn execute_shell_command_with_invocation(
    cmd_str: &str,
    cwd: &Path,
    timeout_ms: u64,
    seatbelt: Option<SeatbeltInvocation>,
    env_overrides: &[(String, String)],
    cancel_token: Option<&CancellationToken>,
) -> Result<(Value, bool), String> {
    let sandboxed = seatbelt.is_some();
    let mut cmd = if let Some(ref sb) = seatbelt {
        let mut c = Command::new("/usr/bin/sandbox-exec");
        c.arg("-p").arg(&sb.profile_sbpl);
        for (k, v) in &sb.parameters {
            c.arg(format!("-D{k}={v}"));
        }
        c.arg("--").arg("/bin/sh").arg("-c").arg(cmd_str);
        c
    } else {
        let mut c = Command::new("/bin/sh");
        c.arg("-c").arg(cmd_str);
        c
    };

    cmd.current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for key in SafetyPolicy::sensitive_env_vars() {
        cmd.env_remove(key);
    }
    if sandboxed {
        for key in crate::plumbing::egress_guard::SCRUBBED_NETWORK_ENV_VARS {
            cmd.env_remove(key);
        }
    }
    enrich_shell_environment(&mut cmd);
    for (k, v) in env_overrides {
        cmd.env(k, v);
    }

    #[cfg(unix)]
    cmd.process_group(0);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn shell command: {e}"))?;

    let child_pid = child.id();
    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();
    Box::pin(async move {
        struct ProcessGroupGuard(Option<u32>);
        impl Drop for ProcessGroupGuard {
            fn drop(&mut self) {
                #[cfg(unix)]
                if let Some(pid) = self.0.take() {
                    let _ = std::process::Command::new("kill")
                        .args(["-KILL", &format!("-{pid}")])
                        .status();
                }
            }
        }
        let mut pg_guard = ProcessGroupGuard(child_pid);
        let out_shared = Arc::new(Mutex::new(Vec::<u8>::new()));
        let err_shared = Arc::new(Mutex::new(Vec::<u8>::new()));
        let mut out_task = tokio::spawn(drain_pipe_into_shared(
            stdout_pipe.take(),
            Arc::clone(&out_shared),
            MAX_PIPE_CAPTURE_BYTES,
        ));
        let mut err_task = tokio::spawn(drain_pipe_into_shared(
            stderr_pipe.take(),
            Arc::clone(&err_shared),
            MAX_PIPE_CAPTURE_BYTES,
        ));

        let timeout_dur = Duration::from_millis(timeout_ms.clamp(100, 600_000));
        let outcome = if let Some(tok) = cancel_token {
            tokio::select! {
                biased;
                _ = tok.cancelled() => {
                    Box::pin(kill_process_tree(child_pid)).await;
                    let _ = child.wait().await;
                    out_task.abort();
                    err_task.abort();
                    pg_guard.0 = None;
                    return Err("Command execution cancelled by user".to_string());
                }
                res = tokio::time::timeout(timeout_dur, child.wait()) => res,
            }
        } else {
            tokio::time::timeout(timeout_dur, child.wait()).await
        };

        let take_shared = |shared: &Arc<Mutex<Vec<u8>>>| -> Vec<u8> {
            shared.lock().unwrap_or_else(|e| e.into_inner()).clone()
        };

        match outcome {
            Ok(Ok(status)) => {
                pg_guard.0 = None;
                flush_pipe_tasks(&mut out_task, &mut err_task).await;
                let signal = decode_unix_signal(&status);
                let exit_code = status
                    .code()
                    .or_else(|| signal.map(|s| 128 + s))
                    .unwrap_or(-1);
                let out_bytes = take_shared(&out_shared);
                let err_bytes = take_shared(&err_shared);
                let (cleaned_out, _pty_replies) =
                    SafetyPolicy::strip_and_respond_pty_queries(&out_bytes, 24, 80);
                let stdout = String::from_utf8_lossy(&cleaned_out).into_owned();
                let stderr = String::from_utf8_lossy(&err_bytes).into_owned();
                let mut advisories = Vec::new();
                if let Some(adv) = SafetyPolicy::detect_heredoc_file_redirection(cmd_str) {
                    advisories.push(adv);
                }
                if let Some(adv) = SafetyPolicy::detect_terminal_file_read(cmd_str) {
                    advisories.push(adv);
                }
                if let Some(adv) = SafetyPolicy::detect_foreground_background_guidance(cmd_str) {
                    advisories.push(adv);
                }
                advisories.extend(collect_macos_runtime_advisories(
                    cmd_str,
                    cwd,
                    sandboxed,
                    exit_code,
                    signal,
                    &stdout,
                    &stderr,
                ));
                let mut payload = json!({
                    "exitCode": exit_code,
                    "success": status.success(),
                    "sandboxed": sandboxed,
                    "stdout": stdout,
                    "stderr": stderr
                });
                if let Some(sig) = signal {
                    payload["signal"] = json!(sig);
                    payload["signalName"] = json!(unix_signal_name(sig));
                }
                if !advisories.is_empty() {
                    payload["ergonomicAdvisories"] = json!(advisories);
                }
                Ok((payload, false))
            }
            Ok(Err(e)) => {
                Box::pin(kill_process_tree(child_pid)).await;
                let _ = child.wait().await;
                out_task.abort();
                err_task.abort();
                pg_guard.0 = None;
                Err(format!("Command execution failed: {e}"))
            }
            Err(_) => {
                Box::pin(kill_process_tree(child_pid)).await;
                let _ = child.wait().await;
                pg_guard.0 = None;
                flush_pipe_tasks(&mut out_task, &mut err_task).await;
                let out_bytes = take_shared(&out_shared);
                let err_bytes = take_shared(&err_shared);
                let (cleaned_out, _pty_replies) =
                    SafetyPolicy::strip_and_respond_pty_queries(&out_bytes, 24, 80);
                let stdout = String::from_utf8_lossy(&cleaned_out).into_owned();
                let stderr = String::from_utf8_lossy(&err_bytes).into_owned();
                let mut advisories = collect_macos_runtime_advisories(
                    cmd_str,
                    cwd,
                    sandboxed,
                    -1,
                    None,
                    &stdout,
                    &stderr,
                );
                let emitted_output = !stdout.trim().is_empty() || !stderr.trim().is_empty();
                advisories.push(if emitted_output {
                    format!(
                        "[Timeout Advisory] Command remained running until the {timeout_ms}ms timeout and emitted output (preserved in stdout/stderr). Interactive GUI apps and servers stay running until stopped—use Run Project (⌘R) or a detached launch rather than `open ./binary`."
                    )
                } else {
                    format!(
                        "[Timeout Advisory] Command remained running until the {timeout_ms}ms timeout with no output. If launching a GUI app or long-running server, use Run Project (⌘R) or pass an explicit startup probe."
                    )
                });
                let payload = json!({
                    "exitCode": -1,
                    "success": false,
                    "timed_out": true,
                    "timedOut": true,
                    "timeoutMs": timeout_ms,
                    "sandboxed": sandboxed,
                    "stdout": stdout,
                    "stderr": stderr,
                    "ergonomicAdvisories": advisories
                });
                Ok((payload, false))
            }
        }
    })
    .await
}

/// Executes a child shell command without OS Seatbelt restriction (backwards-compatible entry point).
pub async fn execute_shell_command(
    cmd_str: &str,
    cwd: &Path,
    timeout_ms: u64,
    cancel_token: Option<&CancellationToken>,
) -> Result<(Value, bool), String> {
    execute_shell_command_sandboxed(
        cmd_str,
        cwd,
        timeout_ms,
        SeatbeltSandboxMode::Unrestricted,
        cancel_token,
    )
    .await
}

/// Detects macOS `open <target>` invocations targeting a bare Unix executable (relative or absolute,
/// not a `.app` bundle, directory, URL, or document), which macOS delegates to Terminal.app and triggers Documents TCC denials.
fn detects_open_bare_executable(cmd_str: &str, cwd: &Path) -> bool {
    let tokens: Vec<&str> = cmd_str
        .split(|c: char| c.is_whitespace() || matches!(c, ';' | '&' | '|'))
        .map(|t| t.trim_matches(|c| c == '"' || c == '\''))
        .filter(|t| !t.is_empty())
        .collect();
    let mut i = 0usize;
    while i < tokens.len() {
        let base = tokens[i].rsplit('/').next().unwrap_or(tokens[i]);
        if base == "open" {
            let mut j = i + 1;
            let mut has_explicit_app = false;
            while j < tokens.len() {
                let tok = tokens[j];
                if matches!(tok, "-a" | "-b") {
                    has_explicit_app = true;
                    j += 2;
                    continue;
                }
                if tok.starts_with('-') {
                    j += 1;
                    continue;
                }
                if has_explicit_app {
                    break;
                }
                let lower = tok.to_ascii_lowercase();
                let is_url = lower.contains("://");
                let is_bundle_or_doc = lower.ends_with(".app")
                    || lower.ends_with(".html")
                    || lower.ends_with(".htm")
                    || lower.ends_with(".pdf")
                    || lower.ends_with(".png")
                    || lower.ends_with(".jpg")
                    || lower.ends_with(".svg")
                    || lower.ends_with(".md")
                    || lower.ends_with(".txt")
                    || lower.ends_with(".json");
                let is_dir_ref = tok == "." || tok == ".." || tok.ends_with('/');
                if is_url || is_bundle_or_doc || is_dir_ref {
                    break;
                }
                let resolved = if Path::new(tok).is_absolute() {
                    PathBuf::from(tok)
                } else {
                    cwd.join(tok)
                };
                if let Ok(meta) = std::fs::metadata(&resolved) {
                    if meta.is_dir() {
                        break;
                    }
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        if (meta.permissions().mode() & 0o111) != 0 {
                            return true;
                        }
                        break;
                    }
                }
                if tok.starts_with("./") {
                    return true;
                }
                break;
            }
        }
        i += 1;
    }
    false
}

/// Scans any `.app` bundle referenced by `cmd_str` inside `cwd` for `.dylib` files placed under
/// `Contents/Resources/`—which `codesign --deep` does NOT re-sign on Apple Silicon macOS.
fn diagnose_app_bundle_resource_dylibs(cmd_str: &str, cwd: &Path) -> Option<String> {
    for raw_tok in cmd_str.split(|c: char| c.is_whitespace() || matches!(c, ';' | '&' | '|')) {
        let tok = raw_tok.trim_matches(|c| c == '"' || c == '\'');
        let Some(app_end) = tok.find(".app") else {
            continue;
        };
        let bundle_rel = &tok[..app_end + 4];
        let bundle_path = if Path::new(bundle_rel).is_absolute() {
            PathBuf::from(bundle_rel)
        } else {
            cwd.join(bundle_rel)
        };
        let resources_dir = bundle_path.join("Contents/Resources");
        let Ok(entries) = std::fs::read_dir(&resources_dir) else {
            continue;
        };
        let mut dylibs: Vec<String> = entries
            .flatten()
            .filter_map(|e| e.file_name().to_str().map(String::from))
            .filter(|name| name.ends_with(".dylib"))
            .collect();
        if dylibs.is_empty() {
            continue;
        }
        dylibs.sort();
        let sample = dylibs[0].clone();
        return Some(format!(
            "[macOS Bundle Signing Diagnostic] Found dylib(s) in {bundle_rel}/Contents/Resources/ ({}). macOS `codesign --deep` does NOT re-sign dylibs in Contents/Resources/ after install_name_tool. Explicitly run `codesign --force --sign - \"{bundle_rel}/Contents/Resources/{sample}\"` (or move dylibs to Contents/Frameworks/) before signing the outer .app bundle, and verify each dylib with `codesign -vvv`.",
            dylibs.join(", ")
        ));
    }
    None
}

/// Emits deterministic diagnostics for macOS Seatbelt Keychain isolation, Apple Silicon AMFI SIGKILL (exit 137),
/// LaunchServices crash exits, `.app/Contents/Resources/*.dylib` signing hazards, bare-executable `open` handoffs,
/// and macOS TCC Files & Folders denials.
pub(crate) fn collect_macos_runtime_advisories(
    cmd_str: &str,
    cwd: &Path,
    sandboxed: bool,
    exit_code: i32,
    signal: Option<i32>,
    stdout: &str,
    stderr: &str,
) -> Vec<String> {
    let mut advisories = Vec::new();
    let lower_cmd = cmd_str.to_ascii_lowercase();
    let combined = format!("{stdout}\n{stderr}").to_ascii_lowercase();

    if sandboxed
        && (lower_cmd.contains("find-identity") || lower_cmd.contains("codesign"))
        && (combined.contains("0 valid identities found")
            || combined.contains("keychain")
            || combined.contains("cssmerr")
            || combined.contains("no identity found"))
    {
        advisories.push(
            "[macOS Seatbelt Keychain Advisory] Seatbelt workspace-write mode denies reads to ~/Library/Keychains, so `security find-identity` reports 0 identities even when Developer ID certificates are installed on this Mac. Switch posture to Full Access (Shift+Tab or /yolo) to read Keychain signing identities."
                .to_string(),
        );
    }

    let launch_services_failed = combined.contains("unable to block on application")
        || combined.contains("lsopenurlswithrole() failed");
    if launch_services_failed {
        advisories.push(
            "[macOS LaunchServices Advisory] The `.app` bundle terminated immediately on launch before LaunchServices could track its PID (often AMFI 'Code Signature Invalid' on a modified nested `.dylib` or missing `@rpath` library). Verify every nested binary and dylib with `codesign -vvv` and inspect `~/Library/Logs/DiagnosticReports/*.ips`."
                .to_string(),
        );
    }

    let is_sigkill = exit_code == 137 || signal == Some(9);
    if is_sigkill {
        advisories.push(
            "[macOS SIGKILL Advisory] Command exited with 137 (SIGKILL). On Apple Silicon, launching a newly built .app or binary commonly hits AMFI 'Code Signature Invalid' when a nested .dylib (e.g. under Contents/Resources/ or Contents/Frameworks/) was modified by install_name_tool and not explicitly re-signed before signing the bundle—rather than a Seatbelt sandbox kill. Verify every nested binary/dylib with `codesign -vvv <path>`."
                .to_string(),
        );
    }

    if is_sigkill || launch_services_failed {
        if let Some(bundle_diag) = diagnose_app_bundle_resource_dylibs(cmd_str, cwd) {
            advisories.push(bundle_diag);
        }
    }

    let cwd_lower = cwd.to_string_lossy().to_ascii_lowercase();
    let touches_tcc_folder = cwd_lower.contains("/documents")
        || cwd_lower.contains("/desktop")
        || cwd_lower.contains("/downloads")
        || lower_cmd.contains("/documents")
        || lower_cmd.contains("/desktop")
        || lower_cmd.contains("/downloads");
    if touches_tcc_folder && detects_open_bare_executable(cmd_str, cwd) {
        advisories.push(
            "[macOS Terminal Handoff Advisory] `open <binary>` inside Documents/Desktop/Downloads delegates raw Unix executables to Terminal.app, which macOS TCC frequently blocks ('Terminal is not allowed in Documents'). Run the binary via Run Project (⌘R), execute it directly, or package a properly signed `.app` bundle (signing all nested `.dylib`s before signing the bundle)."
                .to_string(),
        );
    }
    if touches_tcc_folder
        && (combined.contains("operation not permitted")
            || combined.contains("not allowed")
            || combined.contains("not authorized")
            || combined.contains("permission denied"))
    {
        advisories.push(
            "[macOS TCC Files & Folders Advisory] Access inside Documents/Desktop/Downloads was denied by macOS privacy controls. Grant Files & Folders permission to HEAV3NS-CODE (and Terminal, if launching external shells) in System Settings -> Privacy & Security -> Files and Folders, and avoid launching raw executables via `open ./binary` (which delegates to Terminal.app)."
                .to_string(),
        );
    }

    advisories
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_macos_runtime_advisories_detect_keychain_sigkill_open_and_tcc() {
        let kc = collect_macos_runtime_advisories(
            "security find-identity -v -p codesigning",
            Path::new("/Users/tester/Documents/game"),
            true,
            0,
            None,
            "     0 valid identities found\n",
            "",
        );
        assert!(kc.iter().any(|a| a.contains("Seatbelt Keychain Advisory")));

        let sigkill = collect_macos_runtime_advisories(
            "DUSTLINE.app/Contents/MacOS/dustline",
            Path::new("/Users/tester/Documents/game"),
            true,
            137,
            Some(9),
            "",
            "",
        );
        assert!(sigkill
            .iter()
            .any(|a| a.contains("AMFI 'Code Signature Invalid'")));

        let handoff = collect_macos_runtime_advisories(
            "cd /Users/tester/Documents/excite-bike && open -n ./dustline",
            Path::new("/Users/tester/Documents/excite-bike"),
            true,
            0,
            None,
            "",
            "",
        );
        assert!(handoff
            .iter()
            .any(|a| a.contains("Terminal Handoff Advisory")));

        let bundle_open = collect_macos_runtime_advisories(
            "open DUSTLINE.app",
            Path::new("/Users/tester/Documents/excite-bike"),
            true,
            0,
            None,
            "",
            "",
        );
        assert!(bundle_open.is_empty());

        let tcc = collect_macos_runtime_advisories(
            "ls /Users/tester/Documents/excite-bike",
            Path::new("/Users/tester/Documents/excite-bike"),
            true,
            1,
            None,
            "",
            "The application Terminal is not allowed to open files in Documents (Operation not permitted)",
        );
        assert!(tcc
            .iter()
            .any(|a| a.contains("macOS TCC Files & Folders Advisory")));

        assert_eq!(unix_signal_name(9), "SIGKILL");
        assert_eq!(unix_signal_name(6), "SIGABRT");
    }

    #[test]
    fn test_detects_real_executable_paths_and_bundle_resource_dylib_forensics() {
        let root = std::env::temp_dir().join(format!(
            "heav3ns-forensics-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let docs = root.join("Documents/excite-bike");
        let app_res = docs.join("DUSTLINE.app/Contents/Resources");
        let sub_dir = docs.join("src");
        std::fs::create_dir_all(&app_res).unwrap();
        std::fs::create_dir_all(&sub_dir).unwrap();
        std::fs::write(app_res.join("libraylib.550.dylib"), b"stub").unwrap();
        let bin_path = docs.join("dustline");
        std::fs::write(&bin_path, b"#!/bin/sh\necho hi\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&bin_path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }

        // Absolute path to real executable triggers Terminal handoff advisory; real directory does NOT!
        let abs_cmd = format!("open {}", bin_path.display());
        assert!(detects_open_bare_executable(&abs_cmd, &docs));
        assert!(detects_open_bare_executable("open dustline", &docs));
        assert!(!detects_open_bare_executable("open ./src", &docs));

        // LaunchServices crash + Resources/*.dylib triggers exact bundle signing diagnostic
        let ls_adv = collect_macos_runtime_advisories(
            "open -W DUSTLINE.app",
            &docs,
            true,
            0,
            None,
            "",
            "Unable to block on application (GetProcessPID() returned 18446744073709551016)",
        );
        assert!(ls_adv.iter().any(|a| a.contains("LaunchServices Advisory")));
        assert!(ls_adv
            .iter()
            .any(|a| a.contains("Bundle Signing Diagnostic") && a.contains("libraylib.550.dylib")));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn test_timeout_preserves_partial_stdout_and_reports_timed_out() {
        let tmp = std::env::temp_dir();
        let (out, denied) = execute_shell_command_sandboxed(
            "printf 'boot-ok\\n'; sleep 5",
            &tmp,
            250,
            SeatbeltSandboxMode::Unrestricted,
            None,
        )
        .await
        .expect("timeout should return structured payload preserving partial output");
        assert!(!denied);
        assert_eq!(out["timed_out"], json!(true));
        assert_eq!(out["timedOut"], json!(true));
        assert_eq!(out["success"], json!(false));
        assert!(out["stdout"].as_str().unwrap_or("").contains("boot-ok"));
        assert!(out["ergonomicAdvisories"].as_array().is_some_and(|arr| arr
            .iter()
            .any(|v| v.as_str().unwrap_or("").contains("Timeout Advisory"))));
    }
}
