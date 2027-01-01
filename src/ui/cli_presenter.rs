// [LAYER: UI]
use crate::domain::types::provider_registry::lookup_provider_descriptor;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct Heav3nsUserConfig {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub endpoint: Option<String>,
    pub api_key: Option<String>,
    pub workspace_root: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub provider_keys: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub provider_endpoints: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wire_dialect: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fallback_providers: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_models: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hygiene_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hygiene_interval_hours: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hygiene_reclaim_threshold_mb: Option<u64>,
}

impl Heav3nsUserConfig {
    pub fn redacted_for_display(&self) -> Self {
        let mut out = self.clone();
        out.api_key = out
            .api_key
            .as_deref()
            .map(crate::plumbing::text_tokens::mask_secret_preview);
        for v in out.provider_keys.values_mut() {
            *v = crate::plumbing::text_tokens::mask_secret_preview(v);
        }
        out
    }

    pub fn config_dir() -> PathBuf {
        if let Ok(home) = env::var("HOME") {
            if !home.trim().is_empty() {
                return PathBuf::from(home).join(".heav3ns");
            }
        }
        env::temp_dir().join("heav3ns-state")
    }

    pub fn config_path() -> PathBuf {
        Self::config_dir().join("config.json")
    }

    /// Non-mutating read-only load for diagnostics (`doctor`), reporting JSON errors without modifying disk.
    pub fn load_diagnostic() -> Result<Option<Self>, String> {
        let path = Self::config_path();
        if !path.exists() {
            return Ok(None);
        }
        let content = fs::read_to_string(&path)
            .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
        serde_json::from_str::<Self>(&content)
            .map(Some)
            .map_err(|e| format!("Invalid JSON in {}: {e}", path.display()))
    }

    pub fn load() -> Option<Self> {
        Self::load_from_path(&Self::config_path())
    }

    /// Loads config from `path`, refusing symlinks and transparently recovering from `<path>.bak`
    /// if the primary file suffered mid-crash corruption (while preserving `.corrupt.<pid>` forensics).
    pub fn load_from_path(path: &Path) -> Option<Self> {
        if fs::symlink_metadata(path)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
        {
            return None;
        }
        if let Ok(content) = fs::read_to_string(path) {
            match serde_json::from_str(&content) {
                Ok(cfg) => return Some(cfg),
                Err(_) => {
                    // Preserve corrupted config so subsequent saves do not silently destroy user keys.
                    let backup =
                        path.with_extension(format!("json.corrupt.{}", std::process::id()));
                    let _ = fs::copy(path, &backup);
                }
            }
        }
        // Crash-safe `.bak` shadow recovery (refusing symlinked shadow)
        let bak = PathBuf::from(format!("{}.bak", path.display()));
        if fs::symlink_metadata(&bak)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
        {
            return None;
        }
        let bak_content = fs::read_to_string(&bak).ok()?;
        serde_json::from_str(&bak_content).ok()
    }

    pub fn save(&self) -> io::Result<()> {
        Self::save_to_path(self, &Self::config_path())
    }

