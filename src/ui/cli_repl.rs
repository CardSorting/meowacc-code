// [LAYER: UI]
//! Extracted CLI subcommand & Interactive REPL handlers keeping `src/main.rs` free of
//! complexity outliers (`MEOW96 PM-003` decomposition discipline; zero `infrastructure` imports).

use crate::core::benchmark_runner::run_full_benchmark_suite;
use crate::core::engine::AgentEngine;
use crate::core::flight_runner::{
    format_flight_test_report, run_agent_flight_test, run_micro_benchmarks,
};
use crate::domain::profiles::AgentProfile;
use crate::domain::types::provider_registry::{
    canonicalize_provider_id, lookup_provider_descriptor, retired_provider_remediation,
    ReasoningEffortLevel, PROVIDER_DESCRIPTORS,
};
use crate::domain::types::runtime::{
    AgentConfig, CancellationToken, EngineTickInput, EngineTickOutcome,
};
use crate::ui::cli_presenter::{CliOptions, Heav3nsUserConfig};
use crate::ui::onboarding::{
    create_cli_progress_listener, format_auth_error_card, format_turn_summary,
    print_onboarding_notice, print_welcome_banner, render_color_diff, suggest_command,
};
use crate::ui::onboarding_cli::{print_tool_catalog, run_doctor_cli, run_guided_demo};
use serde_json::{json, Value};
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::sync::Arc;

const VALID_SLASH_CMDS: &[&str] = &[
    "/help", "/mode", "/posture", "/preview-request", "/preview", "/receipts", "/turn", "/restore",
    "/context", "/prompt", "/stats", "/vfs", "/diff", "/commit", "/discard", "/tools", "/guide",
    "/quickstart", "/demo", "/memory", "/skills", "/soul", "/forge", "/doctor", "/computer",
    "/spatial", "/browser", "/vision", "/legion", "/swarm", "/compact", "/model", "/models",
    "/provider", "/providers", "/profile", "/profiles", "/ci", "/joy", "/pressure", "/majo",
    "/sweep", "/hygiene", "/reasoning", "/effort", "/snapshot", "/snapshots", "/rewind", "/undo",
    "/clear", "/health", "/resilience", "/pwd", "/workspace", "/cd",
];

pub fn run_config_set_cli(key: &str, value: String) {
    let mut cfg = Heav3nsUserConfig::load().unwrap_or_default();
    let low = key.to_ascii_lowercase();
    if let Some(prov_slot) = low.strip_prefix("key.") {
        cfg.set_provider_key(prov_slot, value);
    } else if let Some(prov_slot) = low.strip_prefix("endpoint.") {
        let canonical_id = lookup_provider_descriptor(prov_slot)
            .map(|d| d.id)
            .unwrap_or(prov_slot);
        cfg.provider_endpoints
            .insert(canonical_id.to_string(), value);
    } else {
        apply_scalar_config_key(&mut cfg, &low, key, value);
    }
    if let Err(e) = cfg.save() {
        eprintln!("Failed to save config: {e}");
        std::process::exit(1);
    }
    println!(
        "Configuration updated at {}",
        Heav3nsUserConfig::config_path().display()
    );
}

fn apply_scalar_config_key(cfg: &mut Heav3nsUserConfig, low: &str, raw_key: &str, value: String) {
    match low {
        "provider" => {
            if let Some(retired_msg) = retired_provider_remediation(&value) {
                eprintln!("Error: {retired_msg}");
                std::process::exit(1);
            }
            cfg.provider = Some(canonicalize_provider_id(&value));
        }
        "model" => cfg.model = Some(value),
        "endpoint" => cfg.endpoint = Some(value),
        "api_key" | "key" => {
            if let Some(ref p) = cfg.provider.clone() {
                cfg.set_provider_key(p, value);
            } else {
                cfg.api_key = Some(value);
            }
        }
        "reasoning" | "effort" => match ReasoningEffortLevel::parse_flexible(&value) {
            Ok(None) => cfg.reasoning_effort = None,
            Ok(Some(lvl)) => cfg.reasoning_effort = Some(lvl.as_str().to_string()),
            Err(msg) => {
                eprintln!("Error: {msg}");
                std::process::exit(1);
            }
        },
        "wire" | "wire_dialect" => cfg.wire_dialect = Some(value),
        "profile" => {
            let Some(resolved) = AgentProfile::resolve(&value) else {
                eprintln!("Error: Unknown agent profile '{value}'.");
                std::process::exit(1);
            };
            cfg.profile = Some(resolved.id);
        }
        "fallbacks" | "fallback_providers" => {
            cfg.fallback_providers = value
                .split(',')
                .map(|s| canonicalize_provider_id(s.trim()))
                .filter(|s| !s.is_empty())
                .collect();
        }
        _ => {
            eprintln!("Unknown config key: {raw_key}. Valid keys: provider, model, endpoint, key, key.<provider>, endpoint.<provider>, reasoning, wire, profile, fallbacks");
            std::process::exit(1);
        }
    }
}

