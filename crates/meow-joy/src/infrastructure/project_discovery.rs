// [LAYER: INFRASTRUCTURE]
//! Zero-`unsafe`, timeout-bounded cross-workspace runnable target discovery, local TCP port
//! allocation, and PID-identity-verified port reclamation.

use crate::infrastructure::hygiene_ops::run_command_with_timeout;
use crate::infrastructure::workspace_fs::read_text_file_bounded;
use crate::plumbing::hash_utils::fnv1a_32;
use crate::plumbing::project_run_diagnostics::infer_node_script_preview_url;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::net::{SocketAddr, TcpListener as StdTcpListener};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomRunTarget {
    pub command: String,
    pub cwd: String,
    pub preview: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortOccupant {
    pub pid: u32,
    pub command: String,
}

/// Builds a deterministic run target descriptor for `project.discover`.
pub fn make_target_with_kind(
    id: &str,
    title: &str,
    command: &str,
    cwd: &str,
    preview: Option<&str>,
    kind: &str,
) -> Value {
    let rev_src = format!("{id}|{kind}|{command}|{cwd}|{}", preview.unwrap_or(""));
    let revision = format!("{:08x}", fnv1a_32(rev_src.as_bytes()));
    let mut obj = json!({
        "id": id,
        "title": title,
        "name": if command.is_empty() { title } else { command },
        "command": command,
        "cwd": cwd,
        "workingDirectory": cwd,
        "revision": revision,
        "kind": kind
    });
    if let Some(p) = preview {
        obj["preview"] = json!(p);
    }
    obj
}

pub fn make_target(
    id: &str,
    title: &str,
    command: &str,
    cwd: &str,
    preview: Option<&str>,
) -> Value {
    make_target_with_kind(id, title, command, cwd, preview, "command")
}

/// Persists custom run configurations outside the repository (`~/.heav3ns/run-configs/`)
/// so they survive restarts without dirtying Git working trees.
fn custom_config_path(workspace_root: &Path) -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    let canon = workspace_root
        .canonicalize()
        .unwrap_or_else(|_| workspace_root.to_path_buf());
    let key = format!("{:08x}", fnv1a_32(canon.to_string_lossy().as_bytes()));
    Some(
        PathBuf::from(home)
            .join(".heav3ns")
            .join("run-configs")
            .join(format!("{key}.json")),
    )
}

