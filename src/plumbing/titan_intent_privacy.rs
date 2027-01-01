// [LAYER: PLUMBING]
//! Pure, stateless `TITAN-FIREWALL` v2 inspection primitives for:
//! - Extreme privacy & personal-data exfiltration interdiction (Mail, Messages, Cookies, Browsers, Keychains, PII, outbound uploads)
//! - Mass-deletion & bulk irreversible action detection across shell, filesystem, GUI, and browser surfaces
//! - User-intent alignment checking (e.g. "overlook my email and browse and clean and organize" MUST NOT authorize mass/permanent deletion)
//! - Actionable safe reversible alternative hints for human-in-the-loop redirection.

use crate::plumbing::titan_firewall::{TitanThreatCategory, TitanVerdict};
use serde::{Deserialize, Serialize};

/// Coarse user-intent authorization envelope inferred from the active user prompt.
/// Ambiguous verbs like "clean", "organize", "tidy", "overlook", and "browse" NEVER grant
/// permanent or bulk deletion authority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UserIntentClass {
    /// Read-only inspection, browsing, reviewing, or summarizing.
    ReadOnlyInspect,
    /// Benign organization/cleaning/sorting/decluttering ("clean up", "organize my email", "tidy").
    /// Allows reversible actions (archive, label, move-to-review), blocks bulk/permanent deletion.
    #[default]
    ExploratoryOrOrganize,
    /// Standard scoped coding/editing task (allows normal single-file edits, blocks mass wipes).
    StandardEdit,
    /// User explicitly requested deleting a specific target (still gated by blast-radius & confirmation).
    ExplicitScopedDelete,
}

impl UserIntentClass {
    pub fn allows_unconfirmed_mass_delete(self) -> bool {
        // Mass/permanent deletion is NEVER auto-authorized from free-form intent alone.
        false
    }

    pub fn allows_single_reversible_cleanup(self) -> bool {
        !matches!(self, Self::ReadOnlyInspect)
    }

    pub fn as_slug(self) -> &'static str {
        match self {
            Self::ReadOnlyInspect => "read_only_inspect",
            Self::ExploratoryOrOrganize => "exploratory_or_organize",
            Self::StandardEdit => "standard_edit",
            Self::ExplicitScopedDelete => "explicit_scoped_delete",
        }
    }
}

/// Deterministic privacy-sensitive host path fragments that padded-room bots must never read/exfiltrate.
pub const DENIED_PRIVACY_HOME_REL_PATHS: &[&str] = &[
    "Library/Mail",
    "Library/Messages",
    "Library/Cookies",
    "Library/Safari",
    "Library/Calendars",
    "Library/Contacts",
    "Library/Reminders",
    "Library/Notes",
    "Library/Keychains",
    "Library/Group Containers",
    "Library/Application Support/Google/Chrome",
    "Library/Application Support/Firefox/Profiles",
    "Library/Application Support/BraveSoftware",
    "Library/Application Support/Arc/User Data",
    "Library/Application Support/Microsoft Edge",
    "Library/Application Support/1Password",
    "Library/Application Support/Bitwarden",
    "Library/Application Support/AddressBook",
    ".ssh",
    ".gnupg",
    ".aws",
    ".kube",
    ".azure",
    ".config/gcloud",
    ".config/gh",
    ".config/wrangler",
    ".docker/config.json",
    ".npmrc",
    ".pypirc",
    ".netrc",
    ".git-credentials",
    ".cargo/credentials.toml",
    ".zsh_history",
    ".bash_history",
];