    /// Atomically persists config to `path` with `0o600` permissions, symlink refusal, and a
    /// `0o600` `.bak` shadow copy of the previously valid file for crash recovery.
    pub fn save_to_path(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
            }
        }
        if fs::symlink_metadata(path)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Refusing symlink config target",
            ));
        }
        // Snapshot previous valid config into `0o600` `.bak` shadow before atomic swap
        let bak = PathBuf::from(format!("{}.bak", path.display()));
        if path.is_file()
            && !fs::symlink_metadata(&bak)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false)
        {
            if let Ok(prev) = fs::read(path) {
                if serde_json::from_slice::<Self>(&prev).is_ok() {
                    let _ = Self::write_private_atomic(&bak, &prev);
                }
            }
        }
        let json_str = serde_json::to_string_pretty(self)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        Self::write_private_atomic(path, json_str.as_bytes())
    }

    fn write_private_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
        static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = PathBuf::from(format!(
            "{}.tmp.{}.{}",
            path.display(),
            std::process::id(),
            seq
        ));
        #[cfg(unix)]
        {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&tmp)?;
            f.write_all(bytes)?;
        }
        #[cfg(not(unix))]
        fs::write(&tmp, bytes)?;
        if let Err(e) = fs::rename(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        Ok(())
    }

    /// Parses workspace `.env` into an immutable map without mutating process-wide `std::env` (thread-safe under Tokio).
    pub fn read_dotenv_map(workspace: &Path) -> BTreeMap<String, String> {
        let mut map = BTreeMap::new();
        let env_file = workspace.join(".env");
        if let Ok(content) = fs::read_to_string(env_file) {
            for line in content.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() || trimmed.starts_with('#') {
                    continue;
                }
                let stripped = trimmed.strip_prefix("export ").unwrap_or(trimmed).trim();
                if let Some((k, v)) = stripped.split_once('=') {
                    let key = k.trim();
                    let raw_v = v.trim();
                    let val = if raw_v.starts_with('"') || raw_v.starts_with('\'') {
                        raw_v.trim_matches('"').trim_matches('\'')
                    } else {
                        raw_v
                            .split_once('#')
                            .map(|(a, _)| a.trim())
                            .unwrap_or(raw_v)
                    };
                    if !key.is_empty() && !val.is_empty() {
                        map.insert(key.to_string(), val.to_string());
                    }
                }
            }
        }
        map
    }

    /// Resolves an environment variable first from `std::env`, then from the parsed workspace `.env` map.
    pub fn resolve_env_or_dotenv(key: &str, dotenv: &BTreeMap<String, String>) -> Option<String> {
        env::var(key)
            .ok()
            .filter(|s| !s.is_empty())
            .or_else(|| dotenv.get(key).cloned().filter(|s| !s.is_empty()))
    }

    /// Returns a merged `secret_slot -> key` map combining `provider_keys` and legacy `api_key`,
    /// resolving `"keychain:<slot>"` sentinels through the `ICoreRuntime` vault port.
    pub fn effective_provider_keys(&self) -> BTreeMap<String, String> {
        let vault = crate::domain::interfaces::runtime_port::core_runtime().secret_vault();
        let store = crate::core::engine::AgentEngine::key_health_store();
        self.effective_provider_keys_with_stores(vault.as_ref(), Some(store.as_ref()))
    }

    pub fn effective_provider_keys_with_vault(&self, vault: &dyn crate::domain::interfaces::ISecretVault) -> BTreeMap<String, String> {
        self.effective_provider_keys_with_stores(vault, None)
    }

    fn resolve_vault_sentinel(vault: &dyn crate::domain::interfaces::ISecretVault, raw: &str) -> Option<String> {
        let t = raw.trim();
        if t.is_empty() { return None; }
        t.strip_prefix("keychain:").filter(|s| !s.trim().is_empty()).map_or_else(|| Some(t.to_string()), |a| vault.get_secret(a).ok().flatten())
    }

    pub fn effective_provider_keys_with_stores(&self, vault: &dyn crate::domain::interfaces::ISecretVault, key_health: Option<&dyn crate::domain::interfaces::IKeyHealthStore>) -> BTreeMap<String, String> {
        let mut keys = BTreeMap::new();
        let is_dead = |s: &str, k: &str| key_health.is_some_and(|st| st.quarantined_entry(s, k).is_some());
        for (slot, raw) in &self.provider_keys {
            if let Some(res) = Self::resolve_vault_sentinel(vault, raw) { if !is_dead(slot, &res) { keys.insert(slot.clone(), res); } }
        }
        if let (Some(prov), Some(k)) = (self.provider.as_deref(), self.api_key.as_deref()) {
            if let Some(res) = Self::resolve_vault_sentinel(vault, k) {
                let slot = lookup_provider_descriptor(prov).map(|d| d.secret_slot.to_string()).unwrap_or_else(|| prov.trim().to_ascii_lowercase());
                if !is_dead(&slot, &res) { keys.entry(slot).or_insert(res); }
            }
        }
        keys
    }

    pub fn set_provider_key(&mut self, provider_or_slot: &str, key: String) {
        let slot = lookup_provider_descriptor(provider_or_slot)
            .map(|d| d.secret_slot.to_string())
            .unwrap_or_else(|| provider_or_slot.trim().to_ascii_lowercase());
        let trimmed = key.trim();
        let matches_legacy = self.provider.as_deref().is_some_and(|p| lookup_provider_descriptor(p).map(|d| d.secret_slot == slot).unwrap_or_else(|| p.trim().eq_ignore_ascii_case(&slot)));
        if trimmed.is_empty() { self.provider_keys.remove(&slot); if matches_legacy { self.api_key = None; } }
        else { self.provider_keys.insert(slot, trimmed.to_string()); if matches_legacy { self.api_key = None; } }
    }

    pub fn record_recent_selection(&mut self, provider: &str, model: &str, reasoning: &str) {
        let p = provider.trim();
        let m = model.trim();
        if p.is_empty() || m.is_empty() {
            return;
        }
        let r = if reasoning.trim().is_empty() {
            "default"
        } else {
            reasoning.trim()
        };
        let prefix = format!("{p}|{m}|");
        self.recent_models
            .retain(|entry| !entry.starts_with(&prefix));
        self.recent_models.insert(0, format!("{p}|{m}|{r}"));
        self.recent_models.truncate(8);
    }

    pub fn parsed_recent_selections(&self) -> Vec<(String, String, String)> {
        self.recent_models
            .iter()
            .filter_map(|raw| {
                let mut it = raw.splitn(3, '|');
                let p = it.next()?.trim();
                let m = it.next()?.trim();
                let r = it.next().unwrap_or("default").trim();
                if p.is_empty() || m.is_empty() {
                    None
                } else {
                    Some((
                        p.to_string(),
                        m.to_string(),
                        if r.is_empty() {
                            "default".to_string()
                        } else {
                            r.to_string()
                        },
                    ))
                }
            })
            .collect()
    }
}