pub fn load_persisted_custom_target(workspace_root: &Path) -> Option<CustomRunTarget> {
    let path = custom_config_path(workspace_root)?;
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

/// Atomically persists a custom run target via shared `state_io::write_bytes_atomic` (cleans up temp on error).
pub fn save_persisted_custom_target(workspace_root: &Path, target: &CustomRunTarget) {
    let Some(path) = custom_config_path(workspace_root) else {
        return;
    };
    if let Ok(serialized) = serde_json::to_string_pretty(target) {
        let _ = crate::infrastructure::state_io::write_bytes_atomic(&path, serialized.as_bytes());
    }
}

/// Discovers runnable targets across Static Web, Node/Bun/PNPM/Yarn, Rust, Swift, Python, Go, Makefile, and macOS `.app` bundles.
pub fn discover_workspace_targets(
    workspace_root: &Path,
    in_memory_custom: Option<&CustomRunTarget>,
) -> Vec<Value> {
    let mut targets = Vec::new();
    let persisted = if in_memory_custom.is_none() {
        load_persisted_custom_target(workspace_root)
    } else {
        None
    };
    if let Some(custom) = in_memory_custom.or(persisted.as_ref()) {
        targets.push(make_target(
            "custom",
            "Custom Run Command",
            &custom.command,
            &custom.cwd,
            custom.preview.as_deref(),
        ));
    }

    // 1. Node / TypeScript / Bun / PNPM / Yarn projects
    if workspace_root.join("package.json").exists() {
        let pm = detect_node_package_manager(workspace_root);
        let run_prefix = match pm {
            "bun" => "bun run",
            "pnpm" => "pnpm run",
            "yarn" => "yarn",
            _ => "npm run",
        };
        if let Ok(raw) = read_text_file_bounded(&workspace_root.join("package.json"), 1024 * 1024) {
            if let Ok(pkg) = serde_json::from_str::<Value>(&raw) {
                if let Some(scripts) = pkg.get("scripts").and_then(Value::as_object) {
                    for (script_key, id, label) in [
                        ("dev", "npm-dev", "Development Server"),
                        ("start", "npm-start", "Start App"),
                        ("preview", "npm-preview", "Preview Build"),
                    ] {
                        if let Some(script_cmd) = scripts.get(script_key).and_then(Value::as_str) {
                            let full_cmd = if script_key == "start" && pm == "npm" {
                                "npm start".to_string()
                            } else {
                                format!("{run_prefix} {script_key}")
                            };
                            let preview =
                                infer_node_script_preview_url(script_key, script_cmd, &pkg);
                            targets.push(make_target(
                                id,
                                &format!("{label} ({full_cmd})"),
                                &full_cmd,
                                ".",
                                preview.as_deref(),
                            ));
                        }
                    }
                }
            }
        }
        let test_cmd = match pm {
            "bun" => "bun test",
            "pnpm" => "pnpm test",
            "yarn" => "yarn test",
            _ => "npm test",
        };
        targets.push(make_target(
            "npm-test",
            &format!("Node Test Suite ({test_cmd})"),
            test_cmd,
            ".",
            None,
        ));
    }

    // 2. Built-in Static Web Preview
    if workspace_root.join("index.html").is_file() {
        targets.push(make_target_with_kind(
            "web-preview",
            "Built-in Web Preview (index.html)",
            "",
            ".",
            Some("http://127.0.0.1:4173/"),
            "static",
        ));
    } else if workspace_root.join("public/index.html").is_file() {
        targets.push(make_target_with_kind(
            "web-preview-public",
            "Built-in Web Preview (public/index.html)",
            "",
            "public",
            Some("http://127.0.0.1:4173/"),
            "static",
        ));
    } else if workspace_root.join("dist/index.html").is_file() {
        targets.push(make_target_with_kind(
            "web-preview-dist",
            "Built-in Web Preview (dist/index.html)",
            "",
            "dist",
            Some("http://127.0.0.1:4173/"),
            "static",
        ));
    }

    // 3. Rust projects
    if workspace_root.join("Cargo.toml").exists() {
        targets.push(make_target(
            "cargo-run",
            "Run Rust App (cargo run)",
            "cargo run",
            ".",
            None,
        ));
        targets.push(make_target(
            "cargo-test",
            "Rust Test Suite (cargo test)",
            "cargo test",
            ".",
            None,
        ));
        if workspace_root.join("src/core/flight_runner.rs").exists() {
            targets.push(make_target(
                "flight-suite",
                "Agent Flight Verification (--flight)",
                "cargo run -- --flight",
                ".",
                None,
            ));
        }
    }

    // 4. Swift projects
    if workspace_root.join("native/Package.swift").exists() {
        targets.push(make_target(
            "swift-native-test",
            "Native macOS AppKit Tests (swift test)",
            "swift test",
            "native",
            None,
        ));
    } else if workspace_root.join("Package.swift").exists() {
        targets.push(make_target(
            "swift-test",
            "Swift Package Tests (swift test)",
            "swift test",
            ".",
            None,
        ));
    }

    // 5. Python projects (Django / FastAPI / Flask / Script)
    discover_python_targets(workspace_root, &mut targets);

    // 6. Go projects
    if workspace_root.join("go.mod").exists() {
        targets.push(make_target(
            "go-run",
            "Run Go App (go run .)",
            "go run .",
            ".",
            None,
        ));
        targets.push(make_target(
            "go-test",
            "Go Test Suite (go test ./...)",
            "go test ./...",
            ".",
            None,
        ));
    }

    // 7. Makefile targets
    if workspace_root.join("Makefile").exists() {
        if let Ok(makefile) = read_text_file_bounded(&workspace_root.join("Makefile"), 512 * 1024) {
            for (name, id, label) in [
                ("run", "make-run", "Run Project (make run)"),
                ("dev", "make-dev", "Development Target (make dev)"),
                ("open", "make-open", "Launch App (make open)"),
            ] {
                if makefile_has_target(&makefile, name) {
                    targets.push(make_target(id, label, &format!("make {name}"), ".", None));
                }
            }
        }
    }

    // 8. macOS .app bundles in workspace root
    for app_name in discover_macos_app_bundles(workspace_root) {
        let slug = app_name
            .trim_end_matches(".app")
            .to_ascii_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect::<String>();
        let quoted = app_name.replace('\'', "'\\''");
        targets.push(make_target(
            &format!("app-{slug}"),
            &format!("Launch {app_name}"),
            &format!("open -W './{quoted}'"),
            ".",
            None,
        ));
    }

    if targets.is_empty() {
        targets.push(make_target(
            "workspace-status",
            "Workspace Status Check",
            "git status --short",
            ".",
            None,
        ));
    }
    targets
}

fn detect_node_package_manager(workspace_root: &Path) -> &'static str {
    if workspace_root.join("bun.lockb").exists() || workspace_root.join("bun.lock").exists() {
        "bun"
    } else if workspace_root.join("pnpm-lock.yaml").exists() {
        "pnpm"
    } else if workspace_root.join("yarn.lock").exists() {
        "yarn"
    } else {
        "npm"
    }
}

