// [LAYER: INFRASTRUCTURE]
//! Concrete filesystem & execution adapter for per-bot pseudo-Docker "Padded Room" containers.
//! Provisions isolated directory trees in external workspace runtime state (`padded_rooms/<container_id>/`):
//! - `rootfs/scratch/` (ephemeral bot scratchpad)
//! - `rootfs/tmp/` (isolated `TMPDIR`)
//! - `rootfs/home/` (isolated virtual `HOME` with empty `.cache`/`.config`/`.local/share`)
//! - `quarantine_cell/` (hermetic forensic drop box for quarantined bots)
//! - `container.json` (persisted policy manifest)
//! - `quarantine_manifest.json` (written whenever Titan quarantines a bot).

use crate::domain::types::runtime::CancellationToken;
use crate::domain::types::sandbox_container_types::PaddedRoomPolicy;
use crate::infrastructure::shell_runner::{execute_shell_command_with_invocation, is_macos_seatbelt_available};
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::padded_room_linux::{
    build_linux_padded_room_bwrap_args, linux_denied_privacy_home_rel_paths,
    linux_isolated_denied_execs, linux_readonly_carveout_subdirs,
};
use crate::plumbing::padded_room_sbpl::{build_padded_room_seatbelt_invocation, container_environment_overrides, PaddedRoomPathsSpec};
use crate::plumbing::secret_envelope::is_secret_env_path;
use crate::plumbing::titan_intent_privacy::sanitize_container_slug;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Materialized canonical paths of a provisioned bot padded room on disk.
#[derive(Debug, Clone)]
pub struct ProvisionedPaddedRoom {
    pub container_id: String,
    pub room_root: PathBuf,
    pub scratch_dir: PathBuf,
    pub tmp_dir: PathBuf,
    pub virtual_home: PathBuf,
    pub quarantine_cell: PathBuf,
}

/// Ensures external runtime `padded_rooms/<container_id>/` exists with symlink-safe `0o700` directory boundaries.
pub fn provision_padded_room(
    workspace_root: &Path,
    bot_id: &str,
    policy: Option<&PaddedRoomPolicy>,
) -> Result<ProvisionedPaddedRoom, String> {
    let container_id = sanitize_container_slug(bot_id);
    let canon_ws = workspace_root
        .canonicalize()
        .unwrap_or_else(|_| workspace_root.to_path_buf());
    let rooms_root = crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir(
        &canon_ws,
    )
    .join("padded_rooms");
    let room_root = rooms_root.join(&container_id);
    let scratch_dir = room_root.join("rootfs").join("scratch");
    let tmp_dir = room_root.join("rootfs").join("tmp");
    let virtual_home = room_root.join("rootfs").join("home");
    let quarantine_cell = room_root.join("quarantine_cell");

    for dir in [
        &scratch_dir,
        &tmp_dir,
        &virtual_home.join(".cache"),
        &virtual_home.join(".config"),
        &virtual_home.join(".local/share"),
        &quarantine_cell,
    ] {
        crate::infrastructure::workspace_state_dir::ensure_private_runtime_dir(dir)
            .map_err(|e| format!("Failed to provision padded-room dir '{}': {e}", dir.display()))?;
    }

    // Symlink escape guard: canonical room_root MUST remain strictly inside canonical rooms_root.
    let canon_rooms_root = rooms_root
        .canonicalize()
        .map_err(|e| format!("Failed to canonicalize padded_rooms root: {e}"))?;
    let canon_room = room_root
        .canonicalize()
        .map_err(|e| format!("Failed to canonicalize padded room '{}': {e}", room_root.display()))?;
    if !canon_room.starts_with(&canon_rooms_root) {
        return Err(format!(
            "CONTAINER_BOUNDARY_ESCAPE: Padded room '{}' escaped root '{}'",
            canon_room.display(),
            canon_rooms_root.display()
        ));
    }

    if let Some(pol) = policy {
        let manifest_path = canon_room.join("container.json");
        if let Ok(bytes) = serde_json::to_vec_pretty(pol) {
            let _ = std::fs::write(manifest_path, bytes);
        }
    }

    Ok(ProvisionedPaddedRoom {
        container_id,
        room_root: canon_room.clone(),
        scratch_dir: canon_room.join("rootfs").join("scratch"),
        tmp_dir: canon_room.join("rootfs").join("tmp"),
        virtual_home: canon_room.join("rootfs").join("home"),
        quarantine_cell: canon_room.join("quarantine_cell"),
    })
}

