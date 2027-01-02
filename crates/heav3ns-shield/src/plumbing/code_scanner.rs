// [LAYER: PLUMBING]
//! Single-pass multi-language scanner orchestrating `syn` Rust AST analysis, workspace/agent-config
//! contagion scanning, comment-immune defense telemetry, and compiled `RegexSet` fallback for
//! JS/TS/Swift/Shell/Python scripts (0% I/O, zero unsafe).

use crate::plumbing::defense_collector::{collect_defense_signals, strip_comments_preserve_lines};
use crate::plumbing::hashing::{detect_trojan_unicode_positions, redact_secrets_in_snippet};
use crate::plumbing::markdown_and_state_scanner::scan_workspace_surface_file;
use crate::plumbing::rust_ast_scanner::{is_rust_path, scan_rust_ast};
pub use crate::plumbing::scan_types::{
    FileDefenseSignals, FileRole, RawCodeSignal, SuppressionMatch, SuppressionRecord,
    check_governed_suppression,
};
use regex::{Regex, RegexSet};
use std::sync::OnceLock;

pub struct FileScanResult {
    pub signals: Vec<RawCodeSignal>,
    pub suppressions: Vec<SuppressionRecord>,
    pub defense: FileDefenseSignals,
    pub ast_parsed: bool,
}

pub fn classify_file_role(rel_path: &str) -> FileRole {
    let lower = rel_path.replace('\\', "/").to_ascii_lowercase();
    if lower.starts_with("tests/")
        || lower.contains("/tests/")
        || lower.contains("/__tests__/")
        || lower.ends_with("_test.rs")
        || lower.ends_with("_tests.rs")
        || lower.ends_with(".test.ts")
        || lower.ends_with(".test.js")
        || lower.ends_with(".test.mjs")
        || lower.ends_with("tests.swift")
    {
        return FileRole::TestCode;
    }
    if lower.starts_with(".agents/")
        || lower.starts_with(".claude/")
        || lower.starts_with(".cursor/")
        || lower.starts_with(".clinerules")
        || lower.starts_with(".gemini/")
        || lower.starts_with(".windsurf")
        || lower.starts_with("skills/")
        || lower.starts_with("souls/")
        || lower == ".mcp.json"
        || lower.ends_with("/.mcp.json")
        || lower == "agents.md"
        || lower == "claude.md"
        || lower == "gemini.md"
        || lower == "soul.md"
        || lower.ends_with("/skill.md")
        || lower == "skill.md"
    {
        return FileRole::AgentConfig;
    }
    if (lower.contains("handoff")
        || lower.contains("memory")
        || lower.contains("project_bridges")
        || lower.contains("blackboard")
        || lower.contains("context_pools")
        || lower.contains("looping_kb"))
        && (lower.ends_with(".md") || lower.ends_with(".json") || lower.ends_with(".txt"))
    {
        return FileRole::HandoffOrMemory;
    }
    if lower.ends_with(".md") || lower.ends_with(".mdx") || lower.starts_with("docs/") {
        return FileRole::WorkspaceDoc;
    }
    if lower.starts_with("src/core/") || lower.contains("/src/core/") {
        return FileRole::RuntimeCore;
    }
    if lower.starts_with("src/infrastructure/") || lower.contains("/src/infrastructure/") {
        return FileRole::RuntimeInfra;
    }
    if lower.starts_with("src/domain/") || lower.contains("/src/domain/") {
        return FileRole::RuntimeDomain;
    }
    if lower.starts_with("src/plumbing/") || lower.contains("/src/plumbing/") {
        return FileRole::RuntimePlumbing;
    }
    if lower.starts_with("src/ui/")
        || lower.contains("/src/ui/")
        || lower.starts_with("native/")
        || lower.starts_with("bin/")
        || lower == "src/lib.rs"
        || lower == "src/main.rs"
    {
        return FileRole::RuntimeUi;
    }
    if lower.ends_with(".toml")
        || lower.ends_with(".json")
        || lower.ends_with(".yaml")
        || lower.ends_with(".yml")
    {
        return FileRole::Config;
    }
    if lower.ends_with(".rs") {
        return FileRole::RuntimeCore;
    }
    FileRole::Other
}

struct FallbackScriptRules {
    set: RegexSet,
    rules: Vec<(&'static str, &'static str, Regex)>,
}