fn discover_python_targets(workspace_root: &Path, targets: &mut Vec<Value>) {
    if workspace_root.join("manage.py").is_file() {
        targets.push(make_target(
            "django-runserver",
            "Django Dev Server (manage.py runserver)",
            "python3 manage.py runserver 127.0.0.1:8000",
            ".",
            Some("http://127.0.0.1:8000"),
        ));
    }
    for entry_file in ["main.py", "app.py", "server.py"] {
        let path = workspace_root.join(entry_file);
        if !path.is_file() {
            continue;
        }
        let preview = std::fs::read_to_string(&path).ok().and_then(|src| {
            let lower = src.to_ascii_lowercase();
            if lower.contains("fastapi") || lower.contains("uvicorn") {
                Some("http://127.0.0.1:8000")
            } else if lower.contains("flask") {
                Some("http://127.0.0.1:5000")
            } else {
                None
            }
        });
        let slug = entry_file.trim_end_matches(".py");
        targets.push(make_target(
            &format!("python-{slug}"),
            &format!("Run Python ({entry_file})"),
            &format!("python3 {entry_file}"),
            ".",
            preview,
        ));
        break;
    }
}

fn makefile_has_target(makefile: &str, name: &str) -> bool {
    makefile.lines().any(|line| {
        if line.starts_with('\t') || line.starts_with('#') {
            return false;
        }
        let Some((lhs, rest)) = line.split_once(':') else {
            return false;
        };
        if rest.starts_with('=') {
            return false;
        }
        lhs.split_whitespace().any(|tok| tok == name)
    })
}

fn discover_macos_app_bundles(workspace_root: &Path) -> Vec<String> {
    let mut apps = Vec::new();
    let Ok(entries) = std::fs::read_dir(workspace_root) else {
        return apps;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(String::from) else {
            continue;
        };
        if name.ends_with(".app")
            && !name.starts_with('.')
            && path.join("Contents/Info.plist").is_file()
        {
            apps.push(name);
        }
    }
    apps.sort();
    apps.truncate(8);
    apps
}

/// Checks whether an IPv6 loopback bind on `port` is either free or unsupported (IPv6-disabled host).
fn is_ipv6_loopback_clear(port: u16) -> bool {
    match StdTcpListener::bind(SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], port))) {
        Ok(_) => true,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => false,
        Err(_) => true, // IPv6 disabled on host; IPv4 availability suffices.
    }
}

/// Checks whether a local TCP port is free on both IPv4 (`127.0.0.1`) and IPv6 (`[::1]`).
pub fn is_local_port_available(port: u16) -> bool {
    if port == 0 {
        return false;
    }
    if StdTcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port))).is_err() {
        return false;
    }
    is_ipv6_loopback_clear(port)
}

/// Binds a non-blocking, non-colliding loopback TCP listener on `127.0.0.1`, preferring
/// `preferred_port`, falling back to `preferred+1..=preferred+24`, then OS ephemeral port `0`.
/// Handles IPv6-disabled hosts cleanly without falsely rejecting preferred ports.
pub fn bind_free_loopback_listener(
    preferred_port: Option<u16>,
) -> Result<(StdTcpListener, bool), String> {
    if let Some(pref) = preferred_port.filter(|&p| p >= 1024) {
        if let Ok(listener) = StdTcpListener::bind(SocketAddr::from(([127, 0, 0, 1], pref))) {
            if is_ipv6_loopback_clear(pref) {
                listener
                    .set_nonblocking(true)
                    .map_err(|e| format!("Failed to configure non-blocking listener: {e}"))?;
                return Ok((listener, false));
            }
        }
        for offset in 1u16..=24 {
            if let Some(candidate) = pref.checked_add(offset) {
                if let Ok(listener) =
                    StdTcpListener::bind(SocketAddr::from(([127, 0, 0, 1], candidate)))
                {
                    if is_ipv6_loopback_clear(candidate) {
                        listener.set_nonblocking(true).map_err(|e| {
                            format!("Failed to configure non-blocking listener: {e}")
                        })?;
                        return Ok((listener, true));
                    }
                }
            }
        }
    }
    let listener = StdTcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
        .map_err(|e| format!("Failed to bind local preview server: {e}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("Failed to configure non-blocking listener: {e}"))?;
    Ok((listener, preferred_port.is_some()))
}

/// Allocates an available local port, preferring `preferred`, then `preferred+1..preferred+24`,
/// then an OS-assigned ephemeral port. Returns `(port, was_reassigned)`.
pub fn allocate_free_local_port(preferred: Option<u16>) -> Option<(u16, bool)> {
    if let Some(pref) = preferred.filter(|&p| p >= 1024) {
        if is_local_port_available(pref) {
            return Some((pref, false));
        }
        for offset in 1u16..=24 {
            if let Some(cand) = pref.checked_add(offset) {
                if is_local_port_available(cand) {
                    return Some((cand, true));
                }
            }
        }
    }
    for _ in 0..8 {
        if let Ok(l) = StdTcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))) {
            if let Ok(addr) = l.local_addr() {
                let p = addr.port();
                drop(l);
                if is_local_port_available(p) {
                    return Some((p, preferred.is_some()));
                }
            }
        }
    }
    None
}

