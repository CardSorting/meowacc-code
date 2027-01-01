// [LAYER: UI]
//! HEAV3NS-MICRO CLI Composition Root (`MEOW96 PM-003` + `ADR-0008` architecture):
//! - Synchronous `--headless-probe` / `--help` / `--version` / offline commands execute BEFORE
//!   initializing the Tokio runtime (`< 0.5 ms` cold probe).
//! - Cleanly decomposed into focused helpers (`main` stays well below complexity ceilings).

use heav3ns_micro::core::engine::AgentEngine;
use heav3ns_micro::domain::types::provider_registry::{
    canonicalize_provider_id, lookup_provider_descriptor, resolve_effective_wire_override,
    resolve_provider_route, retired_provider_remediation, ReasoningEffortLevel, WireDialect,
    PROVIDER_DESCRIPTORS,
};
use heav3ns_micro::domain::types::runtime::{AgentConfig, EngineTickInput};
use heav3ns_micro::infrastructure::http_provider::{probe_local_ollama_model, HttpProvider};
use heav3ns_micro::infrastructure::project_runner::ProjectRunner;
use heav3ns_micro::infrastructure::telemetry_shipper::TelemetryShipper;
use heav3ns_micro::ui::cli_presenter::{
    parse_args, print_help, CliOptions, Heav3nsUserConfig, RunMode,
};
use heav3ns_micro::ui::cli_repl::{
    print_providers_json, run_bench_cli, run_config_set_cli, run_flight_cli, run_interactive_repl,
    run_models_cli, run_single_prompt_cli, run_smoke_cli,
};
use heav3ns_micro::ui::onboarding_cli::{
    print_tool_catalog, run_doctor_cli, run_guided_demo, run_init_wizard,
};
use heav3ns_micro::ui::rpc_hygiene::{apply_user_hygiene_policy, run_sweep_cli};
use heav3ns_micro::ui::stdio_worker::run_stdio_worker;
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::sync::Arc;

fn collect_saved_keys_and_endpoints(
    opts: &CliOptions,
    user_cfg: Option<&Heav3nsUserConfig>,
    dotenv: &BTreeMap<String, String>,
) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
    let key_health = AgentEngine::key_health_store();
    let is_interactive_cli = !matches!(opts.mode, RunMode::McpServer { .. } | RunMode::StdioWorker);
    let mut saved_keys = user_cfg
        .map(|c| c.effective_provider_keys())
        .unwrap_or_default();
    let mut saved_endpoints = user_cfg
        .map(|c| c.provider_endpoints.clone())
        .unwrap_or_default();

    for d in PROVIDER_DESCRIPTORS.iter().filter(|d| !d.retired) {
        if !saved_keys.contains_key(d.secret_slot) {
            if let Some(val) = d
                .env_vars
                .iter()
                .find_map(|ev| Heav3nsUserConfig::resolve_env_or_dotenv(ev, dotenv))
            {
                if let Some(dead) = key_health.quarantined_entry(d.secret_slot, &val) {
                    if is_interactive_cli {
                        eprintln!(
                            "[key-health] Skipped quarantined dead env key for '{}' ({})",
                            d.secret_slot, dead.masked_preview
                        );
                    }
                } else {
                    saved_keys.insert(d.secret_slot.to_string(), val);
                }
            }
        }
        if let Some(ep_env) = d.endpoint_env {
            if !saved_endpoints.contains_key(d.id) {
                if let Some(ep_val) = Heav3nsUserConfig::resolve_env_or_dotenv(ep_env, dotenv) {
                    saved_endpoints.insert(d.id.to_string(), ep_val);
                }
            }
        }
    }
    if let (Some(p), Some(ep)) = (
        user_cfg.and_then(|c| c.provider.as_deref()),
        user_cfg.and_then(|c| c.endpoint.as_deref()),
    ) {
        let canonical_id = lookup_provider_descriptor(p).map(|d| d.id).unwrap_or(p);
        saved_endpoints
            .entry(canonical_id.to_string())
            .or_insert_with(|| ep.to_string());
    }
    (saved_keys, saved_endpoints)
}

fn select_default_provider(
    explicit_provider: Option<&str>,
    dotenv: &BTreeMap<String, String>,
) -> String {
    if let Some(raw_p) = explicit_provider {
        if let Some(retired_msg) = retired_provider_remediation(raw_p) {
            eprintln!("Error: {retired_msg}");
            std::process::exit(1);
        }
        return canonicalize_provider_id(raw_p);
    }
    if Heav3nsUserConfig::resolve_env_or_dotenv("OPENAI_API_KEY", dotenv).is_some() {
        return "openai".to_string();
    }
    PROVIDER_DESCRIPTORS
        .iter()
        .find(|d| {
            !d.retired
                && d.requires_api_key
                && d.env_vars
                    .iter()
                    .any(|ev| Heav3nsUserConfig::resolve_env_or_dotenv(ev, dotenv).is_some())
        })
        .map(|d| d.id.to_string())
        .or_else(|| {
            AgentEngine::default_account_store()
                .has_active_account()
                .then(|| "openai-codex".to_string())
        })
        .or_else(|| {
            AgentEngine::default_xai_account_store()
                .has_active_account()
                .then(|| "xai-auth".to_string())
        })
        .unwrap_or_else(|| "openai".to_string())
}

