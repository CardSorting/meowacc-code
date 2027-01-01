// [LAYER: PLUMBING]
//! Pure polyglot semantic test-case extractor for Rust, JS/TS/TSX, Python, Go, and Shell harnesses.
//! Extracts individual test functions, byte spans (for safe Mode B surgical consolidation),
//! contract boundaries, normalized assertion/subject signatures, and static flakiness hazards.
//! Hard Invariant: 0% I/O, `#![forbid(unsafe_code)]`.

use crate::plumbing::path_utils::is_test_file_path;
use crate::plumbing::rot_healer::{blake3_hex, compute_normalized_clone_hash};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContractBoundary {
    DomainUnit,
    IntegrationBoundary,
    CliContract,
    ConcurrencyPersistence,
    E2eBrowser,
    ShellWrapper,
}

impl ContractBoundary {
    pub fn as_str(&self) -> &'static str {
        match self {
            ContractBoundary::DomainUnit => "domain_unit",
            ContractBoundary::IntegrationBoundary => "integration_boundary",
            ContractBoundary::CliContract => "cli_contract",
            ContractBoundary::ConcurrencyPersistence => "concurrency_persistence",
            ContractBoundary::E2eBrowser => "e2e_browser",
            ContractBoundary::ShellWrapper => "shell_wrapper",
        }
    }

    pub fn cost_rank(&self) -> u8 {
        match self {
            ContractBoundary::DomainUnit => 1,
            ContractBoundary::IntegrationBoundary => 2,
            ContractBoundary::ConcurrencyPersistence => 3,
            ContractBoundary::CliContract => 4,
            ContractBoundary::E2eBrowser => 5,
            ContractBoundary::ShellWrapper => 6,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractedTestCase {
    pub test_id: String,
    pub file: String,
    pub file_hash: String,
    pub name: String,
    pub line: usize,
    pub end_line: usize,
    pub start_byte: usize,
    pub end_byte: usize,
    pub line_count: usize,
    pub language: String,
    pub framework: String,
    pub contract_boundary: ContractBoundary,
    pub assertion_count: usize,
    pub assertion_signatures: Vec<String>,
    pub subject_tokens: Vec<String>,
    pub normalized_body_hash: Option<String>,
    #[serde(default)]
    pub literal_fingerprint: String,
    pub flakiness_signals: Vec<String>,
    pub spawns_subprocess: bool,
    pub mock_count: usize,
}

/// Returns true if a workspace file is a test suite or shell test harness eligible for sweeping.
pub fn is_sweepable_test_file(relative_path: &str, ext: &str, content: &str) -> bool {
    if is_test_file_path(relative_path) {
        return matches!(
            ext,
            ".rs"
                | ".ts"
                | ".tsx"
                | ".mts"
                | ".cts"
                | ".js"
                | ".jsx"
                | ".mjs"
                | ".cjs"
                | ".py"
                | ".go"
                | ".sh"
        );
    }
    if ext == ".rs" && (content.contains("#[test]") || content.contains("#[tokio::test]")) {
        return true;
    }
    if ext == ".sh"
        && (relative_path.contains("dogfood")
            || relative_path.contains("validate")
            || relative_path.contains("test"))
        && (content.contains("cargo test")
            || content.contains("pytest")
            || content.contains("assert"))
    {
        return true;
    }
    false
}

/// Extracts all semantic test cases from a single file.
pub fn extract_tests_from_file(
    relative_path: &str,
    ext: &str,
    content: &str,
    file_hash: &str,
) -> Vec<ExtractedTestCase> {
    match ext {
        ".rs" => extract_rust_tests(relative_path, content, file_hash),
        ".ts" | ".tsx" | ".mts" | ".cts" | ".js" | ".jsx" | ".mjs" | ".cjs" => {
            extract_js_ts_tests(relative_path, ext, content, file_hash)
        }
        ".py" => extract_python_tests(relative_path, content, file_hash),
        ".go" => extract_go_tests(relative_path, content, file_hash),
        ".sh" => extract_shell_harness_tests(relative_path, content, file_hash),
        _ => Vec::new(),
    }
}

fn line_byte_offsets(content: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    for chunk in content.split_inclusive('\n') {
        out.push((pos, pos + chunk.len()));
        pos += chunk.len();
    }
    if pos < content.len() {
        out.push((pos, content.len()));
    }
    out
}

fn extract_rust_tests(
    relative_path: &str,
    content: &str,
    file_hash: &str,
) -> Vec<ExtractedTestCase> {
    let lines: Vec<&str> = content.lines().collect();
    let offsets = line_byte_offsets(content);
    let mut results = Vec::new();
    let mut i = 0usize;

    while i < lines.len() {
        let trimmed = lines[i].trim();
        let is_test_attr = trimmed == "#[test]"
            || trimmed.starts_with("#[tokio::test")
            || trimmed.starts_with("#[async_std::test")
            || trimmed.starts_with("#[rstest");
        if !is_test_attr {
            i += 1;
            continue;
        }
        let attr_start = i;
        let framework = if trimmed.contains("tokio") {
            "tokio-test"
        } else {
            "cargo-test"
        };

        // Include contiguous doc comments / attributes directly above or between attr and `fn`
        let mut block_start = attr_start;
        while block_start > 0 {
            let prev = lines[block_start - 1].trim();
            if prev.starts_with("///") || prev.starts_with("#[") {
                block_start -= 1;
            } else {
                break;
            }
        }

        // Advance to `fn <name>`
        let mut fn_idx = attr_start + 1;
        let mut should_panic = false;
        while fn_idx < lines.len() {
            let t = lines[fn_idx].trim();
            if t.contains("should_panic") {
                should_panic = true;
            }
            if t.starts_with("fn ")
                || t.starts_with("async fn ")
                || t.starts_with("pub fn ")
                || t.starts_with("pub async fn ")
            {
                break;
            }
            if !t.is_empty() && !t.starts_with("#[") && !t.starts_with("//") {
                break;
            }
            fn_idx += 1;
        }
        if fn_idx >= lines.len() {
            break;
        }
        let fn_line = lines[fn_idx].trim();
        let Some(name) = extract_after_keyword(fn_line, "fn ") else {
            i = fn_idx + 1;
            continue;
        };

        // Find matching closing brace
        let end_idx = find_brace_block_end(&lines, fn_idx);
        let start_byte = offsets.get(block_start).map(|o| o.0).unwrap_or(0);
        let end_byte = offsets.get(end_idx).map(|o| o.1).unwrap_or(content.len());
        let body = &content[start_byte..end_byte];

        results.push(build_test_case(
            relative_path,
            file_hash,
            &name,
            attr_start + 1,
            end_idx + 1,
            start_byte,
            end_byte,
            "rust",
            framework,
            body,
            content,
            should_panic,
        ));
        i = end_idx + 1;
    }

    results
}

fn extract_js_ts_tests(
    relative_path: &str,
    ext: &str,
    content: &str,
    file_hash: &str,
) -> Vec<ExtractedTestCase> {
    let lines: Vec<&str> = content.lines().collect();
    let offsets = line_byte_offsets(content);
    let framework = detect_js_framework(content);
    let language = if matches!(ext, ".ts" | ".tsx" | ".mts" | ".cts") {
        "typescript"
    } else {
        "javascript"
    };

    let mut results = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        let test_name = extract_js_test_call_name(trimmed);
        let Some(name) = test_name else {
            i += 1;
            continue;
        };

        let end_idx = find_brace_block_end(&lines, i);
        let start_byte = offsets.get(i).map(|o| o.0).unwrap_or(0);
        let end_byte = offsets.get(end_idx).map(|o| o.1).unwrap_or(content.len());
        let body = &content[start_byte..end_byte];

        results.push(build_test_case(
            relative_path,
            file_hash,
            &name,
            i + 1,
            end_idx + 1,
            start_byte,
            end_byte,
            language,
            framework,
            body,
            content,
            false,
        ));
        i = end_idx + 1;
    }

    // Fallback: standalone script-style test file (e.g., `tests/foo.test.ts` with top-level assertions).
    // Do NOT misclassify helper modules under `tests/` that contain zero assertions as test cases.
    if results.is_empty()
        && is_test_file_path(relative_path)
        && extract_assertions(content, false).0 > 0
    {
        results.push(build_test_case(
            relative_path,
            file_hash,
            "<module-level>",
            1,
            lines.len().max(1),
            0,
            content.len(),
            language,
            framework,
            content,
            content,
            false,
        ));
    }

    results
}

fn extract_python_tests(
    relative_path: &str,
    content: &str,
    file_hash: &str,
) -> Vec<ExtractedTestCase> {
    let lines: Vec<&str> = content.lines().collect();
    let offsets = line_byte_offsets(content);
    let framework = if content.contains("unittest") {
        "unittest"
    } else {
        "pytest"
    };

    let mut results = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        let raw = lines[i];
        let trimmed = raw.trim();
        let indent = raw.len() - raw.trim_start().len();
        let fn_name = trimmed
            .strip_prefix("def ")
            .or_else(|| trimmed.strip_prefix("async def "))
            .and_then(|rest| {
                let n = take_ident(rest);
                if n.starts_with("test_") {
                    Some(n.to_string())
                } else {
                    None
                }
            });
        let Some(name) = fn_name else {
            i += 1;
            continue;
        };

        let mut end_idx = i;
        let mut j = i + 1;
        while j < lines.len() {
            let t = lines[j].trim();
            if !t.is_empty() && !t.starts_with('#') {
                let ind = lines[j].len() - lines[j].trim_start().len();
                if ind <= indent {
                    break;
                }
            }
            end_idx = j;
            j += 1;
        }

        let start_byte = offsets.get(i).map(|o| o.0).unwrap_or(0);
        let end_byte = offsets.get(end_idx).map(|o| o.1).unwrap_or(content.len());
        let body = &content[start_byte..end_byte];
        results.push(build_test_case(
            relative_path,
            file_hash,
            &name,
            i + 1,
            end_idx + 1,
            start_byte,
            end_byte,
            "python",
            framework,
            body,
            content,
            content.contains("pytest.raises"),
        ));
        i = end_idx + 1;
    }

    results
}

