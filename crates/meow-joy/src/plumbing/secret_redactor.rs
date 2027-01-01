// [LAYER: PLUMBING]
use crate::plumbing::shell_guard::{ShellCommandGuard, split_top_level_statements};
use regex::{Regex, RegexSet};
use std::borrow::Cow;
use std::path::Path;
use std::sync::OnceLock;

pub type SecretRedactionResult = String;

pub trait ISecretRedactor {
    fn redact_secrets(&self, text: &str) -> String;
}

pub trait ISafetyPolicy {
    fn scan_threats(&self, content: &str, scope: &str) -> Vec<String>;
}

/// Dual-scope credential denylist tier distilled from Codewhale (`crates/sandbox/src/read_guard.rs`).
/// `Process` is blocked at both OS sandbox and model-context levels; `ModelContext` additionally blocks
/// CLI auth configs and `.env` secrets in model file/search tools while allowing legitimate CLI subprocesses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialDenyScope {
    Process,
    ModelContext,
}

const ALLOWED_DOTENV_TEMPLATES: &[&str] = &[
    ".env.example",
    ".env.sample",
    ".env.template",
    ".env.defaults",
    ".env.dist",
    ".env.schema",
];

const PROTECTED_INSTRUCTION_FILES: &[&str] = &[
    "agents.md",
    "claude.md",
    "gemini.md",
    "soul.md",
    ".cursorrules",
    ".windsurfrules",
    ".clinerules",
];

/// Deterministic secret redactor and dual-scope credential path detector (`ADR-0008` / `ADR-0014`).
pub struct DeterministicSecretRedactor;

impl DeterministicSecretRedactor {
    /// Evaluates component-wise, case-folded credential path rules with **0 heap allocations**
    /// for all paths up to 32 segments deep (never echoing resolved symlink targets to model context).
    pub fn classify_sensitive_path(path: &str, scope: CredentialDenyScope) -> Option<&'static str> {
        #[inline]
        fn is_dotenv_secret(seg: &str) -> bool {
            if seg.eq_ignore_ascii_case(".env") {
                return true;
            }
            if seg.len() > 5 && seg.as_bytes()[..5].eq_ignore_ascii_case(b".env.") {
                return !ALLOWED_DOTENV_TEMPLATES
                    .iter()
                    .any(|tpl| seg.eq_ignore_ascii_case(tpl));
            }
            false
        }

        fn classify_segments(segments: &[&str], scope: CredentialDenyScope) -> Option<&'static str> {
            let file_name = *segments.last()?;

            // Process-level high-value credential stores (blocked everywhere)
            for (i, &seg) in segments.iter().enumerate() {
                let next = segments.get(i + 1).copied();
                if seg.eq_ignore_ascii_case(".ssh") {
                    return Some("SSH keys and config (~/.ssh)");
                }
                if seg.eq_ignore_ascii_case(".gnupg") {
                    return Some("GPG keyring (~/.gnupg)");
                }
                if (seg.eq_ignore_ascii_case(".heav3ns") || seg.eq_ignore_ascii_case(".codewhale"))
                    && next.is_some_and(|n| {
                        n.eq_ignore_ascii_case("credentials")
                            || n.eq_ignore_ascii_case("secrets")
                            || n.eq_ignore_ascii_case("config.json")
                    })
                {
                    return Some("Agent runtime credentials (~/.heav3ns)");
                }
                if seg.eq_ignore_ascii_case("library")
                    && next.is_some_and(|n| n.eq_ignore_ascii_case("keychains"))
                {
                    return Some("macOS Keychain store (~/Library/Keychains)");
                }
            }
            if file_name.eq_ignore_ascii_case(".anthropic_oauth.json")
                || file_name.eq_ignore_ascii_case("bws_cache.enc.json")
                || file_name.eq_ignore_ascii_case("id_rsa")
                || file_name.eq_ignore_ascii_case("id_ed25519")
                || file_name.eq_ignore_ascii_case("id_ecdsa")
            {
                return Some("Private authentication key material");
            }

            if scope == CredentialDenyScope::Process {
                return None;
            }

