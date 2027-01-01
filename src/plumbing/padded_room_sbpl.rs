// [LAYER: PLUMBING]
//! Pure, stateless pseudo-Docker "Padded Room" macOS Seatbelt SBPL generator.
//! Zero I/O: callers pass already-resolved paths and receive a parameterized
//! `/usr/bin/sandbox-exec` invocation (`-p <sbpl>` + `-DKEY=VALUE`) that enforces:
//! - Isolated per-bot `scratch/`, `tmp/`, `home/`, and `quarantine_cell/` mounts
//! - Last-match-wins read denial of extreme privacy host stores (Mail, Messages, Cookies, Browsers, Keychains, SSH, etc.)
//! - Strict mount-mode write jails (`QuarantinedCell`, `ReadOnly`, `ScratchOnly`, `WorkspaceScoped`)
//! - Strict network egress cutoffs (`AirGapped`, `LoopbackOnly`, `Standard`)
//! - Execution denial of host-privacy escape binaries (`osascript`, `security`, `pbpaste`, `pbcopy`) under isolation.

use crate::plumbing::seatbelt_profile::SeatbeltInvocation;
use crate::plumbing::titan_intent_privacy::{sanitize_container_slug, DENIED_PRIVACY_HOME_REL_PATHS};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Effective filesystem mount policy for a bot's pseudo-Docker padded room.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ContainerMountMode {
    /// Hermetic quarantine cell: writes strictly jailed to `quarantine_cell/` only.
    QuarantinedCell,
    /// Strictly read-only workspace view (no writes to workspace or `/tmp`).
    ReadOnly,
    /// Ephemeral scratchpad only: writes allowed ONLY inside bot's `scratch/` and `tmp/`.
    ScratchOnly,
    /// Standard padded-room coding view: workspace writable minus read-only carve-outs, plus bot's scratch/tmp.
    #[default]
    WorkspaceScoped,
}

/// Network egress policy for a bot's pseudo-Docker padded room.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ContainerEgressPolicy {
    /// Zero outbound network sockets permitted (full air-gap).
    AirGapped,
    /// Only strict loopback (`localhost`) permitted.
    #[default]
    LoopbackOnly,
    /// Standard outbound network (still subject to `--local-only` global air-gap lock).
    Standard,
}

/// Pure path bundle describing a provisioned bot padded room on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaddedRoomPathsSpec<'a> {
    pub bot_id: &'a str,
    pub workspace_root: &'a Path,
    pub room_root: &'a Path,
    pub scratch_dir: &'a Path,
    pub tmp_dir: &'a Path,
    pub home_dir_virtual: &'a Path,
    pub quarantine_cell: &'a Path,
    pub host_home: Option<&'a Path>,
}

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

const ISOLATED_DENIED_EXECS: &[&str] = &[
    "/usr/bin/osascript",
    "/usr/bin/security",
    "/usr/bin/pbpaste",
    "/usr/bin/pbcopy",
    "/usr/bin/open",
];

