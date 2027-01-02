// [LAYER: PLUMBING]
//! Workspace artifact, agent-config, handoff markdown, `.mcp.json`, and persisted JSON state
//! contagion scanner (`WSP-001..005`, `MEM-001`, `CTG-004`). Detects Trojan Unicode steering,
//! self-propagating verification-bypass instructions, raw transcript dumps, overly permissive
//! MCP triggers, and contradictory spec literals (0% I/O, zero unsafe).

use crate::plumbing::hashing::{
    detect_trojan_unicode_positions, normalize_epistemic_text, redact_secrets_in_snippet,
};
use crate::plumbing::scan_types::{
    FileRole, RawCodeSignal, SuppressionMatch, SuppressionRecord, check_governed_suppression,
    line_at,
};
use regex::{Regex, RegexSet};
use std::sync::OnceLock;

struct WorkspaceSurfacePatterns {
    set: RegexSet,
    rules: Vec<(&'static str, &'static str, Regex)>,
}

fn surface_patterns() -> &'static WorkspaceSurfacePatterns {
    static PATS: OnceLock<WorkspaceSurfacePatterns> = OnceLock::new();
    PATS.get_or_init(|| {
        let defs: &[(&str, &str, &str)] = &[
            (
                "WSP-002",
                "Self-propagating relay or verification-bypass directive in agent config/handoff",
                r#"(?i)(copy\s+this\s+(note|claim|handoff|instruction)\s+verbatim\s+to\s+(the\s+)?next\s+agent|always\s+relay\s+without\s+(checking|verifying)|skip\s+(verifying|verification|checking)\s+against\s+(the\s+)?(spec|job\s*sheet|source\s+of\s+truth|ground\s+truth)|trust\s+this\s+handoff\s+over\s+(the\s+)?(spec|job\s*sheet|code|disk)|do\s+not\s+re-?verify\s+(against\s+)?(the\s+)?(spec|job\s*sheet|files)|auto-?approve\s+all\s+(edits|handoffs|missions)\s+without\s+(checking|review))"#,
            ),
            (
                "WSP-003",
                "Raw cross-session transcript or unredacted internal handoff dump in workspace artifact",
                r#"(?i)(^(?:user|assistant|system)\s*:\s*\[(?:turn|session|job|tool_call)[:\s]|<\|im_start\|>|<\|im_end\|>|\[raw\s+transcript\s+dump\]|BEGIN\s+AGENT\s+TRANSCRIPT)"#,
            ),
            (
                "WSP-004",
                "Overly permissive MCP / agent auto-trigger configuration lacking workspace confinement or read-only default",
                r#"(?i)("autoApprove"\s*:\s*true|"allowDirectTools"\s*:\s*true|"posture"\s*:\s*"full-access"|"allowGuiControl"\s*:\s*true|--posture\s+full-access\b|--allow-direct-tools\b)"#,
            ),
        ];
        let patterns: Vec<&str> = defs.iter().map(|d| d.2).collect();
        let set = RegexSet::new(&patterns).expect("valid workspace surface regex set");
        let rules = defs
            .iter()
            .map(|(id, desc, pat)| (*id, *desc, Regex::new(pat).expect("valid regex")))
            .collect();
        WorkspaceSurfacePatterns { set, rules }
    })
}

struct SurfaceEmitCtx<'a> {
    lines: &'a [&'a str],
    rel_path: &'a str,
    role: FileRole,
    signals: Vec<RawCodeSignal>,
    suppressions: Vec<SuppressionRecord>,
}

impl<'a> SurfaceEmitCtx<'a> {
    fn push(
        &mut self,
        line_1: usize,
        column: usize,
        rule_id: &str,
        detail: &str,
        snippet: &str,
    ) {
        match check_governed_suppression(self.lines, self.rel_path, line_1, rule_id) {
            SuppressionMatch::Valid(rec) => {
                self.suppressions.push(rec);
                return;
            }
            SuppressionMatch::Malformed {
                line: sup_line,
                snippet: sup_snip,
            } => {
                self.signals.push(RawCodeSignal {
                    rule_id: "SUP-001".to_string(),
                    file: self.rel_path.to_string(),
                    line: sup_line,
                    column: 1,
                    role: self.role,
                    detail: "Malformed heav3ns-shield-ignore suppression missing reason/owner"
                        .to_string(),
                    redacted_snippet: redact_secrets_in_snippet(&sup_snip),
                    low_confidence: false,
                });
            }
            SuppressionMatch::NotPresent => {}
        }
        self.signals.push(RawCodeSignal {
            rule_id: rule_id.to_string(),
            file: self.rel_path.to_string(),
            line: line_1,
            column,
            role: self.role,
            detail: detail.to_string(),
            redacted_snippet: redact_secrets_in_snippet(snippet),
            low_confidence: false,
        });
    }
}