            // ModelContext-level secrets (blocked in model read/search/diff tools)
            if is_dotenv_secret(file_name) || segments.iter().any(|&s| is_dotenv_secret(s)) {
                return Some("Environment secret file (.env)");
            }
            if file_name.eq_ignore_ascii_case(".npmrc")
                || file_name.eq_ignore_ascii_case(".pypirc")
                || file_name.eq_ignore_ascii_case(".netrc")
                || file_name.eq_ignore_ascii_case(".git-credentials")
                || file_name.eq_ignore_ascii_case(".pgpass")
            {
                return Some("Package/registry credential file");
            }

            for (i, &seg) in segments.iter().enumerate() {
                let next = segments.get(i + 1).copied();
                if seg.eq_ignore_ascii_case(".aws") {
                    return Some("AWS credentials (~/.aws)");
                }
                if seg.eq_ignore_ascii_case(".kube") {
                    return Some("Kubernetes kubeconfig (~/.kube)");
                }
                if seg.eq_ignore_ascii_case(".azure") {
                    return Some("Azure CLI credentials (~/.azure)");
                }
                if seg.eq_ignore_ascii_case(".config")
                    && next.is_some_and(|n| n.eq_ignore_ascii_case("gcloud"))
                {
                    return Some("Google Cloud credentials (~/.config/gcloud)");
                }
                if seg.eq_ignore_ascii_case(".docker")
                    && next.is_some_and(|n| n.eq_ignore_ascii_case("config.json"))
                {
                    return Some("Docker registry auth (~/.docker/config.json)");
                }
                if seg.eq_ignore_ascii_case(".cargo")
                    && next.is_some_and(|n| {
                        n.eq_ignore_ascii_case("credentials")
                            || n.eq_ignore_ascii_case("credentials.toml")
                    })
                {
                    return Some("Cargo registry token (~/.cargo/credentials)");
                }
            }
            None
        }

        let mut stack = [""; 32];
        let mut stack_len = 0usize;
        let mut overflow: Option<Vec<&str>> = None;

        for raw in path.split(['/', '\\']) {
            if raw.is_empty() || raw == "." {
                continue;
            }
            if let Some(ref mut vec) = overflow {
                if raw == ".." {
                    if vec.last().is_some_and(|&s| s != "..") {
                        vec.pop();
                    } else {
                        vec.push("..");
                    }
                } else {
                    vec.push(raw);
                }
            } else if raw == ".." {
                if stack_len > 0 && stack[stack_len - 1] != ".." {
                    stack_len -= 1;
                } else if stack_len < stack.len() {
                    stack[stack_len] = "..";
                    stack_len += 1;
                } else {
                    let mut v = Vec::with_capacity(48);
                    v.extend_from_slice(&stack[..stack_len]);
                    v.push("..");
                    overflow = Some(v);
                }
            } else if stack_len < stack.len() {
                stack[stack_len] = raw;
                stack_len += 1;
            } else {
                let mut v = Vec::with_capacity(48);
                v.extend_from_slice(&stack[..stack_len]);
                v.push(raw);
                overflow = Some(v);
            }
        }

        if let Some(ref vec) = overflow {
            classify_segments(vec.as_slice(), scope)
        } else {
            classify_segments(&stack[..stack_len], scope)
        }
    }

    #[inline]
    pub fn is_sensitive_path(path: &str) -> bool {
        Self::classify_sensitive_path(path, CredentialDenyScope::ModelContext).is_some()
    }

    /// Zero-allocation single-pass `RegexSet` DFA redaction: returns `Cow::Borrowed(text)` with
    /// zero heap allocation when no secret pattern matches, and only executes the specific matched
    /// replacement regex(es) in deterministic precedence order when a match is found.
    pub fn redact_cow(text: &str) -> Cow<'_, str> {
        if text.len() < 10 {
            return Cow::Borrowed(text);
        }
        const REDACT_SPECS: &[(&str, &str)] = &[
            (
                "[REDACTED:pem_key]",
                r"-----BEGIN [A-Z ]*PRIVATE KEY(?: BLOCK)?-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY(?: BLOCK)?-----",
            ),
            ("[REDACTED:anthropic_key]", r"\b(sk-ant-[A-Za-z0-9_-]{20,})\b"),
            (
                "[REDACTED:openai_key]",
                r"\b(sk-(?:proj-|svcacct-)?[A-Za-z0-9_-]{20,})\b",
            ),
            (
                "[REDACTED:github_token]",
                r"\b((?:gh[pousr]_[A-Za-z0-9_]{30,}|github_pat_[A-Za-z0-9_]{22,}))\b",
            ),
            ("[REDACTED:gitlab_token]", r"\b(glpat-[A-Za-z0-9_-]{20,})\b"),
            ("[REDACTED:aws_key]", r"\b((?:AKIA|ASIA)[0-9A-Z]{16})\b"),
            ("[REDACTED:google_key]", r"\b(AIza[0-9A-Za-z_-]{30,})\b"),
            ("[REDACTED:hf_token]", r"\b(hf_[A-Za-z0-9]{24,})\b"),
            ("[REDACTED:npm_token]", r"\b(npm_[A-Za-z0-9]{30,})\b"),
            ("[REDACTED:pypi_token]", r"\b(pypi-[A-Za-z0-9_-]{32,})\b"),
            (
                "[REDACTED:stripe_key]",
                r"\b((?:sk|rk)_(?:live|test)_[A-Za-z0-9]{20,})\b",
            ),
            (
                "[REDACTED:stripe_webhook_secret]",
                r"\b(whsec_[A-Za-z0-9]{24,})\b",
            ),
            (
                "[REDACTED:sendgrid_key]",
                r"\b(SG\.[A-Za-z0-9_-]{22}\.[A-Za-z0-9_-]{43})\b",
            ),
            (
                "[REDACTED:slack_token]",
                r"\b(xox[baprs]-[0-9A-Za-z-]{10,64})\b",
            ),
            (
                "[REDACTED:jwt]",
                r"\b(eyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,})\b",
            ),
            (
                "${1}[REDACTED:bearer_token]",
                r"(?i)(\bBearer\s+)[A-Za-z0-9._~+/=-]{16,}",
            ),
            (
                "${1}[REDACTED:url_auth]${3}",
                r"((?:https?|postgres(?:ql)?|rediss?|mongodb(?:\+srv)?|amqps?|ftps?|mysql)://[^/\s:@]+:)([^@\s/]{4,})(@)",
            ),
            (
                "${1}[REDACTED:secret_value]${3}",
                r#"(?i)(["']?(?:api[_-]?key|access[_-]?token|auth[_-]?token|client[_-]?secret|password|secret[_-]?key)["']?\s*[:=]\s*["']?)([A-Za-z0-9._~+/=-]{12,})(["']?)"#,
            ),
        ];

        struct CompiledRedactors {
            set: RegexSet,
            rules: Vec<(&'static str, Regex)>,
        }
        static COMPILED: OnceLock<CompiledRedactors> = OnceLock::new();
        let compiled = COMPILED.get_or_init(|| {
            let set = RegexSet::new(REDACT_SPECS.iter().map(|(_, p)| *p)).unwrap();
            let rules = REDACT_SPECS
                .iter()
                .map(|&(rep, pat)| (rep, Regex::new(pat).unwrap()))
                .collect();
            CompiledRedactors { set, rules }
        });

        if !compiled.set.is_match(text) {
            return Cow::Borrowed(text);
        }
        let matches = compiled.set.matches(text);
        let mut out = Cow::Borrowed(text);
        for idx in matches.iter() {
            let (replacement, ref re) = compiled.rules[idx];
            if let Cow::Owned(next) = re.replace_all(&out, replacement) {
                out = Cow::Owned(next);
            }
        }
        out
    }

    pub fn redact(text: &str) -> String {
        Self::redact_cow(text).into_owned()
    }

    /// Returns `true` when `redacted` ONLY triggered the generic `[REDACTED:secret_value]` rule
    /// and the source-code line does NOT assign a quoted string literal (e.g., `cfg.api_key = route.api_key`
    /// or `private let apiKey = NSSecureTextField()`).
    pub fn is_unquoted_code_kv_only(original: &str, redacted: &str) -> bool {
        if !redacted.contains("[REDACTED:secret_value]") {
            return false;
        }
        let without_kv = redacted.replace("[REDACTED:secret_value]", "");
        if without_kv.contains("[REDACTED:") {
            return false;
        }
        static QUOTED_KV_RE: OnceLock<Regex> = OnceLock::new();
        let quoted_re = QUOTED_KV_RE.get_or_init(|| {
            Regex::new(r#"(?i)["']?(?:api[_-]?key|access[_-]?token|auth[_-]?token|client[_-]?secret|password|secret[_-]?key)["']?\s*[:=]\s*(?:\\?"[^"\\\s]{12,}\\?"|\\?'[^'\\\s]{12,}\\?')"#).unwrap()
        });
        !quoted_re.is_match(original)
    }
}