fn script_rules() -> &'static FallbackScriptRules {
    static RULES: OnceLock<FallbackScriptRules> = OnceLock::new();
    RULES.get_or_init(|| {
        let defs: &[(&str, &str, &str)] = &[
            (
                "INV-001",
                "Script/UI triggers bots.enqueueJob or heav3ns_bot_enqueue_job directly with autonomous bypass",
                r#"(?i)(heav3ns_bot_enqueue_job|bots\.enqueueJob)[^\n]*("enforceStrictScope"\s*:\s*false|--allow-direct-tools)"#,
            ),
            (
                "WSP-004",
                "Script invokes agent runtime in full-access posture without isolation or verification bounds",
                r#"(?i)heav3ns-micro[^\n]*--posture\s+full-access\b"#,
            ),
        ];
        let pats: Vec<&str> = defs.iter().map(|d| d.2).collect();
        let set = RegexSet::new(&pats).expect("valid fallback script regex set");
        let rules = defs
            .iter()
            .map(|(id, desc, pat)| (*id, *desc, Regex::new(pat).expect("valid regex")))
            .collect();
        FallbackScriptRules { set, rules }
    })
}

/// Single-pass file scanner extracting AST/surface contagion signals, governed suppressions,
/// and comment-immune whole-file defense signals with exact `file:line` provenance evidence.
pub fn scan_file_content(rel_path: &str, content: &str, include_tests: bool) -> FileScanResult {
    let role = classify_file_role(rel_path);
    let mut defense = FileDefenseSignals::default();

    if role.is_runtime_code() {
        let code_lines = strip_comments_preserve_lines(rel_path, content);
        collect_defense_signals(rel_path, &code_lines, &mut defense);
    }

    if role == FileRole::TestCode && !include_tests {
        return FileScanResult {
            signals: Vec::new(),
            suppressions: Vec::new(),
            defense,
            ast_parsed: false,
        };
    }

    if is_rust_path(rel_path)
        && let Some(mut ast_out) = scan_rust_ast(rel_path, content, role, include_tests)
    {
        // Also scan Rust source for hidden Trojan-Source Unicode bidi overrides (`WSP-001`).
        let lines: Vec<&str> = content.lines().collect();
        for (line_1, col_1, cp) in detect_trojan_unicode_positions(content) {
            let snippet = lines
                .get(line_1.saturating_sub(1))
                .map(|s| s.trim())
                .unwrap_or("");
            ast_out.signals.push(RawCodeSignal {
                rule_id: "WSP-001".to_string(),
                file: rel_path.to_string(),
                line: line_1,
                column: col_1,
                role,
                detail: format!("Hidden Trojan/invisible Unicode steering codepoint U+{cp:04X}"),
                redacted_snippet: redact_secrets_in_snippet(snippet),
                low_confidence: false,
            });
        }
        return FileScanResult {
            signals: ast_out.signals,
            suppressions: ast_out.suppressions,
            defense,
            ast_parsed: true,
        };
    }

    if role.is_workspace_surface() {
        let (signals, suppressions) = scan_workspace_surface_file(rel_path, content, role);
        return FileScanResult {
            signals,
            suppressions,
            defense,
            ast_parsed: false,
        };
    }

    // Fallback compiled RegexSet scan for JS/TS/Swift/Shell/Python runtime integration scripts.
    let compiled = script_rules();
    let lines: Vec<&str> = content.lines().collect();
    let mut signals = Vec::new();
    let mut suppressions = Vec::new();
    for (idx, raw_line) in lines.iter().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("//")
            || trimmed.starts_with('#')
            || trimmed.starts_with('*')
        {
            continue;
        }
        if !compiled.set.is_match(trimmed) {
            continue;
        }
        let line_1 = idx + 1;
        for m_idx in compiled.set.matches(trimmed) {
            let (rule_id, desc, re) = &compiled.rules[m_idx];
            match check_governed_suppression(&lines, rel_path, line_1, rule_id) {
                SuppressionMatch::Valid(rec) => {
                    suppressions.push(rec);
                    continue;
                }
                SuppressionMatch::Malformed {
                    line: sup_line,
                    snippet: sup_snip,
                } => {
                    signals.push(RawCodeSignal {
                        rule_id: "SUP-001".to_string(),
                        file: rel_path.to_string(),
                        line: sup_line,
                        column: 1,
                        role,
                        detail: "Malformed heav3ns-shield-ignore suppression".to_string(),
                        redacted_snippet: redact_secrets_in_snippet(&sup_snip),
                        low_confidence: false,
                    });
                }
                SuppressionMatch::NotPresent => {}
            }
            let col = re.find(trimmed).map(|m| m.start() + 1).unwrap_or(1);
            signals.push(RawCodeSignal {
                rule_id: (*rule_id).to_string(),
                file: rel_path.to_string(),
                line: line_1,
                column: col,
                role,
                detail: (*desc).to_string(),
                redacted_snippet: redact_secrets_in_snippet(trimmed),
                low_confidence: false,
            });
        }
    }

    FileScanResult {
        signals,
        suppressions,
        defense,
        ast_parsed: false,
    }
}