/// Timeout-bounded read-only inspection of the process listening on `port` (macOS/Unix via `lsof`).
pub fn inspect_port_occupant(port: u16) -> Option<PortOccupant> {
    let port_flag = format!("-iTCP:{port}");
    let args = ["-nP", port_flag.as_str(), "-sTCP:LISTEN", "-Fpc"];
    let timeout_ms = 3_000;

    let out = {
        let mut cmd = Command::new("/usr/sbin/lsof");
        cmd.args(args);
        run_command_with_timeout(cmd, timeout_ms).ok().or_else(|| {
            let mut fallback = Command::new("lsof");
            fallback.args(args);
            run_command_with_timeout(fallback, timeout_ms).ok()
        })
    }?;

    let text = String::from_utf8_lossy(&out.stdout);
    let mut pid: Option<u32> = None;
    let mut cmd_name: Option<String> = None;
    for line in text.lines() {
        if let Some(p) = line.strip_prefix('p') {
            if let Ok(parsed) = p.trim().parse::<u32>() {
                pid = Some(parsed);
            }
        } else if let Some(c) = line.strip_prefix('c') {
            let trimmed = c.trim();
            if !trimmed.is_empty() {
                cmd_name = Some(trimmed.to_string());
            }
        }
        if pid.is_some() && cmd_name.is_some() {
            break;
        }
    }
    Some(PortOccupant {
        pid: pid?,
        command: cmd_name.unwrap_or_else(|| "process".to_string()),
    })
}

#[cfg(unix)]
fn send_posix_signal_safe(pid: u32, signal: &str) -> bool {
    if pid <= 1 || pid > i32::MAX as u32 {
        return false;
    }
    let pid_str = pid.to_string();
    let mut cmd = Command::new("/bin/kill");
    cmd.args([signal, "--", &pid_str]);
    if let Ok(out) = run_command_with_timeout(cmd, 2_000) {
        return out.status.success();
    }
    let mut fallback = Command::new("kill");
    fallback.args([signal, "--", &pid_str]);
    run_command_with_timeout(fallback, 2_000)
        .ok()
        .is_some_and(|out| out.status.success())
}

/// Safely reclaims a conflicting local TCP listener when explicitly requested by the user.
/// Zero `unsafe`: validates PID bounds (`1 < pid <= i32::MAX`), blocks PID 1 / self / macOS system
/// daemons, and re-verifies port-occupant identity before escalating from `SIGTERM` to `SIGKILL`.
pub fn reclaim_port_listener(port: u16) -> Result<Option<PortOccupant>, String> {
    if is_local_port_available(port) {
        return Ok(None);
    }
    let Some(occupant) = inspect_port_occupant(port) else {
        return Err(format!(
            "Port {port} is busy, but the listening process could not be inspected."
        ));
    };
    let my_pid = std::process::id();
    let blocked_daemons = [
        "launchd",
        "ControlCenter",
        "AirPlayXPCHelper",
        "mDNSResponder",
        "rapportd",
        "sharingd",
    ];
    if occupant.pid <= 1
        || occupant.pid > i32::MAX as u32
        || occupant.pid == my_pid
        || blocked_daemons
            .iter()
            .any(|d| d.eq_ignore_ascii_case(&occupant.command))
    {
        return Err(format!(
            "Refusing to stop system process '{}' (PID {}) holding port {port}; use a free port instead.",
            occupant.command, occupant.pid
        ));
    }

    #[cfg(unix)]
    {
        let _ = send_posix_signal_safe(occupant.pid, "-TERM");
        for _ in 0..30 {
            if is_local_port_available(port) {
                return Ok(Some(occupant));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        // Re-verify occupant identity before SIGKILL so PID reuse can never kill an unrelated process.
        if let Some(current) = inspect_port_occupant(port) {
            if current.pid == occupant.pid && current.command == occupant.command {
                let _ = send_posix_signal_safe(occupant.pid, "-KILL");
                for _ in 0..20 {
                    if is_local_port_available(port) {
                        return Ok(Some(occupant));
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    }

    if is_local_port_available(port) {
        Ok(Some(occupant))
    } else {
        Err(format!(
            "Process '{}' (PID {}) did not release port {port} in time.",
            occupant.command, occupant.pid
        ))
    }
}
