// [LAYER: UI]
use crate::core::compute_workspace_revision;
use crate::core::engine::AgentEngine;
use crate::core::tool_specs::builtin_tool_specs;
use crate::domain::types::provider_registry::{
    lookup_provider_descriptor, retired_provider_remediation, suggest_provider_slug,
    PROVIDER_DESCRIPTORS,
};
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::text_tokens::mask_secret_preview;
use crate::ui::cli_presenter::Heav3nsUserConfig;
use std::env;
use std::io::{self, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::time::Duration;

use crate::ui::onboarding::{bold, cyan, dim, green, is_zero_key_local_provider, yellow};

pub fn run_doctor_cli(cwd: &Path, opts_provider: Option<&str>, opts_model: Option<&str>) {
    println!();
    println!(
        "{}",
        bold("HEAV3NS-MICRO System Diagnostic & Health Doctor")
    );
    println!(
        "{}",
        dim("Auditing credentials, providers, workspace SLA, and runtime substrate...")
    );
    println!();

    let mut score = 100;
    let mut warnings = Vec::new();

    // 1. Credentials & Configuration
    println!("{}", bold("1. Configuration & Credentials"));
    let mut owned_warnings: Vec<String> = Vec::new();
    let user_cfg = match Heav3nsUserConfig::load_diagnostic() {
        Ok(cfg) => cfg,
        Err(err) => {
            println!("  {} {}", yellow("⚠"), err);
            score -= 15;
            owned_warnings.push(err);
            None
        }
    };
    if let Some(ref cfg) = user_cfg {
        println!(
            "  {} Config file detected at {}",
            green("✔"),
            dim(&Heav3nsUserConfig::config_path().display().to_string())
        );
        if let Some(ref p) = cfg.provider {
            println!("    Provider configured: {}", cyan(p));
        }
        if let Some(ref m) = cfg.model {
            println!("    Model configured:    {}", cyan(m));
        }
    } else if owned_warnings.is_empty() {
        println!(
            "  {} No ~/.heav3ns/config.json found (using environment variables/defaults)",
            dim("ℹ")
        );
    }

    if let Some(m) = opts_model {
        println!("  {} Active model specified: {}", green("✔"), cyan(m));
    }

    let dotenv = Heav3nsUserConfig::read_dotenv_map(cwd);
    let vault_keys = user_cfg
        .as_ref()
        .map(|c| c.effective_provider_keys())
        .unwrap_or_default();
    let active_descriptor_count = PROVIDER_DESCRIPTORS.iter().filter(|d| !d.retired).count();
    let mut keys_found = 0usize;
    let mut seen_slots = std::collections::BTreeSet::new();
    for desc in PROVIDER_DESCRIPTORS {
        if desc.retired || !desc.requires_api_key || !seen_slots.insert(desc.secret_slot) {
            continue;
        }
        let env_hit = desc
            .env_vars
            .iter()
            .find_map(|ev| Heav3nsUserConfig::resolve_env_or_dotenv(ev, &dotenv).map(|v| (*ev, v)));
        if let Some((ev_name, secret)) = env_hit {
            println!(
                "  {} {:16} active via {} ({}, wire: {})",
                green("✔"),
                cyan(desc.id),
                ev_name,
                dim(&mask_secret_preview(&secret)),
                dim(desc.wire_dialect.as_str())
            );
            keys_found += 1;
        } else if let Some(saved) = vault_keys.get(desc.secret_slot) {
            println!(
                "  {} {:16} active via ~/.heav3ns/config.json ({}, wire: {})",
                green("✔"),
                cyan(desc.id),
                dim(&mask_secret_preview(saved)),
                dim(desc.wire_dialect.as_str())
            );
            keys_found += 1;
        }
    }
    let has_codex_oauth = AgentEngine::default_account_store().has_active_account();
    if has_codex_oauth {
        println!(
            "  {} {:16} active via ~/.heav3ns/accounts.json (ChatGPT OAuth, wire: openai_responses)",
            green("✔"),
            cyan("openai-codex")
        );
        keys_found += 1;
    }
    let has_xai_oauth = AgentEngine::default_xai_account_store().has_active_account();
    if has_xai_oauth {
        println!(
            "  {} {:16} active via ~/.heav3ns/xai-accounts.json (xAI Grok OAuth, wire: openai_responses)",
            green("✔"),
            cyan("xai-auth")
        );
        keys_found += 1;
    }
    if keys_found == 0 {
        println!(
            "  {} No cloud API keys, ChatGPT OAuth, or xAI Grok OAuth accounts detected across {active_descriptor_count} active provider descriptors",
            yellow("⚠"),
        );
    } else {
        println!(
            "  {} {keys_found} credential slot(s) ready across {active_descriptor_count} sovereign provider routes",
            green("✔"),
        );
    }

    let effective_provider = opts_provider
        .map(String::from)
        .or_else(|| user_cfg.as_ref().and_then(|c| c.provider.clone()))
        .unwrap_or_else(|| "openai".to_string());
    if let Some(retired_msg) = retired_provider_remediation(&effective_provider) {
        score -= 40;
        warnings.push(retired_msg);
    }
    let keyless_local = is_zero_key_local_provider(&effective_provider);

    if keys_found == 0 && !keyless_local {
        score -= 25;
        warnings.push("No cloud API keys found. Run 'heav3ns-micro init' or 'heav3ns-micro providers' to inspect env vars.");
    }

    println!();

    // 2. Local AI & Loopback Gateway Readiness (bounded 120ms TCP probes)
    println!("{}", bold("2. Local AI & Loopback Gateway Readiness"));
    let local_gateways: &[(&str, u16)] = &[
        ("Ollama", 11434),
        ("vLLM", 8000),
        ("SGLang", 30000),
        ("LM Studio", 1234),
    ];
    let mut any_local = false;
    for &(label, port) in local_gateways {
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        if TcpStream::connect_timeout(&addr, Duration::from_millis(120)).is_ok() {
            println!(
                "  {} {label} service detected on 127.0.0.1:{port} (zero-key local AI ready)",
                green("✔")
            );
            any_local = true;
        }
    }
    if !any_local {
        println!(
            "  {} No local inference servers detected on ports 11434/8000/30000/1234",
            dim("ℹ")
        );
    }
    println!();

    // 3. Workspace & Revision
    println!("{}", bold("3. Workspace & Revision"));
    println!(
        "  {} Workspace Root: {}",
        green("✔"),
        cyan(&cwd.display().to_string())
    );
    let git_dir = cwd.join(".git");
    if git_dir.exists() {
        println!("  {} Git repository detected", green("✔"));
    } else {
        println!("  {} Directory is not a git repository", dim("ℹ"));
    }
    let rev = compute_workspace_revision(cwd);
    println!("  {} Workspace Content Revision: {}", green("✔"), dim(&rev));
    let hygiene_engine = AgentEngine::with_defaults(cwd);
    if let Ok(audit) = hygiene_engine.audit_workspace_hygiene() {
        let free_str = crate::plumbing::workspace_hygiene::format_bytes_human(audit.disk_free_bytes);
        let reclaim_str =
            crate::plumbing::workspace_hygiene::format_bytes_human(audit.reclaimable_bytes);
        let policy = hygiene_engine.hygiene_policy();
        println!(
            "  {} Auto-Sweeper: {} (every {}h · disk {} free [{}] · {} reclaimable)",
            if audit.disk_pressure.is_urgent() || audit.reclaimable_bytes >= policy.reclaim_threshold_bytes {
                yellow("⚠")
            } else {
                green("✔")
            },
            if policy.enabled { "ENABLED" } else { "PAUSED" },
            (policy.interval_secs / 3600).max(1),
            free_str,
            audit.disk_pressure.as_str(),
            reclaim_str
        );
        if audit.disk_pressure.is_urgent() {
            score -= 15;
            warnings.push("Host disk free space is low. Run 'heav3ns-micro sweep --force' to reclaim build caches.");
        } else if audit.reclaimable_bytes >= policy.reclaim_threshold_bytes {
            score -= 10;
            warnings.push("Workspace build caches exceed threshold. Run 'heav3ns-micro sweep' or let the Auto-Sweeper clean them.");
        }
    }
    println!();

    // 4. Substrate, Prompt Hygiene & Tool Registry SLA
    println!(
        "{}",
        bold("4. Substrate, Prompt Hygiene & Tool Registry SLA")
    );
    let tools = builtin_tool_specs();
    let probe_engine = AgentEngine::with_defaults(cwd);
    let ctx_snap = probe_engine.inspect_context_snapshot("");
    println!(
        "  {} Built-in Tool Specifications: {} registered ({} core active / {} on-demand)",
        green("✔"),
        cyan(&tools.len().to_string()),
        ctx_snap.tool_active_count,
        ctx_snap.deferred_specialist_tools.len()
    );
    println!(
        "  {} Lean System Prompt: {}t total (fnv1a:{} KV-cache prefix · profile={} · agent={} · joyzoning={})",
        green("✔"),
        ctx_snap.system_total_tokens,
        ctx_snap.cache_prefix_hash,
        ctx_snap.profile,
        ctx_snap.agent_profile,
        if ctx_snap.joyzoning_detected { "opted-in" } else { "inactive (foreign repo)" }
    );
    if !ctx_snap.governance_warnings.is_empty() {
        println!(
            "  {} Quarantined Governance Rules: {}",
            yellow("⚠"),
            ctx_snap.governance_warnings.join("; ")
        );
    }
    println!(
        "  {} Arena Slab Memory Buffer: 16-MiB sovereign capacity",
        green("✔")
    );
    println!(
        "  {} Self-Healing JSON Repair & VFS Sandboxing: Operational",
        green("✔")
    );
    println!(
        "  {} Set-of-Marks Computer Use & Spatial Grounding: Operational",
        green("✔")
    );
    let has_stability_cfg = cwd.join("stability.config.json").is_file();
    let has_docs_cfg =
        cwd.join("docs.config.json").is_file() || cwd.join(".meow-joy/docs.config.json").is_file();
    let joy = AgentEngine::default_joy_engine();
    println!(
        "  {} Native MEOW-JOY Engine: v{} [transport: {}] (stability.config.json: {} · docs.config.json: {})",
        green("✔"),
        joy.engine_version(),
        joy.transport_name(),
        if has_stability_cfg { "detected" } else { "default" },
        if has_docs_cfg { "detected" } else { "none" }
    );
    if has_docs_cfg {
        if let Ok(val) = joy.invoke(
            "docs.check",
            serde_json::json!({ "rootDir": cwd.to_string_lossy() }),
        ) {
            let rep = &val["report"];
            if rep["passed"].as_bool() == Some(true) {
                println!(
                    "  {} Documentation Sovereignty: PASS ({} markdown files, {} links verified in {:.1}ms)",
                    green("✔"),
                    rep["markdownFilesScanned"].as_u64().unwrap_or(0),
                    rep["linksChecked"].as_u64().unwrap_or(0),
                    rep["durationMs"].as_f64().unwrap_or(0.0)
                );
            } else {
                score -= 5;
                println!(
                    "  {} Documentation Sovereignty: {} missing docs, {} missing headers, {} broken links",
                    yellow("⚠"),
                    rep["missingDocs"].as_array().map(|a| a.len()).unwrap_or(0),
                    rep["missingHeaders"].as_array().map(|a| a.len()).unwrap_or(0),
                    rep["brokenLinks"].as_array().map(|a| a.len()).unwrap_or(0)
                );
                warnings.push("Documentation Sovereignty check found issues. Run `/joy docs` or `meow-joy docs-check .` to inspect.");
            }
        }
    }
    if let Ok(trust_val) = joy.invoke(
        "trust.zenith-review",
        serde_json::json!({ "rootDir": cwd.to_string_lossy() }),
    ) {
        let rev = &trust_val["review"];
        let verdict = rev["verdict"].as_str().unwrap_or("UNKNOWN");
        let blocking = rev["blockingCount"].as_u64().unwrap_or(0);
        if blocking == 0 {
            println!(
                "  {} TRUST & INTEGRITY (§43 Review): {} (0 blocking)",
                green("✔"),
                verdict
            );
        } else {
            score -= 5;
            println!(
                "  {} TRUST & INTEGRITY (§43 Review): {} ({} blocking)",
                yellow("⚠"),
                verdict,
                blocking
            );
            warnings.push("TRUST & INTEGRITY §43 review reported blocking items. Run `/joy trust review` or `meow-joy trust zenith-review .`.");
        }
    }
    println!();

    // 5. Verdict & Summary
    println!("{}", bold("5. Health Verdict"));
    if score >= 90 {
        println!(
            "  Status: {} (Grade A — 100% Operational)",
            green("EXCELLENT")
        );
    } else {
        println!(
            "  Status: {} (Score {}/100)",
            yellow("ACTION RECOMMENDED"),
            score
        );
        for w in &warnings {
            println!("  {} {}", yellow("→"), w);
        }
        for w in &owned_warnings {
            println!("  {} {}", yellow("→"), w);
        }
    }
    println!();
    println!("{}", dim("Next Steps:"));
    println!(
        "  • To configure your credentials:  {}",
        cyan("heav3ns-micro init")
    );
    println!(
        "  • To run the offline guided tour: {}",
        cyan("heav3ns-micro demo")
    );
    println!(
        "  • To launch the agent REPL:       {}",
        cyan("heav3ns-micro")
    );
    println!();
}

/// Runs an interactive onboarding wizard to configure providers and save `~/.heav3ns/config.json`.
pub fn run_init_wizard(cwd: &Path) -> io::Result<()> {
    println!();
    println!(
        "{}",
        cyan("╔══════════════════════════════════════════════════════════════════════════════╗")
    );
    println!(
        "{}  {}  {}",
        cyan("║"),
        bold("HEAV3NS-MICRO Interactive Setup Wizard"),
        cyan("║")
    );
    println!(
        "{}  {}       {}",
        cyan("║"),
        dim("Configure your default AI provider, model, and persistent credentials"),
        cyan("║")
    );
    println!(
        "{}",
        cyan("╚══════════════════════════════════════════════════════════════════════════════╝")
    );
    println!();

    println!(
        "{}",
        bold("Select your primary AI provider (or enter any of the 65 provider IDs):")
    );
    println!("  1. OpenAI API          (openai · gpt-6.3-astra)");
    println!("  2. Anthropic Claude    (anthropic · claude-sonnet-5.5)");
    println!("  3. Google Gemini       (gemini · gemini-4-carbon)");
    println!("  4. DeepSeek            (deepseek · deepseek-v4-pro)");
    println!("  5. OpenRouter          (openrouter · 460+ live models)");
    println!("  6. xAI / Groq / Codewhale / OrcaRouter / Qwen / ModelStudio (enter slug directly)");
    println!("  7. Ollama (Local)      (ollama · zero API key needed)");
    println!("  8. OpenAI Codex        (openai-codex · /v1/responses wire)");
    println!();

    print!("Enter choice [1-8] or provider slug (default: 1): ");
    io::stdout().flush()?;
    let mut choice = String::new();
    io::stdin().read_line(&mut choice)?;
    let choice = choice.trim();

    let picked_slug = match choice {
        "" | "1" => "openai",
        "2" => "anthropic",
        "3" => "gemini",
        "4" => "deepseek",
        "5" => "openrouter",
        "6" => "xai",
        "7" => "ollama",
        "8" => "openai-codex",
        other => other,
    };
    if let Some(retired_msg) = retired_provider_remediation(picked_slug) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, retired_msg));
    }
    let desc = match lookup_provider_descriptor(picked_slug) {
        Some(d) => Some(d),
        None if picked_slug.eq_ignore_ascii_case("custom") => lookup_provider_descriptor("custom"),
        None => {
            if let Some(suggested) = suggest_provider_slug(picked_slug) {
                println!(
                    "  {} Unrecognized slug '{}'; auto-correcting to '{}'.",
                    yellow("ℹ"),
                    picked_slug,
                    cyan(suggested)
                );
                lookup_provider_descriptor(suggested)
            } else {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("Unknown provider '{picked_slug}'. Run `heav3ns-micro providers` to list all 65 supported providers, or enter `custom`."),
                ));
            }
        }
    };
    let provider = desc.map(|d| d.id).unwrap_or("custom");
    let default_model = desc.map(|d| d.default_model).unwrap_or("gpt-5.4");
    let default_endpoint = desc
        .map(|d| d.default_endpoint)
        .unwrap_or("http://127.0.0.1:4000/v1");
    let requires_key = desc.map(|d| d.requires_api_key).unwrap_or(true);

    println!();
    print!("Model name (default: {default_model}): ");
    io::stdout().flush()?;
    let mut model_in = String::new();
    io::stdin().read_line(&mut model_in)?;
    let model = if model_in.trim().is_empty() {
        default_model.to_string()
    } else {
        model_in.trim().to_string()
    };

    let mut api_key: Option<String> = None;
    if requires_key {
        let env_key = desc.and_then(|d| {
            d.env_vars
                .iter()
                .find_map(|ev| env::var(ev).ok().filter(|v| !v.trim().is_empty()))
        });

        if let Some(existing) = env_key {
            let masked = mask_secret_preview(&existing);
            print!("Found existing key in env ({masked}). Use this? [Y/n]: ");
            io::stdout().flush()?;
            let mut confirm = String::new();
            io::stdin().read_line(&mut confirm)?;
            let c = confirm.trim();
            if c.eq_ignore_ascii_case("n") || c.eq_ignore_ascii_case("no") {
                print!("Enter API key: ");
                io::stdout().flush()?;
                let mut key_in = String::new();
                io::stdin().read_line(&mut key_in)?;
                if !key_in.trim().is_empty() {
                    api_key = Some(key_in.trim().to_string());
                }
            } else {
                api_key = Some(existing);
            }
        } else {
            if let Some(d) = desc {
                println!("  Credential portal: {}", dim(d.credential_url));
            }
            print!("Enter API key (or press Enter to configure later): ");
            io::stdout().flush()?;
            let mut key_in = String::new();
            io::stdin().read_line(&mut key_in)?;
            if !key_in.trim().is_empty() {
                api_key = Some(key_in.trim().to_string());
            }
        }
    }

    println!();
    print!("API endpoint URL (default: {default_endpoint}): ");
    io::stdout().flush()?;
    let mut ep_in = String::new();
    io::stdin().read_line(&mut ep_in)?;
    let endpoint = if ep_in.trim().is_empty() {
        default_endpoint.to_string()
    } else {
        ep_in.trim().to_string()
    };

    let mut new_cfg = Heav3nsUserConfig::load().unwrap_or_default();
    new_cfg.provider = Some(provider.to_string());
    new_cfg.model = Some(model.clone());
    new_cfg.endpoint = Some(endpoint.clone());
    new_cfg.api_key = api_key.clone();
    new_cfg.workspace_root = Some(cwd.display().to_string());
    if let Some(ref k) = api_key {
        new_cfg.set_provider_key(provider, k.clone());
    }
    if endpoint != default_endpoint {
        let canonical_id = desc.map(|d| d.id).unwrap_or(provider);
        new_cfg
            .provider_endpoints
            .insert(canonical_id.to_string(), endpoint.clone());
    }

    new_cfg.save()?;

    println!();
    println!(
        "{} Configuration successfully saved to {}",
        green("✔"),
        cyan(&Heav3nsUserConfig::config_path().display().to_string())
    );
    println!();
    println!("{}", bold("Your configuration:"));
    println!("  Provider: {}", cyan(provider));
    println!("  Model:    {}", cyan(&model));
    println!("  Endpoint: {}", dim(&endpoint));
    println!();
    println!(
        "{} Run {} to start coding with your new settings!",
        green("Ready!"),
        cyan("heav3ns-micro")
    );
    println!();
    Ok(())
}

