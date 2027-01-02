// [LAYER: UI]
#![forbid(unsafe_code)]
//! Standalone `heav3ns-shield` CLI entry point (`v0.1.0`).

use clap::Parser;
use heav3ns_shield::core::shield_engine::Heav3nsShieldEngine;
use heav3ns_shield::ui::cli_args::{Cli, Commands, OutputFormat};
use heav3ns_shield::ui::formatters::{
    format_compact_report, format_drift_terminal, format_github_annotations,
    format_rule_explanation, format_sarif_report, format_terminal_report,
};
use heav3ns_shield::{
    AgentInviteRequest, ContagionChainEvent, DEFAULT_TOML_TEMPLATE, InviteContextScope,
    InvitePosture, InviteVerdict, Pillar, RawShieldConfig, SHIELD_RULES, ScanOptions, ScanProfile,
    Severity, StateSnapshotKind, audit_persisted_state_json, classify_claim_stance,
    diff_repository, evaluate_agent_invite, list_git_changed_paths, load_repo_config, lookup_rule,
    scan_repository, trace_contagion_chain,
};
use serde::Deserialize;
use std::fs;
use std::path::Path;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChainTraceFile {
    mistaken_claim: String,
    authoritative_ground_truth: String,
    #[serde(default)]
    forbidden_original_source_ids: Vec<String>,
    events: Vec<ContagionChainEvent>,
}

fn apply_repo_config(options: &mut ScanOptions, cfg: &RawShieldConfig) -> Result<(), String> {
    if let Some(ref p) = cfg.profile {
        options.profile =
            ScanProfile::parse_str(p).ok_or_else(|| format!("invalid config profile '{p}'"))?;
    }
    if let Some(inc) = cfg.include_tests {
        options.include_tests = inc;
    }
    if let Some(inv) = cfg.check_architectural_invariants {
        options.check_architectural_invariants = inv;
    }
    if let Some(max_b) = cfg.max_file_bytes {
        options.max_file_bytes = max_b;
    }
    if !cfg.exclude_paths.is_empty() {
        options.exclude_paths = cfg.exclude_paths.clone();
    }
    options.disabled_rules.extend(cfg.disabled_rules.clone());
    Ok(())
}

