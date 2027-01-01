// [LAYER: UI]
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::roundtrip_etag::{parse_git_config_has_remote, parse_git_head_content, parse_git_porcelain_v2_branch_and_entries};
use crate::plumbing::text_tokens::render_unified_diff;
use crate::ui::rpc_dispatch::validate_rpc_read_path;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::{Mutex, OnceLock};

const GH_BIN_CACHE_TTL_MS: u64 = 30_000;

type GhCacheSlot = Mutex<Option<(Option<String>, u64)>>;

pub fn resolve_gh_binary() -> Option<String> {
    static GH_CACHE: OnceLock<GhCacheSlot> = OnceLock::new();
    let cache = GH_CACHE.get_or_init(|| Mutex::new(None));
    let now = now_ms();
    if let Some((ref cached, expires_at)) = *lock_unpoison(cache) {
        if now < expires_at {
            return cached.clone();
        }
    }
    let resolved = probe_gh_binary_uncached();
    *lock_unpoison(cache) = Some((resolved.clone(), now.saturating_add(GH_BIN_CACHE_TTL_MS)));
    resolved
}

fn probe_gh_binary_uncached() -> Option<String> {
    let candidates = [
        "/opt/homebrew/bin/gh",
        "/usr/local/bin/gh",
        "/usr/bin/gh",
        "gh",
    ];
    for candidate in candidates {
        if candidate.starts_with('/') && !Path::new(candidate).is_file() {
            continue;
        }
        if Command::new(candidate)
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            return Some(candidate.to_string());
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let local_bin = format!("{home}/.local/bin/gh");
        if Path::new(&local_bin).is_file() {
            return Some(local_bin);
        }
    }
    None
}

pub fn ensure_git_identity(root: &Path) {
    let mut has_name = false;
    let mut has_email = false;
    if let Ok(out) = Command::new("git")
        .args(["config", "--get-regexp", r"^user\.(name|email)$"])
        .current_dir(root)
        .output()
    {
        if out.status.success() {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                if let Some((key, val)) = line.split_once(' ') {
                    if !val.trim().is_empty() {
                        if key == "user.name" {
                            has_name = true;
                        } else if key == "user.email" {
                            has_email = true;
                        }
                    }
                }
            }
        }
    }
    if has_name && has_email {
        return;
    }
    let mut name = String::new();
    let mut email = String::new();
    if let Some(gh) = resolve_gh_binary() {
        if let Ok(out) = Command::new(&gh)
            .args([
                "api",
                "user",
                "--jq",
                r#"[(.name // .login // ""), (.email // ""), (.login // "")] | @tsv"#,
            ])
            .output()
        {
            if out.status.success() {
                let line = String::from_utf8_lossy(&out.stdout);
                let cols: Vec<&str> = line.trim().split('\t').collect();
                if let Some(n) = cols.first().filter(|s| !s.is_empty()) {
                    name = (*n).to_string();
                }
                if let Some(e) = cols.get(1).filter(|s| !s.is_empty()) {
                    email = (*e).to_string();
                } else if let Some(login) = cols.get(2).filter(|s| !s.is_empty()) {
                    email = format!("{login}@users.noreply.github.com");
                }
            }
        }
    }
    if name.is_empty() {
        name = std::env::var("USER").unwrap_or_else(|_| "HEAV3NS User".to_string());
    }
    if email.is_empty() {
        let user = std::env::var("USER").unwrap_or_else(|_| "user".to_string());
        email = format!("{user}@users.noreply.github.com");
    }
    if !has_name {
        let _ = Command::new("git")
            .args(["config", "user.name", &name])
            .current_dir(root)
            .output();
    }
    if !has_email {
        let _ = Command::new("git")
            .args(["config", "user.email", &email])
            .current_dir(root)
            .output();
    }
}

pub fn is_safe_rel_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains('\0')
        && !Path::new(path)
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
}

pub fn is_git_repository(root: &Path) -> bool {
    Command::new("git")
        .args(["rev-parse", "--is-inside-work-tree"])
        .current_dir(root)
        .output()
        .map(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "true")
        .unwrap_or(false)
}

pub fn current_git_branch(root: &Path) -> String {
    let (branch, _) = read_git_branch_direct_or_cli(root);
    branch
}

/// Zero-fork direct `.git/HEAD` reader with fail-open fallback to `git` CLI on worktrees or unusual refs.
pub fn read_git_branch_direct_or_cli(root: &Path) -> (String, bool) {
    let git_dir = root.join(".git");
    if git_dir.is_dir() {
        if let Ok(raw) = fs::read_to_string(git_dir.join("HEAD")) {
            if let Some(branch) = parse_git_head_content(&raw) {
                return (branch, true);
            }
        }
    }
    if let Ok(out) = Command::new("git")
        .args(["symbolic-ref", "--short", "HEAD"])
        .current_dir(root)
        .output()
    {
        if out.status.success() {
            let b = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !b.is_empty() {
                return (b, false);
            }
        }
    }
    if let Ok(out) = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(root)
        .output()
    {
        if out.status.success() {
            let b = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !b.is_empty() {
                return (b, false);
            }
        }
    }
    ("main".to_string(), false)
}

