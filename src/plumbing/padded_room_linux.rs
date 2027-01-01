// [LAYER: PLUMBING]
//! Pure, stateless Linux **Bubblewrap (`bwrap`)** pseudo-Docker "Padded Room" argument generator
//! (`0% I/O`). Mirrors Flatpak / Bubblewrap least-privilege namespace isolation:
//! - `--unshare-user`, `--unshare-pid`, `--unshare-ipc`, `--unshare-uts`, `--unshare-cgroup-try`
//! - `--unshare-net` when `ContainerEgressPolicy::AirGapped` (kernel-enforced zero network!)
//! - `--clearenv` with explicit safe allowlist + isolated virtual `HOME`/`TMPDIR`/`XDG_*`
//! - Default `--ro-bind / /` with mount-mode write jails (`QuarantinedCell`, `ReadOnly`, `ScratchOnly`, `WorkspaceScoped`)
//! - Cross-container masking (`--tmpfs` over `.heav3ns/padded_rooms` & `.heav3ns/keychain`)
//! - Host privacy `--tmpfs` masks and `--ro-bind /dev/null` masks over `.env*` secret files
//!   (leaving `.env.example`, `.env.sample`, `.env.template`, `.env.dist` readable).

use crate::plumbing::egress_guard::AIR_GAP_OFFLINE_ENV_VARS;
use crate::plumbing::padded_room_sbpl::{
    container_environment_overrides, ContainerEgressPolicy, ContainerMountMode, PaddedRoomPathsSpec,
};
use crate::plumbing::titan_intent_privacy::DENIED_PRIVACY_HOME_REL_PATHS;
use std::path::Path;

const READONLY_CARVEOUT_SUBDIRS: &[&str] = &[
    ".git/hooks",
    ".git/config",
    ".githooks",
    ".heav3ns",
    ".meow-joy",
    ".codewhale",
    ".agents",
    ".claude",
];

const LINUX_ISOLATED_DENIED_EXECS: &[&str] = &[
    "/usr/bin/xclip",
    "/usr/bin/xsel",
    "/usr/bin/wl-paste",
    "/usr/bin/wl-copy",
    "/usr/bin/secret-tool",
    "/usr/bin/xdg-open",
];

