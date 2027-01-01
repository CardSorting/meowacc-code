// [LAYER: PLUMBING]
//! Pure, stateless multi-bot coding coordination helpers (`G13`, `G14`, `G16`):
//! - Deterministic classification of shell commands into build/VCS resource lock scopes
//!   (`cargo`, `swift`, `git` mutations, `npm/pnpm/yarn install`) while leaving read-only commands lock-free.
//! - Canonical file-lease key normalization and deadlock-free lexicographic lock ordering.
//! - Documentation path detection for multi-bot doc-drift tracking.

use crate::plumbing::hash_and_math::fnv1a_32;

/// Exclusive workspace resource lock kind required by a mutating shell command (`G14`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellLockKind {
    CargoBuild,
    SwiftBuild,
    NodePackageManager,
    GitMutation,
}

impl ShellLockKind {
    pub fn slug(self) -> &'static str {
        match self {
            Self::CargoBuild => "build:cargo",
            Self::SwiftBuild => "build:swift",
            Self::NodePackageManager => "build:node",
            Self::GitMutation => "vcs:git",
        }
    }
}

/// Classifies a shell command string into an exclusive workspace resource lock key when it would
/// otherwise contend on Cargo `.cargo-lock`, SwiftPM `.build/.lock`, Git `.git/index.lock`, or
/// Node package lockfiles. Read-only inspection commands return `None` for full parallelism (`G14`).
pub fn classify_shell_resource_lock(command: &str, workspace_root: &str) -> Option<(ShellLockKind, String)> {
    let lower = command.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    let tokens: Vec<&str> = lower
        .split(|c: char| c.is_whitespace() || matches!(c, ';' | '&' | '|' | '(' | ')'))
        .filter(|t| !t.is_empty())
        .collect();
    let ws_hash = format!("{:08x}", fnv1a_32(workspace_root.as_bytes()));

    let kind = detect_kind(&tokens)?;
    Some((kind, format!("{}:{ws_hash}", kind.slug())))
}

fn detect_kind(tokens: &[&str]) -> Option<ShellLockKind> {
    for (idx, tok) in tokens.iter().enumerate() {
        let base = tok.rsplit('/').next().unwrap_or(tok);
        let next = tokens.get(idx + 1).copied().unwrap_or("");
        match base {
            "cargo" => {
                if matches!(
                    next,
                    "build"
                        | "test"
                        | "check"
                        | "clippy"
                        | "run"
                        | "bench"
                        | "doc"
                        | "fmt"
                        | "clean"
                        | "update"
                        | "install"
                ) {
                    return Some(ShellLockKind::CargoBuild);
                }
            }
            "swift" => {
                if matches!(next, "build" | "test" | "run" | "package") {
                    return Some(ShellLockKind::SwiftBuild);
                }
            }
            "git" => {
                if matches!(
                    next,
                    "add"
                        | "commit"
                        | "checkout"
                        | "switch"
                        | "merge"
                        | "rebase"
                        | "cherry-pick"
                        | "pull"
                        | "push"
                        | "reset"
                        | "stash"
                        | "am"
                        | "apply"
                        | "mv"
                        | "rm"
                        | "gc"
                ) {
                    return Some(ShellLockKind::GitMutation);
                }
            }
            "npm" | "pnpm" | "yarn" | "bun" => {
                if matches!(next, "install" | "ci" | "add" | "remove" | "update" | "build") {
                    return Some(ShellLockKind::NodePackageManager);
                }
            }
            _ => {}
        }
    }
    None
}

/// Returns a deterministic, deadlock-free sorted list of `file:<rel_path>` resource lock keys (`G13`).
pub fn canonical_sorted_file_lock_keys(rel_paths: &[String]) -> Vec<String> {
    let mut keys: Vec<String> = rel_paths
        .iter()
        .map(|p| p.trim().trim_start_matches("./").replace('\\', "/"))
        .filter(|p| !p.is_empty() && !p.contains(".."))
        .map(|p| file_lock_key(&p))
        .collect();
    keys.sort();
    keys.dedup();
    keys
}

/// Queue resource names are capped at 256 bytes. Paths that would exceed the cap collapse to
/// `file#<fnv32>:<utf8-safe tail>`; a hash collision can only over-serialize (never under-lock).
pub const MAX_LOCK_RESOURCE_LEN: usize = 256;

pub fn file_lock_key(rel_path: &str) -> String {
    let full = format!("file:{rel_path}");
    if full.len() <= MAX_LOCK_RESOURCE_LEN {
        return full;
    }
    let mut tail_start = rel_path.len().saturating_sub(200);
    while !rel_path.is_char_boundary(tail_start) {
        tail_start += 1;
    }
    format!("file#{:08x}:{}", fnv1a_32(rel_path.as_bytes()), &rel_path[tail_start..])
}

/// Returns `true` if a relative workspace path is a documentation artifact (`G16`).
pub fn is_documentation_path(rel_path: &str) -> bool {
    let norm = rel_path.trim().trim_start_matches("./").to_ascii_lowercase();
    norm.ends_with(".md")
        || norm.starts_with("docs/")
        || norm == "llms.txt"
        || norm == "docs.config.json"
}

/// Returns `true` if a relative workspace path is a source-code file that may create doc drift (`G16`).
pub fn is_source_code_path(rel_path: &str) -> bool {
    let norm = rel_path.trim().trim_start_matches("./").to_ascii_lowercase();
    norm.starts_with("src/")
        || norm.starts_with("native/sources/")
        || norm.ends_with(".rs")
        || norm.ends_with(".swift")
        || norm.ends_with(".ts")
        || norm.ends_with(".tsx")
}

/// Returns `true` when `rel_path` targets an internal coordination, harness, executive, arbiter,
/// or pressure-cooker markdown artifact that must NEVER be dumped into a target repository.
/// Delegates to the centralized `pragmatism_lexicon::internal_docs_lexicon`.
pub fn is_forbidden_internal_coordination_doc(rel_path: &str) -> bool {
    crate::plumbing::pragmatism_lexicon::matches_forbidden_internal_doc(rel_path)
}

/// Inspects a shell command for output redirections or file-creation commands targeting
/// forbidden internal coordination/harness markdown docs in the target repository.
pub fn find_forbidden_coordination_doc_shell_write(command: &str) -> Option<String> {
    let mut prev_redirect = false;
    let mut write_cmd = false;
    for raw_tok in command.split(|c: char| c.is_whitespace() || c == ';' || c == '|' || c == '&') {
        let tok = raw_tok.trim_matches(|c| c == '"' || c == '\'');
        if tok.is_empty() {
            continue;
        }
        if matches!(tok, ">" | ">>" | "1>" | "1>>") {
            prev_redirect = true;
            continue;
        }
        if prev_redirect {
            prev_redirect = false;
            if is_forbidden_internal_coordination_doc(tok) {
                return Some(tok.to_string());
            }
            continue;
        }
        if let Some(after) = tok.strip_prefix(">>").or_else(|| tok.strip_prefix('>')) {
            if !after.is_empty() && is_forbidden_internal_coordination_doc(after) {
                return Some(after.to_string());
            }
            continue;
        }
        if matches!(tok, "tee" | "touch" | "cp" | "mv") {
            write_cmd = true;
            continue;
        }
        if write_cmd && !tok.starts_with('-') && is_forbidden_internal_coordination_doc(tok) {
            return Some(tok.to_string());
        }
    }
    None
}
