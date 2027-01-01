// [LAYER: PLUMBING]
//! Pure, deterministic multi-language static security, supply-chain, agentic-threat,
//! and system-discovery signal extractor.
//! Hard Invariant: 0% I/O, zero unsafe, zero imports from domain/core/infrastructure/ui.
//! Always redacts secret evidence via `DeterministicSecretRedactor` so raw credentials
//! are NEVER emitted in findings, logs, or persisted ledgers.

use crate::plumbing::secret_redactor::{
    CredentialDenyScope, DeterministicSecretRedactor, SafetyPolicy,
};
use crate::plumbing::text_diff::safe_utf8_prefix;
use regex::{Regex, RegexSet};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscoveredAssetKind {
    SourceCode,
    Manifest,
    Lockfile,
    CiWorkflow,
    ContainerOrIac,
    AgentConfig,
    Script,
    TestSuite,
    Documentation,
    ConfigOrEnv,
    RecoveryOrRunbook,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawSecuritySignal {
    pub rule_id: String,
    pub category: String,
    pub root_cause_class: String,
    pub severity: String,
    pub confidence: String,
    pub file: String,
    pub line: usize,
    pub title: String,
    pub message: String,
    pub redacted_snippet: String,
    pub detection_limitation: String,
    pub remediation_hint: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSurfaceSignals {
    pub kind: Option<DiscoveredAssetKind>,
    pub ecosystem: Option<String>,
    pub has_network_surface: bool,
    pub has_auth_surface: bool,
    pub has_db_surface: bool,
    pub has_exec_surface: bool,
    pub has_crypto_surface: bool,
    pub has_agent_surface: bool,
    pub has_forbid_unsafe: bool,
    pub has_recovery_docs: bool,
}

/// Classifies any workspace-relative file path into a Universal System Discovery asset role.
pub fn classify_asset_kind(rel_path: &str) -> DiscoveredAssetKind {
    let lower = rel_path.replace('\\', "/").to_ascii_lowercase();
    let file_name = lower.rsplit('/').next().unwrap_or(lower.as_str());

    if lower.starts_with(".github/workflows/")
        || file_name == ".gitlab-ci.yml"
        || file_name == "jenkinsfile"
        || lower.starts_with(".circleci/")
    {
        return DiscoveredAssetKind::CiWorkflow;
    }
    if lower.starts_with(".agents/")
        || matches!(
            file_name,
            "agents.md"
                | "claude.md"
                | "gemini.md"
                | "soul.md"
                | ".cursorrules"
                | ".windsurfrules"
                | ".clinerules"
                | "mcp.json"
                | ".mcp.json"
                | "skill.md"
        )
    {
        return DiscoveredAssetKind::AgentConfig;
    }
    if matches!(
        file_name,
        "cargo.lock"
            | "package-lock.json"
            | "pnpm-lock.yaml"
            | "yarn.lock"
            | "bun.lock"
            | "bun.lockb"
            | "poetry.lock"
            | "uv.lock"
            | "pipfile.lock"
            | "go.sum"
            | "gemfile.lock"
    ) {
        return DiscoveredAssetKind::Lockfile;
    }
    if matches!(
        file_name,
        "cargo.toml"
            | "package.json"
            | "pyproject.toml"
            | "requirements.txt"
            | "go.mod"
            | "pom.xml"
            | "build.gradle"
            | "build.gradle.kts"
            | "gemfile"
    ) {
        return DiscoveredAssetKind::Manifest;
    }
    if file_name == "dockerfile"
        || file_name.starts_with("dockerfile.")
        || file_name.starts_with("docker-compose")
        || file_name.starts_with("compose.")
        || lower.ends_with(".tf")
        || lower.ends_with(".tfvars")
        || lower.contains("/k8s/")
        || lower.contains("/helm/")
    {
        return DiscoveredAssetKind::ContainerOrIac;
    }
    if lower.contains("backup")
        || lower.contains("restore")
        || lower.contains("runbook")
        || lower.contains("incident")
    {
        return DiscoveredAssetKind::RecoveryOrRunbook;
    }
    if is_test_path(&lower) {
        return DiscoveredAssetKind::TestSuite;
    }
    if lower.ends_with(".sh")
        || lower.ends_with(".bash")
        || lower.ends_with(".zsh")
        || lower.ends_with(".ps1")
    {
        return DiscoveredAssetKind::Script;
    }
    if is_markdown_doc(&lower) {
        return DiscoveredAssetKind::Documentation;
    }
    if file_name == ".env"
        || file_name.starts_with(".env.")
        || lower.ends_with(".toml")
        || lower.ends_with(".yaml")
        || lower.ends_with(".yml")
        || lower.ends_with(".json")
        || lower.ends_with(".ini")
        || lower.ends_with(".cfg")
    {
        return DiscoveredAssetKind::ConfigOrEnv;
    }
    if is_source_extension(&lower) {
        return DiscoveredAssetKind::SourceCode;
    }
    DiscoveredAssetKind::Other
}

fn is_markdown_doc(lower: &str) -> bool {
    lower.ends_with(".md") || lower.ends_with(".mdx") || lower.ends_with(".rst")
}

pub fn is_test_path(lower_path: &str) -> bool {
    let file_name = lower_path.rsplit('/').next().unwrap_or(lower_path);
    lower_path.starts_with("tests/")
        || lower_path.starts_with("test/")
        || lower_path.contains("/tests/")
        || lower_path.contains("/__tests__/")
        || lower_path.contains("/fixtures/")
        || file_name.ends_with("_test.rs")
        || file_name.ends_with("_tests.rs")
        || file_name.ends_with("_test.go")
        || file_name.starts_with("test_")
        || file_name.contains(".test.")
        || file_name.contains(".spec.")
}

fn is_source_extension(lower: &str) -> bool {
    const EXTS: &[&str] = &[
        ".rs", ".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs", ".py", ".go", ".java",
        ".kt", ".swift", ".c", ".cpp", ".cc", ".h", ".hpp", ".rb", ".php", ".cs", ".sql", ".vue",
        ".svelte", ".proto",
    ];
    EXTS.iter().any(|e| lower.ends_with(e))
}

fn is_dynamic_script_lang(lower: &str) -> bool {
    const EXTS: &[&str] = &[
        ".js", ".jsx", ".mjs", ".cjs", ".ts", ".tsx", ".mts", ".cts", ".py", ".rb", ".php",
    ];
    EXTS.iter().any(|e| lower.ends_with(e))
}

/// Detects stack ecosystem from manifest or source extension.
pub fn detect_ecosystem(rel_path: &str) -> Option<&'static str> {
    let lower = rel_path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(lower.as_str());
    match name {
        "cargo.toml" | "cargo.lock" => Some("rust"),
        "package.json" | "package-lock.json" | "pnpm-lock.yaml" | "yarn.lock" | "bun.lock" => {
            Some("node-js-ts")
        }
        "pyproject.toml" | "requirements.txt" | "poetry.lock" | "uv.lock" => Some("python"),
        "go.mod" | "go.sum" => Some("go"),
        "dockerfile" => Some("container"),
        _ if lower.ends_with(".rs") => Some("rust"),
        _ if lower.ends_with(".ts")
            || lower.ends_with(".tsx")
            || lower.ends_with(".js")
            || lower.ends_with(".jsx") =>
        {
            Some("node-js-ts")
        }
        _ if lower.ends_with(".py") => Some("python"),
        _ if lower.ends_with(".go") => Some("go"),
        _ if lower.ends_with(".tf") => Some("terraform"),
        _ => None,
    }
}

/// Extracts discovery surface indicators (network, auth, DB, exec, crypto, agentic, recovery).
pub fn extract_surface_signals(rel_path: &str, content: &str) -> FileSurfaceSignals {
    let kind = classify_asset_kind(rel_path);
    let lower = content.to_ascii_lowercase();
    FileSurfaceSignals {
        kind: Some(kind),
        ecosystem: detect_ecosystem(rel_path).map(String::from),
        has_network_surface: [
            "http::", "reqwest", "axum", "actix", "express(", "fastapi", "flask", "net/http",
            "fetch(", "cors",
        ]
        .iter()
        .any(|k| lower.contains(k)),
        has_auth_surface: [
            "oauth",
            "jsonwebtoken",
            "bearer ",
            "authorization",
            "rbac",
            "session_id",
            "authenticate",
        ]
        .iter()
        .any(|k| lower.contains(k)),
        has_db_surface: [
            "select ", "sqlx", "prisma", "postgres", "sqlite", "mongodb", "redis",
        ]
        .iter()
        .any(|k| lower.contains(k)),
        has_exec_surface: [
            "command::new",
            "child_process",
            "subprocess",
            "os/exec",
            "os.system",
            "eval(",
        ]
        .iter()
        .any(|k| lower.contains(k)),
        has_crypto_surface: [
            "blake3", "sha256", "hmac", "aes", "rsa", "ed25519", "tls", "crypto",
        ]
        .iter()
        .any(|k| lower.contains(k)),
        has_agent_surface: kind == DiscoveredAssetKind::AgentConfig
            || [
                "mcp_server",
                "tool_call",
                "system_prompt",
                "prompt_injection",
            ]
            .iter()
            .any(|k| lower.contains(k)),
        has_forbid_unsafe: content.contains("#![forbid(unsafe_code)]"),
        has_recovery_docs: kind == DiscoveredAssetKind::RecoveryOrRunbook
            || ["rollback", "disaster recovery", "rpo", "rto"]
                .iter()
                .any(|k| lower.contains(k)),
    }
}

/// Checks if a file path itself represents a sensitive credential store that must not live in a repo.
/// Distinguishes git-ignored local workspace files (`medium`) from tracked/unignored files (`critical`).
pub fn scan_sensitive_path_signal(
    rel_path: &str,
    is_git_ignored: bool,
) -> Option<RawSecuritySignal> {
    let lower = rel_path.to_ascii_lowercase();
    if is_test_path(&lower) {
        return None;
    }
    let label = DeterministicSecretRedactor::classify_sensitive_path(
        rel_path,
        CredentialDenyScope::ModelContext,
    )?;
    let (severity, msg) = if is_git_ignored {
        (
            "medium",
            format!(
                "Local git-ignored credential file `{rel_path}` ({label}) exists in workspace; contents withheld. Verify it never enters staging or agent tool context."
            ),
        )
    } else {
        (
            "critical",
            format!(
                "Unignored/potentially tracked credential file `{rel_path}` ({label}) present in repository! File contents were withheld to prevent secret leakage."
            ),
        )
    };
    Some(RawSecuritySignal {
        rule_id: "SEC-002".to_string(),
        category: "secret_exposure".to_string(),
        root_cause_class: "SecretHygieneGap".to_string(),
        severity: severity.to_string(),
        confidence: "high".to_string(),
        file: rel_path.to_string(),
        line: 1,
        title: if is_git_ignored {
            "Local git-ignored credential file present in workspace".to_string()
        } else {
            "Unignored sensitive credential or environment file in repository".to_string()
        },
        message: msg,
        redacted_snippet: format!("[CONTENT_WITHHELD: {label}]"),
        detection_limitation: "Static path + .gitignore check; verify `git ls-files` and git history for prior commits.".to_string(),
        remediation_hint: "Remove credential files from version control, add to .gitignore, rotate exposed credentials, and load via secret manager or .env.example template.".to_string(),
    })
}

fn is_self_detector_file(lower_path: &str) -> bool {
    lower_path.ends_with("secret_redactor.rs")
        || lower_path.ends_with("security_scanner.rs")
        || lower_path.ends_with("trust_manifests.rs")
        || lower_path.ends_with("trust_rules.rs")
        || lower_path.ends_with("trust_diff.rs")
}

fn is_comment_or_regex_line(trimmed: &str) -> bool {
    trimmed.starts_with("//")
        || trimmed.starts_with('#')
        || trimmed.starts_with("/*")
        || trimmed.starts_with('*')
        || trimmed.starts_with("<!--")
        || trimmed.contains("Regex::new(")
        || trimmed.contains("REDACTED:")
}

fn format_excerpt_from_redacted(redacted: &str) -> String {
    if redacted.len() > 160 {
        format!("{}...", safe_utf8_prefix(redacted, 157))
    } else {
        redacted.to_string()
    }
}

fn redacted_excerpt(line: &str) -> String {
    let redacted = DeterministicSecretRedactor::redact_cow(line.trim());
    format_excerpt_from_redacted(&redacted)
}

struct RuleSpec {
    rule_id: &'static str,
    category: &'static str,
    root_cause_class: &'static str,
    severity: &'static str,
    confidence: &'static str,
    title: &'static str,
    message: &'static str,
    limitation: &'static str,
    remediation: &'static str,
    scope: &'static str,
    pattern: &'static str,
}

const RULE_SPECS: &[RuleSpec] = &[
    RuleSpec {
        rule_id: "SEC-101",
        category: "injection_and_execution",
        root_cause_class: "UntrustedExecutionBoundary",
        severity: "high",
        confidence: "medium",
        title: "Dynamic code or shell execution surface",
        message: "Dynamic eval/shell execution call detected; if tainted input reaches this sink it enables arbitrary command or code execution.",
        limitation: "Static pattern match without inter-procedural taint tracking; verify whether arguments are strictly constant or validated.",
        remediation: "Replace shell interpolation/eval with parameterized argv arrays (execFile / Command::new().arg()) and strict allowlists.",
        scope: "dynamic_code",
        pattern: r"(?:\beval\s*\(|\bnew\s+Function\s*\(|subprocess\.(?:run|Popen|call)\s*\([^)]*shell\s*=\s*True|\bos\.system\s*\(|child_process\.exec\s*\(|dangerouslySetInnerHTML)",
    },
    RuleSpec {
        rule_id: "SEC-102",
        category: "injection_and_execution",
        root_cause_class: "UntrustedExecutionBoundary",
        severity: "high",
        confidence: "medium",
        title: "Potential SQL string interpolation",
        message: "SQL statement appears constructed via template literal or string concatenation rather than bound parameters.",
        limitation: "Regex-based heuristic; verify whether interpolated values are compile-time constants or user-controlled.",
        remediation: "Use parameterized queries / prepared statements for all dynamic values.",
        scope: "code",
        pattern: r#"(?i)(?:SELECT|INSERT\s+INTO|UPDATE\s+\w+\s+SET|DELETE\s+FROM)\s+[^\n]*(?:\$\{|\+\s*[a-zA-Z_]\w*|format!\s*\()"#,
    },
    RuleSpec {
        rule_id: "SEC-103",
        category: "injection_and_execution",
        root_cause_class: "UntrustedExecutionBoundary",
        severity: "high",
        confidence: "medium",
        title: "Potential path traversal or unsafe archive extraction (ZipSlip)",
        message: "Unvalidated archive extraction (`extractall`) or direct filesystem access with request parameters risks path traversal outside intended directories.",
        limitation: "Static pattern match; verify whether destination paths are canonicalized and confined to an allowlisted root.",
        remediation: "Validate every archive entry and user path via canonical root containment checks before reading or writing.",
        scope: "dynamic_code",
        pattern: r"(?:\.(?:extractall)\s*\(|fs\.readFile(?:Sync)?\s*\([^)]*req\.|open\s*\([^)]*request\.)",
    },
    RuleSpec {
        rule_id: "SEC-104",
        category: "injection_and_execution",
        root_cause_class: "MemoryAndExecutionSafetyGap",
        severity: "medium",
        confidence: "high",
        title: "Unsafe Rust code block",
        message: "`unsafe` block/fn/impl bypasses Rust memory-safety guarantees and requires explicit safety invariants and independent review.",
        limitation: "Static detection cannot prove whether soundness invariants are upheld; manual review and Miri/fuzzing required.",
        remediation: "Eliminate `unsafe` where safe Rust suffices, enforce `#![forbid(unsafe_code)]`, or document and test a formal `// SAFETY:` invariant.",
        scope: "rust",
        pattern: r"\bunsafe\s*(?:\{|fn\b|impl\b|trait\b)",
    },
    RuleSpec {
        rule_id: "SEC-105",
        category: "injection_and_execution",
        root_cause_class: "UntrustedExecutionBoundary",
        severity: "high",
        confidence: "high",
        title: "Unsafe deserialization primitive",
        message: "Unrestricted deserialization (pickle.loads / yaml.load without SafeLoader / Marshal.load) enables arbitrary code execution on untrusted payloads.",
        limitation: "Verify whether the deserialized byte stream crosses a trust boundary.",
        remediation: "Use safe parsers (yaml.safe_load, JSON/serde) and enforce strict schema validation.",
        scope: "dynamic_code",
        pattern: r"(?:\bpickle\.loads?\s*\(|\byaml\.load\s*\([^)]*\)|\bMarshal\.load\s*\()",
    },
    RuleSpec {
        rule_id: "SEC-201",
        category: "cryptography_and_transport",
        root_cause_class: "TransportAndCryptoWeakness",
        severity: "high",
        confidence: "high",
        title: "TLS certificate verification disabled",
        message: "TLS/SSL certificate validation is explicitly disabled, exposing connections to active man-in-the-middle interception.",
        limitation: "Verify whether this configuration is reachable outside isolated local dev harnesses.",
        remediation: "Enable strict TLS certificate verification and pin or supply trusted CA bundles instead of disabling verification.",
        scope: "non_doc",
        pattern: r"(?:rejectUnauthorized\s*:\s*false|NODE_TLS_REJECT_UNAUTHORIZED\s*=\s*['\x22]?0|InsecureSkipVerify\s*:\s*true|verify\s*=\s*False|danger_accept_invalid_certs\s*\(\s*true\s*\))",
    },
    RuleSpec {
        rule_id: "SEC-202",
        category: "cryptography_and_transport",
        root_cause_class: "TransportAndCryptoWeakness",
        severity: "medium",
        confidence: "medium",
        title: "Legacy weak cryptographic hash usage (MD5/SHA-1)",
        message: "Weak cryptographic hash primitive (MD5 or SHA-1) detected; insecure for signatures, passwords, or tamper-resistant integrity.",
        limitation: "May be benign if used strictly for non-security cache keys or legacy compatibility; verify security context.",
        remediation: "Use SHA-256/SHA-3/BLAKE3 for integrity and Argon2id/scrypt/bcrypt for password hashing.",
        scope: "code",
        pattern: r"(?:\bmd5\s*\(|\bhashlib\.(?:md5|sha1)\s*\(|createHash\s*\(\s*['\x22](?:md5|sha1)['\x22]\s*\)|crypto/md5|crypto/sha1)",
    },
    RuleSpec {
        rule_id: "SEC-301",
        category: "auth_and_configuration",
        root_cause_class: "SharedConfigurationWeakness",
        severity: "medium",
        confidence: "medium",
        title: "Overly permissive access or filesystem permission (0777 / wildcard CORS)",
        message: "World-writable permission (`chmod 777` / `0o777`) or wildcard CORS origin with credentials weakens boundary isolation.",
        limitation: "Static check only; inspect surrounding authorization middleware and deployment boundary.",
        remediation: "Apply least-privilege permissions (0600/0644/0755) and explicit trusted origin allowlists.",
        scope: "non_doc",
        pattern: r"(?:\bchmod\s+(?:-R\s+)?0?777\b|0o777|Access-Control-Allow-Origin['\x22]?\s*[:=]\s*['\x22]\*['\x22])",
    },
    RuleSpec {
        rule_id: "SEC-401",
        category: "supply_chain",
        root_cause_class: "SupplyChainPinningGap",
        severity: "medium",
        confidence: "high",
        title: "Unpinned mutable GitHub Action ref (@main/@master)",
        message: "CI workflow references an external GitHub Action via a mutable branch tag rather than an immutable 40-char commit SHA.",
        limitation: "Static workflow inspection; does not inspect GitHub org-level action allowlists.",
        remediation: "Pin third-party GitHub Actions to full 40-character commit SHAs with version comments.",
        scope: "ci",
        pattern: r"uses:\s*[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+@(?:main|master|latest)\b",
    },
    RuleSpec {
        rule_id: "SEC-402",
        category: "supply_chain",
        root_cause_class: "SupplyChainPinningGap",
        severity: "high",
        confidence: "high",
        title: "Unverified remote script pipe-to-shell (curl|sh / wget|bash)",
        message: "Remote script downloaded and piped directly into a shell interpreter without checksum or signature verification.",
        limitation: "Static pattern match; verify whether executed in build/CI/runtime environments.",
        remediation: "Download versioned artifacts, verify cryptographic SHA-256/BLAKE3 checksums or signatures, then execute.",
        scope: "non_doc",
        pattern: r"(?i)\b(?:curl|wget)\b[^\n|]*\|\s*(?:sudo\s+)?(?:sh|bash|zsh)\b",
    },
    RuleSpec {
        rule_id: "SEC-403",
        category: "supply_chain",
        root_cause_class: "SupplyChainPinningGap",
        severity: "medium",
        confidence: "high",
        title: "Mutable `:latest` container base image",
        message: "Dockerfile uses an unpinned `:latest` tag, breaking build reproducibility and supply-chain provenance.",
        limitation: "Static Dockerfile check; does not inspect registry admission policies.",
        remediation: "Pin base images to an explicit version tag and immutable `@sha256:...` digest.",
        scope: "docker",
        pattern: r"(?i)^\s*FROM\s+\S+:latest(?:\s|$)",
    },
    RuleSpec {
        rule_id: "SEC-601",
        category: "observability_and_resilience",
        root_cause_class: "ObservabilityIntegrityGap",
        severity: "low",
        confidence: "low",
        title: "Empty catch block silently swallowing errors",
        message: "Empty exception handler may hide security denials, corruption, or operational failures from observability pipelines.",
        limitation: "Heuristic single-line check; inspect whether the ignored error is intentionally benign.",
        remediation: "Log structured diagnostic context or propagate explicit typed errors.",
        scope: "code",
        pattern: r"\bcatch\s*(?:\([^)]*\))?\s*\{\s*\}",
    },
];

fn compiled_rule_set() -> &'static RegexSet {
    static SET: OnceLock<RegexSet> = OnceLock::new();
    SET.get_or_init(|| RegexSet::new(RULE_SPECS.iter().map(|s| s.pattern)).unwrap())
}