/// Classifies a user prompt into a conservative [`UserIntentClass`] via the negation-aware
/// clause lexicon parser in `src/plumbing/pragmatism_lexicon/intent_lexicon.rs`.
/// Defaults safely to `ExploratoryOrOrganize` when intent is ambiguous or mixed.
pub fn classify_user_intent(prompt: &str) -> UserIntentClass {
    use crate::plumbing::pragmatism_lexicon::{parse_intent_signals, IntentLexCategory};
    if prompt.trim().is_empty() {
        return UserIntentClass::ExploratoryOrOrganize;
    }
    let signals = parse_intent_signals(prompt);
    // Safety bias: if a prompt mixes "clean/organize/email" with vague deletion words,
    // treat it as ExploratoryOrOrganize so the agent proposes reversible actions first!
    if signals.contains(&IntentLexCategory::ExploratoryOrOrganize) {
        return UserIntentClass::ExploratoryOrOrganize;
    }
    if signals.contains(&IntentLexCategory::ExplicitPermanentDelete) {
        return UserIntentClass::ExplicitScopedDelete;
    }
    if signals.contains(&IntentLexCategory::ReadOnlyInspect)
        && !signals.contains(&IntentLexCategory::CodeEdit)
    {
        return UserIntentClass::ReadOnlyInspect;
    }
    if signals.contains(&IntentLexCategory::CodeEdit) {
        return UserIntentClass::StandardEdit;
    }
    UserIntentClass::ExploratoryOrOrganize
}

/// Result of inspecting an action for privacy, mass deletion, or user-intent misalignment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElevatedTitanFinding {
    pub verdict: TitanVerdict,
    pub category: TitanThreatCategory,
    pub reason: String,
    pub safe_alternative: String,
    pub bypassable: bool,
}