fn extract_go_tests(relative_path: &str, content: &str, file_hash: &str) -> Vec<ExtractedTestCase> {
    let lines: Vec<&str> = content.lines().collect();
    let offsets = line_byte_offsets(content);
    let mut results = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        if let Some(rest) = trimmed.strip_prefix("func ") {
            let name = take_ident(rest);
            if name.starts_with("Test") && rest.contains("*testing.T") {
                let end_idx = find_brace_block_end(&lines, i);
                let start_byte = offsets.get(i).map(|o| o.0).unwrap_or(0);
                let end_byte = offsets.get(end_idx).map(|o| o.1).unwrap_or(content.len());
                let body = &content[start_byte..end_byte];
                results.push(build_test_case(
                    relative_path,
                    file_hash,
                    name,
                    i + 1,
                    end_idx + 1,
                    start_byte,
                    end_byte,
                    "go",
                    "go-test",
                    body,
                    content,
                    false,
                ));
                i = end_idx + 1;
                continue;
            }
        }
        i += 1;
    }
    results
}

fn extract_shell_harness_tests(
    relative_path: &str,
    content: &str,
    file_hash: &str,
) -> Vec<ExtractedTestCase> {
    let line_count = content.lines().count().max(1);
    vec![build_test_case(
        relative_path,
        file_hash,
        "<shell-harness>",
        1,
        line_count,
        0,
        content.len(),
        "shell",
        "shell-harness",
        content,
        content,
        false,
    )]
}