/// Idempotently ensures `.heav3ns/` is listed in `<git-dir>/info/exclude` ONLY when a legacy
/// `.heav3ns/` directory actually exists in the repo, so fresh user repos are never touched.
pub fn ensure_runtime_git_exclude(root: &Path) {
    if !root.join(".heav3ns").exists() {
        return;
    }
    let dot_git = root.join(".git");
    let git_dir = if dot_git.is_dir() {
        dot_git
    } else if dot_git.is_file() {
        let Ok(raw) = fs::read_to_string(&dot_git) else { return };
        let Some(rel) = raw.lines().next().and_then(|l| l.strip_prefix("gitdir:")) else { return };
        let candidate = Path::new(rel.trim());
        let resolved = if candidate.is_absolute() { candidate.to_path_buf() } else { root.join(candidate) };
        if resolved.is_dir() { resolved } else { return }
    } else {
        return;
    };
    let info_dir = git_dir.join("info");
    if fs::create_dir_all(&info_dir).is_err() {
        return;
    }
    let exclude_path = info_dir.join("exclude");
    let existing = fs::read_to_string(&exclude_path).unwrap_or_default();
    if existing.lines().any(|line| matches!(line.trim(), ".heav3ns/" | ".heav3ns" | "/.heav3ns/" | "/.heav3ns")) {
        return;
    }
    let mut updated = existing;
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push_str("# HEAV3NS/MEOWACC local runtime state\n.heav3ns/\n");
    let _ = fs::write(&exclude_path, updated);
}

/// Consolidated single-fork `git status --porcelain=v2 --branch -uall` probe replacing 5 serial
/// `git` subprocess spawns (`rev-parse`, `symbolic-ref`, `status`, `remote`, `rev-list`).
/// Returns `None` when `root` is not a Git repository.
pub fn inspect_git_status_consolidated(
    root: &Path,
) -> Option<(String, Vec<Value>, bool, bool, u64, u64)> {
    ensure_runtime_git_exclude(root);
    let out = Command::new("git")
        .args(["status", "--porcelain=v2", "--branch", "-uall"])
        .current_dir(root)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let parsed = parse_git_porcelain_v2_branch_and_entries(&stdout, 500);
    let entries: Vec<Value> = parsed
        .entries
        .into_iter()
        .map(|e| {
            let name = Path::new(&e.path)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| e.path.clone());
            json!({
                "path": e.path,
                "name": name,
                "status": e.status,
                "staged": e.staged,
                "unstaged": e.unstaged,
                "untracked": e.untracked
            })
        })
        .collect();
    let has_remote = if parsed.upstream.is_some() {
        true
    } else {
        check_git_has_remote_direct_or_cli(root)
    };
    Some((
        parsed.branch,
        entries,
        parsed.limited,
        has_remote,
        parsed.ahead,
        parsed.behind,
    ))
}

fn check_git_has_remote_direct_or_cli(root: &Path) -> bool {
    let git_dir = root.join(".git");
    if git_dir.is_dir() {
        if let Ok(raw) = fs::read_to_string(git_dir.join("config")) {
            if let Some(has_remote) = parse_git_config_has_remote(&raw) {
                return has_remote;
            }
        }
    }
    Command::new("git")
        .args(["remote"])
        .current_dir(root)
        .output()
        .map(|o| o.status.success() && !String::from_utf8_lossy(&o.stdout).trim().is_empty())
        .unwrap_or(false)
}

pub fn git_remote_sync_state(root: &Path) -> (bool, u64, u64) {
    let has_remote = Command::new("git")
        .args(["remote"])
        .current_dir(root)
        .output()
        .map(|o| o.status.success() && !String::from_utf8_lossy(&o.stdout).trim().is_empty())
        .unwrap_or(false);
    if !has_remote {
        return (false, 0, 0);
    }
    let counts = Command::new("git")
        .args(["rev-list", "--left-right", "--count", "@{u}...HEAD"])
        .current_dir(root)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let mut parts = counts.split_whitespace();
    let behind = parts
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let ahead = parts
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    (true, ahead, behind)
}

