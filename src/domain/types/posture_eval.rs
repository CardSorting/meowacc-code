// [LAYER: DOMAIN]
use crate::domain::types::posture_types::{
    normalize_rel_path, AuthorizationVerdict, RepoConstitution,
};
use crate::domain::types::runtime::ExecutionPosture;
use crate::plumbing::seatbelt_profile::{inspect_command_security, CommandSecurityVerdict};
use crate::plumbing::secret_redactor::CredentialDenyScope;
use crate::plumbing::secret_redactor::DeterministicSecretRedactor;
use crate::plumbing::text_tokens::canonical_tool_name;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Complete authorization decision for a single tool invocation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PostureEvaluation {
    pub verdict: AuthorizationVerdict,
    pub layer: String,
    pub reason: String,
    pub session_rule_key: String,
}

/// Evaluates Codewhale's monotonic authorization gate across `ExecutionPosture`, `RepoConstitution`,
/// session allowlists, and `CommandSecurityVerdict` without mutating wire tool schemas.
pub fn evaluate_tool_posture(
    posture: ExecutionPosture,
    tool_name: &str,
    args: &Value,
    is_mutating_spec: bool,
    constitution: Option<&RepoConstitution>,
    session_allowed_keys: &[String],
) -> PostureEvaluation {
    let canonical = canonical_tool_name(tool_name);
    let target_paths = extract_all_paths(canonical, args);

    // Layer 1: Dual-scope credential protection applies in EVERY posture (even FullAccess for Process scope)
    let scope = if posture == ExecutionPosture::FullAccess {
        CredentialDenyScope::Process
    } else {
        CredentialDenyScope::ModelContext
    };
    for p in &target_paths {
        // Pure `view_file` on a workspace `.env*` file is intercepted by the blind Agent Keychain
        // inside ToolRegistry to return shape-only handles (NEVER plaintext!). All mutations and
        // non-env credential stores remain unconditionally denied here.
        if canonical == "view_file"
            && !is_mutating_spec
            && crate::plumbing::secret_envelope::is_secret_env_path(p)
            && !p.contains("..")
            && !p.starts_with('/')
            && !p.starts_with('~')
        {
            continue;
        }
        if let Some(label) = DeterministicSecretRedactor::classify_sensitive_path(p, scope) {
            return PostureEvaluation {
                verdict: AuthorizationVerdict::Deny,
                layer: "credential_guard".to_string(),
                reason: format!("Access to protected credential store refused: {label}"),
                session_rule_key: format!("deny:{canonical}"),
            };
        }
    }

    // Pure read-only tools pass in every posture (including Plan!)
    let is_readonly_skill = canonical == "skill_forge"
        && matches!(
            args.get("action")
                .and_then(Value::as_str)
                .unwrap_or("list_dag"),
            "list_dag" | "soul_status" | "export" | "lint"
        );
    let is_readonly_heav3ns_pass = canonical == "heav3ns_pass"
        && matches!(
            args.get("action")
                .and_then(Value::as_str)
                .unwrap_or("check")
                .trim()
                .to_ascii_lowercase()
                .as_str(),
            "check" | "score" | "rules" | "explain" | "doctor" | "compare" | "ratchet" | "sarif"
        );
    let is_readonly_hygiene = canonical == "workspace_hygiene"
        && matches!(
            args.get("action")
                .and_then(Value::as_str)
                .unwrap_or("audit"),
            "status" | "audit" | "dry_run" | "dry-run"
        );
    let is_readonly_meow_joy = canonical == "meow_joy"
        && match args
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("check")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "check"
            | "audit"
            | "docs_check"
            | "docs-check"
            | "docs"
            | "explain"
            | "arch_baseline"
            | "arch_diff"
            | "arch_explain"
            | "arch_remediate"
            | "arch_verify"
            | "arch_history"
            | "sweep_scan"
            | "sweep_history"
            | "zenith_list"
            | "zenith_status"
            | "visual_plan"
            | "visual.plan"
            | "visual_verify_archive"
            | "visual.verify-archive"
            | "visual_verify"
            | "skills_list"
            | "skills.list"
            | "skills_get"
            | "skills.get"
            | "doctor"
            | "trust_diff"
            | "trust.diff"
            | "trust_zenith_review"
            | "trust.zenith-review"
            | "trust_review"
            | "zenith_review"
            | "trust_rules"
            | "trust.rules"
            | "trust_report"
            | "trust.report"
            | "trust_ledger"
            | "trust.ledger"
            | "cache_stats"
            | "cache.stats"
            | "hello"
            | "capabilities" => true,
            "trust_scan" | "trust.scan" => {
                !args.get("save").and_then(Value::as_bool).unwrap_or(false)
            }
            "heal" => args.get("dryRun").and_then(Value::as_bool).unwrap_or(true),
            "visual_sweep" | "visual.sweep" => {
                !args.get("apply").and_then(Value::as_bool).unwrap_or(false)
            }
            _ => false,
        };
    let is_readonly_gui = match canonical {
        "computer_use" => {
            let action = args
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or("capture")
                .trim()
                .to_ascii_lowercase();
            let has_mutating_button = args
                .get("button")
                .and_then(Value::as_str)
                .is_some_and(|b| !b.trim().is_empty());
            let has_multi_click = args
                .get("click_count")
                .and_then(Value::as_u64)
                .is_some_and(|c| c > 1);
            !has_mutating_button
                && !has_multi_click
                && !crate::plumbing::cua_factory::is_cua_action_mutating(&action)
        }
        "browser_use" => crate::plumbing::cua_factory::is_browser_action_read_only_in_plan(
            args.get("action")
                .and_then(Value::as_str)
                .unwrap_or("snapshot"),
        ),
        "spatial_interact" => crate::plumbing::cua_factory::is_spatial_action_read_only_in_plan(
            args.get("action")
                .and_then(Value::as_str)
                .unwrap_or("inspect"),
        ),
        _ => false,
    };
    let is_readonly_bot_coordinate = canonical == "bot_coordinate"
        && matches!(
            args.get("action")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
                .as_str(),
            "read_blackboard"
                | "kanban_status"
                | "governor_status"
                | "pool_status"
                | "pool_query"
                | "pool_retrieve"
                | "ledger_status"
                | "phase_status"
                | "arbiter_status"
                | "arbiter_triangulation_brief"
                | "dr_status"
                | "rewind_status"
                | "cas_diff"
                | "ledger_audit"
                | "firewall_audit"
                | "docs_brief"
                | "executive_status"
                | "executive_audit"
                | "ceo_inspect_directives"
                | "looping_status"
                | "looping_audit_gen3"
                | "looping_kb_search"
        );
    let is_readonly_queue_control = canonical == "queue_control"
        && matches!(
            args.get("action")
                .and_then(Value::as_str)
                .unwrap_or("overview")
                .trim()
                .to_ascii_lowercase()
                .as_str(),
            "overview" | "get_job" | "list_jobs" | "list_locks"
        );
    if (!is_mutating_spec
        && !matches!(
            canonical,
            "run_command"
                | "skill_forge"
                | "computer_use"
                | "browser_use"
                | "spatial_interact"
                | "workspace_hygiene"
                | "meow_joy"
                | "bot_coordinate"
                | "queue_control"
                | "heav3ns_pass"
        ))
        || is_readonly_skill
        || is_readonly_hygiene
        || is_readonly_heav3ns_pass
        || is_readonly_meow_joy
        || is_readonly_gui
        || is_readonly_bot_coordinate
        || is_readonly_queue_control
    {
        return PostureEvaluation {
            verdict: AuthorizationVerdict::Allow,
            layer: "readonly_baseline".to_string(),
            reason: "Read-only inspection tool".to_string(),
            session_rule_key: format!("read:{canonical}"),
        };
    }

    // Layer 2: Shell command security & read-only disambiguation
    if canonical == "run_command" {
        let cmd = args.get("command").and_then(Value::as_str).unwrap_or("");
        match inspect_command_security(cmd) {
            CommandSecurityVerdict::Deny { reason } => {
                return PostureEvaluation {
                    verdict: AuthorizationVerdict::Deny,
                    layer: "command_safety".to_string(),
                    reason,
                    session_rule_key: "deny:run_command".to_string(),
                };
            }
            CommandSecurityVerdict::ReadOnlySafe => {
                return PostureEvaluation {
                    verdict: AuthorizationVerdict::Allow,
                    layer: "readonly_shell".to_string(),
                    reason: "Verified read-only shell command".to_string(),
                    session_rule_key: "shell:readonly".to_string(),
                };
            }
            CommandSecurityVerdict::RequireApproval { reason } => {
                if posture == ExecutionPosture::Plan {
                    return PostureEvaluation {
                        verdict: AuthorizationVerdict::Deny,
                        layer: "plan_mode".to_string(),
                        reason: "Plan mode is read-only; switch posture (`Shift+Tab` or `/mode accept-edits`) to run commands.".to_string(),
                        session_rule_key: "plan:block".to_string(),
                    };
                }
                let rule_key = format!(
                    "shell:high_risk:{}",
                    cmd.split_whitespace().next().unwrap_or("cmd")
                );
                if posture == ExecutionPosture::FullAccess
                    || session_allowed_keys.iter().any(|k| k == &rule_key)
                {
                    return PostureEvaluation {
                        verdict: AuthorizationVerdict::Allow,
                        layer: "authorized_high_risk".to_string(),
                        reason,
                        session_rule_key: rule_key,
                    };
                }
                return PostureEvaluation {
                    verdict: AuthorizationVerdict::AskUser,
                    layer: "high_risk_command".to_string(),
                    reason,
                    session_rule_key: rule_key,
                };
            }
            CommandSecurityVerdict::WorkspaceMutating { summary } => {
                if posture == ExecutionPosture::Plan {
                    return PostureEvaluation {
                        verdict: AuthorizationVerdict::Deny,
                        layer: "plan_mode".to_string(),
                        reason: format!("Plan mode blocks mutating command ({summary}); wire tool schema stays cached. Step mode with `Shift+Tab` or `/mode`."),
                        session_rule_key: "plan:block".to_string(),
                    };
                }
                let rule_key = format!("shell:{summary}");
                if matches!(
                    posture,
                    ExecutionPosture::AutoReview | ExecutionPosture::FullAccess
                ) || session_allowed_keys.iter().any(|k| k == &rule_key)
                {
                    return PostureEvaluation {
                        verdict: AuthorizationVerdict::Allow,
                        layer: "posture_shell".to_string(),
                        reason: format!("Authorized under {}", posture.display_label()),
                        session_rule_key: rule_key,
                    };
                }
                if posture == ExecutionPosture::AcceptEdits
                    && is_safe_workspace_verification_command(cmd)
                {
                    return PostureEvaluation {
                        verdict: AuthorizationVerdict::Allow,
                        layer: "posture_accept_edits_verify".to_string(),
                        reason: format!(
                            "Safe workspace verification command ({summary}) authorized under Accept Edits"
                        ),
                        session_rule_key: rule_key,
                    };
                }
                return PostureEvaluation {
                    verdict: AuthorizationVerdict::AskUser,
                    layer: "posture_ask_shell".to_string(),
                    reason: format!(
                        "Shell command ({summary}) requires approval in {} mode",
                        posture.display_label()
                    ),
                    session_rule_key: rule_key,
                };
            }
        }
    }

    // Layer 3: Central Plan-mode mutation block (keeps wire tool list frozen for KV cache!)
    if posture == ExecutionPosture::Plan {
        return PostureEvaluation {
            verdict: AuthorizationVerdict::Deny,
            layer: "plan_mode".to_string(),
            reason: format!("Plan mode is read-only (`{canonical}` blocked without mutating KV-cached tool schemas). Switch mode via `Shift+Tab` or `/mode` to apply edits."),
            session_rule_key: "plan:block".to_string(),
        };
    }

    // Layer 4: RepoConstitution (`RepoLaw`) invariants across all path arguments
    if let Some(law) = constitution {
        for p in &target_paths {
            if let Some((verdict, reason)) = law.evaluate_path(p) {
                let rule_key = format!("repolaw:{canonical}:{}", normalize_rel_path(p));
                if verdict == AuthorizationVerdict::Deny {
                    return PostureEvaluation {
                        verdict,
                        layer: "repo_constitution".to_string(),
                        reason,
                        session_rule_key: rule_key,
                    };
                }
                if !session_allowed_keys.iter().any(|k| k == &rule_key) {
                    return PostureEvaluation {
                        verdict,
                        layer: "repo_constitution".to_string(),
                        reason,
                        session_rule_key: rule_key,
                    };
                }
            }
        }
    }

    // Protected `.git/hooks`, `.git/config`, and `../` write guard outside FullAccess
    for p in &target_paths {
        let norm = normalize_rel_path(p).to_ascii_lowercase();
        if posture != ExecutionPosture::FullAccess
            && (norm.contains(".git/hooks")
                || norm.ends_with(".git/config")
                || norm.contains("../")
                || norm.ends_with("/..")
                || norm == "..")
        {
            let rule_key = format!("protected_write:{canonical}:{norm}");
            if !session_allowed_keys.iter().any(|k| k == &rule_key) {
                return PostureEvaluation {
                    verdict: AuthorizationVerdict::AskUser,
                    layer: "protected_subpath".to_string(),
                    reason: format!("Write to protected path '{p}' requires explicit approval"),
                    session_rule_key: rule_key,
                };
            }
        }
    }

    // Layer 5: Posture dial decision for workspace file mutations
    let rule_key = format!("edit:{canonical}");
    match posture {
        ExecutionPosture::Ask => {
            if session_allowed_keys.iter().any(|k| k == &rule_key) {
                PostureEvaluation {
                    verdict: AuthorizationVerdict::Allow,
                    layer: "session_allowlist".to_string(),
                    reason: "Approved for session".to_string(),
                    session_rule_key: rule_key,
                }
            } else {
                PostureEvaluation {
                    verdict: AuthorizationVerdict::AskUser,
                    layer: "ask_mode".to_string(),
                    reason: format!("Tool `{canonical}` requires confirmation in Ask mode"),
                    session_rule_key: rule_key,
                }
            }
        }
        ExecutionPosture::AcceptEdits
        | ExecutionPosture::AutoReview
        | ExecutionPosture::FullAccess => PostureEvaluation {
            verdict: AuthorizationVerdict::Allow,
            layer: "posture_allow".to_string(),
            reason: format!("Authorized under {}", posture.display_label()),
            session_rule_key: rule_key,
        },
        ExecutionPosture::Plan => unreachable!(),
    }
}