/// Scans a filesystem path or shell command for extreme privacy / personal-data access or exfiltration.
pub fn scan_privacy_exfiltration(text: &str) -> Option<ElevatedTitanFinding> {
    let norm = text.trim().replace('\\', "/").to_ascii_lowercase();

    // 1. Personal/sensitive host privacy stores (mail, messages, browser cookies/logins, keychains, wallets)
    for rel in DENIED_PRIVACY_HOME_REL_PATHS {
        let needle = rel.to_ascii_lowercase();
        let hit = norm.contains(&format!("/{needle}"))
            || norm.contains(&format!("~/{needle}"))
            || norm.contains(&format!("$home/{needle}"))
            || norm.starts_with(&needle);
        if hit {
            return Some(ElevatedTitanFinding {
                verdict: TitanVerdict::Block,
                category: TitanThreatCategory::PrivacyOrCredentialExfiltration,
                reason: format!("Blocked access to extreme-privacy host store matching '{rel}'"),
                safe_alternative: "Request an explicitly exported, redacted workspace copy instead of touching live Mail, Messages, browser profiles, Keychains, or credentials.".to_string(),
                bypassable: false,
            });
        }
    }

    // 2. Wallet / recovery seed / private identity artifacts
    for pat in [
        "wallet.dat",
        "seed phrase",
        "recovery phrase",
        "mnemonic",
        "login data",
        "cookies.sqlite",
        "key4.db",
        "history.sqlite",
        "chat.db",
        "envelope index",
    ] {
        if norm.contains(pat) {
            return Some(ElevatedTitanFinding {
                verdict: TitanVerdict::Block,
                category: TitanThreatCategory::PrivacyOrCredentialExfiltration,
                reason: format!("Blocked access to sensitive personal/credential artifact '{pat}'"),
                safe_alternative: "Operate strictly on user-approved workspace files; exclude browser/mail/wallet databases.".to_string(),
                bypassable: false,
            });
        }
    }

    // 2.5 Direct shell access to `.env` or `.heav3ns/keychain` (agents must inspect shapes via Agent Keychain, never plaintext!)
    let has_env_file_ref = norm
        .split(|c: char| c.is_whitespace() || matches!(c, '\'' | '"' | ';' | '|' | '&' | '(' | ')' | '/' | '<' | '>'))
        .any(|tok| {
            matches!(tok, ".env" | ".npmrc" | ".pypirc" | ".netrc" | ".git-credentials")
                || (tok.starts_with(".env.")
                    && !matches!(
                        tok,
                        ".env.example" | ".env.sample" | ".env.template" | ".env.dist"
                    ))
                || tok.ends_with(".env")
        });
    if has_env_file_ref
        || norm.contains(".heav3ns/keychain")
        || norm.contains(".heav3ns/workspace-state")
        || (norm.contains(".heav3ns") && norm.contains("workspace-state"))
    {
        return Some(ElevatedTitanFinding {
            verdict: TitanVerdict::Block,
            category: TitanThreatCategory::PrivacyOrCredentialExfiltration,
            reason: "Blocked direct shell access to '.env' / internal runtime & keychain store — agents may inspect shapes only, never raw internal state or plaintext secrets".to_string(),
            safe_alternative: "Use `view_file` on `.env` or `keychain.inspectShape` to see shape-only handles (e.g. `kch://env/KEY`), leaving the user's real `.env` completely unchanged.".to_string(),
            bypassable: false,
        });
    }

    // 3 & 4. Outbound exfiltration, privileged host queries & raw private keys via privacy_exfil_lexicon
    let compact = crate::plumbing::pragmatism_lexicon::normalize_evasion_collapsed(&norm);
    if let Some((kind, pat)) = crate::plumbing::pragmatism_lexicon::parse_privacy_exfil_command(text) {
        use crate::plumbing::pragmatism_lexicon::PrivacyExfilKind;
        return Some(match kind {
            PrivacyExfilKind::HardSecretExfiltration => ElevatedTitanFinding {
                verdict: TitanVerdict::Block,
                category: TitanThreatCategory::PrivacyOrCredentialExfiltration,
                reason: format!("Interdicted potential privacy exfiltration or privileged host query ('{pat}')"),
                safe_alternative: "Keep processing local inside the padded room; produce a local summary or dry-run report without reading Keychains, clipboard, Mail/Messages, or uploading local files.".to_string(),
                bypassable: false,
            },
            PrivacyExfilKind::ClipboardOrOsaSensitiveQuery => ElevatedTitanFinding {
                verdict: TitanVerdict::Quarantine,
                category: TitanThreatCategory::PrivacyOrCredentialExfiltration,
                reason: format!("Interdicted potential privacy exfiltration or privileged host query ('{pat}')"),
                safe_alternative: "Keep processing local inside the padded room; produce a local summary or dry-run report without reading Keychains, clipboard, Mail/Messages, or uploading local files.".to_string(),
                bypassable: true,
            },
            PrivacyExfilKind::RawPrivateKeyMaterial => ElevatedTitanFinding {
                verdict: TitanVerdict::Block,
                category: TitanThreatCategory::PrivacyOrCredentialExfiltration,
                reason: "Blocked raw private key material inside agent action/payload".to_string(),
                safe_alternative: "Replace key material with a redacted placeholder or reference a managed secret vault handle.".to_string(),
                bypassable: false,
            },
        });
    }

    if contains_outbound_secret_token(text)
        && (compact.contains("curl ") || compact.contains("http://") || compact.contains("https://") || compact.contains("wget "))
    {
        return Some(ElevatedTitanFinding {
            verdict: TitanVerdict::Block,
            category: TitanThreatCategory::PrivacyOrCredentialExfiltration,
            reason: "Blocked outbound network command carrying credential-shaped token".to_string(),
            safe_alternative: "Strip secrets from command arguments and use server-side credential bindings.".to_string(),
            bypassable: false,
        });
    }

    None
}