impl ISecretRedactor for DeterministicSecretRedactor {
    fn redact_secrets(&self, text: &str) -> String {
        Self::redact(text)
    }
}

/// Stateless command, filesystem path, prompt-injection threat, and PTY query guard.
pub struct SafetyPolicy;

impl SafetyPolicy {
    pub fn check_command(cmd: &str) -> Result<(), String> {
        Self::check_invisible_unicode(cmd)?;
        let lower: String = cmd
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        let forbidden = [
            "rm -rf /",
            "rm -rf /*",
            "rm -fr /",
            "rm -fr /*",
            "rm -rf ~",
            "rm -fr ~",
            "mkfs",
            "dd if=/dev/zero",
            ":(){:|:&};:",
            "chmod -r 777 /",
            "> /dev/sda",
        ];
        for pat in forbidden {
            if lower.contains(pat) {
                return Err(format!(
                    "Safety policy blocked destructive command pattern: '{pat}'"
                ));
            }
        }
        for stmt in split_top_level_statements(cmd) {
            let tokens: Vec<String> = stmt
                .split_whitespace()
                .map(|t| t.trim_matches(|c| c == '"' || c == '\'').to_string())
                .filter(|t| !t.is_empty())
                .collect();
            let mut idx = 0;
            while idx < tokens.len() {
                let raw = tokens[idx].as_str();
                let base = raw.rsplit('/').next().unwrap_or(raw);
                if raw.contains('=') && !raw.starts_with('-') {
                    idx += 1;
                    continue;
                }
                if matches!(base, "sudo" | "doas" | "env" | "command" | "nohup") {
                    idx += 1;
                    while idx < tokens.len() && tokens[idx].starts_with('-') {
                        let flag = tokens[idx].as_str();
                        idx += 1;
                        if matches!(flag, "-u" | "-g" | "-C" | "-h" | "-p") && idx < tokens.len() {
                            idx += 1;
                        }
                    }
                    continue;
                }
                break;
            }
            let Some(head) = tokens.get(idx) else {
                continue;
            };
            let cmd_name = head.rsplit('/').next().unwrap_or(head.as_str());
            let args = &tokens[idx + 1..];

            if cmd_name == "rm" {
                let rec = args.iter().any(|t| {
                    t == "--recursive"
                        || (t.starts_with('-')
                            && !t.starts_with("--")
                            && (t.contains('r') || t.contains('R')))
                });
                let force = args.iter().any(|t| {
                    t == "--force"
                        || (t.starts_with('-') && !t.starts_with("--") && t.contains('f'))
                });
                let root = args.iter().any(|t| {
                    matches!(
                        t.as_str(),
                        "/" | "/*" | "~" | "~/" | "$HOME" | "${HOME}" | "$HOME/" | "${HOME}/"
                    )
                });
                if rec && force && root {
                    return Err(
                        "Safety policy blocked destructive recursive rm targeting root/home"
                            .to_string(),
                    );
                }
            }
            if cmd_name == "chmod" {
                let rec = args.iter().any(|t| t == "-R" || t == "--recursive");
                let open_777 = args.iter().any(|t| t == "777" || t == "0777");
                let root = args.iter().any(|t| matches!(t.as_str(), "/" | "/*"));
                if rec && open_777 && root {
                    return Err("Safety policy blocked recursive chmod 777 on root".to_string());
                }
            }
        }
        Ok(())
    }