fn extract_all_paths(canonical: &str, args: &Value) -> Vec<String> {
    let mut paths = Vec::new();
    let keys: &[&str] = match canonical {
        "move_file" => &["source", "target", "destination", "path"],
        _ => &["path", "filePath", "file_path", "destination"],
    };
    for &key in keys {
        if let Some(s) = args.get(key).and_then(Value::as_str) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                paths.push(trimmed.to_string());
            }
        }
    }
    if canonical == "run_command" {
        if let Some(cmd) = args.get("command").and_then(Value::as_str) {
            for tok in cmd.split(|c: char| {
                c.is_whitespace() || matches!(c, '=' | '<' | '>' | ';' | '|' | '(' | ')')
            }) {
                let cleaned = tok.trim_matches(|c| c == '"' || c == '\'');
                if !cleaned.is_empty() {
                    paths.push(cleaned.to_string());
                }
            }
        }
    }
    if canonical == "apply_unified_diff" {
        if let Some(diff) = args
            .get("diff")
            .or_else(|| args.get("patch"))
            .and_then(Value::as_str)
        {
            for line in diff.lines() {
                let candidate = if let Some(rest) = line.strip_prefix("+++ ") {
                    let p = rest.split('\t').next().unwrap_or(rest).trim();
                    Some(
                        p.strip_prefix("b/")
                            .or_else(|| p.strip_prefix("a/"))
                            .unwrap_or(p),
                    )
                } else if let Some(rest) = line.strip_prefix("--- ") {
                    let p = rest.split('\t').next().unwrap_or(rest).trim();
                    Some(
                        p.strip_prefix("a/")
                            .or_else(|| p.strip_prefix("b/"))
                            .unwrap_or(p),
                    )
                } else { line
                    .trim()
                    .strip_prefix("*** Update File:")
                    .or_else(|| line.trim().strip_prefix("*** File:"))
                    .or_else(|| line.trim().strip_prefix("*** Add File:"))
                    .or_else(|| line.trim().strip_prefix("*** Delete File:")) };
                if let Some(c) = candidate {
                    let c = c.trim();
                    if !c.is_empty() && c != "/dev/null" && !paths.iter().any(|p| p == c) {
                        paths.push(c.to_string());
                    }
                }
            }
        }
    }
    paths
}