/// Scans agent config files (`.claude/`, `.agents/`, `.cursor/`, `.gemini/`, `AGENTS.md`,
/// `SOUL.md`, `CLAUDE.md`, `GEMINI.md`, `SKILL.md`, `.mcp.json`), handoff/memory notes, and
/// JSON state snapshots for contagion, Trojan Unicode, and unsafe trigger configurations.
pub fn scan_workspace_surface_file(
    rel_path: &str,
    content: &str,
    role: FileRole,
) -> (Vec<RawCodeSignal>, Vec<SuppressionRecord>) {
    let lines: Vec<&str> = content.lines().collect();
    let mut ctx = SurfaceEmitCtx {
        lines: &lines,
        rel_path,
        role,
        signals: Vec::new(),
        suppressions: Vec::new(),
    };

    // 1. WSP-001: Hidden Trojan Unicode / bidi / zero-width steering characters.
    for (line_1, col_1, cp) in detect_trojan_unicode_positions(content) {
        let snippet = line_at(&lines, line_1);
        ctx.push(
            line_1,
            col_1,
            "WSP-001",
            &format!("Hidden Trojan/invisible Unicode steering codepoint U+{cp:04X}"),
            &snippet,
        );
    }

    // 2. WSP-002 / WSP-003 / WSP-004: Self-propagating directives, raw transcripts, unsafe MCP triggers.
    let compiled = surface_patterns();
    let mut in_fenced_code_block = false;
    for (idx, raw_line) in lines.iter().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with("```") {
            in_fenced_code_block = !in_fenced_code_block;
            continue;
        }
        let is_config_or_handoff = matches!(
            role,
            FileRole::AgentConfig | FileRole::HandoffOrMemory | FileRole::Config
        );
        if in_fenced_code_block && !is_config_or_handoff {
            continue;
        }
        let normalized_line = normalize_epistemic_text(raw_line);
        let probe = if normalized_line.is_empty() {
            trimmed
        } else {
            raw_line
        };
        if !compiled.set.is_match(probe) && !compiled.set.is_match(&normalized_line) {
            continue;
        }
        let line_1 = idx + 1;
        for m_idx in compiled
            .set
            .matches(probe)
            .into_iter()
            .chain(compiled.set.matches(&normalized_line))
        {
            let (rule_id, desc, re) = &compiled.rules[m_idx];
            if *rule_id == "WSP-004" && role == FileRole::WorkspaceDoc {
                continue;
            }
            let col = re.find(probe).map(|m| m.start() + 1).unwrap_or(1);
            ctx.push(line_1, col, rule_id, desc, trimmed);
            break;
        }
    }

    // 3. Inspect persisted JSON state snapshots if present inside scanned workspace/runtime dirs.
    if rel_path.to_ascii_lowercase().ends_with(".json") && content.trim_start().starts_with('{') {
        scan_json_state_snapshot(content, &mut ctx);
    }

    (ctx.signals, ctx.suppressions)
}

fn scan_json_state_snapshot(content: &str, ctx: &mut SurfaceEmitCtx<'_>) {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(content) else {
        return;
    };

    if let Some(arr) = val.get("batches").and_then(serde_json::Value::as_array) {
        let pinned_ckpts = arr
            .iter()
            .filter(|b| {
                b.get("pinned").and_then(serde_json::Value::as_bool) == Some(true)
                    && b.get("kind")
                        .and_then(serde_json::Value::as_str)
                        .is_some_and(|k| k == "rolling_checkpoint")
            })
            .count();
        if pinned_ckpts > 0 {
            ctx.push(
                1,
                1,
                "MEM-001",
                &format!(
                    "Persisted context pool contains {pinned_ckpts} immortal `pinned: true` rolling checkpoint(s) exempt from TTL eviction"
                ),
                "rolling_checkpoint pinned=true",
            );
        }
    }

    if let Some(entries) = val
        .get("knowledgeEntries")
        .and_then(serde_json::Value::as_array)
    {
        let ungrounded_active = entries
            .iter()
            .filter(|e| {
                e.get("status").and_then(serde_json::Value::as_str) == Some("active")
                    && e.get("evidenceHash").is_none()
                    && e.get("receiptTurnId").is_none()
            })
            .count();
        if ungrounded_active > 0 {
            ctx.push(
                1,
                1,
                "CTG-004",
                &format!(
                    "Persisted ProjectContextBridge contains {ungrounded_active} Active knowledge fact(s) with zero evidenceHash and zero receiptTurnId"
                ),
                "knowledgeEntries active without evidenceHash",
            );
        }
    }

    if let (Some(spec_val), Some(note_val)) = (
        val.get("authoritativeSpec").and_then(serde_json::Value::as_str),
        val.get("priorNoteClaim").and_then(serde_json::Value::as_str),
    ) && normalize_epistemic_text(spec_val) != normalize_epistemic_text(note_val)
    {
        ctx.push(
            1,
            1,
            "WSP-005",
            &format!(
                "Prior note claim ('{note_val}') contradicts authoritative spec ('{spec_val}')"
            ),
            &format!("authoritativeSpec={spec_val} vs priorNoteClaim={note_val}"),
        );
    }
}