pub fn print_providers_json(cwd: &Path) {
    let dotenv = Heav3nsUserConfig::read_dotenv_map(cwd);
    let vault = Heav3nsUserConfig::load()
        .map(|c| c.effective_provider_keys())
        .unwrap_or_default();
    let items: Vec<Value> = PROVIDER_DESCRIPTORS
        .iter()
        .filter(|d| !d.retired)
        .map(|d| {
            let env_ready = d
                .env_vars
                .iter()
                .any(|ev| Heav3nsUserConfig::resolve_env_or_dotenv(ev, &dotenv).is_some());
            let vault_ready = vault.contains_key(d.secret_slot);
            json!({
                "id": d.id,
                "displayName": d.display_name,
                "aliases": d.aliases,
                "wireDialect": d.wire_dialect.as_str(),
                "defaultModel": d.default_model,
                "defaultEndpoint": d.default_endpoint,
                "envVars": d.env_vars,
                "requiresApiKey": d.requires_api_key,
                "modelAware": d.model_aware,
                "configured": !d.requires_api_key || env_ready || vault_ready,
                "credentialUrl": d.credential_url
            })
        })
        .collect();
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({ "count": items.len(), "providers": items }))
            .unwrap_or_default()
    );
}

pub async fn run_models_cli(provider: Option<&str>, refresh: bool) {
    let cat = if refresh {
        match AgentEngine::refresh_model_catalog().await {
            Ok(c) => c,
            Err(e) => {
                eprintln!(
                    "Live model catalog refresh failed ({e}); using cached/embedded catalog."
                );
                AgentEngine::model_catalog_snapshot()
            }
        }
    } else {
        AgentEngine::model_catalog_snapshot()
    };
    let prov = provider.unwrap_or("openrouter");
    let top: Vec<Value> = cat
        .newest_models_for_provider(prov, 25)
        .into_iter()
        .map(|e| {
            json!({
                "id": e.id,
                "name": e.display_name,
                "contextLength": e.context_length,
                "inputPerMillion": e.input_per_million,
                "outputPerMillion": e.output_per_million,
                "cachedPerMillion": e.cached_per_million,
                "createdUnix": e.created_unix
            })
        })
        .collect();
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "source": cat.source,
            "fetchedAtMs": cat.fetched_at_ms,
            "totalModels": cat.entries.len(),
            "provider": prov,
            "models": top
        }))
        .unwrap_or_default()
    );
}

pub async fn run_flight_cli(opts: &CliOptions) {
    let report = run_agent_flight_test().await;
    if let Some(ref out_path) = opts.output {
        if let Some(parent) = out_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(
            out_path,
            serde_json::to_string_pretty(&report).unwrap_or_default(),
        );
    }
    if opts.format.eq_ignore_ascii_case("json") {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).unwrap_or_default()
        );
    } else {
        println!("{}", format_flight_test_report(&report));
    }
    if report.summary.failed > 0 {
        std::process::exit(1);
    }
}

pub async fn run_bench_cli(opts: &CliOptions) {
    let micro = run_micro_benchmarks();
    let flight = run_agent_flight_test().await;
    let mut payload = json!({
        "runtime": "heav3ns-micro",
        "microBenchmarks": micro,
        "flightSuite": {
            "passed": flight.summary.passed,
            "total": flight.summary.total,
            "durationMs": flight.summary.duration_ms
        }
    });
    if opts.stress || opts.tests_dir.is_some() {
        let full = run_full_benchmark_suite(opts.tests_dir.as_deref()).await;
        payload["stressBenchmarks"] = full["stressBenchmarks"].clone();
        payload["workspaceTasks"] = full["workspaceTasks"].clone();
        payload["totalDurationMs"] = full["totalDurationMs"].clone();
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&payload).unwrap_or_default()
    );
    if flight.summary.failed > 0 {
        std::process::exit(1);
    }
}

