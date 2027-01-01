// [LAYER: PLUMBING]
//! Deterministic console ANSI stripping, loopback preview URL extraction, port flag rewriting,
//! and actionable project-run failure diagnostics.

use serde_json::{Value, json};

/// Structured, deterministic classification of a failed project run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunFailureDiagnosis {
    pub kind: &'static str,
    pub summary: String,
    pub hint: String,
    pub port: Option<u16>,
    pub recoverable_with_free_port: bool,
    pub last_line: Option<String>,
}

impl RunFailureDiagnosis {
    pub fn to_json(&self) -> Value {
        let mut obj = json!({
            "kind": self.kind,
            "summary": self.summary,
            "hint": self.hint,
            "canRetryFreePort": self.recoverable_with_free_port,
            "canReclaimPort": self.kind == "port_in_use" && self.port.is_some(),
        });
        if let Some(p) = self.port {
            obj["port"] = json!(p);
        }
        if let Some(ref line) = self.last_line {
            obj["lastLine"] = json!(line);
        }
        obj
    }
}

/// Strips ANSI CSI/OSC escape sequences and normalizes standalone `\r` progress overwrites
/// while preserving `\r\n` newlines cleanly for console rendering and regex-free log parsing.
pub fn strip_ansi_sequences(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x1b {
            if i + 1 >= bytes.len() {
                break;
            }
            match bytes[i + 1] {
                b'[' => {
                    i += 2;
                    while i < bytes.len() {
                        let b = bytes[i];
                        i += 1;
                        if (0x40..=0x7e).contains(&b) {
                            break;
                        }
                    }
                }
                b']' => {
                    i += 2;
                    while i < bytes.len() {
                        if bytes[i] == 0x07 {
                            i += 1;
                            break;
                        }
                        if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
                            i += 2;
                            break;
                        }
                        i += 1;
                    }
                }
                b'(' | b')' | b'*' | b'+' => {
                    i = (i + 3).min(bytes.len());
                }
                _ => {
                    i += 2;
                }
            }
            continue;
        }
        if bytes[i] == b'\r' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                out.push('\n');
                i += 2;
            } else {
                if let Some(last_nl) = out.rfind('\n') {
                    out.truncate(last_nl + 1);
                } else {
                    out.clear();
                }
                i += 1;
            }
            continue;
        }
        if let Some(ch) = raw[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

/// Extracts a safe, normalized loopback preview URL from a single console line.
/// Normalizes wildcard bind hosts (`0.0.0.0`, `[::]`, `::`) to `http://127.0.0.1:<port>/`.
pub fn extract_local_preview_url(line: &str) -> Option<String> {
    let clean = strip_ansi_sequences(line);
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        return None;
    }

    for scheme in ["http://", "https://"] {
        let mut search_from = 0;
        while let Some(rel_idx) = trimmed[search_from..].find(scheme) {
            let start = search_from + rel_idx;
            let rest = &trimmed[start..];
            let end = rest
                .find(|c: char| {
                    c.is_whitespace() || matches!(c, ')' | ']' | '>' | '"' | '\'' | ',' | ';')
                })
                .unwrap_or(rest.len());
            let candidate = rest[..end].trim_end_matches('.');
            if let Some(normalized) = normalize_loopback_url(candidate) {
                return Some(normalized);
            }
            search_from = start + scheme.len();
        }
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("serving http")
        || lower.contains("listening on")
        || lower.contains("started server")
        || lower.contains("running on")
        || lower.contains("ready on")
    {
        if let Some(port) = extract_port_after_keyword(&lower, "port ") {
            return Some(format!("http://127.0.0.1:{port}/"));
        }
        if let Some(port) = extract_port_after_keyword(&lower, ":") {
            if port >= 1024 {
                return Some(format!("http://127.0.0.1:{port}/"));
            }
        }
    }

    None
}

fn split_authority_and_suffix(after_scheme: &str) -> (&str, &str) {
    match after_scheme.find(['/', '?', '#']) {
        Some(idx) => (&after_scheme[..idx], &after_scheme[idx..]),
        None => (after_scheme, "/"),
    }
}

fn normalize_loopback_url(candidate: &str) -> Option<String> {
    let (scheme, after_scheme) = if let Some(rest) = candidate.strip_prefix("http://") {
        ("http", rest)
    } else if let Some(rest) = candidate.strip_prefix("https://") {
        ("https", rest)
    } else {
        return None;
    };

    let (authority, suffix) = split_authority_and_suffix(after_scheme);
    if authority.is_empty() || authority.contains('@') {
        return None;
    }

    let (host, port_str) = if authority.starts_with('[') {
        let close = authority.find(']')?;
        let h = &authority[1..close];
        let rem = &authority[close + 1..];
        let p = rem.strip_prefix(':')?;
        (h, p)
    } else {
        authority.split_once(':')?
    };

    let port: u16 = port_str.parse().ok()?;
    if port == 0 {
        return None;
    }

    let canonical_host = match host.to_ascii_lowercase().as_str() {
        "localhost" => "localhost",
        "127.0.0.1" | "0.0.0.0" | "::" | "::1" => "127.0.0.1",
        _ => return None,
    };

    if suffix.starts_with('/') {
        Some(format!("{scheme}://{canonical_host}:{port}{suffix}"))
    } else {
        Some(format!("{scheme}://{canonical_host}:{port}/{suffix}"))
    }
}

fn extract_port_after_keyword(text: &str, keyword: &str) -> Option<u16> {
    let mut offset = 0;
    while let Some(pos) = text[offset..].find(keyword) {
        let start = offset + pos + keyword.len();
        let digits: String = text[start..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        if !digits.is_empty() {
            if let Ok(port) = digits.parse::<u16>() {
                if port > 0 {
                    return Some(port);
                }
            }
        }
        offset = start;
    }
    None
}

/// Extracts the TCP port from an explicit local URL (`http://localhost:4173/...`, `http://localhost:3000?debug=1`).
pub fn extract_url_port(url: &str) -> Option<u16> {
    let after_scheme = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))?;
    let (authority, _) = split_authority_and_suffix(after_scheme);
    if authority.contains('@') {
        return None;
    }
    let port_str = if authority.starts_with('[') {
        let close = authority.find(']')?;
        authority[close + 1..].strip_prefix(':')?
    } else {
        authority.split_once(':')?.1
    };
    let port: u16 = port_str.parse().ok()?;
    (port > 0).then_some(port)
}