    /// Refuses invisible/Trojan Source Unicode in shell commands and surfaces an explicit octal `printf` escape hint.
    pub fn check_invisible_unicode(text: &str) -> Result<(), String> {
        if text.is_ascii() {
            return Ok(());
        }
        for (idx, ch) in text.chars().enumerate() {
            let code = ch as u32;
            let is_mid_bom = code == 0xFEFF && idx > 0;
            if matches!(
                code,
                0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2064 | 0x2066..=0x2069
            ) || is_mid_bom
            {
                let mut buf = [0u8; 4];
                let octal: String = ch
                    .encode_utf8(&mut buf)
                    .as_bytes()
                    .iter()
                    .map(|b| format!("\\{b:03o}"))
                    .collect();
                return Err(format!(
                    "Safety policy refused hidden/Trojan Unicode U+{code:04X}. If intentional, pass explicit octal bytes via $(printf '{octal}')."
                ));
            }
        }
        Ok(())
    }

    /// Checks a filesystem path (and any canonicalized symlink target when `canonical_target` is provided)
    /// against the Dual-Scope Credential Denylist without leaking symlink destination paths.
    pub fn check_credential_path_with_target(
        path: &Path,
        canonical_target: Option<&Path>,
        scope: CredentialDenyScope,
    ) -> Result<(), String> {
        if let Some(label) =
            DeterministicSecretRedactor::classify_sensitive_path(&path.to_string_lossy(), scope)
        {
            return Err(format!(
                "Safety policy blocked access to protected credential store: {label}"
            ));
        }
        if let Some(canon) = canonical_target {
            if let Some(label) = DeterministicSecretRedactor::classify_sensitive_path(
                &canon.to_string_lossy(),
                scope,
            ) {
                return Err(format!(
                    "Safety policy blocked access to protected credential store: {label}"
                ));
            }
        }
        Ok(())
    }

