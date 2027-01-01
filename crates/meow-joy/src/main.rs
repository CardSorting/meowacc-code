// [LAYER: UI]
#![forbid(unsafe_code)]
//! Standalone CLI composition root for `meow-joy`.
//! Exit codes: 0 = pass/clean, 1 = blocking violations / runtime error, 2 = usage error.

use clap::Parser;
use meow_joy::domain::hygiene_models::{HygieneSchedulePolicy, HygieneSweepMode};
use meow_joy::domain::models::{AuditOptions, Theme, ZenithPolicy};
use meow_joy::ui::arch_formatters::{
    format_arch_baseline_text, format_arch_diff_text, format_arch_explain_text,
    format_arch_proposals_text,
};
use meow_joy::ui::cli_args::{
    ArchCommand, Cli, Commands, HygieneCommand, OutputFormat, SweepCommand, ZenithCommand,
};
use meow_joy::ui::doctor_cli::{emit_cli_error, handle_doctor_command, handle_init_command};
use meow_joy::ui::formatters::{
    format_compact_report, format_docs_check_report, format_doctor_report, format_explain_output,
    format_github_annotations, format_heal_report, format_rot_report, format_sarif_report,
    format_sweep_apply_report, format_sweep_compact, format_sweep_report,
    format_sweep_rollback_report, format_text_report,
};
use meow_joy::ui::pressure_cli::handle_pressure_command;
use meow_joy::ui::trust_cli::handle_trust_command;
use meow_joy::ui::visual_cli::{handle_skills_command, handle_visual_command};
use std::process::ExitCode;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let use_cache = !cli.no_cache;

    match cli.command {
        Commands::Check {
            target,
            theme,
            rot,
            rot_local,
            doctor,
            scope,
            neighborhood,
            format,
            json,
        } => {
            let parsed_theme = match theme {
                Some(raw) => match Theme::from_str_name(&raw) {
                    Some(t) => Some(t),
                    None => {
                        emit_cli_error(&format!(
                            "invalid --theme `{raw}` (expected strict|relaxed|safety|zenith)"
                        ));
                        return ExitCode::from(2);
                    }
                },
                None => None,
            };

            let scope_files = scope
                .map(|s| {
                    s.split(',')
                        .map(|p| p.trim().to_string())
                        .filter(|p| !p.is_empty())
                        .collect()
                })
                .unwrap_or_default();

            let options = AuditOptions {
                theme: parsed_theme,
                rot_local_only: rot_local,
                use_cache,
                scope_files,
                neighborhood_depth: neighborhood,
            };

            match meow_joy::audit_project_with_cache(&target, &options, cli.cache_dir) {
                Ok(report) => {
                    let effective_fmt = if json { OutputFormat::Json } else { format };
                    let rendered = match effective_fmt {
                        OutputFormat::Json => {
                            serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".into())
                        }
                        OutputFormat::Sarif => format_sarif_report(&report),
                        OutputFormat::Github => format_github_annotations(&report),
                        OutputFormat::Compact => format_compact_report(&report),
                        OutputFormat::Text => {
                            let mut text = format_text_report(&report);
                            if rot {
                                text.push('\n');
                                text.push_str(&format_rot_report(&report));
                            }
                            if doctor {
                                text.push('\n');
                                text.push_str(&format_doctor_report(&report));
                            }
                            text
                        }
                    };
                    print!("{rendered}");
                    if !rendered.ends_with('\n') {
                        println!();
                    }
                    if report.summary.passed {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::from(1)
                    }
                }
                Err(err) => {
                    emit_cli_error(&err);
                    ExitCode::from(2)
                }
            }
        }

        Commands::Heal {
            target,
            headers,
            rot,
            dry_run,
            json,
        } => {
            let do_headers = headers || !rot;
            let mut combined = Vec::new();
            if do_headers {
                match meow_joy::heal_headers(&target, dry_run) {
                    Ok(r) => combined.push(r),
                    Err(e) => {
                        emit_cli_error(&e);
                        return ExitCode::from(1);
                    }
                }
            }
            if rot {
                match meow_joy::heal_rot(&target, dry_run) {
                    Ok(r) => combined.push(r),
                    Err(e) => {
                        emit_cli_error(&e);
                        return ExitCode::from(1);
                    }
                }
            }
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&combined).unwrap_or_else(|_| "[]".into())
                );
            } else {
                for r in &combined {
                    print!("{}", format_heal_report(r));
                }
            }
            ExitCode::SUCCESS
        }

        Commands::Zenith { action } => match action {
            ZenithCommand::Start {
                target,
                id,
                max_passes,
                min_gravity,
                deep,
            } => {
                let policy = ZenithPolicy {
                    max_passes,
                    min_gravity,
                    deep,
                    ..ZenithPolicy::default()
                };
                match meow_joy::zenith_start(
                    &id,
                    &target,
                    policy,
                    cli.state_dir,
                    cli.cache_dir,
                    use_cache,
                ) {
                    Ok(session) => {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&session).unwrap_or_else(|_| "{}".into())
                        );
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        emit_cli_error(&e);
                        ExitCode::from(1)
                    }
                }
            }

            ZenithCommand::Observe {
                id,
                target,
                tests_passed,
                summary,
            } => match meow_joy::zenith_observe(
                &id,
                target.as_deref(),
                tests_passed,
                summary,
                cli.state_dir,
                cli.cache_dir,
                use_cache,
            ) {
                Ok((session, obs)) => {
                    let payload = serde_json::json!({
                        "sessionId": session.id,
                        "status": session.status,
                        "observation": obs,
                        "nextDirective": session.next_directive,
                    });
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".into())
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    emit_cli_error(&e);
                    ExitCode::from(1)
                }
            },

            ZenithCommand::Status { id } => match meow_joy::zenith_status(&id, cli.state_dir) {
                Ok(session) => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&session).unwrap_or_else(|_| "{}".into())
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    emit_cli_error(&e);
                    ExitCode::from(1)
                }
            },

            ZenithCommand::List => match meow_joy::zenith_list(cli.state_dir) {
                Ok(sessions) => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&sessions).unwrap_or_else(|_| "[]".into())
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    emit_cli_error(&e);
                    ExitCode::from(1)
                }
            },

            ZenithCommand::Finish { id } => match meow_joy::zenith_finish(&id, cli.state_dir) {
                Ok(session) => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&session).unwrap_or_else(|_| "{}".into())
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    emit_cli_error(&e);
                    ExitCode::from(1)
                }
            },
        },

        Commands::Sweep { action } => match action {
            SweepCommand::Scan {
                targets,
                format,
                json,
            } => match meow_joy::sweep_workspaces(&targets, cli.state_dir) {
                Ok(report) => {
                    let effective_fmt = if json { OutputFormat::Json } else { format };
                    let rendered = match effective_fmt {
                        OutputFormat::Json => {
                            serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".into())
                        }
                        OutputFormat::Compact => format_sweep_compact(&report),
                        _ => format_sweep_report(&report),
                    };
                    print!("{rendered}");
                    if !rendered.ends_with('\n') {
                        println!();
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    emit_cli_error(&e);
                    ExitCode::from(2)
                }
            },

            SweepCommand::Apply {
                target,
                proposals,
                apply_safe,
                dry_run,
                verify,
                json,
            } => match meow_joy::sweep_apply(
                &target,
                &proposals,
                apply_safe,
                dry_run,
                verify,
                cli.state_dir,
            ) {
                Ok(report) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".into())
                        );
                    } else {
                        print!("{}", format_sweep_apply_report(&report));
                    }
                    if report.rolled_back {
                        ExitCode::from(1)
                    } else {
                        ExitCode::SUCCESS
                    }
                }
                Err(e) => {
                    emit_cli_error(&e);
                    ExitCode::from(2)
                }
            },

            SweepCommand::Rollback { snapshot_id, json } => {
                match meow_joy::sweep_rollback(&snapshot_id, cli.state_dir) {
                    Ok(report) => {
                        if json {
                            println!(
                                "{}",
                                serde_json::to_string_pretty(&report)
                                    .unwrap_or_else(|_| "{}".into())
                            );
                        } else {
                            print!("{}", format_sweep_rollback_report(&report));
                        }
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        emit_cli_error(&e);
                        ExitCode::from(1)
                    }
                }
            }

            SweepCommand::Reject {
                target,
                proposal,
                reason,
            } => match meow_joy::sweep_reject(&target, &proposal, &reason, cli.state_dir) {
                Ok(rec) => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&rec).unwrap_or_else(|_| "{}".into())
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    emit_cli_error(&e);
                    ExitCode::from(1)
                }
            },

            SweepCommand::History { target } => {
                match meow_joy::sweep_history(&target, cli.state_dir) {
                    Ok(kb) => {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&kb).unwrap_or_else(|_| "{}".into())
                        );
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        emit_cli_error(&e);
                        ExitCode::from(1)
                    }
                }
            }
        },

        Commands::Hygiene { action } => {
            let policy = HygieneSchedulePolicy::default();
            match action {
                HygieneCommand::Audit { target, json } => {
                    match meow_joy::hygiene_audit(&target, &policy, cli.state_dir) {
                        Ok(rep) => {
                            if json {
                                println!(
                                    "{}",
                                    serde_json::to_string_pretty(&rep)
                                        .unwrap_or_else(|_| "{}".into())
                                );
                            } else {
                                println!("{}", rep.format_human_report());
                            }
                            ExitCode::SUCCESS
                        }
                        Err(e) => {
                            emit_cli_error(&e);
                            ExitCode::from(1)
                        }
                    }
                }
                HygieneCommand::Sweep {
                    target,
                    force,
                    json,
                } => match meow_joy::hygiene_sweep(
                    &target,
                    &policy,
                    force,
                    HygieneSweepMode::Manual,
                    cli.state_dir,
                ) {
                    Ok(rep) => {
                        if json {
                            println!(
                                "{}",
                                serde_json::to_string_pretty(&rep).unwrap_or_else(|_| "{}".into())
                            );
                        } else {
                            println!("{}", rep.format_human_report());
                        }
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        emit_cli_error(&e);
                        ExitCode::from(1)
                    }
                },
                HygieneCommand::Status { target } => {
                    match meow_joy::hygiene_status(&target, &policy, cli.state_dir) {
                        Ok(st) => {
                            println!(
                                "{}",
                                serde_json::to_string_pretty(&st).unwrap_or_else(|_| "{}".into())
                            );
                            ExitCode::SUCCESS
                        }
                        Err(e) => {
                            emit_cli_error(&e);
                            ExitCode::from(1)
                        }
                    }
                }
            }
        }

        Commands::DocsCheck {
            target,
            config,
            json,
        } => match meow_joy::docs_check(&target, config.as_deref()) {
            Ok(rep) => {
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&rep).unwrap_or_else(|_| "{}".into())
                    );
                } else {
                    print!("{}", format_docs_check_report(&rep));
                }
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
        },

        Commands::Explain { code } => match format_explain_output(&code) {
            Some(text) => {
                print!("{text}");
                ExitCode::SUCCESS
            }
            None => {
                emit_cli_error(&format!("unknown rule code `{code}`"));
                ExitCode::from(2)
            }
        },

        Commands::Arch { action } => match action {
            ArchCommand::Baseline {
                target,
                save,
                id,
                list,
                json,
            } => {
                if list {
                    if json {
                        match meow_joy::arch_list_baselines(&target, cli.state_dir) {
                            Ok(ids) => {
                                println!(
                                    "{}",
                                    serde_json::to_string_pretty(&ids)
                                        .unwrap_or_else(|_| "[]".into())
                                );
                                ExitCode::SUCCESS
                            }
                            Err(e) => {
                                emit_cli_error(&e);
                                ExitCode::from(1)
                            }
                        }
                    } else {
                        match meow_joy::arch_history_baselines(&target, cli.state_dir) {
                            Ok(hist) => {
                                print!(
                                    "{}",
                                    meow_joy::ui::arch_formatters::format_arch_history_table(&hist)
                                );
                                ExitCode::SUCCESS
                            }
                            Err(e) => {
                                emit_cli_error(&e);
                                ExitCode::from(1)
                            }
                        }
                    }
                } else {
                    match meow_joy::arch_baseline(
                        &target,
                        use_cache,
                        save,
                        id.as_deref(),
                        cli.state_dir,
                        cli.cache_dir,
                    ) {
                        Ok(b) => {
                            if json {
                                println!(
                                    "{}",
                                    serde_json::to_string_pretty(&b)
                                        .unwrap_or_else(|_| "{}".into())
                                );
                            } else {
                                print!("{}", format_arch_baseline_text(&b));
                            }
                            ExitCode::SUCCESS
                        }
                        Err(e) => {
                            emit_cli_error(&e);
                            ExitCode::from(1)
                        }
                    }
                }
            }

            ArchCommand::Diff {
                target,
                before,
                after,
                json,
            } => match meow_joy::arch_diff(
                &target,
                before.as_deref(),
                after.as_deref(),
                use_cache,
                cli.state_dir,
                cli.cache_dir,
            ) {
                Ok(d) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&d).unwrap_or_else(|_| "{}".into())
                        );
                    } else {
                        print!("{}", format_arch_diff_text(&d));
                    }
                    if d.regression_detected {
                        ExitCode::from(1)
                    } else {
                        ExitCode::SUCCESS
                    }
                }
                Err(e) => {
                    emit_cli_error(&e);
                    ExitCode::from(2)
                }
            },

            ArchCommand::Explain {
                target,
                query,
                json,
            } => match meow_joy::arch_explain(
                &target,
                &query,
                use_cache,
                cli.state_dir,
                cli.cache_dir,
            ) {
                Ok(ans) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&ans).unwrap_or_else(|_| "{}".into())
                        );
                    } else {
                        print!("{}", format_arch_explain_text(&ans));
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    emit_cli_error(&e);
                    ExitCode::from(2)
                }
            },

            ArchCommand::Remediate { target, json } => {
                match meow_joy::arch_remediate(&target, use_cache, cli.state_dir, cli.cache_dir) {
                    Ok(props) => {
                        if json {
                            println!(
                                "{}",
                                serde_json::to_string_pretty(&props)
                                    .unwrap_or_else(|_| "[]".into())
                            );
                        } else {
                            print!("{}", format_arch_proposals_text(&props));
                        }
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        emit_cli_error(&e);
                        ExitCode::from(1)
                    }
                }
            }

            ArchCommand::Verify {
                target,
                before,
                json,
            } => match meow_joy::arch_verify(
                &target,
                before.as_deref(),
                use_cache,
                cli.state_dir,
                cli.cache_dir,
            ) {
                Ok(d) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&d).unwrap_or_else(|_| "{}".into())
                        );
                    } else {
                        print!("{}", format_arch_diff_text(&d));
                    }
                    if d.regression_detected {
                        ExitCode::from(1)
                    } else {
                        ExitCode::SUCCESS
                    }
                }
                Err(e) => {
                    emit_cli_error(&e);
                    ExitCode::from(2)
                }
            },

            ArchCommand::History { target, json } => {
                if json {
                    match meow_joy::arch_list_baselines(&target, cli.state_dir) {
                        Ok(ids) => {
                            println!(
                                "{}",
                                serde_json::to_string_pretty(&ids).unwrap_or_else(|_| "[]".into())
                            );
                            ExitCode::SUCCESS
                        }
                        Err(e) => {
                            emit_cli_error(&e);
                            ExitCode::from(1)
                        }
                    }
                } else {
                    match meow_joy::arch_history_baselines(&target, cli.state_dir) {
                        Ok(hist) => {
                            print!(
                                "{}",
                                meow_joy::ui::arch_formatters::format_arch_history_table(&hist)
                            );
                            ExitCode::SUCCESS
                        }
                        Err(e) => {
                            emit_cli_error(&e);
                            ExitCode::from(1)
                        }
                    }
                }
            }

            ArchCommand::Decide {
                target,
                proposal,
                status,
                reason,
                json,
            } => match meow_joy::arch_decide(
                &target,
                &proposal,
                &status,
                &reason,
                use_cache,
                cli.state_dir,
                cli.cache_dir,
            ) {
                Ok(dec) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&dec).unwrap_or_else(|_| "{}".into())
                        );
                    } else {
                        println!(
                            "[meow-joy] recorded `{}` for {} (merkle: {})",
                            dec.status, dec.proposal_id, dec.merkle_root
                        );
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    emit_cli_error(&e);
                    ExitCode::from(2)
                }
            },
        },

        Commands::SpiderCheck {
            target,
            paths,
            theme,
            neighborhood,
            text,
        } => {
            let parsed_theme = match theme {
                Some(raw) => match Theme::from_str_name(&raw) {
                    Some(t) => Some(t),
                    None => {
                        emit_cli_error(&format!(
                            "invalid --theme `{raw}` (expected strict|relaxed|safety|zenith)"
                        ));
                        return ExitCode::from(2);
                    }
                },
                None => None,
            };
            let options = AuditOptions {
                theme: parsed_theme,
                rot_local_only: false,
                use_cache,
                scope_files: Vec::new(),
                neighborhood_depth: neighborhood.min(3),
            };
            match meow_joy::spider_check_with_cache(&target, &paths, &options, cli.cache_dir) {
                Ok(rep) => {
                    if text {
                        println!("{} ({})", rep.summary, rep.outcome);
                        for f in &rep.findings {
                            println!(
                                "  [{}] {} {}:{} — {}",
                                f.severity.to_uppercase(),
                                f.rule,
                                f.path,
                                f.line,
                                f.message
                            );
                        }
                    } else {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&rep).unwrap_or_else(|_| "{}".into())
                        );
                    }
                    if rep.outcome == "findings" {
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

        Commands::Serve => match meow_joy::protocol::serve_stdio_ndjson() {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                emit_cli_error(&format!("serve error: {e}"));
                ExitCode::from(1)
            }
        },

        Commands::Visual { action } => handle_visual_command(action),

        Commands::Skills { action } => handle_skills_command(action),

        Commands::Trust { action } => handle_trust_command(action, cli.state_dir),

        Commands::Pressure { action } => {
            handle_pressure_command(action, cli.state_dir, cli.cache_dir, use_cache)
        }

        Commands::Doctor {
            target,
            strict,
            json,
        } => handle_doctor_command(
            &target,
            strict,
            json,
            cli.state_dir,
            cli.cache_dir,
            use_cache,
        ),

        Commands::Init {
            target,
            no_scaffold,
            force,
            json,
        } => handle_init_command(
            &target,
            no_scaffold,
            force,
            json,
            cli.state_dir,
            cli.cache_dir,
            use_cache,
        ),
    }
}