/// Replaces the port in an `http(s)://host:port/...` URL while preserving scheme, query, fragment, and path.
pub fn replace_url_port(url: &str, new_port: u16) -> String {
    let (scheme, after_scheme) = if let Some(rest) = url.strip_prefix("http://") {
        ("http", rest)
    } else if let Some(rest) = url.strip_prefix("https://") {
        ("https", rest)
    } else {
        return format!("http://127.0.0.1:{new_port}/");
    };
    let (authority, suffix) = split_authority_and_suffix(after_scheme);
    let host = if authority.starts_with('[') {
        "127.0.0.1"
    } else {
        let h = authority.split(':').next().unwrap_or("127.0.0.1");
        if matches!(h, "0.0.0.0" | "::" | "") {
            "127.0.0.1"
        } else {
            h
        }
    };
    if suffix.starts_with('/') {
        format!("{scheme}://{host}:{new_port}{suffix}")
    } else {
        format!("{scheme}://{host}:{new_port}/{suffix}")
    }
}

/// Extracts an explicit port argument from a shell command string (`--port 5173`, `-p 3000`, `http.server 4173`, `PORT=8080`).
pub fn extract_command_port(command: &str) -> Option<u16> {
    let tokens: Vec<&str> = command.split_whitespace().collect();
    for (idx, tok) in tokens.iter().enumerate() {
        if let Some(val) = tok
            .strip_prefix("--port=")
            .or_else(|| tok.strip_prefix("-p="))
            .or_else(|| tok.strip_prefix("PORT="))
        {
            if let Ok(port) = val.parse::<u16>() {
                if port > 0 {
                    return Some(port);
                }
            }
        }
        if matches!(*tok, "--port" | "-p") {
            if let Some(next) = tokens.get(idx + 1) {
                if let Ok(port) = next.parse::<u16>() {
                    if port > 0 {
                        return Some(port);
                    }
                }
            }
        }
        if *tok == "http.server" {
            if let Some(next) = tokens.get(idx + 1) {
                if let Ok(port) = next.parse::<u16>() {
                    if port > 0 {
                        return Some(port);
                    }
                }
            } else {
                return Some(8000);
            }
        }
        if *tok == "runserver" {
            if let Some(next) = tokens.get(idx + 1) {
                let p_str = next.rsplit(':').next().unwrap_or(next);
                if let Ok(port) = p_str.parse::<u16>() {
                    if port > 0 {
                        return Some(port);
                    }
                }
            } else {
                return Some(8000);
            }
        }
    }
    None
}