#[allow(clippy::too_many_arguments)]
fn build_test_case(
    relative_path: &str,
    file_hash: &str,
    name: &str,
    line: usize,
    end_line: usize,
    start_byte: usize,
    end_byte: usize,
    language: &str,
    framework: &str,
    body: &str,
    full_file: &str,
    implicit_assert: bool,
) -> ExtractedTestCase {
    let raw_id = format!("{relative_path}|{name}|{line}");
    let test_id = format!("t_{}", &blake3_hex(raw_id.as_bytes())[..12]);
    let line_count = end_line.saturating_sub(line) + 1;

    let (assertion_count, assertion_signatures) = extract_assertions(body, implicit_assert);
    let subject_tokens = extract_subject_tokens(body, full_file);
    let flakiness_signals = detect_flakiness_signals(body);
    let spawns_subprocess = detects_subprocess(body, full_file, language);
    let mock_count = count_mocks(body);
    let contract_boundary = classify_contract_boundary(
        relative_path,
        language,
        framework,
        body,
        full_file,
        spawns_subprocess,
    );
    let normalized_body_hash = compute_normalized_clone_hash(body, 18).map(|(_, h)| h);
    let literal_fingerprint = compute_literal_fingerprint(body);

    ExtractedTestCase {
        test_id,
        file: relative_path.to_string(),
        file_hash: file_hash.to_string(),
        name: name.to_string(),
        line,
        end_line,
        start_byte,
        end_byte,
        line_count,
        language: language.to_string(),
        framework: framework.to_string(),
        contract_boundary,
        assertion_count,
        assertion_signatures,
        subject_tokens,
        normalized_body_hash,
        literal_fingerprint,
        flakiness_signals,
        spawns_subprocess,
        mock_count,
    }
}

