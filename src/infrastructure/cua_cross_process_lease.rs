// [LAYER: INFRASTRUCTURE]
//! Crash-safe, deadlock-free cross-process physical desktop ownership lease (`desktop_lease.json`).
//!
//! Coordinates independent `heav3ns-micro` OS processes (e.g., `heav3ns-micro mcp` + native Studio
//! stdio worker) sharing one physical macOS cursor/window focus:
//! - Mutual exclusion around read-modify-write via POSIX `O_CREAT | O_EXCL` lockfile (`desktop_lease.lock`)
//!   with 3s stale-lockfile reaping so a `SIGKILL`ed holder can NEVER deadlock other processes.
//! - Live PID validation (`kill(pid, 0)`) + monotonic `expires_at_ms` TTL check automatically reaps
//!   dead or expired cross-process holders cleanly.

use crate::domain::types::cua_lease_types::CrossProcessDesktopLease;
use crate::infrastructure::cua_live_presence::live_presence_dir;
use crate::infrastructure::workspace_state_dir::{ensure_private_runtime_dir, write_atomic_private};
use crate::plumbing::hash_and_math::now_ms;
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const LOCK_STALE_AGE: Duration = Duration::from_secs(3);
const LOCK_ACQUIRE_TIMEOUT: Duration = Duration::from_millis(600);

fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(unix)]
    {
        let rc = unsafe { libc::kill(pid as libc::pid_t, 0) };
        rc == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        true
    }
}

