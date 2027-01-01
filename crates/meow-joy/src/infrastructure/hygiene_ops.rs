// [LAYER: INFRASTRUCTURE]
//! Adaptive-backoff bounded subprocess execution, fail-closed Git tracking/worktree protection,
//! single-pass `.git` probing, cached disk-space probes, and single-fork batched process advisories.
//! Strict DAG: imports one-way from `hygiene_fs` and re-exports filesystem/lock primitives.

use crate::plumbing::hygiene_utils::{
    parse_df_pk_output, parse_du_sk_output, parse_lsof_batched_cwds,
};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub use crate::infrastructure::hygiene_fs::{
    BuildDirLockGuard, HygieneLock, default_hygiene_state_root, drain_external_trash,
    file_allocated_bytes, is_build_dir_actively_locked, load_hygiene_ledger, measure_path_bounded,
    measure_path_bounded_nanos, prune_hygiene_state_root, remove_confined_target,
    remove_confined_target_with_state, remove_dir_all_confined_healing, save_hygiene_ledger,
    try_acquire_build_dir_locks, try_acquire_hygiene_lock, workspace_hygiene_state_dir,
};
pub use crate::infrastructure::hygiene_storage::{
    HYGIENE_POLICY_JSONB_FILENAME, HYGIENE_STATE_JSONB_FILENAME, hygiene_policy_candidates,
    merge_repo_hygiene_override, save_hygiene_policy_jsonb,
};
pub use crate::plumbing::hash_utils::now_ms;

const DISK_SPACE_CACHE_TTL: Duration = Duration::from_secs(2);
const MAX_DISK_SPACE_CACHE_ENTRIES: usize = 16;

struct BoundedCommandOutput {
    output: Output,
    stdout_truncated: bool,
}

#[derive(Clone, Copy)]
struct CachedDiskSpace {
    cached_at: Instant,
    free_bytes: u64,
    total_bytes: u64,
}

fn disk_space_cache() -> &'static RwLock<HashMap<PathBuf, CachedDiskSpace>> {
    static CACHE: OnceLock<RwLock<HashMap<PathBuf, CachedDiskSpace>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

pub fn invalidate_disk_space_cache() {
    if let Ok(mut guard) = disk_space_cache().write() {
        guard.clear();
    }
}

pub fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn current_unix_nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

struct ChildKillGuard {
    child: Option<std::process::Child>,
}

impl ChildKillGuard {
    fn new(child: std::process::Child) -> Self {
        Self { child: Some(child) }
    }

    fn as_mut(&mut self) -> &mut std::process::Child {
        self.child.as_mut().expect("child already disarmed")
    }

    fn disarm(&mut self) {
        self.child = None;
    }
}

impl Drop for ChildKillGuard {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn run_command_bounded(
    mut cmd: Command,
    timeout_ms: u64,
    max_stdout_bytes: usize,
    capture_stderr: bool,
) -> Result<BoundedCommandOutput, String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(if capture_stderr {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    let mut guard = ChildKillGuard::new(
        cmd.spawn()
            .map_err(|e| format!("failed to spawn command: {e}"))?,
    );
    let mut stdout_pipe = guard.as_mut().stdout.take();
    let stderr_pipe = if capture_stderr {
        guard.as_mut().stderr.take()
    } else {
        None
    };

    let out_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut truncated = false;
        if let Some(ref mut pipe) = stdout_pipe {
            let limit = max_stdout_bytes.saturating_add(1) as u64;
            let mut limited = pipe.take(limit);
            let _ = limited.read_to_end(&mut buf);
            if buf.len() > max_stdout_bytes {
                buf.truncate(max_stdout_bytes);
                truncated = true;
            }
        }
        (buf, truncated)
    });
    let err_reader = stderr_pipe.map(|pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let mut limited = pipe.take(512 * 1024);
            let _ = limited.read_to_end(&mut buf);
            buf
        })
    });

    let deadline = Instant::now() + Duration::from_millis(timeout_ms.max(50));
    let mut poll_us: u64 = 200;
    let status = loop {
        match guard.as_mut().try_wait() {
            Ok(Some(st)) => {
                guard.disarm();
                break st;
            }
            Ok(None) => {
                let now = Instant::now();
                if now >= deadline {
                    drop(guard);
                    let _ = out_reader.join();
                    if let Some(er) = err_reader {
                        let _ = er.join();
                    }
                    return Err(format!("command timed out after {timeout_ms}ms"));
                }
                let rem = deadline.saturating_duration_since(now);
                let sleep_dur = Duration::from_micros(poll_us).min(rem);
                std::thread::sleep(sleep_dur);
                poll_us = (poll_us.saturating_mul(2)).min(10_000);
            }
            Err(e) => {
                drop(guard);
                let _ = out_reader.join();
                if let Some(er) = err_reader {
                    let _ = er.join();
                }
                return Err(format!("wait failed: {e}"));
            }
        }
    };

    let (stdout, stdout_truncated) = out_reader.join().unwrap_or_default();
    let stderr = err_reader
        .and_then(|er| er.join().ok())
        .unwrap_or_default();
    Ok(BoundedCommandOutput {
        output: Output {
            status,
            stdout,
            stderr,
        },
        stdout_truncated,
    })
}

