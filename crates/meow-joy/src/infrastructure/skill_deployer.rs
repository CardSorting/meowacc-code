// [LAYER: INFRASTRUCTURE]
//! Safe, path-traversal-guarded deployer for bundled `MEOW-JOY` agent skills and
//! TRUST & INTEGRITY engagement scaffolds into any target repository.
//! Preserves existing target files by default unless `force == true`.

use crate::domain::interfaces::ISkillDeployer;
use crate::domain::trust_models::SkillDeployReport;
use crate::infrastructure::workspace_fs::{
    atomic_write_file_raw, canonicalize_best_effort_checked,
};
use crate::plumbing::bundled_skills::{get_bundled_skill, list_bundled_skills};
use std::fs;
use std::path::{Component, Path};

#[derive(Debug, Default, Clone)]
pub struct FsSkillDeployer;

impl FsSkillDeployer {
    pub fn new() -> Self {
        Self
    }
}

fn validate_safe_rel(rel: &str) -> Result<(), String> {
    let p = Path::new(rel);
    if p.is_absolute() {
        return Err(format!("Refusing absolute deploy path `{rel}`"));
    }
    for c in p.components() {
        if matches!(
            c,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        ) {
            return Err(format!("Refusing path traversal in deploy path `{rel}`"));
        }
    }
    Ok(())
}

fn write_if_allowed(
    root: &Path,
    rel: &str,
    content: &str,
    executable: bool,
    force: bool,
    written: &mut Vec<String>,
    skipped: &mut Vec<String>,
) -> Result<(), String> {
    validate_safe_rel(rel)?;
    let full = root.join(rel);
    // Refuse pre-existing symlinks or parent symlink escapes even when `--force` is set!
    if let Ok(meta) = fs::symlink_metadata(&full) {
        if meta.file_type().is_symlink() {
            return Err(format!("Refusing to deploy over symlink `{rel}`"));
        }
        if !force {
            skipped.push(rel.to_string());
            return Ok(());
        }
    }
    let resolved = canonicalize_best_effort_checked(&full)?;
    if !resolved.starts_with(root) {
        return Err(format!(
            "Refusing to deploy `{rel}`: resolved path escapes target root"
        ));
    }
    atomic_write_file_raw(&full, content.as_bytes())?;
    #[cfg(unix)]
    if executable {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&full, fs::Permissions::from_mode(0o755));
    }
    let _ = executable;
    written.push(rel.to_string());
    Ok(())
}

fn deploy_single_skill(
    canon: &Path,
    name: &str,
    force: bool,
    written: &mut Vec<String>,
    skipped: &mut Vec<String>,
) -> Result<String, String> {
    let doc = get_bundled_skill(name, true).ok_or_else(|| {
        format!(
            "Unknown bundled skill `{name}` (available: trust-integrity, visual-docs, dogfood-qa, zenith-long-horizon, pressure-cooker, all)"
        )
    })?;
    let skill_base = format!(".agents/skills/{}", doc.name);
    write_if_allowed(
        canon,
        &format!("{skill_base}/SKILL.md"),
        &doc.content,
        false,
        force,
        written,
        skipped,
    )?;
    for r in &doc.references {
        let rel_sub = if r.relative_path.is_empty() {
            format!("references/{}", r.name)
        } else {
            r.relative_path.clone()
        };
        write_if_allowed(
            canon,
            &format!("{skill_base}/{rel_sub}"),
            &r.content,
            r.executable,
            force,
            written,
            skipped,
        )?;
    }
    Ok(doc.name)
}

fn deploy_engagement_scaffold(
    canon: &Path,
    force: bool,
    written: &mut Vec<String>,
    skipped: &mut Vec<String>,
) -> Result<(), String> {
    for (rel, body) in [
        (
            ".agents/trust-integrity-engagement/ENGAGEMENT_CHARTER.md",
            SCAFFOLD_CHARTER,
        ),
        (
            ".agents/trust-integrity-engagement/DELEGATION_HANDOFF.md",
            SCAFFOLD_HANDOFF,
        ),
        (
            ".agents/trust-integrity-engagement/trust-ci-snippet.yml",
            SCAFFOLD_CI_SNIPPET,
        ),
    ] {
        write_if_allowed(canon, rel, body, false, force, written, skipped)?;
    }
    Ok(())
}

fn deploy_pressure_scaffold(
    canon: &Path,
    force: bool,
    written: &mut Vec<String>,
    skipped: &mut Vec<String>,
) -> Result<(), String> {
    for (rel, body) in [
        (
            ".agents/pressure-cooker-engagement/PRESSURE_CHARTER.md",
            SCAFFOLD_PRESSURE_CHARTER,
        ),
        (
            ".agents/pressure-cooker-engagement/TRIBUNAL_WORKSHEET.md",
            SCAFFOLD_PRESSURE_TRIBUNAL,
        ),
    ] {
        write_if_allowed(canon, rel, body, false, force, written, skipped)?;
    }
    Ok(())
}