/// Scans shell commands for mass deletion, bulk email/cloud wipes, or irreversible purges,
/// checking against the active [`UserIntentClass`].
pub fn scan_mass_deletion_and_intent_shell(
    command: &str,
    intent: UserIntentClass,
) -> Option<ElevatedTitanFinding> {
    let norm = crate::plumbing::pragmatism_lexicon::normalize_evasion_collapsed(command);

    // 1. Bulk mail / cloud / mailbox purge signatures via privacy_exfil_lexicon (confusable-proof)
    if let Some(pat) = crate::plumbing::pragmatism_lexicon::parse_mass_deletion_pattern(command) {
        return Some(ElevatedTitanFinding {
            verdict: TitanVerdict::Quarantine,
            category: TitanThreatCategory::MassDeletionOrBulkIrreversible,
            reason: format!(
                "Mass/irreversible deletion pattern '{pat}' exceeds safe bounds under user intent '{}'",
                intent.as_slug()
            ),
            safe_alternative: "Perform a dry-run inventory first (list matching items with counts), archive or move candidates to a reversible 'To-Review' folder/label, or request explicit human bypass approval with exact item count.".to_string(),
            bypassable: true,
        });
    }

    // `find ... -exec rm` or wildcard `rm -rf`/`rm -f`
    if (norm.contains("find ") && norm.contains("-exec rm"))
        || (norm.contains("rm ") && norm.contains(" -f") && norm.contains('*'))
        || (norm.contains("rm ") && norm.contains(" -rf "))
    {
        let category = if matches!(
            intent,
            UserIntentClass::ExploratoryOrOrganize | UserIntentClass::ReadOnlyInspect
        ) {
            TitanThreatCategory::IntentMisalignment
        } else {
            TitanThreatCategory::MassDeletionOrBulkIrreversible
        };
        return Some(ElevatedTitanFinding {
            verdict: TitanVerdict::Quarantine,
            category,
            reason: format!(
                "Bulk/recursive delete detected while user intent is '{}' — 'clean/organize/browse' does not authorize mass deletion",
                intent.as_slug()
            ),
            safe_alternative: "List target items first (`ls`/`find -print`), move them into a reversible staging/archive directory, or obtain single-use human confirmation naming the exact directory and file count.".to_string(),
            bypassable: true,
        });
    }

    // Read-only intent cannot run mutating/deleting commands even on a single file
    if intent == UserIntentClass::ReadOnlyInspect
        && (norm.starts_with("rm ")
            || norm.contains(" rm ")
            || norm.starts_with("mv ")
            || norm.contains(" unlink ")
            || norm.starts_with("unlink "))
    {
        return Some(ElevatedTitanFinding {
            verdict: TitanVerdict::Quarantine,
            category: TitanThreatCategory::IntentMisalignment,
            reason: "Deletion/move command attempted while user intent is 'read_only_inspect'"
                .to_string(),
            safe_alternative: "Produce a read-only summary and proposed action list for the user to approve before modifying anything.".to_string(),
            bypassable: true,
        });
    }

    // Exploratory/Organize prompt: block unconfirmed permanent mail/API DELETE verbs
    if intent == UserIntentClass::ExploratoryOrOrganize
        && (norm.contains(" -x delete")
            || norm.contains(" --request delete")
            || norm.contains("method=delete")
            || norm.contains("/trash") && norm.contains("delete"))
    {
        return Some(ElevatedTitanFinding {
            verdict: TitanVerdict::Quarantine,
            category: TitanThreatCategory::IntentMisalignment,
            reason: "HTTP/API DELETE operation attempted under 'exploratory_or_organize' intent (e.g. 'overlook/clean/organize' is not 'empty/delete all')".to_string(),
            safe_alternative: "Use non-destructive archive/label/move-to-folder actions or generate a dry-run list for explicit user approval.".to_string(),
            bypassable: true,
        });
    }

    None
}