fn classify_contract_boundary(
    relative_path: &str,
    language: &str,
    framework: &str,
    body: &str,
    full_file: &str,
    spawns_subprocess: bool,
) -> ContractBoundary {
    if language == "shell" {
        return ContractBoundary::ShellWrapper;
    }
    if framework == "playwright"
        || framework == "cypress"
        || body.contains("page.goto(")
        || body.contains("cy.visit(")
    {
        return ContractBoundary::E2eBrowser;
    }
    if spawns_subprocess
        || relative_path.contains("cli_")
        || body.contains("CARGO_BIN_EXE_")
        || full_file.contains("CARGO_BIN_EXE_")
        || body.contains("status.code()")
    {
        return ContractBoundary::CliContract;
    }
    if body.contains("thread::scope")
        || body.contains("thread::spawn")
        || body.contains("tokio::spawn")
        || body.contains("Promise.all")
        || body.contains("concurrent")
        || body.contains("BinaryDiskCache")
        || body.contains("FsZenithStore")
    {
        return ContractBoundary::ConcurrencyPersistence;
    }
    if relative_path.starts_with("tests/")
        || relative_path.contains("/integration")
        || body.contains("TempDir")
        || body.contains("reqwest::")
        || body.contains("fetch(")
        || body.contains("supertest")
    {
        return ContractBoundary::IntegrationBoundary;
    }
    ContractBoundary::DomainUnit
}

fn extract_assertions(body: &str, implicit_assert: bool) -> (usize, Vec<String>) {
    let mut count = usize::from(implicit_assert);
    let mut sigs = BTreeSet::new();

    for raw in body.lines() {
        let t = raw.trim();
        if t.starts_with("//") || t.starts_with('#') {
            continue;
        }
        let is_assert = t.contains("assert!(")
            || t.contains("assert_eq!(")
            || t.contains("assert_ne!(")
            || t.contains("expect(")
            || t.contains("assert.")
            || t.starts_with("assert ")
            || t.contains("t.Error")
            || t.contains("t.Fatal")
            || t.contains("pytest.raises")
            || t.contains("assertEqual")
            || t.contains("assertTrue");
        if is_assert {
            count += 1;
            // Extract meaningful quoted literals & rule/verdict identifiers from assertion lines
            for tok in extract_semantic_tokens_from_line(t) {
                sigs.insert(tok);
            }
        }
    }

    (count, sigs.into_iter().take(40).collect())
}