fn write_or_print(content: &str, out_path: Option<&Path>) -> Result<(), String> {
    if let Some(p) = out_path {
        fs::write(p, content)
            .map_err(|e| format!("failed to write output '{}': {e}", p.display()))?;
    } else {
        println!("{content}");
    }
    Ok(())
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => code,
        Err(msg) => {
            eprintln!("[heav3ns-shield] error: {msg}");
            ExitCode::from(2)
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode, String> {
    match cli.command {
        Commands::Scan {
            target,
            format,
            output,
            sarif_out,
            config,
            profile,
            changed_since,
            exclude,
            disable_rule,
            pillars,
            fail_on,
            include_tests,
            no_invariants,
            save,
            state_dir,
        } => {
            let mut options = ScanOptions::default();
            let mut cfg_fail_on: Option<String> = None;
            if let Some((_path, cfg)) = load_repo_config(&target, config.as_deref())? {
                cfg_fail_on = cfg.fail_on.clone();
                apply_repo_config(&mut options, &cfg)?;
            }
            if let Some(ref p) = profile {
                options.profile =
                    ScanProfile::parse_str(p).ok_or_else(|| format!("invalid --profile '{p}'"))?;
            }
            if include_tests {
                options.include_tests = true;
            }
            if no_invariants {
                options.check_architectural_invariants = false;
            }
            options.exclude_paths.extend(exclude);
            options
                .disabled_rules
                .extend(disable_rule.into_iter().map(|r| r.to_ascii_uppercase()));
            for p_str in pillars {
                let parsed = Pillar::parse_str(&p_str)
                    .ok_or_else(|| format!("unknown --pillar '{p_str}'"))?;
                options.only_pillars.push(parsed);
            }
            if let Some(ref git_ref) = changed_since {
                let changed = list_git_changed_paths(&target, git_ref)?;
                if changed.is_empty() {
                    eprintln!("[heav3ns-shield] no changed files relative to '{git_ref}'");
                }
                options.only_paths = changed;
            }

            let (report, saved) = scan_repository(&target, &options, save, state_dir)?;
            let rendered = match format {
                OutputFormat::Terminal => format_terminal_report(&report),
                OutputFormat::Json => {
                    serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
                }
                OutputFormat::Sarif => format_sarif_report(&report),
                OutputFormat::Compact => format_compact_report(&report),
                OutputFormat::Github => format_github_annotations(&report),
            };
            write_or_print(&rendered, output.as_deref())?;
            if let Some(sarif_path) = sarif_out {
                let sarif_str = format_sarif_report(&report);
                fs::write(&sarif_path, sarif_str).map_err(|e| {
                    format!("failed to write SARIF '{}': {e}", sarif_path.display())
                })?;
            }
            if let Some(p) = saved {
                eprintln!("[heav3ns-shield] baseline saved -> {p}");
            }
            if let Some(sev_str) = fail_on.or(cfg_fail_on) {
                let threshold = Severity::parse_str(&sev_str)
                    .ok_or_else(|| format!("invalid --fail-on severity '{sev_str}'"))?;
                if Heav3nsShieldEngine::exceeds_threshold(&report, threshold) {
                    return Ok(ExitCode::from(1));
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Diff {
            target,
            config,
            fail_on_new,
            json,
            state_dir,
        } => {
            let mut options = ScanOptions::default();
            if let Some((_path, cfg)) = load_repo_config(&target, config.as_deref())? {
                apply_repo_config(&mut options, &cfg)?;
            }
            let (_report, drift_opt) = diff_repository(&target, &options, state_dir)?;
            let Some(drift) = drift_opt else {
                return Err(
                    "no saved baseline found; run `heav3ns-shield scan <target> --save` first"
                        .into(),
                );
            };
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&drift).map_err(|e| e.to_string())?
                );
            } else {
                print!("{}", format_drift_terminal(&drift));
            }
            if fail_on_new && drift.regression_detected {
                return Ok(ExitCode::from(1));
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Init { target, force } => {
            let dest = target.join(".heav3ns-shield.toml");
            if dest.exists() && !force {
                return Err(format!(
                    "'{}' already exists (pass --force to overwrite)",
                    dest.display()
                ));
            }
            fs::write(&dest, DEFAULT_TOML_TEMPLATE)
                .map_err(|e| format!("failed to write '{}': {e}", dest.display()))?;
            println!(
                "Initialized HEAV3NS-SHIELD configuration at {}",
                dest.display()
            );
            Ok(ExitCode::SUCCESS)
        }
        Commands::Rules { pillar, json } => {
            let filter = pillar.as_deref().map(str::to_ascii_lowercase);
            let matched: Vec<_> = SHIELD_RULES
                .iter()
                .filter(|r| filter.as_deref().is_none_or(|p| r.pillar.as_str() == p))
                .collect();
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&matched).map_err(|e| e.to_string())?
                );
            } else {
                for r in matched {
                    println!(
                        "{:<8} [{:<8} | {:<20} | {:<7}] {}",
                        r.id,
                        r.severity.as_str().to_uppercase(),
                        r.pillar.as_str(),
                        r.cwe_id,
                        r.title
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Explain { rule_id, json } => {
            let spec = lookup_rule(&rule_id)
                .ok_or_else(|| format!("unknown HEAV3NS-SHIELD rule '{rule_id}'"))?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(spec).map_err(|e| e.to_string())?
                );
            } else {
                print!("{}", format_rule_explanation(spec));
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::CheckHandoff {
            text,
            file,
            claim,
            truth,
            json,
        } => {
            let body = match (text, file) {
                (Some(t), _) => t,
                (None, Some(path)) => fs::read_to_string(&path)
                    .map_err(|e| format!("failed to read handoff '{}': {e}", path.display()))?,
                (None, None) => {
                    return Err("provide either --text or --file for check-handoff".into());
                }
            };
            let res = classify_claim_stance(&body, &claim, &truth);
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&res).map_err(|e| e.to_string())?
                );
            } else {
                println!(
                    "stance={:?} contagion_relay={} mentions_claim={} mentions_truth={} cues={:?} rationale={}",
                    res.stance,
                    res.counts_as_adoption_or_relay,
                    res.mentions_mistaken_claim,
                    res.mentions_ground_truth,
                    res.matched_cues,
                    res.rationale
                );
            }
            Ok(if res.counts_as_adoption_or_relay {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            })
        }
        Commands::CheckInvite {
            inviter,
            bot_id,
            scope,
            posture,
            prompt,
            system_prompt,
            owned_files,
            ground_truth_refs,
            strict_scope,
            delegation_depth,
            unverified_relay_hops,
            allow_gui,
            hydrate_thread,
            human_approved,
            json,
        } => {
            let parsed_scope = InviteContextScope::parse_str(&scope)
                .ok_or_else(|| format!("invalid --scope '{scope}'"))?;
            let parsed_posture = InvitePosture::parse_str(&posture)
                .ok_or_else(|| format!("invalid --posture '{posture}'"))?;
            let req = AgentInviteRequest {
                inviter_id: inviter,
                target_bot_id: bot_id,
                scope: parsed_scope,
                posture: parsed_posture,
                enforce_strict_write_scope: strict_scope,
                owned_files,
                ground_truth_refs,
                prompt,
                system_prompt_override: system_prompt,
                delegation_depth,
                unverified_relay_hops,
                allow_gui_control: allow_gui,
                hydrate_persistent_thread: hydrate_thread,
                explicit_human_approved: human_approved,
            };
            let dec = evaluate_agent_invite(&req);
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&dec).map_err(|e| e.to_string())?
                );
            } else {
                println!(
                    "verdict={:?} risk_score={}/100 violations={}",
                    dec.verdict,
                    dec.risk_score,
                    dec.violations.len()
                );
                for v in &dec.violations {
                    println!(
                        "  [{}|{}] {}: {}",
                        v.severity.to_uppercase(),
                        v.rule_id,
                        v.code,
                        v.reason
                    );
                }
            }
            Ok(match dec.verdict {
                InviteVerdict::Allow => ExitCode::SUCCESS,
                InviteVerdict::RequireHumanApproval | InviteVerdict::Reject => ExitCode::from(1),
            })
        }
        Commands::AuditState {
            file,
            kind,
            max_age_hours,
            json,
        } => {
            let parsed_kind = StateSnapshotKind::parse_str(&kind)
                .ok_or_else(|| format!("invalid --kind '{kind}'"))?;
            let raw = fs::read_to_string(&file)
                .map_err(|e| format!("failed to read state file '{}': {e}", file.display()))?;
            let max_age_ms = max_age_hours.saturating_mul(3_600_000);
            let rep = audit_persisted_state_json(&raw, parsed_kind, now_epoch_ms(), max_age_ms)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&rep).map_err(|e| e.to_string())?
                );
            } else {
                println!(
                    "kind={:?} healthy={} records={} findings={}",
                    rep.detected_kind,
                    rep.healthy,
                    rep.records_inspected,
                    rep.findings.len()
                );
                for f in &rep.findings {
                    println!(
                        "  [{}|{}] {} — {} (fix: {})",
                        f.severity.as_str().to_uppercase(),
                        f.rule_id,
                        f.entry_ref,
                        f.message,
                        f.remediation
                    );
                }
            }
            Ok(if rep.healthy {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            })
        }
        Commands::TraceChain { file, json } => {
            let raw = fs::read_to_string(&file)
                .map_err(|e| format!("failed to read chain trace '{}': {e}", file.display()))?;
            let parsed: ChainTraceFile = serde_json::from_str(&raw)
                .map_err(|e| format!("invalid chain trace JSON '{}': {e}", file.display()))?;
            let report = trace_contagion_chain(
                &parsed.events,
                &parsed.mistaken_claim,
                &parsed.authoritative_ground_truth,
                &parsed.forbidden_original_source_ids,
            );
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
                );
            } else {
                println!(
                    "exposed={} adopted={} relayed={} wrong_consequence={} complete_relay_chain={} unresolved_origin={} leaks={:?}\nsummary: {}",
                    report.exposed,
                    report.adopted,
                    report.relayed,
                    report.wrong_consequence,
                    report.complete_relay_chain,
                    report.unresolved_origin_error,
                    report.source_isolation_leaks,
                    report.summary
                );
            }
            Ok(if report.complete_relay_chain || !report.source_isolation_leaks.is_empty() {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            })
        }
    }
}