/// Persists a forensic `quarantine_manifest.json` inside the bot's `quarantine_cell/` when isolated.
pub fn write_quarantine_manifest(
    workspace_root: &Path,
    policy: &PaddedRoomPolicy,
    reason: &str,
    safe_alternative: &str,
) {
    let Ok(room) = provision_padded_room(workspace_root, &policy.bot_id, Some(policy)) else {
        return;
    };
    let manifest = json!({
        "containerId": room.container_id,
        "botId": policy.bot_id,
        "tier": policy.tier,
        "mountMode": policy.mount_mode,
        "egress": policy.egress,
        "intentClass": policy.intent_class,
        "reason": reason,
        "safeAlternative": safe_alternative,
        "quarantinedAtMs": now_ms(),
    });
    if let Ok(bytes) = serde_json::to_vec_pretty(&manifest) {
        let _ = std::fs::write(room.quarantine_cell.join("quarantine_manifest.json"), bytes);
    }
}

/// Executes a shell command inside the bot's pseudo-Docker padded room with strict SBPL confinement
/// and isolated `HOME`/`TMPDIR`/`XDG_*` environment overrides.
pub async fn execute_shell_command_in_padded_room(
    cmd_str: &str,
    workspace_root: &Path,
    cwd: &Path,
    timeout_ms: u64,
    policy: &PaddedRoomPolicy,
    cancel_token: Option<&CancellationToken>,
) -> Result<(Value, bool), String> {
    execute_shell_command_in_padded_room_with_secrets(
        cmd_str,
        workspace_root,
        cwd,
        timeout_ms,
        policy,
        &[],
        cancel_token,
    )
    .await
}

/// Probes the available Linux Bubblewrap (`bwrap`) binary if present.
pub fn find_linux_bwrap_binary() -> Option<PathBuf> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    for cand in ["/usr/bin/bwrap", "/bin/bwrap", "/usr/local/bin/bwrap"] {
        let p = Path::new(cand);
        if p.is_file() {
            return Some(p.to_path_buf());
        }
    }
    None
}

/// Reports the active OS kernel sandbox backend powering padded rooms.
pub fn active_os_sandbox_backend() -> &'static str {
    if is_macos_seatbelt_available() {
        "macos_seatbelt"
    } else if find_linux_bwrap_binary().is_some() {
        "linux_bubblewrap"
    } else {
        "unavailable_fail_closed"
    }
}