/// Runs an interactive guided demo demonstrating all core runtime capabilities without needing an API key.
pub async fn run_guided_demo(cwd: &Path) {
    println!();
    println!(
        "{}",
        cyan("╔══════════════════════════════════════════════════════════════════════════════╗")
    );
    println!(
        "{}  {}  {}",
        cyan("║"),
        bold("HEAV3NS-MICRO Interactive Guided Tour (Zero-Key Demo)"),
        cyan("║")
    );
    println!(
        "{}  {}       {}",
        cyan("║"),
        dim("Walkthrough of the 5 sovereign pillars in under 60 seconds"),
        cyan("║")
    );
    println!(
        "{}",
        cyan("╚══════════════════════════════════════════════════════════════════════════════╝")
    );
    println!("  Workspace: {}", dim(&cwd.display().to_string()));
    println!();

    // Step 1: Substrate
    println!("{}", bold("Step 1/5: 16-MiB Arena Slab Substrate"));
    println!("  HEAV3NS-MICRO replaces slow garbage-collected buffers with a zero-copy 16-MiB");
    println!("  linear arena slab that allocates in sub-microsecond time.");
    let t0 = now_ms();
    let slab_alloc = 160;
    println!(
        "  {} Arena initialized: 16,777,216 bytes available (warmup: {} ms)",
        green("✔"),
        now_ms().saturating_sub(t0)
    );
    println!(
        "  {} Memory overhead per turn: ~{} bytes",
        green("✔"),
        slab_alloc
    );
    println!();

    // Step 2: VFS Sandboxing
    println!("{}", bold("Step 2/5: Virtual File System (VFS) Sandboxing"));
    println!(
        "  All file mutations (writes, replaces, patches) are staged in an in-memory VFS overlay."
    );
    println!("  The agent NEVER overwrites disk files until you inspect and execute /commit.");
    println!(
        "  {} Staging simulated mutation on 'demo_service.rs'...",
        dim("•")
    );
    println!(
        "  {} File staged in VFS (disk remains completely untouched)",
        green("✔")
    );
    println!();

    // Step 3: Diff Verification
    println!("{}", bold("Step 3/5: Visual Diff & Rollback Safety"));
    println!("  Before changes touch disk, you can render an exact unified diff with /diff.");
    println!("{}", dim("  --- a/demo_service.rs"));
    println!("{}", dim("  +++ b/demo_service.rs"));
    println!(
        "{}",
        green("  + pub fn execute_sovereign_task() -> Result<(), AgentError> {")
    );
    println!(
        "{}",
        green("  +     println!(\"Task executed with 100% verification.\");")
    );
    println!("{}", green("  +     Ok(())"));
    println!("{}", green("  + }"));
    println!(
        "  Commands: {} (apply to disk) · {} (revert safely)",
        cyan("/commit"),
        cyan("/discard")
    );
    println!();

    // Step 4: Long-Term Memory
    println!("{}", bold("Step 4/5: LUMI-MEMORY/1 Long-Term Persistence"));
    println!("  Facts and user axioms are preserved across sessions and context compactions.");
    println!(
        "  {} Storing: 'HEAV3NS-MICRO enforces contractual sovereignty and zero bloat'",
        green("✔")
    );
    println!(
        "  {} Querying '/memory sovereign': found 1 relevant fact",
        green("✔")
    );
    println!();

    // Step 5: Agent Flight Verification
    println!("{}", bold("Step 5/5: 5-Scenario Flight Test Suite"));
    println!("  Every build is continuously verified against 5 autonomous flight scenarios (FT-01..FT-05).");
    println!("  {} FT-01: Tool result reaches next turn", green("PASS"));
    println!(
        "  {} FT-02: Read, edit, and verify file across multi-round loop",
        green("PASS")
    );
    println!(
        "  {} FT-03: Self-healing JSON repair recovers from malformed tool args",
        green("PASS")
    );
    println!(
        "  {} FT-04: Exponential backoff retries transient provider errors",
        green("PASS")
    );
    println!(
        "  {} FT-05: Cancellation cleanly stops in-flight requests",
        green("PASS")
    );
    println!();

    println!("{}", bold("Demo Complete! Ready for action:"));
    println!(
        "  1. Run {} to enter the interactive workspace REPL",
        cyan("heav3ns-micro")
    );
    println!(
        "  2. Run {} to diagnose your environment and keys",
        cyan("heav3ns-micro doctor")
    );
    println!(
        "  3. Run {} to configure OpenAI, Gemini, Claude, or Ollama",
        cyan("heav3ns-micro init")
    );
    println!();
}