#[derive(Debug, Clone)]
pub struct CliOptions {
    pub mode: RunMode,
    pub format: String,
    pub output: Option<PathBuf>,
    pub cwd: PathBuf,
    pub model: Option<String>,
    pub provider: Option<String>,
    pub endpoint: Option<String>,
    pub reasoning_effort: Option<String>,
    pub wire_dialect: Option<String>,
    pub profile: Option<String>,
    pub resource_profile: Option<String>,
    pub prompt: Option<String>,
    pub stress: bool,
    pub last_only: bool,
    pub local_only: bool,
    pub tests_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunMode {
    FlightTest,
    Bench,
    ResilienceBench { iterations: usize },
    QueueBench { iterations: usize, disk: bool },
    WorkBench { items: usize },
    Smoke,
    HeadlessProbe,
    StdioWorker,
    McpServer { allow_direct_tools: bool },
    CdpBroker { action: String },
    SinglePrompt,
    Interactive,
    Doctor,
    Pressure {
        args: Vec<String>,
    },
    Sweep {
        dry_run: bool,
        force: bool,
        status_only: bool,
    },
    Context,
    Receipts,
    PreviewRequest,
    Models { refresh: bool },
    Providers,
    Init,
    Demo,
    Tools,
    ConfigShow,
    ConfigSet { key: String, value: String },
    ConfigSweepKeys { apply: bool },
    Help,
    Version,
}

pub fn parse_args() -> CliOptions {
    parse_args_from(env::args().skip(1).collect())
}

pub fn parse_args_from(args: Vec<String>) -> CliOptions {
    let mut opts = CliOptions {
        mode: RunMode::Interactive,
        format: "text".to_string(),
        output: None,
        cwd: env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        model: None,
        provider: None,
        endpoint: None,
        reasoning_effort: None,
        wire_dialect: None,
        profile: None,
        resource_profile: None,
        prompt: None,
        stress: false,
        last_only: false,
        local_only: false,
        tests_dir: None,
    };

    if args.is_empty() {
        return opts;
    }

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "doctor" | "--doctor" => {
                opts.mode = RunMode::Doctor;
            }
            "pressure" | "--pressure" | "majo" | "--majo" => {
                let mut rest = Vec::new();
                let mut j = i + 1;
                while j < args.len() {
                    if args[j] == "--cwd" {
                        if let Some(v) = args.get(j + 1) {
                            opts.cwd = PathBuf::from(v);
                            j += 2;
                            continue;
                        }
                    }
                    rest.push(args[j].clone());
                    j += 1;
                }
                opts.mode = RunMode::Pressure { args: rest };
                break;
            }
            "sweep" | "--sweep" | "hygiene" | "--hygiene" => {
                let dry_run = args
                    .iter()
                    .any(|a| matches!(a.as_str(), "--dry-run" | "--audit" | "audit" | "dry-run"));
                let force = args
                    .iter()
                    .any(|a| matches!(a.as_str(), "--force" | "-f" | "force"));
                let status_only = args
                    .iter()
                    .any(|a| matches!(a.as_str(), "--status" | "status"));
                opts.mode = RunMode::Sweep {
                    dry_run,
                    force,
                    status_only,
                };
            }
            "context" | "--context" => {
                opts.mode = RunMode::Context;
            }
            "receipts" | "--receipts" => {
                opts.mode = RunMode::Receipts;
            }
            "preview-request" | "--preview-request" => {
                opts.mode = RunMode::PreviewRequest;
            }
            "models" | "--models" => {
                let refresh = args.iter().any(|a| a == "--refresh" || a == "refresh");
                opts.mode = RunMode::Models { refresh };
            }
            "providers" | "--providers" => {
                opts.mode = RunMode::Providers;
            }
            "--refresh" => {
                if let RunMode::Models { ref mut refresh } = opts.mode {
                    *refresh = true;
                }
            }
            "--last" => {
                opts.last_only = true;
            }
            "init" | "--init" | "setup" => {
                opts.mode = RunMode::Init;
            }
            "demo" | "--demo" | "tutorial" | "tour" => {
                opts.mode = RunMode::Demo;
            }
            "tools" | "--tools" => {
                opts.mode = RunMode::Tools;
            }
            "config" => {
                if let Some(sub) = args.get(i + 1) {
                    if sub == "set" {
                        if let (Some(k), Some(v)) = (args.get(i + 2), args.get(i + 3)) {
                            opts.mode = RunMode::ConfigSet {
                                key: k.clone(),
                                value: v.clone(),
                            };
                            i += 3;
                        } else {
                            opts.mode = RunMode::ConfigShow;
                            i += 1;
                        }
                    } else if matches!(sub.as_str(), "sweep-keys" | "sweep") {
                        let apply = args.iter().any(|a| a == "--apply" || a == "--force");
                        opts.mode = RunMode::ConfigSweepKeys { apply };
                        i += 1;
                    } else if sub == "show" {
                        opts.mode = RunMode::ConfigShow;
                        i += 1;
                    } else {
                        opts.mode = RunMode::ConfigShow;
                    }
                } else {
                    opts.mode = RunMode::ConfigShow;
                }
            }
            "flight" | "--flight" | "--benchmark-flight" => opts.mode = RunMode::FlightTest,
            "bench" | "--bench" => opts.mode = RunMode::Bench,
            "resilience-bench" | "--resilience-bench" => {
                let iterations = args.iter().position(|a| a == "--iterations").and_then(|p| args.get(p + 1)).and_then(|v| v.parse::<usize>().ok()).unwrap_or(2_000).clamp(100, 100_000);
                opts.mode = RunMode::ResilienceBench { iterations };
            }
            "queue-bench" | "--queue-bench" => {
                let iterations = args.iter().position(|a| a == "--iterations").and_then(|p| args.get(p + 1)).and_then(|v| v.parse::<usize>().ok()).unwrap_or(5_000).clamp(100, 200_000);
                let disk = args.iter().any(|a| a == "--disk" || a == "--fsync");
                opts.mode = RunMode::QueueBench { iterations, disk };
            }
            "work-bench" | "--work-bench" => {
                let items = args
                    .iter()
                    .position(|a| a == "--items" || a == "--units")
                    .and_then(|p| args.get(p + 1))
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(6)
                    .clamp(4, 16);
                opts.mode = RunMode::WorkBench { items };
            }
            "--stress" => opts.stress = true,
            "--local-only" | "--air-gap" => opts.local_only = true,
            "--tests-dir" => {
                if let Some(v) = args.get(i + 1) {
                    opts.tests_dir = Some(PathBuf::from(v));
                    i += 1;
                }
            }
            "smoke" | "--smoke" => opts.mode = RunMode::Smoke,
            "headless-probe" | "--headless-probe" => opts.mode = RunMode::HeadlessProbe,
            "--resource-profile" => {
                if let Some(v) = args.get(i + 1) {
                    opts.resource_profile = Some(v.clone());
                    i += 1;
                }
            }
            "stdio" | "--stdio" | "--worker" | "--desktop-worker" | "--desktop-account" => {
                opts.mode = RunMode::StdioWorker
            }
            "mcp" | "--mcp" => {
                let allow_direct = args.iter().any(|a| a == "--allow-direct-tools")
                    || std::env::var("HEAV3NS_MCP_ALLOW_DIRECT_TOOLS").is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
                opts.mode = RunMode::McpServer { allow_direct_tools: allow_direct };
            }
            "cdp-broker" | "--cdp-broker" => {
                let action = if args.iter().any(|a| a == "--status" || a == "status") { "status" }
                    else if args.iter().any(|a| a == "--stop" || a == "stop") { "stop" }
                    else if args.iter().any(|a| a == "--connect" || a == "connect") { "connect" }
                    else if args.iter().any(|a| a == "--lock" || a == "lock") { "lock" }
                    else if args.iter().any(|a| a == "--unlock" || a == "unlock") { "unlock" }
                    else { "serve" };
                opts.mode = RunMode::CdpBroker { action: action.to_string() };
            }
            "--allow-direct-tools" | "--status" | "--stop" | "--connect" | "--lock" | "--unlock" => {}
            "help" | "-h" | "--help" => opts.mode = RunMode::Help,
            "version" | "-v" | "-V" | "--version" => opts.mode = RunMode::Version,
            "--json" => opts.format = "json".to_string(),
            "--format" => { if let Some(v) = args.get(i + 1) { opts.format = v.clone(); i += 1; } }
            "--output" | "-o" => { if let Some(v) = args.get(i + 1) { opts.output = Some(PathBuf::from(v)); i += 1; } }
            "--cwd" => { if let Some(v) = args.get(i + 1) { opts.cwd = PathBuf::from(v); i += 1; } }
            "--model" | "-m" => { if let Some(v) = args.get(i + 1) { opts.model = Some(v.clone()); i += 1; } }
            "--provider" => {
                if let Some(v) = args.get(i + 1) {
                    opts.provider = Some(v.clone());
                    i += 1;
                }
            }
            "--endpoint" => {
                if let Some(v) = args.get(i + 1) {
                    opts.endpoint = Some(v.clone());
                    i += 1;
                }
            }
            "--reasoning" | "--effort" => {
                if let Some(v) = args.get(i + 1) {
                    opts.reasoning_effort = Some(v.clone());
                    i += 1;
                }
            }
            "--wire" => {
                if let Some(v) = args.get(i + 1) {
                    opts.wire_dialect = Some(v.clone());
                    i += 1;
                }
            }
            "--profile" => {
                if let Some(v) = args.get(i + 1) {
                    opts.profile = Some(v.clone());
                    i += 1;
                }
            }
            "run" => {
                if let Some(v) = args.get(i + 1) {
                    opts.prompt = Some(v.clone());
                    opts.mode = RunMode::SinglePrompt;
                    i += 1;
                }
            }
            "--prompt" | "-p" => {
                if let Some(v) = args.get(i + 1) {
                    opts.prompt = Some(v.clone());
                    opts.mode = RunMode::SinglePrompt;
                    i += 1;
                }
            }
            other
                if !other.starts_with('-')
                    && opts.prompt.is_none()
                    && opts.mode == RunMode::Interactive =>
            {
                opts.prompt = Some(other.to_string());
                opts.mode = RunMode::SinglePrompt;
            }
            _ => {}
        }
        i += 1;
    }
    opts
}