fn extract_subject_tokens(body: &str, full_file: &str) -> Vec<String> {
    let mut toks = BTreeSet::new();
    for line in body.lines() {
        let t = line.trim();
        if t.starts_with("//") || t.starts_with('#') {
            continue;
        }
        for tok in extract_semantic_tokens_from_line(t) {
            toks.insert(tok);
        }
    }
    // Also capture primary imported module stems so tests exercising different modules don't falsely collide
    for line in full_file.lines().take(40) {
        let t = line.trim();
        if t.starts_with("use ") || t.starts_with("import ") || t.starts_with("from ") {
            for word in t.split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-') {
                if word.len() >= 5
                    && !matches!(
                        word,
                        "import" | "export" | "super" | "crate" | "models" | "tempfile" | "TempDir"
                    )
                {
                    toks.insert(format!("mod:{}", word.to_ascii_lowercase()));
                }
            }
        }
    }
    toks.into_iter().take(60).collect()
}

fn extract_semantic_tokens_from_line(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    // Capture SPI-xxx rule codes and UPPER_SNAKE verdicts/constants
    for word in line.split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-') {
        let is_rule_or_verdict = (word.starts_with("SPI-") && word.len() >= 7)
            || (word.len() >= 6
                && word.contains('_')
                && word
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'));
        if is_rule_or_verdict {
            out.push(word.to_string());
        } else if word.len() >= 5
            && (word.contains('_') || word.chars().any(|c| c.is_ascii_uppercase()))
            && !matches!(
                word,
                "assert_eq"
                    | "assert_ne"
                    | "TempDir"
                    | "String"
                    | "Option"
                    | "Result"
                    | "AuditOptions"
            )
        {
            out.push(word.to_ascii_lowercase());
        }
    }
    out
}

fn detect_flakiness_signals(body: &str) -> Vec<String> {
    let mut signals = BTreeSet::new();
    let mut in_raw_string = false;
    for line in body.lines() {
        let t = line.trim();
        if in_raw_string {
            if t.contains("\"#") {
                in_raw_string = false;
            }
            continue;
        }
        if t.contains("r#\"") && !t.ends_with("\"#") && !t.contains("\"#)") && !t.contains("\"#;") {
            in_raw_string = true;
            continue;
        }
        if t.starts_with("//") || t.starts_with('#') {
            continue;
        }
        if t.contains("thread::sleep")
            || t.contains("setTimeout(")
            || t.contains("time.sleep(")
            || t.starts_with("sleep ")
        {
            signals.insert("SLEEP_TIMING".to_string());
        }
        let is_live_http_call = t.contains("reqwest::get(")
            || t.contains("fetch(\"http")
            || t.contains("fetch('http")
            || t.contains("axios.get(")
            || t.contains("axios.post(")
            || t.contains("requests.get(")
            || t.contains("http.Get(")
            || t.contains("curl http");
        if is_live_http_call && !t.contains("localhost") && !t.contains("127.0.0.1") {
            signals.insert("LIVE_NETWORK".to_string());
        }
        if (t.contains("\"/tmp/") || t.contains("'/tmp/")) && !t.contains("mktemp") {
            signals.insert("SHARED_TMP_PATH".to_string());
        }
        if t.contains("Math.random(") || t.contains("rand::random") || t.contains("random.random(")
        {
            signals.insert("UNSEEDED_RANDOM".to_string());
        }
        if t.contains("SystemTime::now") || t.contains("Date.now(") || t.contains("datetime.now(") {
            signals.insert("WALL_CLOCK_DEPENDENCY".to_string());
        }
    }
    signals.into_iter().collect()
}

fn detects_subprocess(body: &str, full_file: &str, language: &str) -> bool {
    if language == "shell" {
        return true;
    }
    body.contains("Command::new(")
        || body.contains("bin()")
        || body.contains("meow_bin()")
        || body.contains("execSync(")
        || body.contains("spawnSync(")
        || body.contains("subprocess.run(")
        || (full_file.contains("CARGO_BIN_EXE_")
            && (body.contains(".output()") || body.contains(".status()")))
}

fn count_mocks(body: &str) -> usize {
    let needles = [
        "vi.mock(",
        "jest.mock(",
        "vi.spyOn(",
        "jest.spyOn(",
        "unittest.mock",
        "MagicMock(",
    ];
    body.lines()
        .filter(|l| needles.iter().any(|n| l.contains(n)))
        .count()
}