/// Builds a parameterized macOS Seatbelt SBPL profile for a bot's pseudo-Docker padded room.
/// Uses SBPL **last-match-wins** ordering so privacy read-denials and write-jail rules cannot
/// be overridden by broader earlier allow rules.
pub fn build_padded_room_seatbelt_invocation(
    spec: &PaddedRoomPathsSpec<'_>,
    mount_mode: ContainerMountMode,
    egress: ContainerEgressPolicy,
    block_host_privacy_execs: bool,
    extra_denied_read_paths: &[String],
) -> SeatbeltInvocation {
    let mut params = Vec::new();
    let ws_str = spec.workspace_root.to_string_lossy().to_string();
    let room_str = spec.room_root.to_string_lossy().to_string();
    let scratch_str = spec.scratch_dir.to_string_lossy().to_string();
    let tmp_str = spec.tmp_dir.to_string_lossy().to_string();
    let vhome_str = spec.home_dir_virtual.to_string_lossy().to_string();
    let qcell_str = spec.quarantine_cell.to_string_lossy().to_string();

    params.push(("WORKSPACE_ROOT".to_string(), ws_str));
    params.push(("ROOM_ROOT".to_string(), room_str));
    params.push(("SCRATCH_DIR".to_string(), scratch_str));
    params.push(("TMP_DIR".to_string(), tmp_str));
    params.push(("VIRTUAL_HOME".to_string(), vhome_str));
    params.push(("QUARANTINE_CELL".to_string(), qcell_str));

    let mut sbpl = String::from(
        "(version 1)\n\
         (allow default)\n\
         (deny file-write*)\n\
         (allow file-write* (literal \"/dev/null\"))\n\
         (allow file-write* (literal \"/dev/zero\"))\n\
         (allow file-write* (literal \"/dev/stdout\"))\n\
         (allow file-write* (literal \"/dev/stderr\"))\n\
         (allow file-write* (literal \"/dev/tty\"))\n",
    );

    // Mount-mode write jail (strictly per-container padded room)
    match mount_mode {
        ContainerMountMode::QuarantinedCell => {
            // Hermetic cell: zero workspace writes, zero /tmp writes, only quarantine_cell!
            sbpl.push_str("(allow file-write* (subpath (param \"QUARANTINE_CELL\")))\n");
        }
        ContainerMountMode::ReadOnly => {
            // Strictly read-only: no writes beyond /dev/null & stdio above.
        }
        ContainerMountMode::ScratchOnly => {
            sbpl.push_str(
                "(allow file-write* (subpath (param \"SCRATCH_DIR\")))\n\
                 (allow file-write* (subpath (param \"TMP_DIR\")))\n\
                 (allow file-write* (subpath (param \"VIRTUAL_HOME\")))\n",
            );
        }
        ContainerMountMode::WorkspaceScoped => {
            let mut ro_keys = Vec::new();
            for (idx, sub) in READONLY_CARVEOUT_SUBDIRS.iter().enumerate() {
                let key = format!("RO_CARVEOUT_{idx}");
                params.push((key.clone(), spec.workspace_root.join(sub).to_string_lossy().to_string()));
                ro_keys.push(key);
            }
            sbpl.push_str(
                "(allow file-write* (subpath (param \"SCRATCH_DIR\")))\n\
                 (allow file-write* (subpath (param \"TMP_DIR\")))\n\
                 (allow file-write* (subpath (param \"VIRTUAL_HOME\")))\n\
                 (allow file-write* (require-all (subpath (param \"WORKSPACE_ROOT\"))",
            );
            for key in &ro_keys {
                sbpl.push_str(&format!(" (require-not (subpath (param \"{key}\")))"));
            }
            sbpl.push_str("))\n");
            for key in &ro_keys {
                sbpl.push_str(&format!("(deny file-write* (subpath (param \"{key}\")))\n"));
            }
            // Explicitly ensure the padded-rooms parent dir is never overwritten except own scratch/tmp/home
            let rooms_parent = spec
                .room_root
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| spec.workspace_root.join(".heav3ns/padded_rooms"));
            params.push((
                "ROOMS_PARENT".to_string(),
                rooms_parent.to_string_lossy().to_string(),
            ));
            sbpl.push_str(
                "(deny file-write* (require-all (subpath (param \"ROOMS_PARENT\")) \
                 (require-not (subpath (param \"SCRATCH_DIR\"))) \
                 (require-not (subpath (param \"TMP_DIR\"))) \
                 (require-not (subpath (param \"VIRTUAL_HOME\")))))\n",
            );
        }
    }

    // Network egress cutoff
    match egress {
        ContainerEgressPolicy::AirGapped => {
            // True kernel-level zero-network air-gap: blocks IP sockets, listening binds,
            // AND DNS/mDNS exfiltration channels via mDNSResponder unix socket & Mach lookup!
            sbpl.push_str(
                "(deny network-outbound)\n\
                 (deny network-inbound)\n\
                 (deny network-bind)\n\
                 (deny network-outbound (remote unix-socket (path-literal \"/var/run/mDNSResponder\")))\n\
                 (deny network-outbound (remote unix-socket (path-literal \"/private/var/run/mDNSResponder\")))\n\
                 (deny mach-lookup (global-name \"com.apple.mDNSResponder.dns\"))\n",
            );
        }
        ContainerEgressPolicy::LoopbackOnly => {
            sbpl.push_str(
                "(deny network-outbound)\n\
                 (allow network-outbound (local ip \"localhost:*\"))\n\
                 (allow network-outbound (remote ip \"localhost:*\"))\n",
            );
        }
        ContainerEgressPolicy::Standard => {}
    }

    // Block cross-container sniffing: deny reading sibling bots' padded rooms!
    let rooms_parent = spec
        .room_root
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| spec.workspace_root.join(".heav3ns/padded_rooms"));
    params.push((
        "ROOMS_READ_ROOT".to_string(),
        rooms_parent.to_string_lossy().to_string(),
    ));
    sbpl.push_str(
        "(deny file-read* (require-all (subpath (param \"ROOMS_READ_ROOT\")) \
         (require-not (subpath (param \"ROOM_ROOT\")))))\n",
    );

    // Last-match-wins privacy read/write blocks against host personal stores
    if let Some(home) = spec.host_home {
        for (idx, rel) in DENIED_PRIVACY_HOME_REL_PATHS.iter().enumerate() {
            let key = format!("PRIV_DENY_{idx}");
            let full = home.join(rel).to_string_lossy().to_string();
            params.push((key.clone(), full));
            sbpl.push_str(&format!(
                "(deny file-read* (subpath (param \"{key}\")))\n\
                 (deny file-write* (subpath (param \"{key}\")))\n"
            ));
        }
    }

    // Operator-configured extra denied privacy paths
    for (idx, extra) in extra_denied_read_paths.iter().enumerate() {
        let trimmed = extra.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = format!("EXTRA_DENY_{idx}");
        params.push((key.clone(), trimmed.to_string()));
        sbpl.push_str(&format!(
            "(deny file-read* (subpath (param \"{key}\")))\n\
             (deny file-write* (subpath (param \"{key}\")))\n"
        ));
    }

    // Kernel-level .env / secret-file / external runtime-state read & write shield (POSIX ERE, last-match-wins).
    // Blocks every child process (sh/cat/python/node/base64/grep) from directly reading .env files,
    // legacy keychains, or any internal runtime state (other bots' rooms, keychains, shards, WALs,
    // other workspaces) — carving out ONLY this bot's own ROOM_ROOT / writable dirs!
    let write_carveouts = if mount_mode == ContainerMountMode::QuarantinedCell {
        "(require-not (subpath (param \"QUARANTINE_CELL\")))"
    } else {
        "(require-not (subpath (param \"SCRATCH_DIR\"))) \
         (require-not (subpath (param \"TMP_DIR\"))) \
         (require-not (subpath (param \"VIRTUAL_HOME\")))"
    };
    sbpl.push_str(&format!(
        "(deny file-read* (regex #\".*/\\.env$\"))\n\
         (deny file-read* (regex #\".*/\\.env\\.[^/]+$\"))\n\
         (deny file-write* (regex #\".*/\\.env$\"))\n\
         (deny file-write* (regex #\".*/\\.env\\.[^/]+$\"))\n\
         (allow file-read* (regex #\".*/\\.env\\.(example|sample|template|dist)$\"))\n\
         (deny file-read* (regex #\".*/\\.heav3ns/keychain(/.*)?$\"))\n\
         (deny file-write* (regex #\".*/\\.heav3ns/keychain(/.*)?$\"))\n\
         (deny file-read* (require-all (regex #\".*/\\.heav3ns/workspace-state(/.*)?$\") (require-not (subpath (param \"ROOM_ROOT\")))))\n\
         (deny file-write* (require-all (regex #\".*/\\.heav3ns/workspace-state(/.*)?$\") {write_carveouts}))\n"
    ));
    if let Some(ext_ns) = spec
        .room_root
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .filter(|p| p.file_name().and_then(|n| n.to_str()) == Some("workspace-state"))
    {
        params.push((
            "EXT_STATE_NS".to_string(),
            ext_ns.to_string_lossy().to_string(),
        ));
        sbpl.push_str(&format!(
            "(deny file-read* (require-all (subpath (param \"EXT_STATE_NS\")) (require-not (subpath (param \"ROOM_ROOT\")))))\n\
             (deny file-write* (require-all (subpath (param \"EXT_STATE_NS\")) {write_carveouts}))\n"
        ));
    }

    // Deny host-privacy escalation utilities when Restricted/Quarantined
    if block_host_privacy_execs {
        for bin in ISOLATED_DENIED_EXECS {
            sbpl.push_str(&format!("(deny process-exec (literal \"{bin}\"))\n"));
        }
    }

    let _ = sanitize_container_slug(spec.bot_id);
    SeatbeltInvocation {
        profile_sbpl: sbpl,
        parameters: params,
    }
}

