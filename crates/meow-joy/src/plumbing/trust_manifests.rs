// [LAYER: PLUMBING]
//! Deep supply-chain manifest/CI analyzers, `CODEOWNERS` ownership resolver,
//! and governed inline suppression parser (`meow-trust-ignore: SEC-xxx reason="..."`).
//! Hard Invariant: 0% I/O, zero unsafe, zero imports from domain/core/infrastructure/ui.

use crate::plumbing::path_utils::matches_glob_pattern;
use crate::plumbing::security_scanner::{DiscoveredAssetKind, RawSecuritySignal};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeOwnerRule {
    pub pattern: String,
    pub owners: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InlineSuppression {
    pub file: String,
    pub line: usize,
    pub rule_id: String,
    pub reason: String,
    pub owner: Option<String>,
    pub valid: bool,
    pub rejection_reason: Option<String>,
}

/// Parses GitHub/GitLab `CODEOWNERS` lines into ordered pattern -> owners rules.
pub fn parse_codeowners(content: &str) -> Vec<CodeOwnerRule> {
    let mut rules = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(pattern) = parts.next() else {
            continue;
        };
        let owners: Vec<String> = parts
            .filter(|p| !p.starts_with('#'))
            .map(String::from)
            .collect();
        if !owners.is_empty() {
            rules.push(CodeOwnerRule {
                pattern: pattern.trim_start_matches('/').to_string(),
                owners,
            });
        }
    }
    rules
}

/// Resolves the last matching `CODEOWNERS` owner string for `rel_path` (standard CODEOWNERS precedence).
pub fn resolve_codeowner(rel_path: &str, rules: &[CodeOwnerRule]) -> Option<String> {
    let norm = rel_path.replace('\\', "/");
    let mut matched: Option<&[String]> = None;
    for rule in rules {
        let pat = rule.pattern.trim_end_matches('/');
        let hit = pat == "*"
            || norm == pat
            || norm.starts_with(&format!("{pat}/"))
            || matches_glob_pattern(&norm, &rule.pattern);
        if hit {
            matched = Some(&rule.owners);
        }
    }
    matched.map(|o| o.join(", "))
}