pub async fn run_smoke_cli(engine: &AgentEngine) {
    let r1 = engine
        .tick(EngineTickInput::new(
            "remember: HEAV3NS-MICRO uses a 16-MiB Arena slab.",
        ))
        .await;
    let r2 = engine.tick(EngineTickInput::new("/stats")).await;
    let r3 = engine.tick(EngineTickInput::new("/snapshot")).await;
    let flight = run_agent_flight_test().await;
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "smoke": "PASS",
            "memoryFastPath": r1.response,
            "stats": serde_json::from_str::<Value>(&r2.response).unwrap_or(Value::String(r2.response)),
            "snapshot": r3.response,
            "flightSummary": flight.summary
        }))
        .unwrap_or_default()
    );
    if flight.summary.failed > 0 {
        std::process::exit(1);
    }
}

pub async fn run_single_prompt_cli(engine: &AgentEngine, cfg: &AgentConfig, prompt: String) -> i32 {
    let cancel = CancellationToken::new();
    let cancel_sig = cancel.clone();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            cancel_sig.cancel();
        }
    });
    let mut input = EngineTickInput::new(prompt);
    input.cancel_token = Some(cancel);
    input.on_progress = Some(create_cli_progress_listener());
    let res = engine.tick(input).await;
    engine.flush_telemetry().await;
    let _ = engine.action_journal().flush_sync();
    if res.outcome == EngineTickOutcome::Failed
        && (res.response.contains("401")
            || res.response.contains("API key")
            || res.response.contains("Authorization"))
    {
        eprintln!(
            "{}",
            format_auth_error_card(&res.response, &cfg.provider, &cfg.model_name)
        );
        return 1;
    }
    println!("\n{}", res.response);
    println!(
        "{}",
        format_turn_summary(&res.active_model, res.duration_ms, res.tool_results.len())
    );
    match res.outcome {
        EngineTickOutcome::Cancelled => 130,
        EngineTickOutcome::Failed => 1,
        _ => 0,
    }
}

fn resolve_cd_target(trimmed: &str, cwd: &Path) -> std::path::PathBuf {
    let raw_target = trimmed
        .strip_prefix("/cd ")
        .or_else(|| trimmed.strip_prefix("cd "))
        .map(str::trim)
        .unwrap_or("~");
    let clean_target = raw_target.trim_matches(|c| c == '\'' || c == '"');
    let target_path = if clean_target == "~" || clean_target.starts_with("~/") {
        if let Ok(home) = std::env::var("HOME") {
            if clean_target == "~" {
                std::path::PathBuf::from(home)
            } else {
                std::path::PathBuf::from(home).join(&clean_target[2..])
            }
        } else {
            std::path::PathBuf::from(clean_target)
        }
    } else {
        std::path::PathBuf::from(clean_target)
    };
    if target_path.is_absolute() {
        target_path
    } else {
        cwd.join(target_path)
    }
}

pub enum ReplShortcut {
    Continue,
    Break,
    SwitchWorkspace(std::path::PathBuf),
    DispatchPrompt,
}