async fn build_engine(opts: &CliOptions) -> (Arc<AgentEngine>, AgentConfig) {
    let dotenv = Heav3nsUserConfig::read_dotenv_map(&opts.cwd);
    let user_cfg = Heav3nsUserConfig::load();
    let mut cfg = AgentConfig::default();
    let (saved_keys, saved_endpoints) =
        collect_saved_keys_and_endpoints(opts, user_cfg.as_ref(), &dotenv);

    let explicit_provider = opts
        .provider
        .clone()
        .or_else(|| user_cfg.as_ref().and_then(|c| c.provider.clone()));
    let selected_provider = select_default_provider(explicit_provider.as_deref(), &dotenv);

    AgentEngine::trigger_model_catalog_auto_refresh();
    let catalog = AgentEngine::model_catalog_snapshot();

    let cfg_model_matches = explicit_provider.is_none()
        || opts.provider.is_none()
        || user_cfg
            .as_ref()
            .and_then(|c| c.provider.as_deref())
            .is_some_and(|up| canonicalize_provider_id(up) == selected_provider);
    let explicit_model = opts
        .model
        .clone()
        .or_else(|| cfg_model_matches.then(|| user_cfg.as_ref().and_then(|c| c.model.clone())).flatten());
    let wire_override = resolve_effective_wire_override(
        opts.wire_dialect.as_deref(),
        user_cfg.as_ref().and_then(|c| c.wire_dialect.as_deref()),
        user_cfg.as_ref().and_then(|c| c.provider.as_deref()),
        &selected_provider,
    );
    let route = resolve_provider_route(
        &selected_provider,
        explicit_model.as_deref(),
        opts.endpoint.as_deref(),
        None,
        wire_override.as_deref(),
        None,
        None,
        &saved_keys,
        &saved_endpoints,
        |env_key| Heav3nsUserConfig::resolve_env_or_dotenv(env_key, &dotenv),
    );

    cfg.provider = route.provider_id.clone();
    cfg.model_name = if explicit_model.is_some() {
        route.model_name
    } else if matches!(
        route.provider_id.as_str(),
        "gemini" | "anthropic" | "openrouter" | "deepseek" | "xai" | "mistral" | "qwen" | "moonshot" | "zai"
    ) {
        catalog.recommend_tiers(&route.provider_id).1
    } else {
        route.model_name
    };
    cfg.api_endpoint = route.api_endpoint;
    cfg.api_key = route.api_key;
    let has_explicit_wire = wire_override.is_some();
    cfg.wire_dialect = wire_override;
    let raw_reasoning = opts
        .reasoning_effort
        .clone()
        .or_else(|| user_cfg.as_ref().and_then(|c| c.reasoning_effort.clone()));
    cfg.reasoning_effort = raw_reasoning.and_then(|raw| {
        ReasoningEffortLevel::parse_flexible(&raw)
            .ok()
            .flatten()
            .map(|l| l.as_str().to_string())
    });
    cfg.fallback_providers = user_cfg
        .as_ref()
        .map(|c| c.fallback_providers.clone())
        .unwrap_or_default();
    cfg.provider_keys = saved_keys;
    cfg.provider_endpoints = saved_endpoints;
    if let Some(prof) = opts
        .profile
        .clone()
        .or_else(|| user_cfg.as_ref().and_then(|c| c.profile.clone()))
    {
        cfg.profile_id = Some(prof);
    }
    if let Some(rp) = opts
        .resource_profile
        .as_deref()
        .and_then(heav3ns_micro::domain::types::resource_profile::ResourceBudgetProfile::parse_label)
    {
        cfg.resource_profile = rp;
    }
    if cfg.provider != "openai" {
        cfg.fallback_model = None;
    }

    let mut effective_wire = route.wire_dialect;
    let mut keep_explicit_wire = has_explicit_wire;
    if cfg.api_key.is_none()
        && explicit_provider.is_none()
        && opts.endpoint.is_none()
        && !matches!(cfg.provider.as_str(), "openai-codex" | "xai-auth")
        && lookup_provider_descriptor(&cfg.provider).is_none_or(|d| d.requires_api_key)
    {
        if let Some(local_model) = probe_local_ollama_model().await {
            cfg.provider = "ollama".to_string();
            cfg.api_endpoint = "http://127.0.0.1:11434/v1".to_string();
            effective_wire = WireDialect::ChatCompletions;
            keep_explicit_wire = false;
            if opts.model.is_none() {
                cfg.model_name = local_model;
            }
        }
    }

    let provider = Arc::new(
        HttpProvider::new(
            cfg.provider.clone(),
            cfg.api_endpoint.clone(),
            cfg.api_key.clone(),
            cfg.provider_timeout_ms,
        )
        .with_wire_dialect(effective_wire)
        .with_explicit_wire_override(keep_explicit_wire),
    );

    let engine = Arc::new(AgentEngine::new(&opts.cwd, cfg.clone(), provider));
    apply_user_hygiene_policy(&engine, user_cfg.as_ref());
    engine.set_telemetry_sink(TelemetryShipper::spawn_default());
    if let Some(bridge) =
        heav3ns_micro::infrastructure::sovereign_telemetry_bridge::SovereignTelemetryBridge::from_env_default()
    {
        engine.set_sovereign_telemetry_bridge(bridge);
    }
    if let Some(ref prof) = opts.profile {
        if let Err(e) = engine.set_profile(prof) {
            eprintln!("Error: {e}. Run `/profiles` or see `heav3ns-micro --help` for valid profiles.");
            std::process::exit(1);
        }
    }
    (engine, cfg)
}