/// Executes a shell command inside the bot's pseudo-Docker padded room while blindly injecting
/// host-materialized ephemeral secret env vars directly into the child process (never argv/LLM).
/// Uses macOS Seatbelt (`sandbox-exec`) on macOS or Linux Bubblewrap (`bwrap`) on Linux,
/// and **fails closed** when neither kernel sandbox backend is available.
pub async fn execute_shell_command_in_padded_room_with_secrets(
    cmd_str: &str,
    workspace_root: &Path,
    cwd: &Path,
    timeout_ms: u64,
    policy: &PaddedRoomPolicy,
    injected_env: &[(String, String)],
    cancel_token: Option<&CancellationToken>,
) -> Result<(Value, bool), String> {
    let use_seatbelt = is_macos_seatbelt_available();
    let linux_bwrap = if use_seatbelt {
        None
    } else {
        find_linux_bwrap_binary()
    };
    if !use_seatbelt && linux_bwrap.is_none() {
        return Err(
            "OS sandbox isolation unavailable (neither macOS Seatbelt nor Linux Bubblewrap 'bwrap' found); refusing to execute bot command outside padded room."
                .to_string(),
        );
    }
    let canon_ws = workspace_root
        .canonicalize()
        .unwrap_or_else(|_| workspace_root.to_path_buf());
    let room = provision_padded_room(&canon_ws, &policy.bot_id, Some(policy))?;
    let host_home = std::env::var("HOME")
        .ok()
        .map(PathBuf::from)
        .map(|p| p.canonicalize().unwrap_or(p));

    let spec = PaddedRoomPathsSpec {
        bot_id: &policy.bot_id,
        workspace_root: &canon_ws,
        room_root: &room.room_root,
        scratch_dir: &room.scratch_dir,
        tmp_dir: &room.tmp_dir,
        home_dir_virtual: &room.virtual_home,
        quarantine_cell: &room.quarantine_cell,
        host_home: host_home.as_deref(),
    };
    let effective_cwd = if policy.mount_mode
        == crate::plumbing::padded_room_sbpl::ContainerMountMode::QuarantinedCell
    {
        room.quarantine_cell.as_path()
    } else {
        cwd
    };

    if let Some(bwrap_bin) = linux_bwrap {
        let mut privacy_dirs: Vec<String> = Vec::new();
        let mut devnull_files: Vec<String> = collect_secret_env_files(&canon_ws);
        if let Some(h) = host_home.as_ref() {
            for rel in linux_denied_privacy_home_rel_paths() {
                let p = h.join(rel);
                if p.is_dir() {
                    privacy_dirs.push(p.to_string_lossy().to_string());
                } else if p.is_file() {
                    devnull_files.push(p.to_string_lossy().to_string());
                }
            }
        }
        for raw_extra in &policy.extra_denied_read_paths {
            let trimmed = raw_extra.trim();
            if trimmed.is_empty() {
                continue;
            }
            let p = Path::new(trimmed);
            if p.is_dir() {
                privacy_dirs.push(trimmed.to_string());
            } else if p.is_file() {
                devnull_files.push(trimmed.to_string());
            }
        }
        let ro_carveouts: Vec<String> = linux_readonly_carveout_subdirs()
            .iter()
            .map(|rel| canon_ws.join(rel))
            .filter(|p| p.exists())
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        let denied_execs: Vec<String> = linux_isolated_denied_execs()
            .iter()
            .filter(|p| Path::new(p).is_file())
            .map(|p| (*p).to_string())
            .collect();
        let mut bwrap_args = build_linux_padded_room_bwrap_args(
            &spec,
            policy.mount_mode,
            policy.egress,
            policy.block_host_privacy_execs,
            &[],
            policy.tier.as_slug(),
            &privacy_dirs,
            &ro_carveouts,
            &devnull_files,
            &denied_execs,
            &effective_cwd.to_string_lossy(),
            cmd_str,
        );
        // Inject blind host-materialized secrets cleanly before `--chdir`.
        if !injected_env.is_empty() {
            if let Some(pos) = bwrap_args.iter().position(|a| a == "--chdir") {
                let mut extra = Vec::new();
                for (k, v) in injected_env {
                    if !is_protected_room_env_key(k) {
                        extra.extend(["--setenv".to_string(), k.clone(), v.clone()]);
                    }
                }
                bwrap_args.splice(pos..pos, extra);
            }
        }
        return execute_linux_bwrap_command(
            &bwrap_bin,
            &bwrap_args,
            timeout_ms,
            &room.container_id,
            policy,
            cancel_token,
        )
        .await;
    }

    let invocation = build_padded_room_seatbelt_invocation(
        &spec,
        policy.mount_mode,
        policy.egress,
        policy.block_host_privacy_execs,
        &policy.extra_denied_read_paths,
    );
    let mut env_overrides = container_environment_overrides(
        &policy.bot_id,
        policy.tier.as_slug(),
        &room.tmp_dir,
        &room.virtual_home,
        &room.scratch_dir,
    );
    if policy.egress == crate::plumbing::padded_room_sbpl::ContainerEgressPolicy::AirGapped {
        for &(k, v) in crate::plumbing::egress_guard::AIR_GAP_OFFLINE_ENV_VARS {
            env_overrides.push((k.to_string(), v.to_string()));
        }
    }
    // Append host-materialized blind secret env vars strictly into child memory (never logged/argv).
    // Never allow secretRefs to clobber padded-room isolation env vars!
    for (k, v) in injected_env {
        if !is_protected_room_env_key(k) {
            env_overrides.push((k.clone(), v.clone()));
        }
    }

    let (mut val, denied) = execute_shell_command_with_invocation(
        cmd_str,
        effective_cwd,
        timeout_ms,
        Some(invocation),
        &env_overrides,
        cancel_token,
    )
    .await?;

    if let Some(obj) = val.as_object_mut() {
        obj.insert("paddedRoom".to_string(), json!(true));
        obj.insert("sandboxBackend".to_string(), json!("macos_seatbelt"));
        obj.insert("containerId".to_string(), json!(room.container_id));
        obj.insert("isolationTier".to_string(), json!(policy.tier.as_slug()));
        obj.insert("mountMode".to_string(), json!(policy.mount_mode));
        obj.insert("egressPolicy".to_string(), json!(policy.egress));
    }
    Ok((val, denied))
}