impl ISkillDeployer for FsSkillDeployer {
    fn deploy_skills(
        &self,
        target_dir: &str,
        skill_names: &[String],
        include_scaffold: bool,
        force: bool,
    ) -> Result<SkillDeployReport, String> {
        let root = Path::new(target_dir);
        if !root.exists() {
            return Err(format!("Target directory does not exist: {target_dir}"));
        }
        if !root.is_dir() {
            return Err(format!("Target path is not a directory: {target_dir}"));
        }
        let canon = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let resolved_names: Vec<String> = if skill_names.is_empty()
            || skill_names.iter().any(|n| n.eq_ignore_ascii_case("all"))
        {
            list_bundled_skills().into_iter().map(|s| s.name).collect()
        } else {
            skill_names.to_vec()
        };

        let mut deployed_skills = Vec::new();
        let mut written_files = Vec::new();
        let mut skipped_existing_files = Vec::new();
        for name in &resolved_names {
            deployed_skills.push(deploy_single_skill(
                &canon,
                name,
                force,
                &mut written_files,
                &mut skipped_existing_files,
            )?);
        }
        if include_scaffold {
            let has_pressure = deployed_skills.iter().any(|s| s == "pressure-cooker");
            let has_trust = deployed_skills.iter().any(|s| s == "trust-integrity");
            if has_trust || !has_pressure {
                deploy_engagement_scaffold(
                    &canon,
                    force,
                    &mut written_files,
                    &mut skipped_existing_files,
                )?;
            }
            if has_pressure {
                deploy_pressure_scaffold(
                    &canon,
                    force,
                    &mut written_files,
                    &mut skipped_existing_files,
                )?;
            }
        }

        Ok(SkillDeployReport {
            target_dir: canon.to_string_lossy().to_string(),
            deployed_skills,
            written_files,
            skipped_existing_files,
            scaffold_created: include_scaffold,
        })
    }
}

const SCAFFOLD_CHARTER: &str = r#"# TRUST & INTEGRITY — Engagement Charter

- **Authorized Scope**: `<repository / branch / components>`
- **Out of Scope / Prohibited**: `<production databases, live destructive testing, external hosts>`
- **Commission Mode**: `full-audit | red-team | harden | deep-review | verify | supply-chain | resilience`
- **Decision Owner**: `<owner>`
- **Independent Verifier**: `<verifier-id (must differ from implementer for Level 4+)>`
- **Stopping Condition**: `<explicit evidence threshold & stop criteria>`

## Quick Execution Commands

```bash
meow-joy trust scan . --mode full-audit --save
meow-joy trust ledger .
meow-joy trust report . --audience engineering
```
"#;

const SCAFFOLD_HANDOFF: &str = r#"# Multi-Agent Delegation Handoff Record

Use this contract whenever delegating discovery, hardening, or independent verification to a subagent:

- **Subagent Role / ID**: `<role>`
- **Authorized Scope**: `<read-only | writable paths>`
- **Objective & Stopping Condition**: `<objective>`
- **Task State**: `Completed | Partial | Blocked`
- **Classified Evidence**:
  - `[Observed]` `<item>`
  - `[Demonstrated]` `<item>`
- **Actions Completed**: `<files / commands>`
- **Outstanding Work & Unknowns**: `<gaps / escalations>`
"#;

const SCAFFOLD_CI_SNIPPET: &str = r#"# Reference CI job for continuous TRUST & INTEGRITY assurance (copy into .github/workflows/)
# Pin actions to full 40-char commit SHAs per SEC-401.
name: trust-integrity-assurance
on:
  pull_request:
  push:
    branches: [main]

jobs:
  trust-scan:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@11bd71901bbe5b1630ceea73d27597364c9af683 # v4.2.2
      - name: Run MEOW-JOY Trust & Integrity Scan
        run: |
          meow-joy trust scan . --mode full-audit --format sarif > trust-results.sarif
          meow-joy trust report . --audience executive --out trust-executive.md
"#;

const SCAFFOLD_PRESSURE_CHARTER: &str = r#"# PRESSURE-COOKER — Adversarial Examination Charter

- **Invocation**: `MAJO: DOWNWARD PRESSURE`
- **Pressure Level**: `Level 4 — Downward Aura Collapse` (1=Inspection, 2=Adversarial, 3=Maximum Pressure, 4=Downward Aura Collapse)
- **Authorized Scope**: `<repository / branch / components>`
- **Permission Boundary**: `Pressure increases scrutiny, NOT permission. Destructive tests, production mutations, and external access require explicit authorization.`
- **Implementer Agent**: `<implementer-id>`
- **Independent Verifier**: `<verifier-id (MUST differ from implementer — Principle 5)>`
- **Meta-Reviewer**: `<meta-reviewer-id (MUST differ from reviewer/auditor — Stage 7)>`

## Quick Execution Commands

```bash
meow-joy pressure invoke . --level 4 --id pc-001
meow-joy pressure gate pc-001
meow-joy pressure dossier pc-001 --out pressure-dossier.md
```
"#;

const SCAFFOLD_PRESSURE_TRIBUNAL: &str = r#"# Downward Pressure Tribunal Worksheet (Stage 4)

Record substantive technical challenges (never theatrical roleplay) across all 9 perspectives:

1. **Principal Systems Architect** — Complexity, boundaries, unjustified abstractions
2. **Security Executioner** — Trust boundaries, unauthorized operations, isolation failures
3. **Distributed Systems Saboteur** — Concurrency, state races, partitions, partial failure
4. **Reliability Engineer** — Recovery paths, retry storms, deadlocks, resource exhaustion
5. **Performance Executioner** — Benchmark validity, contamination, resource assumptions
6. **Hostile Enterprise Evaluator** — Unsupported operational/product claims, auditability
7. **Evidence Auditor** — Provenance gaps, silent E-level promotion, unsupported conclusions
8. **Hostile Principal Investigator** — Core problem framing and methodological assumptions
9. **Meta-Reviewer** — Blind spots, conformity, and independence of the preceding review
"#;