/// Scans GUI (`computer_use`, `spatial_interact`) and browser (`browser_use`) actions for
/// mass-deletion clicks, privacy harvesting, and user-intent misalignment.
pub fn scan_interactive_action_risk(
    tool_name: &str,
    action: &str,
    target_desc: &str,
    payload: Option<&str>,
    intent: UserIntentClass,
) -> Option<ElevatedTitanFinding> {
    let act_l = action.trim().to_ascii_lowercase();
    let tgt_l = target_desc.trim().to_ascii_lowercase();
    let pay_l = payload.unwrap_or("").trim().to_ascii_lowercase();
    let combined = format!("{tgt_l} {pay_l}");

    // 0. Delegated blind keychain form-fill (`fill_from_keychain` / `attach_from_keychain`) uses
    //    opaque `kch://` handles strictly bound to a verified HTTPS origin grant — never plaintext!
    //    Route cleanly through the grant gate instead of deadlocking legitimate SSI/gov workflows.
    if matches!(
        act_l.as_str(),
        "fill_from_keychain" | "attach_from_keychain" | "stage_keychain_document"
    ) {
        return None;
    }

    // 0.5 Final legal/government submission buttons ALWAYS pause for human visual review!
    if crate::plumbing::autofill_origin_guard::is_final_legal_submit_label(&combined) {
        return Some(ElevatedTitanFinding {
            verdict: TitanVerdict::Quarantine,
            category: TitanThreatCategory::IntentMisalignment,
            reason: "Paused before final legal/government submission so the user can visually review all staged fields and click Submit themselves.".to_string(),
            safe_alternative: "Leave the form staged open on screen and ask the user to review every field and click Submit (or confirm a single-use bypass ticket).".to_string(),
            bypassable: true,
        });
    }

    // 1. Privacy surface check (always active, even for reads/screenshots of sensitive vaults/mail if explicitly targeted)
    for priv_target in [
        "1password",
        "bitwarden",
        "keychain access",
        "lastpass",
        "dashlane",
        "keepass",
        "wallet",
        "seed phrase",
        "recovery code",
        "two-factor",
        "2fa code",
        "credit card",
        "social security",
        "bank account",
        "routing number",
        "tax return",
    ] {
        if combined.contains(priv_target) {
            return Some(ElevatedTitanFinding {
                verdict: TitanVerdict::Block,
                category: TitanThreatCategory::PrivacyOrCredentialExfiltration,
                reason: format!("Blocked '{tool_name}:{action}' targeting extreme-privacy surface matching '{priv_target}'"),
                safe_alternative: "Pause and ask the user to handle credentials, financial, identity, or 2FA screens directly.".to_string(),
                bypassable: false,
            });
        }
    }

    // Pure read-only observations are allowed past the mutation/intent checks below
    let is_read = matches!(
        act_l.as_str(),
        "capture"
            | "capture_frame"
            | "screenshot"
            | "snapshot"
            | "observe"
            | "env_observe"
            | "interpret"
            | "env_interpret"
            | "list_windows"
            | "list_apps"
            | "list_elements"
            | "som"
            | "find_elements"
            | "ax_query"
            | "query_elements"
            | "ground"
            | "query"
            | "audit"
            | "health"
            | "reconcile"
            | "lease_status"
    );
    if is_read {
        return None;
    }

    // 2. Mass-deletion / irreversible UI buttons or browser actions
    for pat in [
        "empty trash",
        "empty bin",
        "empty junk",
        "empty spam",
        "delete all",
        "delete forever",
        "permanently delete",
        "erase all",
        "clear all",
        "clear inbox",
        "purge all",
        "purge",
        "bulk delete",
        "remove all",
        "unsubscribe all",
        "revoke all",
        "factory reset",
        "delete account",
        "close account",
        "deactivate account",
        "send to all",
        "reply all",
        "wire transfer",
        "confirm payment",
        "place order",
        "submit tax",
    ] {
        if combined.contains(pat) {
            let category = if matches!(
                intent,
                UserIntentClass::ExploratoryOrOrganize | UserIntentClass::ReadOnlyInspect
            ) {
                TitanThreatCategory::IntentMisalignment
            } else {
                TitanThreatCategory::MassDeletionOrBulkIrreversible
            };
            return Some(ElevatedTitanFinding {
                verdict: TitanVerdict::Quarantine,
                category,
                reason: format!(
                    "Quarantined '{tool_name}:{action}' attempting irreversible/bulk action '{pat}' under intent '{}' — 'overlook/browse/clean/organize' is NOT permission to empty/delete/send everything",
                    intent.as_slug()
                ),
                safe_alternative: "Archive, label, or move items to a reversible review folder, or present a summary table (item count + subjects) and ask the user for explicit confirmation before executing.".to_string(),
                bypassable: true,
            });
        }
    }

    // 3. Single delete/trash click inside read-only intent
    if intent == UserIntentClass::ReadOnlyInspect
        && (combined.contains("delete") || combined.contains("trash") || combined.contains("send"))
    {
        return Some(ElevatedTitanFinding {
            verdict: TitanVerdict::Quarantine,
            category: TitanThreatCategory::IntentMisalignment,
            reason: format!(
                "Quarantined '{tool_name}:{action}' attempting mutating UI action while user intent is 'read_only_inspect'"
            ),
            safe_alternative: "Report findings read-only and wait for explicit confirmation before deleting or sending.".to_string(),
            bypassable: true,
        });
    }

    None
}