/// Builds a parameterized `/usr/bin/bwrap` CLI argument vector enforcing Linux kernel
/// namespace, mount, privacy, `.env`, and air-gap isolation for a bot's padded room.
///
/// `existing_env_files` contains canonical absolute paths of discovered `.env*` secret files
/// inside the workspace that must be masked with `/dev/null` inside the container.
/// `existing_ro_carveouts` contains existing read-only carve-out paths (since `bwrap` requires
/// bind targets to exist before mounting).
#[allow(clippy::too_many_arguments)]
pub fn build_linux_padded_room_bwrap_args(
    spec: &PaddedRoomPathsSpec<'_>,
    mount_mode: ContainerMountMode,
    egress: ContainerEgressPolicy,
    block_host_privacy_execs: bool,
    extra_denied_read_paths: &[String],
    tier_slug: &str,
    existing_privacy_paths: &[String],
    existing_ro_carveouts: &[String],
    existing_env_files: &[String],
    existing_denied_execs: &[String],
    effective_cwd: &str,
    cmd_str: &str,
) -> Vec<String> {
    let mut args = vec![
        "--die-with-parent".to_string(),
        "--new-session".to_string(),
        "--unshare-user".to_string(),
        "--unshare-pid".to_string(),
        "--unshare-ipc".to_string(),
        "--unshare-uts".to_string(),
        "--unshare-cgroup-try".to_string(),
    ];

    if egress == ContainerEgressPolicy::AirGapped {
        // Kernel network namespace isolation: zero sockets, zero DNS, zero loopback!
        args.push("--unshare-net".to_string());
    }

    // Default read-only rootfs + minimal virtual filesystems
    args.extend([
        "--ro-bind".to_string(), "/".to_string(), "/".to_string(),
        "--proc".to_string(), "/proc".to_string(),
        "--dev".to_string(), "/dev".to_string(),
    ]);

    let scratch = spec.scratch_dir.to_string_lossy().to_string();
    let tmp = spec.tmp_dir.to_string_lossy().to_string();
    let vhome = spec.home_dir_virtual.to_string_lossy().to_string();
    let qcell = spec.quarantine_cell.to_string_lossy().to_string();
    let ws = spec.workspace_root.to_string_lossy().to_string();
    let room = spec.room_root.to_string_lossy().to_string();

    // Mount-mode write jail
    match mount_mode {
        ContainerMountMode::QuarantinedCell => {
            args.extend(["--bind".to_string(), qcell.clone(), qcell]);
        }
        ContainerMountMode::ReadOnly => {
            // Zero writable binds outside /dev/null.
        }
        ContainerMountMode::ScratchOnly => {
            args.extend([
                "--bind".to_string(), scratch.clone(), scratch.clone(),
                "--bind".to_string(), tmp.clone(), tmp.clone(),
                "--bind".to_string(), vhome.clone(), vhome.clone(),
            ]);
        }
        ContainerMountMode::WorkspaceScoped => {
            args.extend([
                "--bind".to_string(), ws.clone(), ws.clone(),
                "--bind".to_string(), scratch.clone(), scratch.clone(),
                "--bind".to_string(), tmp.clone(), tmp.clone(),
                "--bind".to_string(), vhome.clone(), vhome.clone(),
            ]);
            for ro in existing_ro_carveouts {
                args.extend(["--ro-bind".to_string(), ro.clone(), ro.clone()]);
            }
        }
    }

    // Mask external runtime state BEFORE binding this bot's own room so sibling bots,
    // keychains, context shards, WALs, and other workspaces are completely hidden!
    if let Some(ext_ns) = spec
        .room_root
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .filter(|p| p.file_name().and_then(|n| n.to_str()) == Some("workspace-state"))
    {
        args.extend(["--tmpfs".to_string(), ext_ns.to_string_lossy().to_string()]);
    }
    if let Some(h) = spec.host_home {
        let ws_state_dir = h
            .join(".heav3ns/workspace-state")
            .to_string_lossy()
            .to_string();
        args.extend(["--tmpfs".to_string(), ws_state_dir]);
    }

    // Cross-container isolation: mask all sibling padded rooms with empty tmpfs,
    // then expose ONLY this bot's own room!
    let rooms_parent = spec
        .room_root
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| spec.workspace_root.join(".heav3ns/padded_rooms"))
        .to_string_lossy()
        .to_string();
    args.extend(["--tmpfs".to_string(), rooms_parent]);
    match mount_mode {
        ContainerMountMode::QuarantinedCell => {
            let q = spec.quarantine_cell.to_string_lossy().to_string();
            args.extend(["--bind".to_string(), q.clone(), q]);
        }
        ContainerMountMode::ReadOnly => {
            args.extend(["--ro-bind".to_string(), room.clone(), room]);
        }
        ContainerMountMode::ScratchOnly | ContainerMountMode::WorkspaceScoped => {
            args.extend([
                "--ro-bind".to_string(), room.clone(), room,
                "--bind".to_string(), scratch.clone(), scratch,
                "--bind".to_string(), tmp.clone(), tmp,
                "--bind".to_string(), vhome.clone(), vhome,
            ]);
        }
    }

    // Mask workspace `.heav3ns/keychain` unconditionally with empty tmpfs!
    let kc_dir = spec
        .workspace_root
        .join(".heav3ns/keychain")
        .to_string_lossy()
        .to_string();
    args.extend(["--tmpfs".to_string(), kc_dir]);

    // Mask host privacy stores with empty tmpfs (defeats direct & symlinked reads!)
    for p in existing_privacy_paths {
        args.extend(["--tmpfs".to_string(), p.clone()]);
    }
    for extra in extra_denied_read_paths {
        let t = extra.trim();
        if !t.is_empty() {
            args.extend(["--tmpfs".to_string(), t.to_string()]);
        }
    }

    // Mask workspace `.env` and secret `.env.*` files with `/dev/null` (templates remain readable!)
    for env_file in existing_env_files {
        args.extend(["--ro-bind".to_string(), "/dev/null".to_string(), env_file.clone()]);
    }

    // Mask host clipboard/secret/launcher binaries when Restricted/Quarantined
    if block_host_privacy_execs {
        for bin in existing_denied_execs {
            args.extend(["--ro-bind".to_string(), "/dev/null".to_string(), bin.clone()]);
        }
    }

    // Clean environment with isolated virtual HOME/TMPDIR/XDG_* + offline flags when AirGapped
    args.push("--clearenv".to_string());
    args.extend([
        "--setenv".to_string(),
        "PATH".to_string(),
        "/usr/local/bin:/usr/bin:/bin".to_string(),
        "--setenv".to_string(),
        "TERM".to_string(),
        "xterm-256color".to_string(),
    ]);
    for (k, v) in container_environment_overrides(
        spec.bot_id,
        tier_slug,
        spec.tmp_dir,
        spec.home_dir_virtual,
        spec.scratch_dir,
    ) {
        args.extend(["--setenv".to_string(), k, v]);
    }
    if egress == ContainerEgressPolicy::AirGapped {
        for &(k, v) in AIR_GAP_OFFLINE_ENV_VARS {
            args.extend(["--setenv".to_string(), k.to_string(), v.to_string()]);
        }
    }

    args.extend([
        "--chdir".to_string(),
        effective_cwd.to_string(),
        "--".to_string(),
        "/bin/sh".to_string(),
        "-c".to_string(),
        cmd_str.to_string(),
    ]);

    args
}

/// Returns canonical read-only carve-out relative subdirectories for Linux `bwrap`.
pub fn linux_readonly_carveout_subdirs() -> &'static [&'static str] {
    READONLY_CARVEOUT_SUBDIRS
}

/// Returns privacy-sensitive host home-relative directories to mask on Linux `bwrap`.
pub fn linux_denied_privacy_home_rel_paths() -> &'static [&'static str] {
    DENIED_PRIVACY_HOME_REL_PATHS
}

/// Returns Linux clipboard/secret/launcher binaries to mask when isolated.
pub fn linux_isolated_denied_execs() -> &'static [&'static str] {
    LINUX_ISOLATED_DENIED_EXECS
}