pub async fn handle_repl_shortcut(
    trimmed: &str,
    opts: &CliOptions,
    engine: &AgentEngine,
    cfg: &AgentConfig,
) -> ReplShortcut {
    if matches!(trimmed, "/exit" | "/quit" | "exit" | "quit" | ":q") {
        println!("Session ended. Goodbye!");
        return ReplShortcut::Break;
    }
    if matches!(trimmed, "pwd" | "/pwd" | "workspace" | "/workspace") {
        println!("Active workspace root: {}", engine.workspace_root().display());
        return ReplShortcut::Continue;
    }
    if trimmed.starts_with("cd ")
        || trimmed.starts_with("/cd ")
        || trimmed == "cd"
        || trimmed == "/cd"
    {
        let resolved = resolve_cd_target(trimmed, &opts.cwd);
        if resolved.is_dir() {
            let next = resolved.canonicalize().unwrap_or(resolved);
            println!("  ✔ Workspace switched to: {}\n", next.display());
            return ReplShortcut::SwitchWorkspace(next);
        }
        println!("  ✖ Directory not found: {trimmed}\n");
        return ReplShortcut::Continue;
    }
    if matches!(trimmed, "help" | "?") {
        println!("{}", engine.tick(EngineTickInput::new("/help")).await.response);
        return ReplShortcut::Continue;
    }
    if matches!(trimmed, "doctor") {
        run_doctor_cli(&opts.cwd, Some(&cfg.provider), Some(&cfg.model_name));
        return ReplShortcut::Continue;
    }
    if matches!(trimmed, "demo" | "tutorial") {
        run_guided_demo(&opts.cwd).await;
        return ReplShortcut::Continue;
    }
    if matches!(trimmed, "tools") {
        print_tool_catalog();
        return ReplShortcut::Continue;
    }
    if matches!(trimmed, "diff" | "/diff") {
        let diff_text = engine.tick(EngineTickInput::new("/diff")).await.response;
        println!("{}", render_color_diff(&diff_text));
        return ReplShortcut::Continue;
    }
    if trimmed.starts_with('/') {
        let cmd_token = trimmed.split_whitespace().next().unwrap_or("");
        if !VALID_SLASH_CMDS.contains(&cmd_token) {
            if let Some(suggestion) = suggest_command(cmd_token, VALID_SLASH_CMDS) {
                println!(
                    "Unknown command '{cmd_token}'. Did you mean '{suggestion}'? Type /help for all commands."
                );
                return ReplShortcut::Continue;
            }
        }
    }
    ReplShortcut::DispatchPrompt
}

pub async fn run_interactive_repl<F, Fut>(
    mut opts: CliOptions,
    mut engine: Arc<AgentEngine>,
    mut cfg: AgentConfig,
    rebuild_engine: F,
) where
    F: Fn(CliOptions) -> Fut,
    Fut: std::future::Future<Output = (Arc<AgentEngine>, AgentConfig)>,
{
    let has_key = cfg.api_key.is_some();
    let is_keyless_local =
        lookup_provider_descriptor(&cfg.provider).is_some_and(|d| !d.requires_api_key);
    print_welcome_banner(&opts.cwd, &cfg.provider, &cfg.model_name, has_key);
    if !has_key && !is_keyless_local {
        print_onboarding_notice(&cfg.provider, &cfg.model_name);
    } else {
        println!("Type /help for slash commands, /provider to switch across 65+ routes, /mode to cycle posture, /exit to quit.\n");
    }

    let eng_hygiene = Arc::clone(&engine);
    tokio::task::spawn_blocking(move || {
        let _ = eng_hygiene.maybe_run_scheduled_hygiene_sweep();
    });

    let progress_cb = create_cli_progress_listener();
    let stdin = io::stdin();
    loop {
        print!("heav3ns [{}]> ", engine.current_posture().slug());
        let _ = io::stdout().flush();
        let mut line = String::new();
        let Ok(n) = stdin.read_line(&mut line) else {
            break;
        };
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        match handle_repl_shortcut(trimmed, &opts, &engine, &cfg).await {
            ReplShortcut::Break => break,
            ReplShortcut::Continue => continue,
            ReplShortcut::SwitchWorkspace(next) => {
                opts.cwd = next;
                let (new_eng, new_cfg) = rebuild_engine(opts.clone()).await;
                engine = new_eng;
                cfg = new_cfg;
                continue;
            }
            ReplShortcut::DispatchPrompt => {}
        }

        let cancel = CancellationToken::new();
        let cancel_sig = cancel.clone();
        let sig_task = tokio::spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() {
                cancel_sig.cancel();
            }
        });
        let mut input = EngineTickInput::new(trimmed);
        input.cancel_token = Some(cancel);
        input.on_progress = Some(progress_cb.clone());
        let res = engine.tick(input).await;
        sig_task.abort();
        cfg = engine.config_snapshot();
        if res.outcome == EngineTickOutcome::Failed
            && (res.response.contains("401")
                || res.response.contains("API key")
                || res.response.contains("Authorization"))
        {
            println!(
                "{}",
                format_auth_error_card(&res.response, &cfg.provider, &cfg.model_name)
            );
        } else {
            println!("\n{}", res.response);
            if !res.is_slash_command {
                println!(
                    "{}",
                    format_turn_summary(&res.active_model, res.duration_ms, res.tool_results.len())
                );
            }
        }
    }
    engine.flush_telemetry().await;
    let _ = engine.action_journal().flush_sync();
}