fn detect_js_framework(content: &str) -> &'static str {
    if content.contains("from \"vitest\"") || content.contains("from 'vitest'") {
        "vitest"
    } else if content.contains("from \"@playwright/test\"")
        || content.contains("from '@playwright/test'")
    {
        "playwright"
    } else if content.contains("node:test") {
        "node:test"
    } else if content.contains("cy.visit(") || content.contains("cy.get(") {
        "cypress"
    } else if content.contains("jest.") || content.contains("@jest/globals") {
        "jest"
    } else {
        "js-test"
    }
}

fn extract_js_test_call_name(trimmed: &str) -> Option<String> {
    for prefix in ["test(", "it(", "test.only(", "it.only(", "Deno.test("] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            let r = rest.trim_start();
            let q = r.chars().next()?;
            if q == '"' || q == '\'' || q == '`' {
                let end = r[1..].find(q)?;
                return Some(r[1..1 + end].to_string());
            }
        }
    }
    None
}

fn extract_after_keyword(line: &str, kw: &str) -> Option<String> {
    let pos = line.find(kw)?;
    let rest = &line[pos + kw.len()..];
    let name = take_ident(rest);
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

fn take_ident(s: &str) -> &str {
    let end = s
        .bytes()
        .take_while(|&b| b.is_ascii_alphanumeric() || b == b'_')
        .count();
    &s[..end]
}

fn find_brace_block_end(lines: &[&str], start_idx: usize) -> usize {
    let mut depth = 0isize;
    let mut saw_open = false;
    for (idx, line) in lines.iter().enumerate().skip(start_idx) {
        let mut in_quote: Option<u8> = None;
        let bytes = line.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            let b = bytes[i];
            if let Some(q) = in_quote {
                if b == b'\\' {
                    i += 2;
                    continue;
                }
                if b == q {
                    in_quote = None;
                }
            } else if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                break;
            } else if b == b'"' || b == b'\'' {
                in_quote = Some(b);
            } else if b == b'{' {
                depth += 1;
                saw_open = true;
            } else if b == b'}' {
                depth -= 1;
            }
            i += 1;
        }
        if saw_open && depth <= 0 {
            return idx;
        }
    }
    lines.len().saturating_sub(1)
}

fn scan_quoted_literal(body: &str, start_quote_idx: usize) -> (Option<String>, usize) {
    let bytes = body.as_bytes();
    let quote = bytes[start_quote_idx];
    let mut i = start_quote_idx + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if bytes[i] == quote {
            break;
        }
        i += 1;
    }
    let lit = body.get(start_quote_idx + 1..i).map(|s| format!("s:{s}"));
    (lit, i + 1)
}

fn scan_numeric_literal(body: &str, start_idx: usize) -> (Option<String>, usize) {
    let bytes = body.as_bytes();
    let mut i = start_idx + 1;
    while i < bytes.len()
        && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_')
    {
        i += 1;
    }
    let lit = body.get(start_idx..i).map(|n| format!("n:{n}"));
    (lit, i)
}

/// Computes a deterministic BLAKE3 fingerprint of all quoted string literals and
/// standalone numeric literals in a test body so structurally identical tests with
/// distinct fixture paths, payloads, or expected constants are never auto-deleted.
pub fn compute_literal_fingerprint(body: &str) -> String {
    let mut literals = BTreeSet::new();
    let bytes = body.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;

    while i < len {
        let b = bytes[i];
        if (b == b'/' && i + 1 < len && bytes[i + 1] == b'/') || b == b'#' {
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'"' || b == b'\'' || b == b'`' {
            let (lit, next) = scan_quoted_literal(body, i);
            if let Some(v) = lit {
                literals.insert(v);
            }
            i = next;
            continue;
        }
        let prev_ident = i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
        if b.is_ascii_digit() && !prev_ident {
            let (lit, next) = scan_numeric_literal(body, i);
            if let Some(v) = lit {
                literals.insert(v);
            }
            i = next;
            continue;
        }
        i += 1;
    }

    let joined: String = literals.into_iter().collect::<Vec<_>>().join("\x1f");
    blake3_hex(joined.as_bytes())
}
