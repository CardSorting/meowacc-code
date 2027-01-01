// [LAYER: UI]
//! CLI command handler for `meow-joy visual` (`plan`, `render`, `sweep`, `verify-archive`).
//! Hard Invariant: Zero imports from `infrastructure`; delegates strictly through `crate::` facade.

use crate::domain::visual_docs::VisualTheme;
use crate::ui::cli_args::{SkillsCommand, VisualCommand};
use crate::ui::doctor_cli::emit_cli_error;
use crate::ui::formatters::{
    format_archive_verify_text, format_visual_plan_text, format_visual_render_text,
    format_visual_sweep_text,
};
use crate::ui::trust_formatters::format_skill_deploy_text;
use serde::Serialize;
use std::path::PathBuf;
use std::process::ExitCode;

pub fn handle_skills_command(action: SkillsCommand) -> ExitCode {
    match action {
        SkillsCommand::List { json } => run_skills_list(json),
        SkillsCommand::Show {
            name,
            references,
            json,
        } => run_skills_show(&name, references, json),
        SkillsCommand::Deploy {
            name,
            target,
            scaffold,
            force,
            json,
        } => match crate::skills_deploy(&target, &[name], scaffold, force) {
            Ok(rep) => {
                emit_output(&rep, json, format_skill_deploy_text);
                ExitCode::SUCCESS
            }
            Err(e) => {
                emit_cli_error(&e);
                ExitCode::from(2)
            }
        },
    }
}

fn run_skills_list(json: bool) -> ExitCode {
    let skills = crate::skills_list();
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&skills).unwrap_or_else(|_| "[]".into())
        );
    } else {
        for s in &skills {
            println!("{} ({}) — {}", s.name, s.version, s.summary);
        }
    }
    ExitCode::SUCCESS
}

fn run_skills_show(name: &str, references: bool, json: bool) -> ExitCode {
    let Some(doc) = crate::skill_get(name, references) else {
        emit_cli_error(&format!(
            "unknown skill `{name}` (available: trust-integrity, visual-docs, dogfood-qa, zenith-long-horizon, pressure-cooker)"
        ));
        return ExitCode::from(2);
    };
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&doc).unwrap_or_else(|_| "{}".into())
        );
    } else {
        print!("{}", doc.content);
        for r in &doc.references {
            println!("\n---\n# Reference: {}\n\n{}", r.name, r.content);
        }
    }
    ExitCode::SUCCESS
}

pub fn handle_visual_command(action: VisualCommand) -> ExitCode {
    match action {
        VisualCommand::Plan {
            target,
            config,
            json,
        } => run_plan(&target, config, json),
        VisualCommand::Render {
            spec,
            target,
            out,
            theme,
            version,
            guide,
            json,
        } => run_render(spec, &target, out, &theme, version, guide, json),
        VisualCommand::Sweep {
            target,
            archive_dir,
            apply,
            include_orphans,
            reason,
            json,
        } => run_sweep(&target, archive_dir, apply, include_orphans, &reason, json),
        VisualCommand::VerifyArchive {
            target,
            archive_dir,
            json,
        } => run_verify_archive(&target, archive_dir, json),
    }
}

fn emit_output<T: Serialize>(value: &T, json: bool, format_text: impl FnOnce(&T) -> String) {
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(value).unwrap_or_else(|_| "{}".into())
        );
    } else {
        print!("{}", format_text(value));
    }
}

fn run_plan(target: &str, config: Option<PathBuf>, json: bool) -> ExitCode {
    match crate::visual_plan(target, config.as_deref()) {
        Ok(plan) => {
            emit_output(&plan, json, format_visual_plan_text);
            ExitCode::SUCCESS
        }
        Err(e) => {
            emit_cli_error(&e);
            ExitCode::from(2)
        }
    }
}

fn run_render(
    spec: Option<PathBuf>,
    target: &str,
    out: PathBuf,
    theme: &str,
    version: Option<String>,
    guide: bool,
    json: bool,
) -> ExitCode {
    let Some(parsed_theme) = VisualTheme::from_str_name(theme) else {
        emit_cli_error(&format!("invalid --theme `{theme}` (expected dark|light)"));
        return ExitCode::from(2);
    };
    let specs_res = match spec {
        Some(path) => crate::visual_load_specs(&path),
        None => crate::visual_plan(target, None)
            .map(|p| p.plates.into_iter().map(|pl| pl.spec).collect()),
    };
    match specs_res.and_then(|s| {
        crate::visual_render_versioned(&s, &out, parsed_theme, guide, version.as_deref())
    }) {
        Ok(rep) => {
            emit_output(&rep, json, format_visual_render_text);
            ExitCode::SUCCESS
        }
        Err(e) => {
            emit_cli_error(&e);
            ExitCode::from(2)
        }
    }
}

fn run_sweep(
    target: &str,
    archive_dir: Option<PathBuf>,
    apply: bool,
    include_orphans: bool,
    reason: &str,
    json: bool,
) -> ExitCode {
    match crate::visual_sweep(
        target,
        archive_dir.as_deref(),
        apply,
        include_orphans,
        reason,
    ) {
        Ok(rep) => {
            emit_output(&rep, json, format_visual_sweep_text);
            ExitCode::SUCCESS
        }
        Err(e) => {
            emit_cli_error(&e);
            ExitCode::from(2)
        }
    }
}

fn run_verify_archive(target: &str, archive_dir: Option<PathBuf>, json: bool) -> ExitCode {
    match crate::visual_verify_archive(target, archive_dir.as_deref()) {
        Ok(rep) => {
            emit_output(&rep, json, format_archive_verify_text);
            if rep.passed {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(e) => {
            emit_cli_error(&e);
            ExitCode::from(2)
        }
    }
}