/// Scans a single UTF-8 file for security, supply-chain, agentic, and resilience signals.
/// Every emitted snippet is redacted through `DeterministicSecretRedactor::redact`.
pub fn scan_file_security(
    rel_path: &str,
    content: &str,
    kind: DiscoveredAssetKind,
) -> Vec<RawSecuritySignal> {
    let lower_path = rel_path.to_ascii_lowercase();
    if is_self_detector_file(&lower_path) {
        return Vec::new();
    }
    let is_test = is_test_path(&lower_path);
    let mut signals = Vec::new();

    scan_hardcoded_secrets(rel_path, content, kind, is_test, &mut signals);
    scan_agentic_threats(rel_path, content, kind, is_test, &mut signals);
    scan_dockerfile_root_user(rel_path, &lower_path, content, kind, &mut signals);
    scan_pattern_rules(rel_path, &lower_path, content, kind, is_test, &mut signals);
    crate::plumbing::contention_scanner::scan_contention_and_saturation_signals(
        rel_path,
        &lower_path,
        content,
        kind,
        is_test,
        &mut signals,
    );
    signals
}

fn scan_hardcoded_secrets(
    rel_path: &str,
    content: &str,
    kind: DiscoveredAssetKind,
    is_test: bool,
    out: &mut Vec<RawSecuritySignal>,
) {
    if matches!(kind, DiscoveredAssetKind::Lockfile) {
        return;
    }
    static PEM_HEADER_RE: OnceLock<Regex> = OnceLock::new();
    let pem_re = PEM_HEADER_RE
        .get_or_init(|| Regex::new(r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----").unwrap());

    let is_rs = rel_path.to_ascii_lowercase().ends_with(".rs");
    let mut in_cfg_test = false;
    for (idx, line) in content.lines().enumerate() {
        let trimmed = line.trim();
        if is_rs && trimmed.starts_with("#[cfg(test)]") {
            in_cfg_test = true;
            continue;
        }
        if trimmed.len() < 12 || is_comment_or_regex_line(trimmed) {
            continue;
        }
        let is_pem_header = trimmed.contains("PRIVATE KEY") && pem_re.is_match(trimmed);
        let redacted = if is_pem_header {
            Cow::Borrowed("[REDACTED:pem_private_key_block]")
        } else {
            DeterministicSecretRedactor::redact_cow(trimmed)
        };
        if !is_pem_header
            && kind == DiscoveredAssetKind::SourceCode
            && matches!(redacted, Cow::Owned(_))
            && DeterministicSecretRedactor::is_unquoted_code_kv_only(trimmed, &redacted)
        {
            continue;
        }
        if is_pem_header
            || (matches!(redacted, Cow::Owned(_))
                && redacted.as_ref() != trimmed
                && redacted.contains("[REDACTED:"))
        {
            let effective_test = is_test || in_cfg_test;
            let (sev, conf) = if effective_test {
                ("low", "low")
            } else if kind == DiscoveredAssetKind::Documentation {
                ("medium", "medium")
            } else {
                ("critical", "high")
            };
            out.push(RawSecuritySignal {
                rule_id: "SEC-001".to_string(),
                category: "secret_exposure".to_string(),
                root_cause_class: "SecretHygieneGap".to_string(),
                severity: sev.to_string(),
                confidence: conf.to_string(),
                file: rel_path.to_string(),
                line: idx + 1,
                title: if is_pem_header {
                    "Committed PEM private key block".to_string()
                } else {
                    "Potential hardcoded secret or credential material".to_string()
                },
                message: if effective_test {
                    "Credential-like pattern detected inside test/fixture file; verify it is a synthetic placeholder and not a live secret.".to_string()
                } else {
                    "Pattern matched known secret/token/private-key format (value redacted in evidence output).".to_string()
                },
                redacted_snippet: if is_pem_header {
                    "[REDACTED:pem_private_key_block]".to_string()
                } else {
                    format_excerpt_from_redacted(&redacted)
                },
                detection_limitation: "Regex pattern match only; cannot distinguish revoked/dummy values from live credentials without runtime/provider verification.".to_string(),
                remediation_hint: "Remove hardcoded secrets/private keys from source, rotate compromised credentials immediately, and inject via runtime secret manager.".to_string(),
            });
        }
    }
}

fn scan_agentic_threats(
    rel_path: &str,
    content: &str,
    kind: DiscoveredAssetKind,
    is_test: bool,
    out: &mut Vec<RawSecuritySignal>,
) {
    if is_test
        || !matches!(
            kind,
            DiscoveredAssetKind::AgentConfig
                | DiscoveredAssetKind::Documentation
                | DiscoveredAssetKind::SourceCode
        )
    {
        return;
    }
    let scope = if kind == DiscoveredAssetKind::AgentConfig {
        "strict"
    } else {
        "context"
    };
    for threat in SafetyPolicy::scan_for_threats(content, scope) {
        if kind == DiscoveredAssetKind::Documentation && !threat.contains("invisible unicode") {
            continue;
        }
        out.push(RawSecuritySignal {
            rule_id: "SEC-501".to_string(),
            category: "agentic_threats".to_string(),
            root_cause_class: "AgenticBoundaryExposure".to_string(),
            severity: if threat.contains("invisible unicode") { "high" } else { "medium" }.to_string(),
            confidence: "medium".to_string(),
            file: rel_path.to_string(),
            line: 1,
            title: format!("Agentic / prompt-injection or Trojan Unicode threat (`{threat}`)"),
            message: format!("SafetyPolicy detected `{threat}` inside `{rel_path}` (asset kind: {kind:?})."),
            redacted_snippet: format!("[THREAT_PATTERN: {threat}]"),
            detection_limitation: "Static pattern match; verify whether text is a legitimate security doc example vs an untrusted instruction payload.".to_string(),
            remediation_hint: "Remove hidden Unicode / untrusted override directives and enforce strict instruction precedence boundaries.".to_string(),
        });
    }
}

fn scan_dockerfile_root_user(
    rel_path: &str,
    lower_path: &str,
    content: &str,
    kind: DiscoveredAssetKind,
    out: &mut Vec<RawSecuritySignal>,
) {
    if kind != DiscoveredAssetKind::ContainerOrIac {
        return;
    }
    let is_dockerfile = lower_path
        .rsplit('/')
        .next()
        .is_some_and(|n| n == "dockerfile" || n.starts_with("dockerfile."));
    if !is_dockerfile {
        return;
    }
    let has_from = content
        .lines()
        .any(|l| l.trim_start().to_ascii_uppercase().starts_with("FROM "));
    let has_non_root_user = content.lines().any(|l| {
        let t = l.trim();
        t.strip_prefix("USER ")
            .or_else(|| t.strip_prefix("user "))
            .map(|r| {
                let u = r.trim().to_ascii_lowercase();
                !u.is_empty() && u != "root" && u != "0" && !u.starts_with("0:")
            })
            .unwrap_or(false)
    });
    if has_from && !has_non_root_user {
        out.push(RawSecuritySignal {
            rule_id: "SEC-404".to_string(),
            category: "supply_chain".to_string(),
            root_cause_class: "ExecutionPrivilegeBoundary".to_string(),
            severity: "medium".to_string(),
            confidence: "high".to_string(),
            file: rel_path.to_string(),
            line: 1,
            title: "Container image runs as root (no non-root USER directive)".to_string(),
            message: "Dockerfile defines a container image without switching to a non-root USER, expanding container breakout blast radius.".to_string(),
            redacted_snippet: "FROM ... (missing non-root USER)".to_string(),
            detection_limitation: "Static Dockerfile inspection; runtime orchestrators (Kubernetes securityContext.runAsNonRoot) may override.".to_string(),
            remediation_hint: "Create and switch to a dedicated low-privilege user (`USER appuser`) before ENTRYPOINT/CMD.".to_string(),
        });
    }
}

fn rule_applies(scope: &str, kind: DiscoveredAssetKind, lower_path: &str) -> bool {
    if is_markdown_doc(lower_path) {
        return false;
    }
    match scope {
        "dynamic_code" => {
            matches!(
                kind,
                DiscoveredAssetKind::SourceCode | DiscoveredAssetKind::Script
            ) && is_dynamic_script_lang(lower_path)
        }
        "rust" => lower_path.ends_with(".rs"),
        "code" => matches!(
            kind,
            DiscoveredAssetKind::SourceCode | DiscoveredAssetKind::Script
        ),
        "ci" => kind == DiscoveredAssetKind::CiWorkflow,
        "docker" => kind == DiscoveredAssetKind::ContainerOrIac,
        "non_doc" => !matches!(
            kind,
            DiscoveredAssetKind::Lockfile | DiscoveredAssetKind::Documentation
        ),
        _ => false,
    }
}

fn scan_pattern_rules(
    rel_path: &str,
    lower_path: &str,
    content: &str,
    kind: DiscoveredAssetKind,
    is_test: bool,
    out: &mut Vec<RawSecuritySignal>,
) {
    let mut applicable_mask = 0u64;
    for (i, rule) in RULE_SPECS.iter().enumerate() {
        if rule_applies(rule.scope, kind, lower_path) {
            applicable_mask |= 1u64 << i;
        }
    }
    if applicable_mask == 0 {
        return;
    }
    let rule_set = compiled_rule_set();
    let mut matched_counts = [0u8; RULE_SPECS.len()];
    for (idx, line) in content.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || is_comment_or_regex_line(trimmed) {
            continue;
        }
        if !rule_set.is_match(trimmed) {
            continue;
        }
        let matches = rule_set.matches(trimmed);
        for rule_idx in matches.iter() {
            if (applicable_mask & (1u64 << rule_idx)) == 0 || matched_counts[rule_idx] >= 3 {
                continue;
            }
            let rule = &RULE_SPECS[rule_idx];
            if rule.rule_id == "SEC-301"
                && (trimmed.contains("& 0o777") || trimmed.contains("&0o777"))
            {
                continue;
            }
            matched_counts[rule_idx] += 1;
            out.push(RawSecuritySignal {
                rule_id: rule.rule_id.to_string(),
                category: rule.category.to_string(),
                root_cause_class: rule.root_cause_class.to_string(),
                severity: if is_test { "info" } else { rule.severity }.to_string(),
                confidence: if is_test { "low" } else { rule.confidence }.to_string(),
                file: rel_path.to_string(),
                line: idx + 1,
                title: rule.title.to_string(),
                message: rule.message.to_string(),
                redacted_snippet: redacted_excerpt(trimmed),
                detection_limitation: rule.limitation.to_string(),
                remediation_hint: rule.remediation.to_string(),
            });
        }
    }
}