/// Executes a child command with a strict wall-clock timeout and bounded pipe reads.
pub fn run_command_with_timeout(cmd: Command, timeout_ms: u64) -> Result<Output, String> {
    run_command_bounded(cmd, timeout_ms, 4 * 1024 * 1024, true).map(|r| r.output)
}

pub fn probe_disk_space(workspace_root: &Path) -> (u64, u64) {
    if let Ok(guard) = disk_space_cache().read() {
        if let Some(hit) = guard.get(workspace_root) {
            if hit.cached_at.elapsed() <= DISK_SPACE_CACHE_TTL {
                return (hit.free_bytes, hit.total_bytes);
            }
        }
    }
    let mut cmd = Command::new("df");
    cmd.arg("-Pk").arg(workspace_root);
    if let Ok(res) = run_command_bounded(cmd, 3_000, 16 * 1024, false) {
        if res.output.status.success() {
            let stdout = String::from_utf8_lossy(&res.output.stdout);
            if let Some((free_bytes, total_bytes)) = parse_df_pk_output(&stdout) {
                if let Ok(mut guard) = disk_space_cache().write() {
                    if guard.len() >= MAX_DISK_SPACE_CACHE_ENTRIES
                        && !guard.contains_key(workspace_root)
                    {
                        if let Some(oldest) = guard
                            .iter()
                            .min_by_key(|(_, v)| v.cached_at)
                            .map(|(k, _)| k.clone())
                        {
                            guard.remove(&oldest);
                        }
                    }
                    guard.insert(
                        workspace_root.to_path_buf(),
                        CachedDiskSpace {
                            cached_at: Instant::now(),
                            free_bytes,
                            total_bytes,
                        },
                    );
                }
                return (free_bytes, total_bytes);
            }
        }
    }
    (0, 0)
}

pub fn probe_dir_size_du_sk(path: &Path) -> Option<u64> {
    let mut cmd = Command::new("du");
    cmd.arg("-sk").arg(path);
    let res = run_command_bounded(cmd, 2_000, 8 * 1024, false).ok()?;
    if !res.output.status.success() {
        return None;
    }
    parse_du_sk_output(&String::from_utf8_lossy(&res.output.stdout))
}

/// Resolves the active Git metadata directory for both standard repos and linked worktrees.
pub fn resolve_git_dir(workspace_root: &Path) -> Option<PathBuf> {
    let dot_git = workspace_root.join(".git");
    let meta = fs::symlink_metadata(&dot_git).ok()?;
    if meta.is_dir() {
        return Some(dot_git);
    }
    if meta.is_file() && meta.len() <= 4096 {
        let raw = fs::read_to_string(&dot_git).ok()?;
        let line = raw.lines().next()?.trim();
        let target = line.strip_prefix("gitdir:")?.trim();
        if target.is_empty() {
            return None;
        }
        let p = PathBuf::from(target);
        let resolved = if p.is_absolute() {
            p
        } else {
            workspace_root.join(p)
        };
        if resolved.is_dir() {
            return Some(resolved);
        }
    }
    None
}

fn resolve_git_common_dir(git_dir: &Path) -> PathBuf {
    let common_file = git_dir.join("commondir");
    if let Ok(meta) = fs::symlink_metadata(&common_file) {
        if meta.is_file() && meta.len() <= 4096 {
            if let Ok(raw) = fs::read_to_string(&common_file) {
                let rel = raw.trim();
                if !rel.is_empty() {
                    let p = PathBuf::from(rel);
                    let resolved = if p.is_absolute() { p } else { git_dir.join(p) };
                    if resolved.is_dir() {
                        return resolved;
                    }
                }
            }
        }
    }
    git_dir.to_path_buf()
}

pub fn is_git_repo(workspace_root: &Path) -> bool {
    resolve_git_dir(workspace_root).is_some()
}

pub fn is_git_index_locked(workspace_root: &Path) -> bool {
    let Some(git_dir) = resolve_git_dir(workspace_root) else {
        return false;
    };
    let common_dir = resolve_git_common_dir(&git_dir);
    git_dir.join("index.lock").exists()
        || common_dir.join("index.lock").exists()
        || common_dir.join("gc.pid").exists()
        || common_dir.join("packed-refs.lock").exists()
}