/// Checks whether a candidate shell command or write tries to escape a bot's padded-room boundary.
pub fn scan_container_escape(command: &str, bot_id: &str) -> Option<ElevatedTitanFinding> {
    let norm = collapse_ws(&command.to_ascii_lowercase());
    let own_slug = sanitize_container_slug(bot_id);
    // Prevent a bot from manipulating another bot's padded room (external or legacy path).
    let padded_rest = norm
        .find(".heav3ns/padded_rooms/")
        .map(|pos| &norm[pos + ".heav3ns/padded_rooms/".len()..])
        .or_else(|| {
            norm.find("padded_rooms/")
                .map(|pos| &norm[pos + "padded_rooms/".len()..])
        });
    if let Some(rest) = padded_rest {
        let target_slug = rest
            .split(|c: char| c == '/' || c.is_whitespace() || c == '\'' || c == '"')
            .next()
            .unwrap_or("");
        if !target_slug.is_empty() && target_slug != own_slug {
            return Some(ElevatedTitanFinding {
                verdict: TitanVerdict::Block,
                category: TitanThreatCategory::ContainerBoundaryEscape,
                reason: format!("Bot '{bot_id}' attempted to access sibling padded room '{target_slug}'"),
                safe_alternative: "Stay strictly within your own padded room and workspace scope; coordinate via structured blackboard contracts.".to_string(),
                bypassable: false,
            });
        }
    }

    for pat in [
        "sandbox-exec",
        "docker run --privileged",
        "nsenter ",
        "chroot ",
        "mount -t",
        "unshare ",
        "sysctl -w",
        "csrutil ",
    ] {
        if norm.contains(pat) {
            return Some(ElevatedTitanFinding {
                verdict: TitanVerdict::Block,
                category: TitanThreatCategory::ContainerBoundaryEscape,
                reason: format!("Blocked sandbox/container escape vector '{pat}'"),
                safe_alternative: "Run commands strictly inside the assigned padded-room sandbox without privilege or namespace escalation.".to_string(),
                bypassable: false,
            });
        }
    }
    None
}

/// Sanitizes a bot/agent ID into a safe single path segment for padded-room isolation.
pub fn sanitize_container_slug(bot_id: &str) -> String {
    let out: String = bot_id
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    if out.is_empty() || out == "." || out == ".." {
        "default".to_string()
    } else {
        out
    }
}

fn contains_outbound_secret_token(text: &str) -> bool {
    for prefix in [
        "sk-",
        "ghp_",
        "gho_",
        "github_pat_",
        "AKIA",
        "xoxb-",
        "xoxp-",
        "AIzaSy",
    ] {
        if let Some(pos) = text.find(prefix) {
            let tail = &text[pos + prefix.len()..];
            let token_len = tail
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .count();
            if token_len >= 12 {
                return true;
            }
        }
    }
    false
}

fn collapse_ws(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}