/// Attempts to handle synchronous CLI modes BEFORE building the Tokio runtime (`< 0.5 ms` cold probe).
fn try_run_sync_mode(opts: &CliOptions) -> bool {
    match &opts.mode {
        RunMode::Help => print_help(),
        RunMode::Version => println!("heav3ns-micro {}", env!("CARGO_PKG_VERSION")),
        RunMode::HeadlessProbe => {
            heav3ns_micro::ui::headless_probe::run_headless_probe_cli(
                opts.resource_profile.as_deref(),
            );
        }
        RunMode::Tools => {
            if opts.format.eq_ignore_ascii_case("json") {
                heav3ns_micro::ui::onboarding_cli::print_tool_catalog_json();
            } else {
                print_tool_catalog();
            }
        }
        RunMode::ConfigShow => match Heav3nsUserConfig::load() {
            Some(cfg) => println!(
                "{}",
                serde_json::to_string_pretty(&cfg.redacted_for_display()).unwrap_or_default()
            ),
            None => println!(
                "No configuration file found at {}",
                Heav3nsUserConfig::config_path().display()
            ),
        },
        RunMode::ConfigSweepKeys { apply } => {
            heav3ns_micro::ui::config_keys_cli::run_config_sweep_keys_cli(
                *apply,
                opts.format.eq_ignore_ascii_case("json"),
            );
        }
        RunMode::ConfigSet { key, value } => run_config_set_cli(key, value.clone()),
        RunMode::Doctor => {
            heav3ns_micro::ensure_core_runtime();
            run_doctor_cli(&opts.cwd, opts.provider.as_deref(), opts.model.as_deref());
        }
        RunMode::Init => {
            if let Err(e) = run_init_wizard(&opts.cwd) {
                eprintln!("Initialization wizard error: {e}");
                std::process::exit(1);
            }
        }
        RunMode::ResilienceBench { iterations } => {
            heav3ns_micro::ensure_core_runtime();
            heav3ns_micro::ui::resilience_bench::print_resilience_bench(*iterations);
        }
        RunMode::QueueBench { iterations, disk } => {
            heav3ns_micro::ensure_core_runtime();
            heav3ns_micro::ui::resilience_bench::print_queue_bench(*iterations, *disk);
        }
        RunMode::CdpBroker { action } => {
            std::process::exit(
                heav3ns_micro::infrastructure::chrome_cdp_broker::run_cdp_broker_cli(action),
            );
        }
        RunMode::Pressure { args } => {
            heav3ns_micro::ensure_core_runtime();
            let joy = heav3ns_micro::infrastructure::joy_engine_adapter::shared_joy_engine();
            let root_str = opts.cwd.to_string_lossy().into_owned();
            let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let out = heav3ns_micro::core::joy_tools::handle_joy_pressure_slash(
                &root_str,
                &arg_refs,
                joy.as_ref(),
            );
            println!("{out}");
            let _ = heav3ns_micro::infrastructure::joy_engine_adapter::flush_joy_persistence_queue();
        }
        RunMode::Providers if opts.format.eq_ignore_ascii_case("json") => {
            print_providers_json(&opts.cwd);
        }
        _ => return false,
    }
    true
}