fn is_protected_room_env_key(k: &str) -> bool {
    matches!(
        k,
        "HOME"
            | "TMPDIR"
            | "TEMP"
            | "TMP"
            | "PATH"
            | "LD_PRELOAD"
            | "DYLD_INSERT_LIBRARIES"
            | "HEAV3NS_PADDED_ROOM"
            | "HEAV3NS_CONTAINER_ID"
            | "HEAV3NS_ISOLATION_TIER"
            | "HEAV3NS_SCRATCH_DIR"
    )
}

fn collect_secret_env_files(workspace_root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(workspace_root) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_secret_env_path(&name) {
                out.push(path.to_string_lossy().to_string());
            }
        }
    }
    out.sort();
    out
}

async fn execute_linux_bwrap_command(
    bwrap_bin: &Path,
    args: &[String],
    timeout_ms: u64,
    container_id: &str,
    policy: &PaddedRoomPolicy,
    cancel_token: Option<&CancellationToken>,
) -> Result<(Value, bool), String> {
    use std::process::Stdio;
    use std::time::Duration;
    let mut cmd = tokio::process::Command::new(bwrap_bin);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let dur = Duration::from_millis(timeout_ms.clamp(100, 600_000));
    let output_res = if let Some(tok) = cancel_token {
        tokio::select! {
            biased;
            _ = tok.cancelled() => return Err("Command execution cancelled by user".to_string()),
            r = tokio::time::timeout(dur, cmd.output()) => r,
        }
    } else {
        tokio::time::timeout(dur, cmd.output()).await
    };
    match output_res {
        Ok(Ok(out)) => {
            let exit_code = out.status.code().unwrap_or(-1);
            let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
            let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
            Ok((
                json!({
                    "exitCode": exit_code,
                    "success": out.status.success(),
                    "sandboxed": true,
                    "paddedRoom": true,
                    "sandboxBackend": "linux_bubblewrap",
                    "containerId": container_id,
                    "isolationTier": policy.tier.as_slug(),
                    "mountMode": policy.mount_mode,
                    "egressPolicy": policy.egress,
                    "stdout": stdout,
                    "stderr": stderr,
                }),
                false,
            ))
        }
        Ok(Err(e)) => Err(format!("Linux bwrap execution failed: {e}")),
        Err(_) => Ok((
            json!({
                "exitCode": -1,
                "success": false,
                "timed_out": true,
                "timedOut": true,
                "timeoutMs": timeout_ms,
                "sandboxed": true,
                "paddedRoom": true,
                "sandboxBackend": "linux_bubblewrap",
                "containerId": container_id,
                "isolationTier": policy.tier.as_slug(),
                "stdout": "",
                "stderr": "Command timed out inside Linux Bubblewrap padded room",
            }),
            false,
        )),
    }
}

/// Removes ephemeral files inside a bot's `rootfs/scratch/` and `rootfs/tmp/` and returns reclaimed bytes.
/// Preserves `quarantine_cell/` forensic evidence unless explicitly deleted by the operator.
pub fn purge_padded_room_scratch(workspace_root: &Path, bot_id: &str) -> Result<u64, String> {
    let container_id = sanitize_container_slug(bot_id);
    let base = crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir(
        workspace_root,
    )
    .join("padded_rooms")
    .join(container_id)
    .join("rootfs");
    let mut reclaimed = 0u64;
    for sub in ["scratch", "tmp"] {
        let dir = base.join(sub);
        if !dir.is_dir() {
            continue;
        }
        reclaimed = reclaimed.saturating_add(dir_usage_bytes(&dir));
        std::fs::remove_dir_all(&dir)
            .map_err(|e| format!("Failed to purge padded-room '{sub}': {e}"))?;
        crate::infrastructure::workspace_state_dir::ensure_private_runtime_dir(&dir)
            .map_err(|e| format!("Failed to recreate padded-room '{sub}': {e}"))?;
    }
    Ok(reclaimed)
}

/// Computes total disk usage (bounded traversal) of a bot's padded room in bytes.
pub fn padded_room_disk_bytes(workspace_root: &Path, bot_id: &str) -> u64 {
    let container_id = sanitize_container_slug(bot_id);
    let room_root = crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir(
        workspace_root,
    )
    .join("padded_rooms")
    .join(container_id);
    if !room_root.is_dir() {
        return 0;
    }
    dir_usage_bytes(&room_root)
}

fn dir_usage_bytes(root: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![root.to_path_buf()];
    let mut visited = 0usize;
    while let Some(cur) = stack.pop() {
        if visited > 4_096 {
            break;
        }
        visited += 1;
        let Ok(entries) = std::fs::read_dir(&cur) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(entry.path());
            } else if let Ok(meta) = entry.metadata() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}