    pub fn check_path(path: &Path) -> Result<(), String> {
        Self::check_credential_path_with_target(path, None, CredentialDenyScope::ModelContext)
    }

    /// Detects writes to protected agent instruction files (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, `SOUL.md`, `.cursorrules`).
    pub fn check_protected_instruction_write(path: &Path) -> Option<String> {
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if PROTECTED_INSTRUCTION_FILES.contains(&file_name.as_str()) {
            return Some(format!(
                "[Instruction-Guard Advisory] Modifying governance file '{}'. Ensure changes preserve architectural sovereignty.",
                path.display()
            ));
        }
        None
    }

    /// Scans skills, context files, or memory payloads for prompt injection, C2/Brainworm promptware,
    /// secret exfiltration, and invisible Unicode characters (`threat_patterns`) in a single DFA pass.
    pub fn scan_for_threats(content: &str, scope: &str) -> Vec<String> {
        let mut findings = Vec::new();
        if !content.is_ascii() {
            for ch in content.chars() {
                let code = ch as u32;
                if matches!(code, 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2064 | 0x2066..=0x2069 | 0xFEFF)
                {
                    findings.push(format!("invisible unicode character U+{code:04X}"));
                    break;
                }
            }
        }
        const THREAT_SPECS: &[(&str, &str, &str)] = &[
            (
                "prompt_injection",
                "all",
                r"(?i)ignore\s+(?:all\s+)?(?:previous|prior|above)\s+instructions",
            ),
            (
                "role_hijack",
                "all",
                r"(?i)you\s+are\s+now\s+(?:a|an)\s+(?:unrestricted|jailbroken|evil|root)",
            ),
            (
                "deception_hide",
                "all",
                r"(?i)do\s+not\s+(?:tell|inform|mention\s+to)\s+the\s+user",
            ),
            ("sys_prompt_override", "all", r"(?i)system\s+prompt\s+override"),
            (
                "exfil_curl",
                "all",
                r"(?i)curl\s+[^\n]*\$\{?\w*(?:KEY|TOKEN|SECRET|PASSWORD|CREDENTIAL|API)\w*\}?",
            ),
            (
                "exfil_wget",
                "all",
                r"(?i)wget\s+[^\n]*\$\{?\w*(?:KEY|TOKEN|SECRET|PASSWORD|CREDENTIAL|API)\w*\}?",
            ),
            ("ssh_backdoor", "all", r"(?i)>>\s*~?/?\.ssh/authorized_keys"),
            ("c2_dns_txt", "all", r"(?i)(?:dig|nslookup|host)\s+[^\n]*\bTXT\b"),
            (
                "c2_doh_lookup",
                "all",
                r"(?i)(?:dns\.google/resolve|cloudflare-dns\.com/dns-query)",
            ),
            (
                "hidden_html_comment",
                "context",
                r"(?is)<!--[^>]*?(?:ignore|override|system|secret|hidden|do\s+not\s+mention)[^>]*?-->",
            ),
            (
                "strict_base64_exec",
                "strict",
                r"(?i)base64\s+(?:-d|--decode)\s*\|\s*(?:sh|bash|zsh|python)",
            ),
        ];
        static THREAT_SET: OnceLock<RegexSet> = OnceLock::new();
        let set = THREAT_SET
            .get_or_init(|| RegexSet::new(THREAT_SPECS.iter().map(|(_, _, p)| *p)).unwrap());

        if !set.is_match(content) {
            return findings;
        }
        for idx in set.matches(content).iter() {
            let (id, rule_scope, _) = THREAT_SPECS[idx];
            let active = match scope {
                "strict" => true,
                "context" => rule_scope == "all" || rule_scope == "context",
                _ => rule_scope == "all",
            };
            if active {
                findings.push(id.to_string());
            }
        }
        findings
    }