fn build_tokio_runtime() -> tokio::runtime::Runtime {
    #[cfg(feature = "runtime-mt")]
    let mut builder = tokio::runtime::Builder::new_multi_thread();
    #[cfg(not(feature = "runtime-mt"))]
    let mut builder = tokio::runtime::Builder::new_current_thread();
    builder
        .enable_all()
        .build()
        .expect("failed to initialize Tokio runtime")
}

async fn run_async_mode(opts: CliOptions) {
    heav3ns_micro::ensure_core_runtime();
    match opts.mode.clone() {
        RunMode::Sweep {
            dry_run,
            force,
            status_only,
        } => {
            let (engine, _) = build_engine(&opts).await;
            let code = run_sweep_cli(&engine, dry_run, force, status_only, &opts.format);
            if code != 0 {
                std::process::exit(code);
            }
        }
        RunMode::Context => {
            let (engine, _) = build_engine(&opts).await;
            let fmt = if opts.format.eq_ignore_ascii_case("json") { "json" } else { "" };
            println!("{}", engine.render_context_hud(fmt));
        }
        RunMode::PreviewRequest => {
            let (engine, _) = build_engine(&opts).await;
            let fmt = if opts.format.eq_ignore_ascii_case("json") { "json" } else { "" };
            println!("{}", engine.render_request_manifest(fmt));
        }
        RunMode::Providers => {
            let (engine, _) = build_engine(&opts).await;
            println!("{}", engine.inspect_or_switch_provider("list"));
        }
        RunMode::Models { refresh } => {
            run_models_cli(opts.provider.as_deref(), refresh).await;
        }
        RunMode::Receipts => {
            let (engine, _) = build_engine(&opts).await;
            let mut parts = Vec::new();
            if opts.last_only {
                parts.push("last");
            }
            if opts.format.eq_ignore_ascii_case("json") {
                parts.push("json");
            }
            let cmd = if parts.is_empty() {
                "/receipts".to_string()
            } else {
                format!("/receipts {}", parts.join(" "))
            };
            println!("{}", engine.tick(EngineTickInput::new(cmd)).await.response);
        }
        RunMode::Demo => run_guided_demo(&opts.cwd).await,
        RunMode::FlightTest => run_flight_cli(&opts).await,
        RunMode::Bench => run_bench_cli(&opts).await,
        RunMode::WorkBench { items } => {
            heav3ns_micro::ui::rpc_work_coordination::print_work_bench(items).await;
        }
        RunMode::Smoke => {
            let (engine, _) = build_engine(&opts).await;
            run_smoke_cli(&engine).await;
        }
        RunMode::StdioWorker => {
            let (engine, _) = build_engine(&opts).await;
            run_stdio_worker(Arc::clone(&engine), Arc::new(ProjectRunner::create_runner())).await;
            engine.flush_telemetry().await;
            let _ = engine.action_journal().flush_sync();
            let _ = heav3ns_micro::infrastructure::joy_engine_adapter::flush_joy_persistence_queue();
        }
        RunMode::McpServer { allow_direct_tools } => {
            let (e, _) = build_engine(&opts).await;
            let fe = Arc::clone(&e);
            heav3ns_micro::ui::run_mcp_server(e, opts.local_only, allow_direct_tools).await;
            let _ = tokio::time::timeout(
                std::time::Duration::from_millis(1_500),
                fe.flush_telemetry(),
            )
            .await;
            let _ = fe.action_journal().flush_sync();
            let _ = heav3ns_micro::infrastructure::joy_engine_adapter::flush_joy_persistence_queue();
            let _ = io::stdout().flush();
            let _ = io::stderr().flush();
            std::process::exit(0);
        }
        RunMode::SinglePrompt => {
            let (engine, cfg) = build_engine(&opts).await;
            let prompt = opts.prompt.unwrap_or_default();
            let code = run_single_prompt_cli(&engine, &cfg, prompt).await;
            let _ = heav3ns_micro::infrastructure::joy_engine_adapter::flush_joy_persistence_queue();
            if code != 0 {
                std::process::exit(code);
            }
        }
        RunMode::Interactive => {
            let (engine, cfg) = build_engine(&opts).await;
            run_interactive_repl(opts, engine, cfg, |next_opts| async move {
                build_engine(&next_opts).await
            })
            .await;
            let _ = heav3ns_micro::infrastructure::joy_engine_adapter::flush_joy_persistence_queue();
        }
        _ => {}
    }
}

fn main() {
    let opts = parse_args();
    if opts.local_only {
        heav3ns_micro::plumbing::egress_guard::set_local_only_egress_lock(true);
    }
    if try_run_sync_mode(&opts) {
        return;
    }
    build_tokio_runtime().block_on(run_async_mode(opts));
}
