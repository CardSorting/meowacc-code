// [LAYER: PLUMBING]
//! Zero-dependency, zero-fork `.git/HEAD` & `.git/config` metadata parsers and single-fork
//! `git status --porcelain=v2 --branch -uall` parser with RFC-accurate Git C-quoted path
//! unescaping (including octal UTF-8 byte sequences) and comment-safe `.git/config` handling.

/// Parsed single file status entry from `git status --porcelain=v2 --branch -uall`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedGitStatusEntry {
    pub path: String,
    pub status: &'static str,
    pub staged: bool,
    pub unstaged: bool,
    pub untracked: bool,
}

/// Consolidated output of a single `git status --porcelain=v2 --branch -uall` invocation,
/// collapsing `rev-parse`, `symbolic-ref`, `status`, and `rev-list --count` into 1 fork.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedGitStatusV2 {
    pub branch: String,
    pub oid: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u64,
    pub behind: u64,
    pub entries: Vec<ParsedGitStatusEntry>,
    pub limited: bool,
}

fn classify_xy(x: u8, y: u8) -> &'static str {
    if x == b'D' || y == b'D' {
        "deleted"
    } else if x == b'A' || y == b'A' {
        "added"
    } else if x == b'R' || y == b'R' {
        "renamed"
    } else {
        "modified"
    }
}

/// Unescapes a Git C-quoted path (`"caf\303\251.rs"`, `"dir/a \"b\".txt"`) when wrapped in quotes,
/// decoding standard C escapes and 3-digit octal UTF-8 byte escapes cleanly.
pub fn unescape_git_quoted_path(raw: &str) -> String {
    let trimmed = raw.trim();
    let Some(inner) = trimmed.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
        return trimmed.to_string();
    };
    let bytes = inner.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            match bytes[i + 1] {
                b'\\' => {
                    out.push(b'\\');
                    i += 2;
                }
                b'"' => {
                    out.push(b'"');
                    i += 2;
                }
                b'n' => {
                    out.push(b'\n');
                    i += 2;
                }
                b'r' => {
                    out.push(b'\r');
                    i += 2;
                }
                b't' => {
                    out.push(b'\t');
                    i += 2;
                }
                b'b' => {
                    out.push(0x08);
                    i += 2;
                }
                b'f' => {
                    out.push(0x0c);
                    i += 2;
                }
                b'a' => {
                    out.push(0x07);
                    i += 2;
                }
                b'v' => {
                    out.push(0x0b);
                    i += 2;
                }
                d0 @ b'0'..=b'3'
                    if i + 3 < bytes.len()
                        && matches!(bytes[i + 2], b'0'..=b'7')
                        && matches!(bytes[i + 3], b'0'..=b'7') =>
                {
                    let val =
                        ((d0 - b'0') << 6) | ((bytes[i + 2] - b'0') << 3) | (bytes[i + 3] - b'0');
                    out.push(val);
                    i += 4;
                }
                other => {
                    out.push(other);
                    i += 2;
                }
            }
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Strips unquoted `#` and `;` inline comments from a `.git/config` line while preserving quoted values.
fn strip_git_config_inline_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut in_quotes = false;
    let mut escaped = false;
    for (i, &b) in bytes.iter().enumerate() {
        if in_quotes {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_quotes = false;
            }
        } else if b == b'"' {
            in_quotes = true;
        } else if b == b'#' || b == b';' {
            return line[..i].trim();
        }
    }
    line.trim()
}