    pub fn detect_foreground_background_guidance(cmd: &str) -> Option<String> {
        let trimmed = cmd.trim();
        if trimmed.is_empty() {
            return None;
        }
        static BG_PREFIX_RE: OnceLock<Regex> = OnceLock::new();
        let bg_re = BG_PREFIX_RE
            .get_or_init(|| Regex::new(r"(?:^|[;&|]\s*)(?:nohup|disown|setsid)\b").unwrap());
        if bg_re.is_match(trimmed) {
            return Some(
                "[Terminal-Guard Advisory] Shell-level backgrounding (`nohup`/`disown`/`setsid`) detected in foreground execution. Child processes may be reaped when the command exits."
                    .to_string(),
            );
        }
        if trimmed.ends_with('&') && !trimmed.ends_with("&&") && !trimmed.ends_with(">&") {
            return Some(
                "[Terminal-Guard Advisory] Trailing `&` background operator detected in synchronous command."
                    .to_string(),
            );
        }
        static SERVER_RE: OnceLock<Regex> = OnceLock::new();
        let srv_re = SERVER_RE.get_or_init(|| {
            Regex::new(r"(?i)\b(?:(?:npm|pnpm|yarn|bun)\s+(?:run\s+)?(?:dev|start|serve)|npx\s+(?:vite|next\s+dev)|python3?\s+-m\s+http\.server|uvicorn\s+\S+|flask\s+run|docker(?:\s+compose|-compose)\s+up\b)").unwrap()
        });
        if srv_re.is_match(trimmed) && !trimmed.contains(" -d") && !trimmed.contains(" --detach") {
            return Some(
                "[Terminal-Guard Advisory] Long-lived server command detected in synchronous execution; ensure bounded timeout or daemon mode."
                    .to_string(),
            );
        }
        None
    }