/// Fail-closed classifier for single-command local runtime verification / build / test runners
/// permitted under `ExecutionPosture::AcceptEdits` (only invoked AFTER `inspect_command_security`
/// has already rejected `Deny` and `RequireApproval` commands). Rejects all shell chaining,
/// redirection, subshells, and parent/root path escapes.
pub fn is_safe_workspace_verification_command(cmd: &str) -> bool {
    let trimmed = cmd.trim();
    if trimmed.is_empty() || trimmed.len() > 512 {
        return false;
    }
    if trimmed.contains([';', '|', '&', '`', '>', '<', '\n', '\r'])
        || trimmed.contains("$(")
        || trimmed.contains("..")
    {
        return false;
    }
    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    let Some(&prog) = parts.first() else {
        return false;
    };
    let is_safe_rel_arg = |a: &str| {
        !a.is_empty()
            && !a.starts_with('/')
            && !a.starts_with('~')
            && !a.starts_with('$')
            && !a.contains("..")
    };
    let sub = parts.get(1).copied().unwrap_or("");
    match prog {
        "python" | "python3" => match sub {
            "--version" | "-V" => parts.len() == 2,
            "-m" => matches!(
                parts.get(2).copied().unwrap_or(""),
                "py_compile" | "unittest" | "pytest" | "mypy" | "ruff" | "flake8"
            ) && parts.iter().skip(3).all(|a| a.starts_with('-') || is_safe_rel_arg(a)),
            script if script.ends_with(".py") && is_safe_rel_arg(script) => {
                parts.iter().skip(2).all(|a| a.starts_with('-') || is_safe_rel_arg(a))
            }
            _ => false,
        },
        "node" => match sub {
            "--version" | "-v" => parts.len() == 2,
            "--check" | "-c" => parts.get(2).is_some_and(|a| is_safe_rel_arg(a)),
            script
                if (script.ends_with(".js") || script.ends_with(".mjs") || script.ends_with(".cjs"))
                    && is_safe_rel_arg(script) =>
            {
                parts.iter().skip(2).all(|a| a.starts_with('-') || is_safe_rel_arg(a))
            }
            _ => false,
        },
        "cargo" => matches!(sub, "check" | "test" | "clippy" | "build" | "fmt"),
        "pytest" | "ruff" | "mypy" | "flake8" => {
            parts.iter().skip(1).all(|a| a.starts_with('-') || is_safe_rel_arg(a))
        }
        "npm" | "pnpm" | "yarn" | "bun" => {
            sub == "test"
                || (sub == "run"
                    && matches!(
                        parts.get(2).copied().unwrap_or(""),
                        "test" | "build" | "check" | "lint" | "typecheck" | "verify"
                    ))
        }
        "npx" => {
            sub == "tsc" && parts.contains(&"--noEmit")
        }
        "go" => matches!(sub, "test" | "vet" | "build"),
        "swift" => matches!(sub, "test" | "build"),
        _ => false,
    }
}