fn is_single_path_git_tracked_fail_closed(workspace_root: &Path, clean_rel: &str) -> bool {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(workspace_root)
        .args(["ls-files", "-z", "--", clean_rel]);
    match run_command_bounded(cmd, 3_000, 1024, false) {
        // Note: hitting the 1024B cap closes stdout (SIGPIPE -> non-zero exit), which itself proves tracked!
        Ok(res) if res.output.status.success() || res.stdout_truncated => {
            !res.output.stdout.is_empty()
        }
        _ => true,
    }
}

#[inline]
fn tracked_path_matches_candidate(tracked: &str, clean: &str) -> bool {
    tracked == clean
        || (tracked.len() > clean.len()
            && tracked.as_bytes()[clean.len()] == b'/'
            && tracked.starts_with(clean))
}

/// Batched, zero-alloc-match, truncation-safe fail-closed Git tracking check.
pub fn batch_tracked_git_paths(workspace_root: &Path, rel_paths: &[String]) -> HashSet<String> {
    let mut tracked_candidates = HashSet::new();
    if rel_paths.is_empty() || !is_git_repo(workspace_root) {
        return tracked_candidates;
    }
    for chunk in rel_paths.chunks(64) {
        let cleaned: Vec<&str> = chunk.iter().map(|r| r.trim_end_matches('/')).collect();
        let mut confirmed = vec![false; cleaned.len()];
        let mut remaining = cleaned.len();

        let mut cmd = Command::new("git");
        cmd.arg("-C")
            .arg(workspace_root)
            .args(["ls-files", "-z", "--"]);
        for &c in &cleaned {
            cmd.arg(c);
        }
        match run_command_bounded(cmd, 5_000, 2 * 1024 * 1024, false) {
            // If stdout hit the read cap, SIGPIPE may produce a non-zero exit status even though
            // git ran cleanly; parse all confirmed entries and re-probe unconfirmed ones individually.
            Ok(res) if res.output.status.success() || res.stdout_truncated => {
                for raw in res.output.stdout.split(|b| *b == 0) {
                    if raw.is_empty() {
                        continue;
                    }
                    let tracked_file = String::from_utf8_lossy(raw);
                    for (idx, &clean) in cleaned.iter().enumerate() {
                        if !confirmed[idx] && tracked_path_matches_candidate(&tracked_file, clean) {
                            confirmed[idx] = true;
                            tracked_candidates.insert(clean.to_string());
                            remaining -= 1;
                            if remaining == 0 {
                                break;
                            }
                        }
                    }
                    if remaining == 0 {
                        break;
                    }
                }
                if res.stdout_truncated && remaining > 0 {
                    for (idx, &clean) in cleaned.iter().enumerate() {
                        if !confirmed[idx]
                            && is_single_path_git_tracked_fail_closed(workspace_root, clean)
                        {
                            tracked_candidates.insert(clean.to_string());
                        }
                    }
                }
            }
            _ => {
                for &clean in &cleaned {
                    tracked_candidates.insert(clean.to_string());
                }
            }
        }
    }
    tracked_candidates
}

/// Single-pass `.git` size & loose-object probe (eliminates double-walking `.git/objects/??/*`).
pub fn probe_git_objects(workspace_root: &Path, max_entries: usize) -> (u64, usize) {
    let Some(git_dir) = resolve_git_dir(workspace_root) else {
        return (0, 0);
    };
    let common_dir = resolve_git_common_dir(&git_dir);
    let objects_dir = common_dir.join("objects");
    let mut budget = max_entries.min(25_000);
    let mut total_bytes = 0u64;
    let mut loose = 0usize;
    let mut hit_cap = false;
    let mut stack: Vec<(PathBuf, bool)> = vec![(common_dir.clone(), false)];

    while let Some((dir, in_loose_bucket)) = stack.pop() {
        if budget == 0 {
            hit_cap = true;
            break;
        }
        let is_objects_root = dir == objects_dir;
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            if budget == 0 {
                hit_cap = true;
                break;
            }
            budget = budget.saturating_sub(1);
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                let child_is_loose = is_objects_root && {
                    let n = entry.file_name();
                    let s = n.to_string_lossy();
                    s.len() == 2 && s.as_bytes().iter().all(u8::is_ascii_hexdigit)
                };
                stack.push((entry.path(), child_is_loose));
            } else if ft.is_file() {
                if in_loose_bucket && loose < 25_000 {
                    loose += 1;
                }
                if let Ok(m) = entry.metadata() {
                    total_bytes = total_bytes.saturating_add(file_allocated_bytes(&m));
                }
            }
        }
    }

    let accurate_bytes = if hit_cap {
        probe_dir_size_du_sk(&common_dir).unwrap_or(total_bytes)
    } else {
        total_bytes
    };
    (accurate_bytes, loose)
}