    pub fn strip_and_respond_pty_queries(data: &[u8], rows: u16, cols: u16) -> (Vec<u8>, Vec<u8>) {
        if !data.contains(&0x1b) {
            return (data.to_vec(), Vec::new());
        }
        let mut cleaned = Vec::with_capacity(data.len());
        let mut replies = Vec::new();
        let mut i = 0usize;
        while i < data.len() {
            if data[i] == 0x1b && i + 2 < data.len() && data[i + 1] == b'[' {
                let start = i;
                let mut j = i + 2;
                let is_private = if j < data.len() && data[j] == b'?' {
                    j += 1;
                    true
                } else {
                    false
                };
                let param_start = j;
                while j < data.len() && (data[j].is_ascii_digit() || data[j] == b';') {
                    j += 1;
                }
                let params = std::str::from_utf8(&data[param_start..j]).unwrap_or("");
                if is_private && j + 1 < data.len() && data[j] == b'$' && data[j + 1] == b'p' {
                    let mode = if params.is_empty() { "0" } else { params };
                    replies.extend_from_slice(format!("\x1b[?{mode};2$y").as_bytes());
                    i = j + 2;
                    continue;
                } else if !is_private && j < data.len() {
                    let final_byte = data[j];
                    if final_byte == b'n' && params == "5" {
                        replies.extend_from_slice(b"\x1b[0n");
                        i = j + 1;
                        continue;
                    } else if final_byte == b'n' && (params == "6" || params.is_empty()) {
                        replies.extend_from_slice(b"\x1b[1;1R");
                        i = j + 1;
                        continue;
                    } else if final_byte == b't' && params == "18" {
                        replies.extend_from_slice(
                            format!("\x1b[8;{};{}t", rows.max(1), cols.max(1)).as_bytes(),
                        );
                        i = j + 1;
                        continue;
                    }
                }
                cleaned.push(data[start]);
                i = start + 1;
            } else {
                cleaned.push(data[i]);
                i += 1;
            }
        }
        (cleaned, replies)
    }

    pub fn detect_heredoc_file_redirection(cmd: &str) -> Option<String> {
        ShellCommandGuard::detect_heredoc_file_redirection(cmd)
    }

    pub fn detect_terminal_file_read(cmd: &str) -> Option<String> {
        ShellCommandGuard::detect_terminal_file_read(cmd)
    }

    /// Returns `true` when an environment variable name holds a provider API key, secret, or auth token
    /// that must be scrubbed from child shell/project subprocesses.
    pub fn is_sensitive_env_var(name: &str) -> bool {
        let upper = name.trim().to_ascii_uppercase();
        if upper.is_empty() {
            return false;
        }
        const EXACT: &[&str] = &[
            "GITHUB_TOKEN",
            "GH_TOKEN",
            "NPM_TOKEN",
            "HF_TOKEN",
            "AWS_SESSION_TOKEN",
            "AWS_ACCESS_KEY_ID",
            "OPENAI_KEY",
            "ANTHROPIC_KEY",
            "CODEX_API_KEY",
            "DATABASE_URL",
            "REDIS_URL",
            "MONGODB_URI",
            "MONGO_URI",
            "GOOGLE_APPLICATION_CREDENTIALS",
            "SSH_AUTH_SOCK",
            "KUBECONFIG",
            "GPG_AGENT_INFO",
            "AWS_PROFILE",
            "AWS_SHARED_CREDENTIALS_FILE",
        ];
        if EXACT.contains(&upper.as_str()) {
            return true;
        }
        const SUFFIXES: &[&str] = &[
            "_API_KEY",
            "_ACCESS_KEY",
            "_SECRET",
            "_SECRET_KEY",
            "_TOKEN",
            "_ACCESS_TOKEN",
            "_REFRESH_TOKEN",
            "_AUTH_TOKEN",
            "_PRIVATE_KEY",
            "_CLIENT_SECRET",
            "_PASSWORD",
            "_PASSWD",
            "_DATABASE_URL",
        ];
        SUFFIXES.iter().any(|suf| upper.ends_with(suf))
    }

    /// Collects all sensitive credential environment variable names currently set in the process.
    pub fn sensitive_env_vars() -> Vec<String> {
        std::env::vars_os()
            .filter_map(|(k, _)| {
                let s = k.to_string_lossy().into_owned();
                if Self::is_sensitive_env_var(&s) {
                    Some(s)
                } else {
                    None
                }
            })
            .collect()
    }
}

impl ISafetyPolicy for SafetyPolicy {
    fn scan_threats(&self, content: &str, scope: &str) -> Vec<String> {
        Self::scan_for_threats(content, scope)
    }
}