/// Rewrites explicit port flags/arguments in a command string to `new_port`.
/// Returns `(rewritten_command, did_rewrite_command)`.
pub fn rewrite_command_for_port(command: &str, old_port: u16, new_port: u16) -> (String, bool) {
    let old_s = old_port.to_string();
    let new_s = new_port.to_string();
    let tokens: Vec<&str> = command.split_whitespace().collect();
    let mut out: Vec<String> = Vec::with_capacity(tokens.len() + 2);
    let mut rewritten = false;
    let mut i = 0;

    while i < tokens.len() {
        let tok = tokens[i];
        if tok == format!("--port={old_s}") {
            out.push(format!("--port={new_s}"));
            rewritten = true;
            i += 1;
            continue;
        }
        if tok == format!("-p={old_s}") {
            out.push(format!("-p={new_s}"));
            rewritten = true;
            i += 1;
            continue;
        }
        if tok == format!("PORT={old_s}") {
            out.push(format!("PORT={new_s}"));
            rewritten = true;
            i += 1;
            continue;
        }
        if matches!(tok, "--port" | "-p") && tokens.get(i + 1) == Some(&old_s.as_str()) {
            out.push(tok.to_string());
            out.push(new_s.clone());
            rewritten = true;
            i += 2;
            continue;
        }
        if tok == "http.server" {
            out.push(tok.to_string());
            if tokens.get(i + 1) == Some(&old_s.as_str()) {
                out.push(new_s.clone());
                rewritten = true;
                i += 2;
            } else if tokens.get(i + 1).is_none_or(|n| n.starts_with('-')) {
                out.push(new_s.clone());
                rewritten = true;
                i += 1;
            } else {
                i += 1;
            }
            continue;
        }
        if tok == "runserver" {
            out.push(tok.to_string());
            if let Some(next) = tokens.get(i + 1) {
                if *next == old_s {
                    out.push(new_s.clone());
                    rewritten = true;
                    i += 2;
                    continue;
                }
                if let Some((host, p)) = next.rsplit_once(':') {
                    if p == old_s {
                        out.push(format!("{host}:{new_s}"));
                        rewritten = true;
                        i += 2;
                        continue;
                    }
                }
            }
            out.push(format!("127.0.0.1:{new_s}"));
            rewritten = true;
            i += 1;
            continue;
        }
        out.push(tok.to_string());
        i += 1;
    }

    if rewritten {
        (out.join(" "), true)
    } else {
        (command.to_string(), false)
    }
}