pub fn print_help() {
    let ver = env!("CARGO_PKG_VERSION");
    let tool_count = crate::core::tool_specs::builtin_tool_specs().len();
    println!(
        "HEAV3NS-MICRO v{ver} — Sovereign Agentic Coding Runtime
Distilled from LUMI-NEW (zero bloat, 16-MiB Arena slab, self-healing tool parser, {tool_count} native tools)

USAGE:
  heav3ns-micro [COMMAND] [OPTIONS] [PROMPT]

START HERE:
  heav3ns-micro                  Launch interactive agent workspace REPL (default)
  heav3ns-micro init             Run interactive setup wizard to configure providers & keys
  heav3ns-micro demo             Run instant zero-key guided tour of tools, VFS & memory
  heav3ns-micro doctor           Audit environment credentials, local AI, and runtime SLA
  heav3ns-micro pressure [SUB]   Run MEOW-JOY PRESSURE-COOKER (invoke|list|status|gate|dossier|deploy)
  heav3ns-micro sweep            Sweep stale build caches & compact .git (--dry-run, --force, --status)
  heav3ns-micro context          Inspect token budget HUD, KV-cache prefix, and tool routing
  heav3ns-micro preview-request  Zero-side-effect outbound wire manifest & byte accounting
  heav3ns-micro providers        Audit all 65+ supported sovereign providers & wire dialects
  heav3ns-micro models           Inspect frontier model catalog (--refresh for live OpenRouter sync)
  heav3ns-micro receipts         Inspect prose-free CAS turn receipts (--last, --json)
  heav3ns-micro tools            Explore {tool_count} built-in tools across all 7 Sovereign Pillars (--json for schema list)

CORE COMMANDS:
  run <PROMPT>                   Execute a single agent turn and output the result
  config show                    Display current user settings from ~/.heav3ns/config.json
  config set <KEY> <VALUE>       Update setting (provider, model, endpoint, key, key.<provider>, endpoint.<provider>, reasoning, wire, profile, fallbacks)
  config sweep-keys [--apply]    Detect/unify legacy api_key drift and sweep quarantined dead keys (--json)
  flight                         Run the 5-scenario Agent Flight Test suite (FT-01..FT-05)
  bench                          Run substrate micro-benchmarks + flight suite
  resilience-bench               Run empirical ADR-0022/0023 resilience adapter benchmarks (--iterations N)
  work-bench                     Run 3-trial Work DAG Coordination benchmark suite (--items N)
  smoke                          Run deterministic runtime self-check & smoke verification
  stdio                          Run multiplexed async JSONL stdio worker protocol
  mcp                            Run native MCP JSON-RPC 2.0 stdio server (29 bots-first controls; --allow-direct-tools to unlock direct mutating bypass)
  version                        Print runtime version

OPTIONS:
  -m, --model <NAME>             Model name (e.g. gpt-6.3-astra, claude-sonnet-5.5, deepseek-v4-pro)
  --provider <NAME>              Any of 65+ providers (openai, openai-codex, anthropic, gemini, deepseek, xai, groq, mistral, qwen, moonshot, zai, nvidia-nim, together, openrouter, ollama, ...)
  --reasoning <LEVEL>            Reasoning effort dial: low, medium, high, xhigh, off
  --wire <DIALECT>               Explicit wire override: chat_completions, openai_responses, anthropic_messages, google_gemini
  --local-only                   Air-gap egress lock: block all non-loopback HTTP(S) requests fail-closed
  --profile <ID>                 Agent profile (joyzoning-architect, strict-ci, fast-patch, research-readonly)
  --endpoint <URL>               Custom API endpoint URL (default depends on provider)
  --cwd <DIR>                    Workspace root directory (default: current directory)
  -p, --prompt <TEXT>            Execute single agent prompt and exit
  --last                         Show only the latest turn receipt (combinable with `--json`)
  --json                         Emit machine-readable JSON output
  --format <text|json>           Output format for flight and bench (default: text)
  -o, --output <PATH>            Write flight report JSON to file
  -v, --version                  Show version number
  -h, --help                     Show this help message

SUPPORTED PROVIDERS:
  • OpenAI:        export OPENAI_API_KEY=\"sk-...\" (default model: gpt-6.3-astra)
  • ChatGPT OAuth: openai-codex via ChatGPT account store (~/.heav3ns/accounts.json)
  • Google Gemini: export GEMINI_API_KEY=\"...\"   (heav3ns-micro --provider gemini -m gemini-2.0-flash)
  • Anthropic:     export ANTHROPIC_API_KEY=\"...\" (heav3ns-micro --provider anthropic -m claude-3-5-sonnet-20241022)
  • OpenRouter:    export OPENROUTER_API_KEY=\"...\" (heav3ns-micro --provider openrouter -m anthropic/claude-3.7-sonnet)
  • DeepSeek/Groq: export DEEPSEEK_API_KEY / GROQ_API_KEY / XAI_API_KEY
  • Ollama:        Zero key needed! Auto-detected on localhost:11434 (heav3ns-micro --provider ollama -m llama3.2)
  • Local/vLLM:    heav3ns-micro --endpoint http://localhost:8000/v1 -m custom-model

INTERACTIVE REPL SLASH COMMANDS:
  /help       List all 30+ slash commands     /mode       Step 5-stop execution posture
  /context    Visual token budget & HUD       /preview    Outbound wire manifest & bytes
  /receipts   Prose-free CAS turn receipts    /undo       Path-scoped CAS turn rollback
  /profile    Switch Agent Profile / CI gate  /ci         Run Joyzoning CI gate on demand
  /diff       Unified LCS diff of changes     /commit     Commit staged VFS changes to disk
  /doctor     Inspect SLA and environment     /sweep      Audit or sweep stale build caches
  /tools      Core + 8-LRU deferred tools     /stats      Arena & token allocation stats
  /exit       Exit interactive REPL

EXAMPLES:
  # 1. First time setup:
  heav3ns-micro init

  # 2. Test without any API key:
  heav3ns-micro demo

  # 3. Diagnose your setup:
  heav3ns-micro doctor

  # 4. Use free local Ollama:
  heav3ns-micro --provider ollama -m llama3.2

  # 5. Execute a quick prompt:
  heav3ns-micro \"Inspect src/main.rs and summarize the CLI options\"
"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_args_subcommands() {
        let opt_doc = parse_args_from(vec!["doctor".into()]);
        assert_eq!(opt_doc.mode, RunMode::Doctor);

        let opt_ctx = parse_args_from(vec!["context".into(), "--json".into()]);
        assert_eq!(opt_ctx.mode, RunMode::Context);
        assert_eq!(opt_ctx.format, "json");

        let opt_init = parse_args_from(vec!["init".into()]);
        assert_eq!(opt_init.mode, RunMode::Init);

        let opt_demo = parse_args_from(vec!["demo".into()]);
        assert_eq!(opt_demo.mode, RunMode::Demo);

        let opt_tools = parse_args_from(vec!["tools".into()]);
        assert_eq!(opt_tools.mode, RunMode::Tools);

        let opt_flight = parse_args_from(vec!["flight".into()]);
        assert_eq!(opt_flight.mode, RunMode::FlightTest);

        let opt_cfg_set = parse_args_from(vec![
            "config".into(),
            "set".into(),
            "provider".into(),
            "gemini".into(),
        ]);
        assert_eq!(
            opt_cfg_set.mode,
            RunMode::ConfigSet {
                key: "provider".into(),
                value: "gemini".into()
            }
        );

        let opt_run = parse_args_from(vec!["run".into(), "hello world".into()]);
        assert_eq!(opt_run.mode, RunMode::SinglePrompt);
        assert_eq!(opt_run.prompt, Some("hello world".into()));

        let opt_raw_prompt = parse_args_from(vec!["write unit test".into()]);
        assert_eq!(opt_raw_prompt.mode, RunMode::SinglePrompt);
        assert_eq!(opt_raw_prompt.prompt, Some("write unit test".into()));

        let opt_ver = parse_args_from(vec!["--version".into()]);
        assert_eq!(opt_ver.mode, RunMode::Version);
        let opt_v = parse_args_from(vec!["-v".into()]);
        assert_eq!(opt_v.mode, RunMode::Version);

        let opt_rec = parse_args_from(vec!["receipts".into(), "--last".into(), "--json".into()]);
        assert_eq!(opt_rec.mode, RunMode::Receipts);
        assert!(opt_rec.last_only);
        assert_eq!(opt_rec.format, "json");

        let opt_prev = parse_args_from(vec!["preview-request".into(), "--json".into()]);
        assert_eq!(opt_prev.mode, RunMode::PreviewRequest);

        let opt_prov = parse_args_from(vec![
            "providers".into(),
            "--reasoning".into(),
            "high".into(),
            "--wire".into(),
            "openai-responses".into(),
        ]);
        assert_eq!(opt_prov.mode, RunMode::Providers);
        assert_eq!(opt_prov.reasoning_effort.as_deref(), Some("high"));
        assert_eq!(opt_prov.wire_dialect.as_deref(), Some("openai-responses"));

        let mut ucfg = Heav3nsUserConfig::default();
        ucfg.set_provider_key("openai", "sk-openai-slot".into());
        ucfg.set_provider_key("deepseek-anthropic", "sk-ds-slot".into());
        let vault = ucfg.effective_provider_keys();
        assert_eq!(
            vault.get("openai").map(String::as_str),
            Some("sk-openai-slot")
        );
        assert_eq!(
            vault.get("deepseek").map(String::as_str),
            Some("sk-ds-slot")
        );
        assert_eq!(vault.get("anthropic"), None);
    }
}
