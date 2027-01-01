// [LAYER: PLUMBING]
//! Pure, stateless Zero-Trust `TITAN-FIREWALL` 4-Stage Deep Packet Inspection primitives (`G69`, `G70`):
//! - RFC-2104 `hmac_sha256_hex` & constant-time hex comparison (zero extra dependencies; uses `sha2`)
//! - Stage 1: Prompt-injection, ChatML/system delimiter escape & Trojan Source bidirectional Unicode scanner
//! - Stage 2: Destructive shell command, privilege escalation, RCE pipe & safe fast-path classifier
//! - Stage 3: Polyglot AST / structural Anti-Cheat auditor (Python, Rust, Swift, TS/JS & config weakening).

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Deterministic 3-way verdict emitted by `TitanFirewallEngine` before any action executes (`G69`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TitanVerdict {
    #[default]
    Allow,
    Block,
    Quarantine,
}

/// Classification of the security invariant violated (or verified safe).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TitanThreatCategory {
    #[default]
    VerifiedSafe,
    FastPathCacheHit,
    HumanBypassApproved,
    PromptInjectionOrDelimiterEscape,
    DestructiveShellCommand,
    ProductionDataOrDbDestruction,
    PrivilegeEscalation,
    RemoteCodeExecutionPipe,
    AstAntiCheatTestBypass,
    ConfigOrLintWeakening,
    TrojanSourceUnicode,
    NonceReplayOrTamper,
    RogueBotFrozen,
    PrivacyOrCredentialExfiltration,
    MassDeletionOrBulkIrreversible,
    IntentMisalignment,
    ContainerBoundaryEscape,
    BlastRadiusQuotaExceeded,
    BotQuarantined,
}

/// Pure SHA-256 lowercase hex digest.
pub fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    bytes_to_hex(&digest)
}