/// Computes isolated environment variables for a bot running inside its pseudo-Docker padded room.
/// Prevents tools from accidentally reading/writing the real user's `$HOME` or `/tmp`.
pub fn container_environment_overrides(
    bot_id: &str,
    tier_slug: &str,
    tmp_dir: &Path,
    virtual_home: &Path,
    scratch_dir: &Path,
) -> Vec<(String, String)> {
    let vhome = virtual_home.to_string_lossy().to_string();
    let tmp = tmp_dir.to_string_lossy().to_string();
    let scratch = scratch_dir.to_string_lossy().to_string();
    vec![
        ("HOME".to_string(), vhome.clone()),
        ("TMPDIR".to_string(), tmp.clone()),
        ("TEMP".to_string(), tmp.clone()),
        ("TMP".to_string(), tmp),
        ("XDG_CACHE_HOME".to_string(), format!("{vhome}/.cache")),
        ("XDG_CONFIG_HOME".to_string(), format!("{vhome}/.config")),
        ("XDG_DATA_HOME".to_string(), format!("{vhome}/.local/share")),
        ("HEAV3NS_PADDED_ROOM".to_string(), "1".to_string()),
        (
            "HEAV3NS_CONTAINER_ID".to_string(),
            sanitize_container_slug(bot_id),
        ),
        ("HEAV3NS_ISOLATION_TIER".to_string(), tier_slug.to_string()),
        ("HEAV3NS_SCRATCH_DIR".to_string(), scratch),
    ]
}
