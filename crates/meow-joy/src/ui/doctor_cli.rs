// [LAYER: UI]
//! Presentation formatters, unified secret-redacted stderr helper, and CLI handlers
//! for `meow-joy doctor` and one-command `meow-joy init`.
//! Hard Invariant: Zero imports from `infrastructure`; delegates strictly through `crate::` facade.

use crate::domain::doctor_models::{WorkspaceDoctorReport, WorkspaceInitReport};
use crate::plumbing::secret_redactor::DeterministicSecretRedactor;

/// Prints a secret-redacted CLI error message to stderr (`[meow-joy] error: ...`).
/// Guarantees zero accidental token/credential leakage across all CLI subcommands.
pub fn emit_cli_error(msg: &str) {
    eprintln!(
        "[meow-joy] error: {}",
        DeterministicSecretRedactor::redact(msg)
    );
}

pub fn format_workspace_doctor_text(rep: &WorkspaceDoctorReport) -> String {
    let mut out = format!(
        "MEOW-JOY v{} — Workspace Doctor ({})\nVerdict: {} | Pillars: {} pass, {} warn, {} fail | {:.1}ms\n\n",
        rep.engine_version,
        rep.root_dir,
        rep.verdict,
        rep.pass_count,
        rep.warn_count,
        rep.fail_count,
        rep.duration_ms
    );
    for p in &rep.pillars {
        out.push_str(&format!(
            "  [{:<4}] {:<28} — {}\n",
            p.status, p.name, p.summary
        ));
    }
    if !rep.next_actions.is_empty() {
        out.push_str("\nNext Recommended Actions:\n");
        for (idx, act) in rep.next_actions.iter().enumerate() {
            out.push_str(&format!("  {}. {}\n", idx + 1, act));
        }
    }
    out.push_str(&format!("\nQualification: {}\n", rep.qualification_note));
    out
}

pub fn format_workspace_init_text(rep: &WorkspaceInitReport) -> String {
    let mut out = format!(
        "MEOW-JOY Init — {}\nDeployed skills: [{}] (+{} written, {} preserved) | Scaffold: {} | {:.1}ms\n",
        rep.target_dir,
        rep.skills_deploy.deployed_skills.join(", "),
        rep.skills_deploy.written_files.len(),
        rep.skills_deploy.skipped_existing_files.len(),
        if rep.skills_deploy.scaffold_created {
            "yes"
        } else {
            "no"
        },
        rep.duration_ms
    );
    if let Some(ref b) = rep.arch_baseline_id {
        out.push_str(&format!("Arch Baseline:  {b} (saved externally)\n"));
    }
    if let (Some(e), Some(m)) = (&rep.trust_engagement_id, &rep.trust_merkle_root) {
        out.push_str(&format!(
            "Trust Ledger:   {e} (Merkle {} — tamper-evident BLAKE3 chain saved externally)\n",
            &m[..16.min(m.len())]
        ));
    }
    for w in &rep.warnings {
        out.push_str(&format!("  [warn] {w}\n"));
    }
    out.push('\n');
    out.push_str(&format_workspace_doctor_text(&rep.doctor));
    out
}

#[cfg(feature = "cli")]
pub fn handle_doctor_command(
    target: &str,
    strict: bool,
    json: bool,
    state_dir: Option<std::path::PathBuf>,
    cache_dir: Option<std::path::PathBuf>,
    use_cache: bool,
) -> std::process::ExitCode {
    use std::process::ExitCode;
    match crate::workspace_doctor(target, state_dir, cache_dir, use_cache) {
        Ok(rep) => {
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&rep).unwrap_or_else(|_| "{}".into())
                );
            } else {
                print!("{}", format_workspace_doctor_text(&rep));
            }
            if rep.fail_count > 0 || (strict && rep.warn_count > 0) {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(e) => {
            emit_cli_error(&e);
            ExitCode::from(2)
        }
    }
}

#[cfg(feature = "cli")]
pub fn handle_init_command(
    target: &str,
    no_scaffold: bool,
    force: bool,
    json: bool,
    state_dir: Option<std::path::PathBuf>,
    cache_dir: Option<std::path::PathBuf>,
    use_cache: bool,
) -> std::process::ExitCode {
    use std::process::ExitCode;
    match crate::workspace_init(target, !no_scaffold, force, state_dir, cache_dir, use_cache) {
        Ok(rep) => {
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&rep).unwrap_or_else(|_| "{}".into())
                );
            } else {
                print!("{}", format_workspace_init_text(&rep));
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            emit_cli_error(&e);
            ExitCode::from(2)
        }
    }
}