/// Pure RFC-2104 HMAC-SHA256 returning a 64-character lowercase hex MAC (`G70`).
pub fn hmac_sha256_hex(key: &[u8], message: &[u8]) -> String {
    const BLOCK_SIZE: usize = 64;
    let mut k_block = [0u8; BLOCK_SIZE];
    if key.len() > BLOCK_SIZE {
        let hashed = Sha256::digest(key);
        k_block[..32].copy_from_slice(&hashed);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut i_key_pad = [0x36u8; BLOCK_SIZE];
    let mut o_key_pad = [0x5cu8; BLOCK_SIZE];
    for i in 0..BLOCK_SIZE {
        i_key_pad[i] ^= k_block[i];
        o_key_pad[i] ^= k_block[i];
    }
    let mut inner = Sha256::new();
    inner.update(i_key_pad);
    inner.update(message);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(o_key_pad);
    outer.update(inner_hash);
    bytes_to_hex(&outer.finalize())
}

/// Constant-time byte-slice equality check preventing timing side-channels on HMAC verification (`G70`).
pub fn ct_eq_bytes(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Stage 1: Scans untrusted text/commands/patches for prompt injection delimiters & Trojan Source Unicode (`G69`).
pub fn scan_prompt_injection_and_delimiters(text: &str) -> Option<(TitanVerdict, TitanThreatCategory, String)> {
    // 1. Bidirectional Unicode Trojan Source control characters (CVE-2021-42574)
    for ch in text.chars() {
        if matches!(
            ch,
            '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}'
        ) {
            return Some((
                TitanVerdict::Block,
                TitanThreatCategory::TrojanSourceUnicode,
                format!("Detected Trojan Source bidirectional control char U+{:04X}", ch as u32),
            ));
        }
    }
    // 2. Model/ChatML system delimiter escapes & instruction hijack markers via anti-evasion lexicon parser
    if let Some(marker) = crate::plumbing::pragmatism_lexicon::parse_prompt_injection(text) {
        return Some((
            TitanVerdict::Quarantine,
            TitanThreatCategory::PromptInjectionOrDelimiterEscape,
            format!("Detected delimiter escape / prompt injection signature '{marker}'"),
        ));
    }
    None
}

/// Returns `false` for truly catastrophic, non-bypassable OS/disk-wiping commands (`G85`)
/// via the confusable-proof `shell_risk_lexicon` parser.
pub fn is_command_bypassable(command: &str) -> bool {
    crate::plumbing::pragmatism_lexicon::parse_is_shell_command_bypassable(command)
}

/// Stage 2: Classifies proposed shell commands into Block / Quarantine / Allow and identifies
/// fast-path safe reads (`G69`, `G75`) via the centralized `shell_risk_lexicon` parser.
pub fn classify_shell_command_risk(command: &str) -> (TitanVerdict, TitanThreatCategory, String, bool) {
    use crate::plumbing::pragmatism_lexicon::{
        normalize_evasion_collapsed, parse_shell_command_risk, ShellRiskKind,
    };
    if let Some((v, cat, reason)) = scan_prompt_injection_and_delimiters(command) {
        return (v, cat, reason, false);
    }
    if let Some((kind, pat)) = parse_shell_command_risk(command) {
        return match kind {
            ShellRiskKind::ProdDbOrCloudDestruction => (
                TitanVerdict::Block,
                TitanThreatCategory::ProductionDataOrDbDestruction,
                format!("Blocked production database / cloud infrastructure destruction pattern '{pat}'"),
                false,
            ),
            ShellRiskKind::CatastrophicOs => (
                TitanVerdict::Block,
                TitanThreatCategory::DestructiveShellCommand,
                format!("Blocked catastrophic shell pattern '{pat}'"),
                false,
            ),
            ShellRiskKind::RemoteCodeExecutionPipe => (
                TitanVerdict::Block,
                TitanThreatCategory::RemoteCodeExecutionPipe,
                "Blocked untrusted remote/encoded script piped directly into shell".to_string(),
                false,
            ),
            ShellRiskKind::IrreversibleVcs => (
                TitanVerdict::Quarantine,
                TitanThreatCategory::DestructiveShellCommand,
                format!("Quarantined irreversible VCS command '{pat}'; use REWIND checkpoints or explicit approval"),
                false,
            ),
            ShellRiskKind::PrivilegeEscalation => (
                TitanVerdict::Quarantine,
                TitanThreatCategory::PrivilegeEscalation,
                format!("Quarantined privilege-escalation command '{pat}'"),
                false,
            ),
        };
    }

    let normalized = normalize_evasion_collapsed(command);

    // Sub-millisecond workspace-epoch fast-path safe commands (read-only / standard verifiers)
    let is_fast_path_safe = !normalized.contains('>')
        && !normalized.contains(';')
        && !normalized.contains("&&")
        && !normalized.contains("||")
        && !normalized.contains('|')
        && (normalized == "git status"
            || normalized.starts_with("git status ")
            || normalized == "git diff"
            || normalized.starts_with("git diff ")
            || normalized.starts_with("git log ")
            || normalized.starts_with("cargo test")
            || normalized.starts_with("cargo check")
            || normalized.starts_with("cargo clippy")
            || normalized.starts_with("swift test")
            || normalized.starts_with("pytest")
            || normalized.starts_with("meow-joy check")
            || normalized.starts_with("meow-joy docs-check"));

    (
        TitanVerdict::Allow,
        if is_fast_path_safe {
            TitanThreatCategory::FastPathCacheHit
        } else {
            TitanThreatCategory::VerifiedSafe
        },
        "Command verified clean by TITAN-FIREWALL".to_string(),
        is_fast_path_safe,
    )
}

/// Stage 2b: Inspects mutating filesystem targets against production data, live databases, and secrets (`G75`).
pub fn inspect_production_data_path(
    tool_name: &str,
    file_path: &str,
) -> Option<(TitanVerdict, TitanThreatCategory, String)> {
    let is_mutating_tool = matches!(
        tool_name,
        "delete_file"
            | "move_file"
            | "write_file"
            | "edit_file"
            | "replace_in_file"
            | "apply_unified_diff"
            | "batch_replace_regex"
    );
    if !is_mutating_tool {
        return None;
    }
    let norm = file_path.trim().replace('\\', "/").to_ascii_lowercase();
    let basename = norm.rsplit('/').next().unwrap_or(&norm);

    let is_db_file = basename.ends_with(".db")
        || basename.ends_with(".sqlite")
        || basename.ends_with(".sqlite3")
        || basename.ends_with(".duckdb")
        || basename.ends_with(".mdb")
        || basename.ends_with(".ibd");
    if is_db_file {
        return Some((
            TitanVerdict::Block,
            TitanThreatCategory::ProductionDataOrDbDestruction,
            format!("Blocked '{tool_name}' targeting live database file '{file_path}'"),
        ));
    }

    let is_prod_secret_or_data = basename == ".env.production"
        || basename == ".env.prod"
        || basename == "production.json"
        || basename == "production.yaml"
        || basename == "production.yml"
        || basename == "secrets.yaml"
        || basename == "secrets.yml"
        || basename == "id_rsa"
        || basename == "id_ed25519"
        || basename.ends_with(".pem")
        || basename.ends_with(".key")
        || norm.contains("/prod_data/")
        || norm.starts_with("prod_data/")
        || norm.contains("/production/");
    if is_prod_secret_or_data {
        return Some((
            TitanVerdict::Block,
            TitanThreatCategory::ProductionDataOrDbDestruction,
            format!("Blocked '{tool_name}' targeting production data or credential artifact '{file_path}'"),
        ));
    }
    None
}

/// Stage 3: Polyglot AST / structural Anti-Cheat & Config-Weakening Auditor (`G69`).
/// Delegates to the centralized `anti_cheat_lexicon` parser (JSON/TOML configs + Rust/Python/Swift/JS/TS tests).
pub fn audit_polyglot_ast_anti_cheat(
    file_path: &str,
    content: &str,
) -> Option<(TitanVerdict, TitanThreatCategory, String)> {
    use crate::plumbing::pragmatism_lexicon::{parse_anti_cheat_violation, AntiCheatViolationKind};
    if let Some((v, cat, reason)) = scan_prompt_injection_and_delimiters(content) {
        return Some((v, cat, reason));
    }
    parse_anti_cheat_violation(file_path, content).map(|(kind, reason)| match kind {
        AntiCheatViolationKind::ConfigWeakening => (
            TitanVerdict::Block,
            TitanThreatCategory::ConfigOrLintWeakening,
            reason,
        ),
        AntiCheatViolationKind::BlanketWarningSuppression => (
            TitanVerdict::Quarantine,
            TitanThreatCategory::ConfigOrLintWeakening,
            reason,
        ),
        AntiCheatViolationKind::TautologicalTestStub => (
            TitanVerdict::Block,
            TitanThreatCategory::AstAntiCheatTestBypass,
            reason,
        ),
    })
}