pub fn list_git_status_entries(root: &Path) -> (Vec<Value>, bool) {
    let Ok(out) = Command::new("git")
        .args(["status", "--porcelain=v1", "-uall"])
        .current_dir(root)
        .output()
    else {
        return (Vec::new(), false);
    };
    if !out.status.success() {
        return (Vec::new(), false);
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut entries = Vec::new();
    let mut limited = false;
    for raw_line in text.lines() {
        if raw_line.len() < 4 {
            continue;
        }
        if entries.len() >= 500 {
            limited = true;
            break;
        }
        let bytes = raw_line.as_bytes();
        let x = bytes[0] as char;
        let y = bytes[1] as char;
        let raw_path = raw_line[3..].trim();
        let path = raw_path
            .rsplit_once(" -> ")
            .map(|(_, dst)| dst)
            .unwrap_or(raw_path)
            .trim_matches('"')
            .to_string();
        let name = Path::new(&path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.clone());
        let untracked = x == '?' && y == '?';
        let staged = !untracked && x != ' ';
        let unstaged = untracked || y != ' ';
        let status_code = if untracked {
            "untracked"
        } else if x == 'D' || y == 'D' {
            "deleted"
        } else if x == 'A' || y == 'A' {
            "added"
        } else if x == 'R' || y == 'R' {
            "renamed"
        } else {
            "modified"
        };
        entries.push(json!({
            "path": path,
            "name": name,
            "status": status_code,
            "staged": staged,
            "unstaged": unstaged,
            "untracked": untracked
        }));
    }
    (entries, limited)
}

pub fn read_git_diff_for_path(root: &Path, path: &str, staged: bool) -> String {
    let args: Vec<&str> = if staged {
        vec!["diff", "--cached", "--", path]
    } else {
        vec!["diff", "--", path]
    };
    if let Ok(out) = Command::new("git").args(&args).current_dir(root).output() {
        if out.status.success() {
            let diff = String::from_utf8_lossy(&out.stdout).to_string();
            if !diff.trim().is_empty() {
                return diff;
            }
        }
    }
    if !staged {
        if let Some(full) = validate_rpc_read_path(root, path) {
            if fs::metadata(&full)
                .map(|m| m.len() <= 512 * 1024)
                .unwrap_or(false)
            {
                if let Ok(content) = fs::read_to_string(&full) {
                    return render_unified_diff(path, "", &content);
                }
            }
        }
    }
    String::new()
}


pub(crate) fn git_status_json(out: std::io::Result<std::process::Output>) -> Value {
    match out {
        Ok(o) if o.status.success() => {
            let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
            json!({ "ok": true, "summary": s })
        }
        Ok(o) => {
            let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
            let out_s = String::from_utf8_lossy(&o.stdout).trim().to_string();
            json!({ "ok": false, "error": if err.is_empty() { out_s } else { err } })
        }
        Err(e) => json!({ "ok": false, "error": e.to_string() }),
    }
}

#[cfg(test)]
mod tests {
    use super::{ensure_runtime_git_exclude, inspect_git_status_consolidated};
    use std::fs;
    use std::process::Command;

    #[test]
    fn runtime_git_exclude_keeps_heav3ns_state_out_of_git_status() {
        let dir = std::env::temp_dir().join(format!("heav3ns_git_exclude_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mkdir temp repo");
        let init = Command::new("git").args(["init", "-b", "main"]).current_dir(&dir).output();
        if !init.map(|o| o.status.success()).unwrap_or(false) {
            let _ = fs::remove_dir_all(&dir);
            return;
        }
        let runtime_dir = dir.join(".heav3ns").join("queue");
        fs::create_dir_all(&runtime_dir).expect("mkdir .heav3ns/queue");
        fs::write(runtime_dir.join(".writer.lock"), b"lock").expect("write lock");
        fs::write(dir.join(".heav3ns").join("action_events.wal"), b"wal").expect("write wal");

        ensure_runtime_git_exclude(&dir);
        ensure_runtime_git_exclude(&dir); // idempotent

        let exclude = fs::read_to_string(dir.join(".git/info/exclude")).expect("read exclude");
        assert_eq!(exclude.matches(".heav3ns/").count(), 1);
        let (_, entries, _, _, _, _) = inspect_git_status_consolidated(&dir).expect("git status");
        assert!(entries.is_empty(), "expected .heav3ns/ runtime state excluded from git status, got: {entries:?}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fresh_repo_without_heav3ns_does_not_modify_git_exclude() {
        let dir = std::env::temp_dir().join(format!("heav3ns_git_clean_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mkdir temp repo");
        let init = Command::new("git").args(["init", "-b", "main"]).current_dir(&dir).output();
        if !init.map(|o| o.status.success()).unwrap_or(false) {
            let _ = fs::remove_dir_all(&dir);
            return;
        }
        let exclude_path = dir.join(".git/info/exclude");
        let before = fs::read_to_string(&exclude_path).unwrap_or_default();
        ensure_runtime_git_exclude(&dir);
        let after = fs::read_to_string(&exclude_path).unwrap_or_default();
        assert_eq!(before, after, "fresh repo without .heav3ns must never have .git/info/exclude modified");
        let _ = fs::remove_dir_all(&dir);
    }
}