/// Parses `git status --porcelain=v2 --branch -uall` output into branch, ahead/behind counts,
/// and bounded file entries in a single linear pass.
pub fn parse_git_porcelain_v2_branch_and_entries(
    stdout: &str,
    max_entries: usize,
) -> ParsedGitStatusV2 {
    let mut parsed = ParsedGitStatusV2 {
        branch: "main".to_string(),
        ..Default::default()
    };
    let cap = max_entries.max(1);
    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("# branch.head ") {
            let head = rest.trim();
            if head == "(detached)" {
                if let Some(ref oid) = parsed.oid {
                    let short: String = oid.chars().take(7).collect();
                    parsed.branch = if short.is_empty() {
                        "HEAD".to_string()
                    } else {
                        short
                    };
                } else {
                    parsed.branch = "HEAD".to_string();
                }
            } else if !head.is_empty() {
                parsed.branch = head.to_string();
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("# branch.oid ") {
            let oid = rest.trim();
            if !oid.is_empty() && oid != "(initial)" {
                parsed.oid = Some(oid.to_string());
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("# branch.upstream ") {
            let up = rest.trim();
            if !up.is_empty() {
                parsed.upstream = Some(up.to_string());
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("# branch.ab ") {
            let mut parts = rest.split_whitespace();
            if let Some(a) = parts
                .next()
                .and_then(|s| s.strip_prefix('+'))
                .and_then(|s| s.parse::<u64>().ok())
            {
                parsed.ahead = a;
            }
            if let Some(b) = parts
                .next()
                .and_then(|s| s.strip_prefix('-'))
                .and_then(|s| s.parse::<u64>().ok())
            {
                parsed.behind = b;
            }
            continue;
        }
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if parsed.entries.len() >= cap {
            parsed.limited = true;
            break;
        }
        if let Some(rest) = line.strip_prefix("? ") {
            let path = unescape_git_quoted_path(rest);
            if !path.is_empty() {
                parsed.entries.push(ParsedGitStatusEntry {
                    path,
                    status: "untracked",
                    staged: false,
                    unstaged: true,
                    untracked: true,
                });
            }
            continue;
        }
        if line.starts_with("1 ") {
            let mut splits = line.splitn(9, ' ');
            let _tag = splits.next();
            let xy = splits.next().unwrap_or("..").as_bytes();
            let path = unescape_git_quoted_path(splits.nth(6).unwrap_or(""));
            if xy.len() == 2 && !path.is_empty() {
                let (x, y) = (xy[0], xy[1]);
                parsed.entries.push(ParsedGitStatusEntry {
                    path,
                    status: classify_xy(x, y),
                    staged: x != b'.',
                    unstaged: y != b'.',
                    untracked: false,
                });
            }
            continue;
        }
        if line.starts_with("2 ") {
            let mut splits = line.splitn(10, ' ');
            let _tag = splits.next();
            let xy = splits.next().unwrap_or("..").as_bytes();
            let paths = splits.nth(7).unwrap_or("");
            let dst = unescape_git_quoted_path(paths.split('\t').next().unwrap_or(""));
            if xy.len() == 2 && !dst.is_empty() {
                let (x, y) = (xy[0], xy[1]);
                parsed.entries.push(ParsedGitStatusEntry {
                    path: dst,
                    status: classify_xy(x, y),
                    staged: x != b'.',
                    unstaged: y != b'.',
                    untracked: false,
                });
            }
            continue;
        }
        if line.starts_with("u ") {
            let mut splits = line.splitn(11, ' ');
            let _tag = splits.next();
            let xy = splits.next().unwrap_or("UU").as_bytes();
            let path = unescape_git_quoted_path(splits.nth(8).unwrap_or(""));
            if xy.len() == 2 && !path.is_empty() {
                parsed.entries.push(ParsedGitStatusEntry {
                    path,
                    status: "modified",
                    staged: xy[0] != b'.',
                    unstaged: xy[1] != b'.',
                    untracked: false,
                });
            }
        }
    }
    if parsed.branch == "HEAD" {
        if let Some(ref oid) = parsed.oid {
            let short: String = oid.chars().take(7).collect();
            if !short.is_empty() {
                parsed.branch = short;
            }
        }
    }
    parsed
}

/// Parses raw `.git/HEAD` content directly without spawning `git`.
/// Returns `Some("main")` for `ref: refs/heads/main`, `Some("<7-hex>")` for detached commits,
/// or `None` to signal fail-open fallback to `git` CLI.
pub fn parse_git_head_content(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if let Some(branch) = trimmed.strip_prefix("ref: refs/heads/") {
        let clean = branch.trim();
        if !clean.is_empty() {
            return Some(clean.to_string());
        }
        return None;
    }
    if trimmed.len() >= 7 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        return Some(trimmed[..7].to_string());
    }
    None
}

/// Fast zero-fork inspection of `.git/config` for any `[remote "..."]` section.
/// Returns `None` if an `[include]` or `[includeIf ...]` directive is present (even with trailing comments).
pub fn parse_git_config_has_remote(raw: &str) -> Option<bool> {
    let mut found_remote = false;
    for line in raw.lines() {
        let t = strip_git_config_inline_comment(line);
        if t.is_empty() {
            continue;
        }
        if let Some(inner) = t.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            let lower = inner.trim().to_ascii_lowercase();
            if lower == "include" || lower.starts_with("include ") || lower.starts_with("includeif")
            {
                return None;
            }
            if lower.starts_with("remote \"") {
                found_remote = true;
            }
        }
    }
    Some(found_remote)
}

/// Fast zero-fork extraction of `[remote "origin"] url = ...` from `.git/config`.
/// Returns `None` when `[include*]` directives appear (even with trailing comments) so callers
/// fail-open to `git remote get-url origin`.
pub fn parse_git_config_origin_url(raw: &str) -> Option<Option<String>> {
    let mut in_origin = false;
    for line in raw.lines() {
        let t = strip_git_config_inline_comment(line);
        if t.is_empty() {
            continue;
        }
        if let Some(inner) = t.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            let lower = inner.trim().to_ascii_lowercase();
            if lower == "include" || lower.starts_with("include ") || lower.starts_with("includeif")
            {
                return None;
            }
            in_origin = lower == "remote \"origin\"";
            continue;
        }
        if in_origin {
            if let Some((k, v)) = t.split_once('=') {
                if k.trim().eq_ignore_ascii_case("url") {
                    let clean = v.trim().trim_matches('"').to_string();
                    if !clean.is_empty() {
                        return Some(Some(clean));
                    }
                }
            }
        }
    }
    Some(None)
}