/// Infers an accurate default local preview URL for a `package.json` script based on
/// explicit port flags and framework dependencies.
pub fn infer_node_script_preview_url(
    script_name: &str,
    script_cmd: &str,
    pkg: &Value,
) -> Option<String> {
    if let Some(explicit) = extract_command_port(script_cmd) {
        return Some(format!("http://localhost:{explicit}"));
    }
    let lower_cmd = script_cmd.to_ascii_lowercase();
    let has_dep = |name: &str| {
        pkg.get("dependencies")
            .and_then(Value::as_object)
            .is_some_and(|m| m.contains_key(name))
            || pkg
                .get("devDependencies")
                .and_then(Value::as_object)
                .is_some_and(|m| m.contains_key(name))
    };

    let port = if lower_cmd.contains("vite") || has_dep("vite") || has_dep("@sveltejs/kit") {
        if script_name == "preview" || lower_cmd.contains("vite preview") {
            4173
        } else {
            5173
        }
    } else if lower_cmd.contains("astro") || has_dep("astro") {
        4321
    } else if lower_cmd.contains("wrangler") || has_dep("wrangler") {
        8787
    } else if lower_cmd.contains("ng serve") || has_dep("@angular/cli") {
        4200
    } else if lower_cmd.contains("parcel") || has_dep("parcel") {
        1234
    } else if lower_cmd.contains("gatsby") || has_dep("gatsby") {
        8000
    } else if lower_cmd.contains("storybook") || has_dep("storybook") {
        6006
    } else if matches!(script_name, "dev" | "start" | "serve" | "preview") {
        3000
    } else {
        return None;
    };

    Some(format!("http://localhost:{port}"))
}

/// Classifies a non-zero exit run failure into actionable diagnostics.
pub fn diagnose_run_failure(
    raw_output: &str,
    exit_code: Option<i32>,
    command: &str,
    preview_url: Option<&str>,
) -> RunFailureDiagnosis {
    let clean = strip_ansi_sequences(raw_output);
    let last_line = clean
        .lines()
        .map(str::trim)
        .rev()
        .find(|line| !line.is_empty() && !line.chars().all(|c| matches!(c, '^' | '~' | '-' | '=')))
        .map(|s| s.chars().take(180).collect::<String>());
    let lower = clean.to_ascii_lowercase();

    let is_port_in_use = lower.contains("address already in use")
        || lower.contains("eaddrinuse")
        || lower.contains("errno 48")
        || lower.contains("errno 98")
        || lower.contains("port is already in use")
        || lower.contains("only one usage of each socket address");

    if is_port_in_use {
        let port = extract_port_from_error(&clean)
            .or_else(|| preview_url.and_then(extract_url_port))
            .or_else(|| extract_command_port(command));
        let summary = match port {
            Some(p) => format!("Port {p} is already in use by another process."),
            None => "The target network port is already in use by another process.".to_string(),
        };
        let hint = match port {
            Some(p) => format!(
                "Retry on an automatically assigned free port, or free port {p} and relaunch."
            ),
            None => {
                "Retry on a free port or stop the conflicting process holding the port.".to_string()
            }
        };
        return RunFailureDiagnosis {
            kind: "port_in_use",
            summary,
            hint,
            port,
            recoverable_with_free_port: true,
            last_line,
        };
    }

    if exit_code == Some(137) || lower.contains("signal 9 (sigkill)") {
        return RunFailureDiagnosis {
            kind: "sigkill",
            summary: "Process was terminated by SIGKILL (exit code 137).".to_string(),
            hint: "On Apple Silicon macOS, verify nested binaries and .dylib signatures with `codesign -vvv`, or check for out-of-memory termination.".to_string(),
            port: None,
            recoverable_with_free_port: false,
            last_line,
        };
    }

    if exit_code == Some(127)
        || lower.contains("command not found")
        || lower.contains("is not recognized as an internal or external command")
    {
        return RunFailureDiagnosis {
            kind: "command_not_found",
            summary: "Required executable or toolchain was not found in PATH.".to_string(),
            hint: "Verify the command is installed or update the run command in Details."
                .to_string(),
            port: None,
            recoverable_with_free_port: false,
            last_line,
        };
    }

    if lower.contains("modulenotfounderror")
        || lower.contains("cannot find module")
        || lower.contains("err_module_not_found")
    {
        return RunFailureDiagnosis {
            kind: "missing_dependency",
            summary: "A required package or dependency is missing.".to_string(),
            hint: "Install workspace dependencies (e.g. npm install / pip install) or let LUMI repair it.".to_string(),
            port: None,
            recoverable_with_free_port: false,
            last_line,
        };
    }

    if lower.contains("eacces") || lower.contains("errno 13") || lower.contains("permission denied")
    {
        return RunFailureDiagnosis {
            kind: "permission_denied",
            summary: "The process lacked permission to access a required file or port.".to_string(),
            hint: "Check file permissions, macOS Privacy settings, or avoid privileged ports (< 1024).".to_string(),
            port: None,
            recoverable_with_free_port: false,
            last_line,
        };
    }

    let code_suffix = exit_code
        .map(|c| format!(" (exit code {c})"))
        .unwrap_or_default();
    RunFailureDiagnosis {
        kind: "runtime_error",
        summary: format!("The app stopped unexpectedly{code_suffix}."),
        hint: "LUMI can inspect the failure output and repair the project.".to_string(),
        port: None,
        recoverable_with_free_port: false,
        last_line,
    }
}