/// Extracts governed inline suppressions (`meow-trust-ignore: SEC-xxx reason="..." [owner="..."]`).
/// Bare suppressions without a reason are explicitly recorded as `valid: false` (never silently honored!).
/// Only inspects comment directives in non-doc, non-test source/config files so docs and test fixtures
/// are never misread as live suppression directives.
pub fn extract_inline_suppressions(
    rel_path: &str,
    content: &str,
    kind: DiscoveredAssetKind,
) -> Vec<InlineSuppression> {
    let lower = rel_path.to_ascii_lowercase();
    if matches!(
        kind,
        DiscoveredAssetKind::Documentation
            | DiscoveredAssetKind::TestSuite
            | DiscoveredAssetKind::AgentConfig
            | DiscoveredAssetKind::Lockfile
    ) || lower.ends_with("trust_manifests.rs")
    {
        return Vec::new();
    }
    static DIRECTIVE_RE: OnceLock<Regex> = OnceLock::new();
    static REASON_RE: OnceLock<Regex> = OnceLock::new();
    static OWNER_RE: OnceLock<Regex> = OnceLock::new();

    let dir_re = DIRECTIVE_RE.get_or_init(|| {
        Regex::new(r"(?i)(?://|#|/\*|--)\s*meow-trust-ignore\s*:\s*(SEC-\d{3})\b(.*)$").unwrap()
    });
    let reason_re =
        REASON_RE.get_or_init(|| Regex::new(r#"(?i)reason\s*=\s*["']([^"']{4,})["']"#).unwrap());
    let owner_re =
        OWNER_RE.get_or_init(|| Regex::new(r#"(?i)owner\s*=\s*["']([^"']{2,})["']"#).unwrap());

    let mut out = Vec::new();
    for (idx, line) in content.lines().enumerate() {
        let trimmed = line.trim();
        // Skip Rust/JS/Python string literals containing documentation or fixture snippets
        if trimmed.starts_with('"') || trimmed.starts_with('\'') || trimmed.starts_with("r#") {
            continue;
        }
        let Some(caps) = dir_re.captures(line) else {
            continue;
        };
        let rule_id = caps[1].to_ascii_uppercase();
        let tail = caps.get(2).map(|m| m.as_str()).unwrap_or("");
        let reason = reason_re.captures(tail).map(|c| c[1].trim().to_string());
        let owner = owner_re.captures(tail).map(|c| c[1].trim().to_string());
        let (valid, final_reason, rejection) = match reason {
            Some(r) if !r.is_empty() => (true, r, None),
            _ => (
                false,
                String::new(),
                Some(
                    "Suppression rejected (§3): `reason=\"...\"` (>=4 chars) is mandatory."
                        .to_string(),
                ),
            ),
        };
        out.push(InlineSuppression {
            file: rel_path.to_string(),
            line: idx + 1,
            rule_id,
            reason: final_reason,
            owner,
            valid,
            rejection_reason: rejection,
        });
    }
    out
}

/// Deep supply-chain & CI security scanner for manifests (`package.json`, `Cargo.toml`, `requirements.txt`)
/// and GitHub Actions workflows (`.github/workflows/*.yml`).
pub fn scan_manifest_and_ci_security(
    rel_path: &str,
    content: &str,
    kind: DiscoveredAssetKind,
) -> Vec<RawSecuritySignal> {
    let lower = rel_path.to_ascii_lowercase();
    let file_name = lower.rsplit('/').next().unwrap_or(lower.as_str());
    let mut signals = Vec::new();

    if kind == DiscoveredAssetKind::CiWorkflow {
        scan_github_workflow(rel_path, content, &mut signals);
    }
    if file_name == "package.json" {
        scan_package_json(rel_path, content, &mut signals);
    } else if file_name == "cargo.toml" {
        scan_cargo_toml(rel_path, content, &mut signals);
    } else if file_name == "requirements.txt" {
        scan_requirements_txt(rel_path, content, &mut signals);
    }
    signals
}

fn scan_github_workflow(rel_path: &str, content: &str, out: &mut Vec<RawSecuritySignal>) {
    static GHA_INJECT_RE: OnceLock<Regex> = OnceLock::new();
    let inj_re = GHA_INJECT_RE.get_or_init(|| {
        Regex::new(r"\$\{\{\s*github\.event\.(?:issue|pull_request|comment|review|discussion|head_commit|commits)\.(?:title|body|message)|github\.head_ref").unwrap()
    });

    let mut has_permissions = false;
    for (idx, line) in content.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with("permissions:") {
            has_permissions = true;
            if trimmed.contains("write-all") {
                out.push(RawSecuritySignal {
                    rule_id: "SEC-408".to_string(),
                    category: "supply_chain".to_string(),
                    root_cause_class: "ExecutionPrivilegeBoundary".to_string(),
                    severity: "high".to_string(),
                    confidence: "high".to_string(),
                    file: rel_path.to_string(),
                    line: idx + 1,
                    title: "GitHub Actions workflow grants `permissions: write-all`".to_string(),
                    message: "Overly broad `write-all` GITHUB_TOKEN permissions expand CI compromise blast radius across packages, releases, and code.".to_string(),
                    redacted_snippet: trimmed.to_string(),
                    detection_limitation: "Static workflow check; repository default token settings may further restrict or expand permissions.".to_string(),
                    remediation_hint: "Declare minimal explicit top-level `permissions: { contents: read }` and scope job-level write permissions strictly.".to_string(),
                });
            }
        }
        if inj_re.is_match(trimmed) {
            out.push(RawSecuritySignal {
                rule_id: "SEC-407".to_string(),
                category: "supply_chain".to_string(),
                root_cause_class: "UntrustedExecutionBoundary".to_string(),
                severity: "critical".to_string(),
                confidence: "high".to_string(),
                file: rel_path.to_string(),
                line: idx + 1,
                title: "GitHub Actions expression injection via untrusted event metadata".to_string(),
                message: "Untrusted attacker-controlled GitHub event metadata (`issue.title`, `pull_request.title`, `comment.body`, `head_ref`) is interpolated directly into workflow shell/expressions.".to_string(),
                redacted_snippet: trimmed.chars().take(150).collect(),
                detection_limitation: "Static pattern match; verify whether expression appears inside a `run:` block or safe `env:` binding.".to_string(),
                remediation_hint: "Pass untrusted event strings through an intermediate `env:` variable and reference quoted `\"$VAR\"` in shell steps.".to_string(),
            });
        }
    }

    if !has_permissions && content.contains("jobs:") {
        out.push(RawSecuritySignal {
            rule_id: "SEC-408".to_string(),
            category: "supply_chain".to_string(),
            root_cause_class: "ExecutionPrivilegeBoundary".to_string(),
            severity: "low".to_string(),
            confidence: "high".to_string(),
            file: rel_path.to_string(),
            line: 1,
            title: "GitHub Actions workflow omits explicit least-privilege `permissions:` block".to_string(),
            message: "Workflow relies on implicit repository default GITHUB_TOKEN permissions rather than pinning explicit read-only defaults.".to_string(),
            redacted_snippet: "jobs: (missing top-level `permissions:` block)".to_string(),
            detection_limitation: "GitHub repo/org settings may default GITHUB_TOKEN to read-only, which is not visible statically.".to_string(),
            remediation_hint: "Add explicit `permissions: contents: read` at the top level of the workflow.".to_string(),
        });
    }
}

fn scan_package_json(rel_path: &str, content: &str, out: &mut Vec<RawSecuritySignal>) {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(content) else {
        return;
    };
    for section in ["dependencies", "devDependencies", "optionalDependencies"] {
        let Some(obj) = val.get(section).and_then(|v| v.as_object()) else {
            continue;
        };
        for (pkg, ver_v) in obj {
            let Some(ver) = ver_v.as_str() else { continue };
            let trimmed = ver.trim();
            if trimmed == "*"
                || trimmed.eq_ignore_ascii_case("latest")
                || trimmed.starts_with("http://")
                || trimmed.starts_with("git+http://")
            {
                out.push(RawSecuritySignal {
                    rule_id: "SEC-406".to_string(),
                    category: "supply_chain".to_string(),
                    root_cause_class: "SupplyChainPinningGap".to_string(),
                    severity: if trimmed.starts_with("http://") || trimmed.starts_with("git+http://") { "high" } else { "medium" }.to_string(),
                    confidence: "high".to_string(),
                    file: rel_path.to_string(),
                    line: 1,
                    title: format!("Unpinned or insecure npm dependency `{pkg}: {trimmed}`"),
                    message: format!("`{section}.{pkg}` specifies `{trimmed}`, breaking reproducible builds or fetching over plaintext HTTP."),
                    redacted_snippet: format!("\"{pkg}\": \"{trimmed}\""),
                    detection_limitation: "Static manifest check; lockfile may partially pin resolution until regenerated.".to_string(),
                    remediation_hint: "Pin explicit SemVer ranges over HTTPS and maintain a committed lockfile (`npm ci` / `pnpm --frozen-lockfile`).".to_string(),
                });
            }
        }
    }
    if let Some(scripts) = val.get("scripts").and_then(|v| v.as_object()) {
        for hook in ["preinstall", "install", "postinstall"] {
            if let Some(cmd) = scripts.get(hook).and_then(|v| v.as_str()) {
                let lc = cmd.to_ascii_lowercase();
                if lc.contains("curl ")
                    || lc.contains("wget ")
                    || lc.contains("powershell")
                    || lc.contains("node -e")
                {
                    out.push(RawSecuritySignal {
                        rule_id: "SEC-406".to_string(),
                        category: "supply_chain".to_string(),
                        root_cause_class: "UntrustedExecutionBoundary".to_string(),
                        severity: "high".to_string(),
                        confidence: "medium".to_string(),
                        file: rel_path.to_string(),
                        line: 1,
                        title: format!("Risky npm lifecycle hook `{hook}` executes network/inline script"),
                        message: format!("Lifecycle hook `{hook}` runs external download or inline eval during `npm install`."),
                        redacted_snippet: format!("\"{hook}\": \"{}\"", cmd.chars().take(120).collect::<String>()),
                        detection_limitation: "Verify whether the install hook is an expected build step and audit its script provenance.".to_string(),
                        remediation_hint: "Avoid network fetches or inline eval inside npm install hooks; use verified prebuilt artifacts or explicit build commands.".to_string(),
                    });
                }
            }
        }
    }
}

fn scan_cargo_toml(rel_path: &str, content: &str, out: &mut Vec<RawSecuritySignal>) {
    for (idx, line) in content.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            continue;
        }
        if trimmed.contains("git = \"http://") {
            out.push(RawSecuritySignal {
                rule_id: "SEC-406".to_string(),
                category: "supply_chain".to_string(),
                root_cause_class: "SupplyChainPinningGap".to_string(),
                severity: "high".to_string(),
                confidence: "high".to_string(),
                file: rel_path.to_string(),
                line: idx + 1,
                title: "Cargo git dependency uses unencrypted `http://` transport".to_string(),
                message: "Fetching Cargo dependencies over plaintext HTTP enables MITM supply-chain tampering.".to_string(),
                redacted_snippet: trimmed.chars().take(140).collect(),
                detection_limitation: "Static Cargo.toml inspection.".to_string(),
                remediation_hint: "Use `https://` git URLs pinned to an immutable `rev = \"<40-char-sha>\"`.".to_string(),
            });
        } else if trimmed.contains("git = \"https://")
            && !trimmed.contains("rev =")
            && !trimmed.contains("tag =")
        {
            out.push(RawSecuritySignal {
                rule_id: "SEC-406".to_string(),
                category: "supply_chain".to_string(),
                root_cause_class: "SupplyChainPinningGap".to_string(),
                severity: "medium".to_string(),
                confidence: "high".to_string(),
                file: rel_path.to_string(),
                line: idx + 1,
                title: "Cargo git dependency is not pinned to `rev` or `tag`".to_string(),
                message: "Unpinned git dependency floats on a mutable branch tip.".to_string(),
                redacted_snippet: trimmed.chars().take(140).collect(),
                detection_limitation:
                    "Cargo.lock pins resolved commits until `cargo update` is run.".to_string(),
                remediation_hint:
                    "Pin `rev = \"<commit-sha>\"` or an immutable signed release tag.".to_string(),
            });
        }
    }
}

fn scan_requirements_txt(rel_path: &str, content: &str, out: &mut Vec<RawSecuritySignal>) {
    for (idx, line) in content.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.contains("http://")
            && !trimmed.contains("localhost")
            && !trimmed.contains("127.0.0.1")
        {
            out.push(RawSecuritySignal {
                rule_id: "SEC-406".to_string(),
                category: "supply_chain".to_string(),
                root_cause_class: "SupplyChainPinningGap".to_string(),
                severity: "high".to_string(),
                confidence: "high".to_string(),
                file: rel_path.to_string(),
                line: idx + 1,
                title: "Python requirement references unencrypted `http://` source".to_string(),
                message: "Installing Python packages over plaintext HTTP allows MITM package substitution.".to_string(),
                redacted_snippet: trimmed.chars().take(140).collect(),
                detection_limitation: "Static requirements.txt inspection.".to_string(),
                remediation_hint: "Use HTTPS package indexes with `--require-hashes` pinned digests.".to_string(),
            });
        }
    }
}