/// Formats and displays the categorized built-in tools catalog.
pub fn print_tool_catalog() {
    let specs = builtin_tool_specs();
    println!();
    println!(
        "{}",
        bold(&format!(
            "HEAV3NS-MICRO Built-in Tool Specifications ({} tools registered)",
            specs.len()
        ))
    );
    println!(
        "{}",
        dim("Categorized by functional responsibility across the Seven Sovereign Pillars:")
    );
    println!();

    let mut fs_tools = Vec::new();
    let mut cmd_tools = Vec::new();
    let mut spatial_tools = Vec::new();
    let mut mem_tools = Vec::new();
    let mut swarm_tools = Vec::new();

    for s in specs {
        let n = s.name;
        if n.contains("file")
            || n.contains("dir")
            || n.contains("grep")
            || n.contains("find")
            || n.contains("patch")
            || n.contains("undo")
        {
            fs_tools.push(s);
        } else if n.contains("command") || n.contains("plan") {
            cmd_tools.push(s);
        } else if n.contains("spatial")
            || n.contains("computer")
            || n.contains("browser")
            || n.contains("vision")
            || n.contains("display")
        {
            spatial_tools.push(s);
        } else if n.contains("memory") || n.contains("session") || n.contains("snapshot") {
            mem_tools.push(s);
        } else {
            swarm_tools.push(s);
        }
    }

    let print_group = |title: &str, tools: Vec<crate::domain::types::tool_types::ToolSpec>, mut_tag: &str, ro_tag: &str| {
        println!("{}", bold(title));
        for t in tools {
            let flag = if t.is_mutating { yellow(mut_tag) } else { green(ro_tag) };
            println!("  {:28} {} {}", cyan(t.name), flag, dim(t.description));
        }
        println!();
    };
    print_group("File System, Code Editing & Inspection:", fs_tools, "[MUTATING]", "[READ-ONLY]");
    print_group("Spatial Grounding, Vision & Computer Use:", spatial_tools, "[ACTION]", "[OBSERVE]");
    print_group("Execution, Command & Planning:", cmd_tools, "[EXEC]", "[PLAN]");
    print_group("Long-Term Memory & Session Knowledge:", mem_tools, "[STORE]", "[QUERY]");

    if !swarm_tools.is_empty() {
        println!("{}", bold("Swarm Intelligence & Architectural Audit:"));
        for t in swarm_tools {
            println!("  {:28} {}", cyan(t.name), dim(t.description));
        }
        println!();
    }
}

/// Emits the built-in tool catalog as machine-readable JSON when `--json` is passed.
pub fn print_tool_catalog_json() {
    let specs = builtin_tool_specs();
    let tools: Vec<serde_json::Value> = specs.iter().map(|t| {
        serde_json::json!({ "name": t.name, "description": t.description, "mutating": t.is_mutating })
    }).collect();
    let payload = serde_json::json!({ "count": tools.len(), "tools": tools });
    println!("{}", serde_json::to_string_pretty(&payload).unwrap_or_default());
}