fn extract_port_from_error(clean: &str) -> Option<u16> {
    for line in clean.lines().rev() {
        let lower = line.to_ascii_lowercase();
        if lower.contains("eaddrinuse")
            || lower.contains("address already in use")
            || lower.contains("port ")
        {
            for kw in [
                "port ",
                "[::1]:",
                "[::]:",
                ":::",
                "127.0.0.1:",
                "0.0.0.0:",
                "localhost:",
            ] {
                if let Some(p) = extract_port_after_keyword(&lower, kw) {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// Builds a concise, evidence-grounded repair prompt from a failed run status payload.
pub fn build_repair_prompt(status: &Value, requested_launch: Option<&str>) -> String {
    let target = status.get("target");
    let title = target
        .and_then(|t| t.get("title"))
        .and_then(Value::as_str)
        .unwrap_or("Project Run Target");
    let command = target
        .and_then(|t| t.get("command"))
        .and_then(Value::as_str)
        .unwrap_or("(unknown command)");
    let cwd = target
        .and_then(|t| t.get("cwd"))
        .and_then(Value::as_str)
        .unwrap_or(".");
    let exit_code = status
        .get("exitCode")
        .and_then(Value::as_i64)
        .map(|c| c.to_string())
        .unwrap_or_else(|| "unknown".to_string());
    let failure_summary = status
        .get("failure")
        .and_then(|f| f.get("summary"))
        .and_then(Value::as_str)
        .unwrap_or("The app stopped unexpectedly.");
    let failure_hint = status
        .get("failure")
        .and_then(|f| f.get("hint"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let occupant_note = status
        .get("failure")
        .and_then(|f| f.get("occupant"))
        .and_then(|o| {
            let pid = o.get("pid").and_then(Value::as_u64)?;
            let cmd = o
                .get("command")
                .and_then(Value::as_str)
                .unwrap_or("process");
            Some(format!("Port occupant: {cmd} (PID {pid})"))
        })
        .unwrap_or_default();

    let raw_output = status.get("output").and_then(Value::as_str).unwrap_or("");
    let clean_output = strip_ansi_sequences(raw_output);
    let tail_chars = 3500;
    let output_tail = if clean_output.chars().count() > tail_chars {
        let skip = clean_output.chars().count() - tail_chars;
        format!(
            "…(truncated)…\n{}",
            clean_output.chars().skip(skip).collect::<String>()
        )
    } else {
        clean_output
    };

    let launch_note = requested_launch
        .filter(|s| !s.is_empty())
        .map(|l| format!(" (launch {l})"))
        .unwrap_or_default();

    let mut prompt = format!(
        "Investigate and repair the failed project run{launch_note}.\n\n\
         - Target: {title}\n\
         - Command: `{command}` (cwd: `{cwd}`)\n\
         - Exit Code: {exit_code}\n\
         - Diagnosis: {failure_summary}\n"
    );
    if !failure_hint.is_empty() {
        prompt.push_str(&format!("- Hint: {failure_hint}\n"));
    }
    if !occupant_note.is_empty() {
        prompt.push_str(&format!("- {occupant_note}\n"));
    }
    if !output_tail.trim().is_empty() {
        prompt.push_str("\nRecent console output:\n```text\n");
        prompt.push_str(output_tail.trim());
        prompt.push_str("\n```\n");
    }
    prompt.push_str(
        "\nIdentify the root cause in this workspace, apply the minimal targeted fix, and verify the project starts cleanly.",
    );
    prompt
}