struct LockFileGuard(PathBuf);
impl Drop for LockFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn acquire_lockfile(dir: &Path) -> Result<LockFileGuard, String> {
    ensure_private_runtime_dir(dir)?;
    let lock_path = dir.join("desktop_lease.lock");
    let deadline = Instant::now() + LOCK_ACQUIRE_TIMEOUT;
    loop {
        match OpenOptions::new().write(true).create_new(true).open(&lock_path) {
            Ok(_) => return Ok(LockFileGuard(lock_path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if let Ok(meta) = fs::metadata(&lock_path) {
                    if let Ok(modified) = meta.modified() {
                        if modified.elapsed().unwrap_or_default() >= LOCK_STALE_AGE {
                            let _ = fs::remove_file(&lock_path);
                            continue;
                        }
                    }
                }
                if Instant::now() >= deadline {
                    return Err("CROSS_PROCESS_LEASE_LOCK_TIMEOUT: timed out acquiring desktop_lease.lock".into());
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(format!("desktop_lease.lock error: {e}")),
        }
    }
}

fn read_lease_file(dir: &Path) -> Option<CrossProcessDesktopLease> {
    let raw = fs::read_to_string(dir.join("desktop_lease.json")).ok()?;
    serde_json::from_str(&raw).ok()
}

fn lease_is_live(lease: &CrossProcessDesktopLease, now: u64) -> bool {
    now < lease.expires_at_ms && is_pid_alive(lease.holder_pid)
}

/// Inspects the currently live cross-process desktop lease in `dir`, ignoring dead PIDs / expired TTLs.
fn inspect_cross_process_desktop_lease_in_dir(dir: &Path) -> Option<CrossProcessDesktopLease> {
    let lease = read_lease_file(dir)?;
    let now = now_ms();
    if lease_is_live(&lease, now) { Some(lease) } else { None }
}

/// Inspects the currently live cross-process desktop lease, if any (ignoring dead PIDs / expired TTLs).
pub(crate) fn inspect_cross_process_desktop_lease() -> Option<CrossProcessDesktopLease> {
    inspect_cross_process_desktop_lease_in_dir(&live_presence_dir())
}

fn validate_cross_process_desktop_lease_in_dir(dir: &Path, _owner_agent_id: &str) -> Result<(), CrossProcessDesktopLease> {
    let Some(lease) = inspect_cross_process_desktop_lease_in_dir(dir) else {
        return Ok(());
    };
    if lease.holder_pid != std::process::id() {
        return Err(lease);
    }
    Ok(())
}

/// Validates that no OTHER live `heav3ns-micro` OS process currently owns the physical desktop.
pub(crate) fn validate_cross_process_desktop_lease(owner_agent_id: &str) -> Result<(), CrossProcessDesktopLease> {
    validate_cross_process_desktop_lease_in_dir(&live_presence_dir(), owner_agent_id)
}

fn acquire_cross_process_desktop_lease_in_dir(
    dir: &Path,
    owner_agent_id: &str,
    scope_key: &str,
    lease_token: &str,
    fencing_epoch: u64,
    ttl_ms: u64,
) -> Result<CrossProcessDesktopLease, String> {
    let _guard = acquire_lockfile(dir)?;
    let now = now_ms();
    let my_pid = std::process::id();
    if let Some(existing) = read_lease_file(dir) {
        if lease_is_live(&existing, now) && existing.holder_pid != my_pid {
            return Err(format!(
                "CUA_CROSS_PROCESS_DESKTOP_CONTESTED: physical desktop is owned by PID {} ('{}', scope='{}', epoch={})",
                existing.holder_pid, existing.owner_agent_id, existing.scope_key, existing.fencing_epoch
            ));
        }
    }
    let next = CrossProcessDesktopLease {
        holder_pid: my_pid,
        owner_agent_id: owner_agent_id.trim().chars().take(64).collect(),
        scope_key: scope_key.trim().chars().take(96).collect(),
        lease_token: lease_token.trim().chars().take(80).collect(),
        fencing_epoch,
        acquired_at_ms: now,
        expires_at_ms: now.saturating_add(ttl_ms.clamp(1_000, 300_000)),
    };
    let bytes = serde_json::to_vec(&next).map_err(|e| format!("desktop_lease encode error: {e}"))?;
    write_atomic_private(&dir.join("desktop_lease.json"), &bytes)?;
    Ok(next)
}

/// Acquires or renews the cross-process physical desktop lease for this OS process.
pub(crate) fn acquire_cross_process_desktop_lease(
    owner_agent_id: &str,
    scope_key: &str,
    lease_token: &str,
    fencing_epoch: u64,
    ttl_ms: u64,
) -> Result<CrossProcessDesktopLease, String> {
    acquire_cross_process_desktop_lease_in_dir(&live_presence_dir(), owner_agent_id, scope_key, lease_token, fencing_epoch, ttl_ms)
}

fn release_cross_process_desktop_lease_in_dir(dir: &Path, owner_agent_id: &str, lease_token: Option<&str>) -> bool {
    let Ok(_guard) = acquire_lockfile(dir) else {
        return false;
    };
    let Some(existing) = read_lease_file(dir) else {
        return false;
    };
    if existing.holder_pid != std::process::id() {
        return false;
    }
    if !owner_agent_id.is_empty() && existing.owner_agent_id != owner_agent_id {
        return false;
    }
    if let Some(tok) = lease_token {
        if !tok.is_empty() && existing.lease_token != tok {
            return false;
        }
    }
    fs::remove_file(dir.join("desktop_lease.json")).is_ok()
}

/// Releases the cross-process physical desktop lease if owned by this OS process.
pub(crate) fn release_cross_process_desktop_lease(owner_agent_id: &str, lease_token: Option<&str>) -> bool {
    release_cross_process_desktop_lease_in_dir(&live_presence_dir(), owner_agent_id, lease_token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cross_process_lease_blocks_live_foreign_pid_and_reaps_dead_or_expired_pid() {
        let dir = std::env::temp_dir().join(format!("heav3ns_xproc_lease_{}_{}", std::process::id(), now_ms()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        // 1. Seed a live foreign PID (PID 1 launchd is always alive on macOS/Unix!)
        let foreign_live = CrossProcessDesktopLease {
            holder_pid: 1,
            owner_agent_id: "external-mcp-worker".into(),
            scope_key: "project:ext".into(),
            lease_token: "ext-tok-1".into(),
            fencing_epoch: 5,
            acquired_at_ms: now_ms(),
            expires_at_ms: now_ms() + 60_000,
        };
        write_atomic_private(&dir.join("desktop_lease.json"), &serde_json::to_vec(&foreign_live).unwrap()).unwrap();
        let blocked = validate_cross_process_desktop_lease_in_dir(&dir, "local-bot").unwrap_err();
        assert_eq!(blocked.holder_pid, 1);
        let acq_err = acquire_cross_process_desktop_lease_in_dir(&dir, "local-bot", "project:local", "t1", 1, 30_000).unwrap_err();
        assert!(acq_err.contains("CUA_CROSS_PROCESS_DESKTOP_CONTESTED"));

        // 2. Seed a dead PID (spawn+reap `/usr/bin/true` so PID is guaranteed exited) -> automatically reaped!
        let mut child = std::process::Command::new("/usr/bin/true").spawn().unwrap();
        let dead_pid = child.id();
        let _ = child.wait();
        let foreign_dead = CrossProcessDesktopLease { holder_pid: dead_pid, ..foreign_live.clone() };
        write_atomic_private(&dir.join("desktop_lease.json"), &serde_json::to_vec(&foreign_dead).unwrap()).unwrap();
        assert!(validate_cross_process_desktop_lease_in_dir(&dir, "local-bot").is_ok());

        // 3. Seed an expired live PID -> automatically reaped!
        let foreign_expired = CrossProcessDesktopLease {
            expires_at_ms: now_ms().saturating_sub(1_000),
            ..foreign_live.clone()
        };
        write_atomic_private(&dir.join("desktop_lease.json"), &serde_json::to_vec(&foreign_expired).unwrap()).unwrap();
        assert!(validate_cross_process_desktop_lease_in_dir(&dir, "local-bot").is_ok());
        let mine = acquire_cross_process_desktop_lease_in_dir(&dir, "local-bot", "project:local", "tok-mine", 7, 30_000).unwrap();
        assert_eq!(mine.holder_pid, std::process::id());
        assert!(validate_cross_process_desktop_lease_in_dir(&dir, "local-bot").is_ok());
        assert!(release_cross_process_desktop_lease_in_dir(&dir, "local-bot", Some("tok-mine")));
        assert!(inspect_cross_process_desktop_lease_in_dir(&dir).is_none());

        let _ = fs::remove_dir_all(&dir);
    }
}