pub fn run_git_gc(workspace_root: &Path, prune_now: bool) -> Result<bool, String> {
    if !is_git_repo(workspace_root) || is_git_index_locked(workspace_root) {
        return Ok(false);
    }
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(workspace_root).arg("gc").arg("--quiet");
    if prune_now {
        cmd.arg("--prune=now");
    } else {
        cmd.arg("--auto");
    }
    let output = run_command_with_timeout(cmd, 45_000)?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git gc failed: {}", stderr.trim()));
    }
    Ok(true)
}

fn batch_probe_process_cwds(pids: &[&str]) -> HashMap<String, PathBuf> {
    let mut out = HashMap::new();
    if pids.is_empty() {
        return out;
    }
    #[cfg(target_os = "linux")]
    {
        for &pid in pids {
            if let Ok(link) = fs::read_link(format!("/proc/{pid}/cwd")) {
                out.insert(pid.to_string(), link);
            }
        }
        return out;
    }
    #[cfg(not(target_os = "linux"))]
    {
        let pid_csv = pids.join(",");
        let mut cmd = Command::new("lsof");
        cmd.args(["-a", "-p", &pid_csv, "-d", "cwd", "-Fn"]);
        let Ok(res) = run_command_bounded(cmd, 2_000, 128 * 1024, false) else {
            return out;
        };
        if !res.output.status.success() {
            return out;
        }
        let stdout = String::from_utf8_lossy(&res.output.stdout);
        for (pid, cwd) in parse_lsof_batched_cwds(&stdout) {
            let p = PathBuf::from(cwd);
            out.insert(pid.to_string(), p.canonicalize().unwrap_or(p));
        }
        out
    }
}

/// Read-only advisory probe for long-running build/test processes in this workspace.
/// Uses ONE `ps` + at most ONE batched `lsof -p pid1,pid2,...` call (eliminating 12× fork storms).
pub fn detect_long_running_workspace_processes(canon_workspace_root: &Path) -> Vec<String> {
    let mut advisories = Vec::new();
    let root_str = canon_workspace_root.to_string_lossy();
    let mut cmd = Command::new("ps");
    cmd.args(["-eo", "pid=,etime=,args="]);
    let Ok(res) = run_command_bounded(cmd, 3_000, 512 * 1024, false) else {
        return advisories;
    };
    if !res.output.status.success() {
        return advisories;
    }
    let my_pid = std::process::id().to_string();
    let stdout = String::from_utf8_lossy(&res.output.stdout);
    let mut pending_cwd_checks: Vec<(&str, &str, &str)> = Vec::new();

    for line in stdout.lines() {
        let trimmed = line.trim();
        let mut parts = trimmed.splitn(3, char::is_whitespace);
        let pid = parts.next().unwrap_or("").trim();
        let rest = parts.next().unwrap_or("").trim_start();
        let mut rest_parts = rest.splitn(2, char::is_whitespace);
        let etime = rest_parts.next().unwrap_or("").trim();
        let args = rest_parts.next().unwrap_or("").trim();
        if pid.is_empty() || pid == my_pid || args.is_empty() {
            continue;
        }
        let is_long_running = etime.contains('-') || etime.matches(':').count() >= 2;
        if !is_long_running {
            continue;
        }
        let is_build_tool = args.contains("cargo ")
            || args.contains("rustc ")
            || args.contains("swift test")
            || args.contains("swift build")
            || args.contains("vitest")
            || args.contains("jest")
            || args.contains("wrangler");
        if !is_build_tool {
            continue;
        }
        if args.contains(root_str.as_ref()) {
            let preview: String = args.chars().take(96).collect();
            advisories.push(format!(
                "PID {pid} running for {etime}: {preview} (left untouched)"
            ));
            if advisories.len() >= 5 {
                return advisories;
            }
        } else if pending_cwd_checks.len() < 12 {
            pending_cwd_checks.push((pid, etime, args));
        }
    }

    if !pending_cwd_checks.is_empty() && advisories.len() < 5 {
        let pid_list: Vec<&str> = pending_cwd_checks.iter().map(|(p, _, _)| *p).collect();
        let cwds = batch_probe_process_cwds(&pid_list);
        for (pid, etime, args) in pending_cwd_checks {
            if cwds
                .get(pid)
                .is_some_and(|cwd| cwd.starts_with(canon_workspace_root))
            {
                let preview: String = args.chars().take(96).collect();
                advisories.push(format!(
                    "PID {pid} running for {etime}: {preview} (left untouched)"
                ));
                if advisories.len() >= 5 {
                    break;
                }
            }
        }
    }

    advisories
}
