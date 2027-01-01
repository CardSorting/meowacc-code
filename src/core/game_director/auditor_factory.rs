// [LAYER: CORE]
//! Factory-Pattern `GameDirectorAuditorFactory` producing strictly domain-isolated
//! `IGameDirectorAuditor` instances (`DesignBibleAuditor`, `WebGameAuditor`,
//! `EngineNativeAuditor`, `EconomyAndLiveOpsAuditor`, `TabletopAndCardAuditor`).
//! Eliminates cross-domain context poisoning while inspecting real game code, assets & GDDs.

use crate::domain::interfaces::game_director::{GameAuditContext, GameDomain, IGameDirectorAuditor};
use crate::plumbing::game_director::{audit_engine_artifacts, audit_gdd_bible, list_concepts_compact, simulate_machinations_economy, synthesize_game_director_sweep, GameGenreFactory, GameGenreProfile, GameImageSample, GameSourceSample};
use meow_joy::plumbing::jsonb::decode_jsonb_or_json;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const GDD_CANDIDATES: &[&str] = &[
    "design/game_design_bible.jsonb",
    "design/gdd.jsonb",
    "game_design_bible.jsonb",
    "gdd.jsonb",
    "docs/gdd.jsonb",
];

fn find_first_existing(cwd: &Path, candidates: &[&str]) -> Option<PathBuf> {
    candidates.iter().map(|rel| cwd.join(rel)).find(|p| p.is_file())
}

fn dir_has_extension(dir: &Path, exts: &[&str]) -> bool {
    let Ok(rd) = fs::read_dir(dir) else { return false };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_file() {
            if let Some(e) = p.extension().and_then(|s| s.to_str()) {
                if exts.iter().any(|want| e.eq_ignore_ascii_case(want)) {
                    return true;
                }
            }
        }
    }
    false
}

fn collect_bounded_files(
    root: &Path,
    rel_dirs: &[&str],
    exts: &[&str],
    max_files: usize,
) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut queue: Vec<PathBuf> = rel_dirs.iter().map(|d| root.join(d)).filter(|p| p.is_dir()).collect();
    if queue.is_empty() {
        queue.push(root.to_path_buf());
    }
    while let Some(dir) = queue.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if out.len() >= max_files {
                return out;
            }
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if matches!(name, "node_modules" | "target" | ".git" | "dist" | "build" | ".godot" | "Library") {
                continue;
            }
            if p.is_dir() {
                if queue.len() < 48 {
                    queue.push(p);
                }
            } else if p.is_file() {
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                if exts.iter().any(|w| *w == ext) {
                    let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                    out.push((rel, p));
                }
            }
        }
    }
    out
}

fn load_gdd_if_present(ctx: &GameAuditContext) -> Result<Option<(String, Value)>, String> {
    let target = ctx
        .path
        .as_deref()
        .map(|p| ctx.cwd.join(p))
        .filter(|p| p.is_file())
        .or_else(|| find_first_existing(&ctx.cwd, GDD_CANDIDATES));
    let Some(path) = target else { return Ok(None) };
    let rel = path.strip_prefix(&ctx.cwd).unwrap_or(&path).to_string_lossy().replace('\\', "/");
    let bytes = fs::read(&path).map_err(|e| format!("Failed to read GDD '{rel}': {e}"))?;
    let val: Value = decode_jsonb_or_json(&bytes).map_err(|e| format!("Invalid GDD JSONB '{rel}': {e}"))?;
    Ok(Some((rel, val)))
}

fn detect_engine_signature(cwd: &Path) -> &'static str {
    if cwd.join("project.godot").is_file() {
        "godot"
    } else if cwd.join("ProjectSettings/ProjectVersion.txt").is_file() || dir_has_extension(&cwd.join("Assets"), &["cs", "unity"]) {
        "unity"
    } else if dir_has_extension(cwd, &["uproject"]) {
        "unreal"
    } else if cwd.join("Cargo.toml").is_file()
        && fs::read_to_string(cwd.join("Cargo.toml"))
            .map(|c| c.contains("bevy") || c.contains("macroquad") || c.contains("ggez") || c.contains("fyrox"))
            .unwrap_or(false)
    {
        "bevy_rust"
    } else if cwd.join("main.lua").is_file() {
        "love2d"
    } else if cwd.join("index.html").is_file() || dir_has_extension(&cwd.join("src"), &["ts", "js", "tsx", "jsx"]) {
        "web_canvas"
    } else if dir_has_extension(cwd, &["py"]) || dir_has_extension(&cwd.join("src"), &["py"]) {
        "pygame_python"
    } else {
        "gdd_only"
    }
}

fn scan_code_and_assets(ctx: &GameAuditContext, engine_kind: &str, require_rt_feel: bool) -> Value {
    let src_files = collect_bounded_files(
        &ctx.cwd,
        &["src", "scripts", "Assets", "game"],
        &["ts", "js", "tsx", "jsx", "gd", "cs", "rs", "lua", "py", "cpp", "h"],
        ctx.max_items.min(40),
    );
    let mut sources = Vec::new();
    // Inspect root project manifests (`project.godot` [input] map, `package.json` frameworks, `index.html`, `Cargo.toml`)
    for manifest_rel in ["project.godot", "package.json", "index.html", "Cargo.toml"] {
        let mp = ctx.cwd.join(manifest_rel);
        if mp.is_file() {
            if let Ok(content) = fs::read_to_string(&mp) {
                let capped = if content.len() > 32_768 { content[..32_768].to_string() } else { content };
                sources.push(GameSourceSample { rel_path: manifest_rel.to_string(), content: capped });
            }
        }
    }
    for (rel, path) in src_files {
        if let Ok(content) = fs::read_to_string(&path) {
            let capped = if content.len() > 65_536 { content[..65_536].to_string() } else { content };
            sources.push(GameSourceSample { rel_path: rel, content: capped });
        }
    }
    let img_files = collect_bounded_files(
        &ctx.cwd,
        &["assets", "public", "sprites", "art"],
        &["png", "jpg", "jpeg", "webp"],
        ctx.max_items.min(24),
    );
    let mut images = Vec::new();
    for (rel, path) in img_files {
        if let Ok(bytes) = fs::read(&path) {
            images.push(GameImageSample { rel_path: rel, bytes });
        }
    }
    let audio_files = collect_bounded_files(
        &ctx.cwd,
        &["assets", "audio", "sfx", "sounds", "public"],
        &["wav", "ogg", "mp3", "flac", "m4a"],
        16,
    );
    audit_engine_artifacts(engine_kind, &sources, &images, audio_files.len(), require_rt_feel)
}

/// Factory classifying the workspace's game production domain and instantiating the isolated
/// concrete `IGameDirectorAuditor`.
pub struct GameDirectorAuditorFactory;

impl GameDirectorAuditorFactory {
    /// Deterministically detects the workspace's game domain with explicit provenance signals.
    pub fn detect_domain(cwd: &Path) -> (GameDomain, Vec<String>) {
        let mut signals = Vec::new();
        let engine = detect_engine_signature(cwd);
        if matches!(engine, "godot" | "unity" | "unreal" | "bevy_rust" | "love2d" | "pygame_python") {
            signals.push(format!("detected native game engine signature '{engine}'"));
            return (GameDomain::EngineNative, signals);
        }
        if let Some(gdd_path) = find_first_existing(cwd, GDD_CANDIDATES) {
            if let Ok(bytes) = fs::read(&gdd_path) {
                if let Ok(val) = decode_jsonb_or_json::<Value>(&bytes) {
                    let genre = GameGenreFactory::resolve(None, &val).genre_id();
                    if genre == "tabletop_card_battler" {
                        signals.push("found GameDesignBible with tabletop/card genre".to_string());
                        return (GameDomain::TabletopAndCard, signals);
                    }
                    if genre == "gacha_liveops_rpg" || genre == "idle_incremental" {
                        signals.push(format!("found GameDesignBible with economy-centric genre '{genre}'"));
                        return (GameDomain::EconomyAndLiveOps, signals);
                    }
                }
            }
            if engine == "web_canvas" {
                signals.push("found GameDesignBible alongside web game code (index.html / src/*)".to_string());
                return (GameDomain::WebGame, signals);
            }
            signals.push(format!("found living GameDesignBible at '{}'", gdd_path.strip_prefix(cwd).unwrap_or(&gdd_path).display()));
            return (GameDomain::DesignBible, signals);
        }
        if engine == "web_canvas" {
            signals.push("found web/canvas/browser game workspace (index.html / src/*.ts|js)".to_string());
            return (GameDomain::WebGame, signals);
        }
        signals.push("no engine manifest detected; defaulting to design_bible preproduction profile".to_string());
        (GameDomain::DesignBible, signals)
    }

    /// Instantiates the concrete domain auditor for `requested` (or auto-detects on `Auto`).
    pub fn create(requested: GameDomain, cwd: &Path) -> (Box<dyn IGameDirectorAuditor>, Vec<String>) {
        let (resolved, signals) = match requested {
            GameDomain::Auto => Self::detect_domain(cwd),
            explicit => (explicit, vec![format!("explicit domain='{}' selected", explicit.as_slug())]),
        };
        let auditor: Box<dyn IGameDirectorAuditor> = match resolved {
            GameDomain::DesignBible | GameDomain::Auto => Box::new(DesignBibleAuditor),
            GameDomain::WebGame => Box::new(WebGameAuditor),
            GameDomain::EngineNative => Box::new(EngineNativeAuditor),
            GameDomain::EconomyAndLiveOps => Box::new(EconomyAndLiveOpsAuditor),
            GameDomain::TabletopAndCard => Box::new(TabletopAndCardAuditor),
        };
        (auditor, signals)
    }

    pub fn list_domains() -> Value {
        json!({
            "domains": [
                {
                    "domain": "design_bible",
                    "profile": "game_design_bible_v2",
                    "targetFrameBudgetMs": null,
                    "focus": "Living GDD Bible, High Concept Razor, Pillars + Anti-Pillars, MDA, 3-Tier Micro/Meso/Macro Loops, SDT/Flow/Kishōtenketsu Psychology & Ethical Guardrails (zero false engine blockers)"
                },
                {
                    "domain": "web_game",
                    "profile": "web_game_canvas_v2",
                    "targetFrameBudgetMs": 16.67,
                    "focus": "HTML5 Canvas / WebGL / Phaser / Pixi / Three.js web games: fixed-timestep audit, input/pause/restart ergonomics, live heav3ns_pass HUD WCAG craft, asset richness & living GDD"
                },
                {
                    "domain": "engine_native",
                    "profile": "engine_native_60fps_v2",
                    "targetFrameBudgetMs": 16.67,
                    "focus": "Godot / Unity / Unreal / Bevy / Love2D / Pygame native builds: fixed-timestep determinism, action-mapped controls, hitstop/coyote/audio juice, sprite entropy & Vertical Slice gates"
                },
                {
                    "domain": "economy_liveops",
                    "profile": "machinations_economy_v2",
                    "targetFrameBudgetMs": null,
                    "focus": "Machinations 30-step faucet/sink currency simulation, hyperinflation & softlock detection, progression curve pacing & strict anti-dark-pattern ethical monetization guardrails"
                },
                {
                    "domain": "tabletop_card",
                    "profile": "tabletop_card_ergonomics_v2",
                    "targetFrameBudgetMs": null,
                    "focus": "Board games, TCGs & TTRPGs: turn-structure loop clarity, Sid Meier interesting decisions, economy balance, iconography & <10min teachability (zero false 60fps blockers)"
                }
            ],
            "genreCount": GameGenreFactory::list_genres_compact().len(),
            "conceptCount": list_concepts_compact().len(),
            "genres": GameGenreFactory::list_genres_compact(),
            "concepts": list_concepts_compact(),
            "hint": "Use search_genres(query='...') or explain_concept(query='flow') for deep frameworks without flooding context.",
        })
    }
}

/// 1. Living GDD Bible / Pre-Production Domain Auditor.
pub struct DesignBibleAuditor;

impl IGameDirectorAuditor for DesignBibleAuditor {
    fn domain(&self) -> GameDomain { GameDomain::DesignBible }
    fn profile_id(&self) -> &'static str { "game_design_bible_v2" }
    fn target_frame_budget_ms(&self) -> Option<f64> { None }
    fn audit_project(&self, ctx: &GameAuditContext) -> Result<Value, String> { self.run_scoped(ctx, "audit_project") }
    fn director_sweep(&self, ctx: &GameAuditContext) -> Result<Value, String> { self.run_scoped(ctx, "director_sweep") }
}

impl DesignBibleAuditor {
    fn run_scoped(&self, ctx: &GameAuditContext, action: &str) -> Result<Value, String> {
        let mut findings = Vec::new();
        let (gdd_file, gdd_audit, genre_slug) = match load_gdd_if_present(ctx)? {
            Some((rel, val)) => {
                let rep = audit_gdd_bible(&val, ctx.genre.as_deref(), ctx.strict_ethics);
                let g = rep["genre"].as_str().unwrap_or("roguelike_action").to_string();
                if let Some(arr) = rep["findings"].as_array() {
                    for f in arr.iter().filter_map(Value::as_str) { findings.push(f.to_string()); }
                }
                (Some(rel), Some(rep), g)
            }
            None => {
                findings.push("Missing design/game_design_bible.jsonb in DesignBible workspace (run scaffold_gdd or ingest_markdown_gdd)".to_string());
                (None, None, ctx.genre.clone().unwrap_or_else(|| "roguelike_action".to_string()))
            }
        };
        let sweep = synthesize_game_director_sweep(self.domain().as_slug(), &genre_slug, gdd_audit.as_ref(), None, None, &findings);
        Ok(json!({
            "action": action,
            "domain": self.domain().as_slug(),
            "profile": self.profile_id(),
            "passed": findings.is_empty(),
            "gddFile": gdd_file,
            "directorSweep": sweep,
            "gddAudit": gdd_audit,
            "findings": findings,
        }))
    }
}

/// 2. Web / HTML5 Canvas / WebGL Game Domain Auditor (couples live `heav3ns_pass` HUD WCAG craft).
pub struct WebGameAuditor;

impl IGameDirectorAuditor for WebGameAuditor {
    fn domain(&self) -> GameDomain { GameDomain::WebGame }
    fn profile_id(&self) -> &'static str { "web_game_canvas_v2" }
    fn target_frame_budget_ms(&self) -> Option<f64> { Some(16.67) }
    fn audit_project(&self, ctx: &GameAuditContext) -> Result<Value, String> { self.run_scoped(ctx, "audit_project") }
    fn director_sweep(&self, ctx: &GameAuditContext) -> Result<Value, String> { self.run_scoped(ctx, "director_sweep") }
}

impl WebGameAuditor {
    fn run_scoped(&self, ctx: &GameAuditContext, action: &str) -> Result<Value, String> {
        let mut findings = Vec::new();
        let loaded = load_gdd_if_present(ctx)?;
        let (gdd_file, gdd_audit, genre_slug, req_rt) = match loaded {
            Some((rel, val)) => {
                let prof = GameGenreFactory::resolve(ctx.genre.as_deref(), &val);
                let rep = audit_gdd_bible(&val, ctx.genre.as_deref(), ctx.strict_ethics);
                if let Some(arr) = rep["findings"].as_array() {
                    for f in arr.iter().filter_map(Value::as_str) { findings.push(f.to_string()); }
                }
                (Some(rel), Some(rep), prof.genre_id().to_string(), prof.requires_realtime_feel())
            }
            None => {
                let prof = GameGenreFactory::resolve(ctx.genre.as_deref(), &json!({}));
                (None, None, prof.genre_id().to_string(), prof.requires_realtime_feel())
            }
        };
        let eng_audit = scan_code_and_assets(ctx, "web_canvas", req_rt);
        if let Some(arr) = eng_audit["findings"].as_array() {
            for f in arr.iter().filter_map(Value::as_str) { findings.push(f.to_string()); }
        }
        let design_audit = crate::core::heav3ns_pass_tool::run_workspace_design_audit(&ctx.cwd, None, false).ok();
        let design_health = design_audit.as_ref().map(|d| &d["health"]);
        let sweep = synthesize_game_director_sweep(
            self.domain().as_slug(),
            &genre_slug,
            gdd_audit.as_ref(),
            Some(&eng_audit),
            design_health,
            &findings,
        );
        Ok(json!({
            "action": action,
            "domain": self.domain().as_slug(),
            "profile": self.profile_id(),
            "targetFrameBudgetMs": self.target_frame_budget_ms(),
            "passed": findings.is_empty() && design_health.and_then(|h| h["errorCount"].as_u64()).unwrap_or(0) == 0,
            "gddFile": gdd_file,
            "directorSweep": sweep,
            "gddAudit": gdd_audit,
            "engineAudit": eng_audit,
            "designAudit": if ctx.include_raw_items { design_audit } else { None },
            "findings": findings,
        }))
    }
}

/// 3. Native Game Engine (Godot / Unity / Unreal / Bevy / Love2D / Pygame) Domain Auditor.
pub struct EngineNativeAuditor;

impl IGameDirectorAuditor for EngineNativeAuditor {
    fn domain(&self) -> GameDomain { GameDomain::EngineNative }
    fn profile_id(&self) -> &'static str { "engine_native_60fps_v2" }
    fn target_frame_budget_ms(&self) -> Option<f64> { Some(16.67) }
    fn audit_project(&self, ctx: &GameAuditContext) -> Result<Value, String> { self.run_scoped(ctx, "audit_project") }
    fn director_sweep(&self, ctx: &GameAuditContext) -> Result<Value, String> { self.run_scoped(ctx, "director_sweep") }
}

impl EngineNativeAuditor {
    fn run_scoped(&self, ctx: &GameAuditContext, action: &str) -> Result<Value, String> {
        let mut findings = Vec::new();
        let engine = detect_engine_signature(&ctx.cwd);
        let (gdd_file, gdd_audit, genre_slug, req_rt) = match load_gdd_if_present(ctx)? {
            Some((rel, val)) => {
                let prof = GameGenreFactory::resolve(ctx.genre.as_deref(), &val);
                let rep = audit_gdd_bible(&val, ctx.genre.as_deref(), ctx.strict_ethics);
                if let Some(arr) = rep["findings"].as_array() {
                    for f in arr.iter().filter_map(Value::as_str) { findings.push(f.to_string()); }
                }
                (Some(rel), Some(rep), prof.genre_id().to_string(), prof.requires_realtime_feel())
            }
            None => {
                let prof = GameGenreFactory::resolve(ctx.genre.as_deref(), &json!({}));
                (None, None, prof.genre_id().to_string(), prof.requires_realtime_feel())
            }
        };
        let eng_audit = scan_code_and_assets(ctx, engine, req_rt);
        if let Some(arr) = eng_audit["findings"].as_array() {
            for f in arr.iter().filter_map(Value::as_str) { findings.push(f.to_string()); }
        }
        let sweep = synthesize_game_director_sweep(
            self.domain().as_slug(),
            &genre_slug,
            gdd_audit.as_ref(),
            Some(&eng_audit),
            None,
            &findings,
        );
        Ok(json!({
            "action": action,
            "domain": self.domain().as_slug(),
            "profile": self.profile_id(),
            "detectedEngine": engine,
            "targetFrameBudgetMs": self.target_frame_budget_ms(),
            "passed": findings.is_empty(),
            "gddFile": gdd_file,
            "directorSweep": sweep,
            "gddAudit": gdd_audit,
            "engineAudit": eng_audit,
            "findings": findings,
        }))
    }
}

/// 4. Economy & Live-Ops Systems Balance Domain Auditor (Machinations 30-step simulation).
pub struct EconomyAndLiveOpsAuditor;

impl IGameDirectorAuditor for EconomyAndLiveOpsAuditor {
    fn domain(&self) -> GameDomain { GameDomain::EconomyAndLiveOps }
    fn profile_id(&self) -> &'static str { "machinations_economy_v2" }
    fn target_frame_budget_ms(&self) -> Option<f64> { None }
    fn audit_project(&self, ctx: &GameAuditContext) -> Result<Value, String> { self.run_scoped(ctx, "audit_project") }
    fn director_sweep(&self, ctx: &GameAuditContext) -> Result<Value, String> { self.run_scoped(ctx, "director_sweep") }
}

impl EconomyAndLiveOpsAuditor {
    fn run_scoped(&self, ctx: &GameAuditContext, action: &str) -> Result<Value, String> {
        let mut findings = Vec::new();
        let (gdd_file, gdd_audit, econ_sim, genre_slug) = match load_gdd_if_present(ctx)? {
            Some((rel, val)) => {
                let rep = audit_gdd_bible(&val, ctx.genre.as_deref(), true);
                let sim = simulate_machinations_economy(&val, 30);
                let g = rep["genre"].as_str().unwrap_or("gacha_liveops_rpg").to_string();
                if let Some(arr) = rep["findings"].as_array() {
                    for f in arr.iter().filter_map(Value::as_str) { findings.push(f.to_string()); }
                }
                if sim["currencyCount"].as_u64().unwrap_or(0) == 0 {
                    findings.push("EconomyAndLiveOps domain requires at least one currency in economy.currencies".to_string());
                }
                (Some(rel), Some(rep), Some(sim), g)
            }
            None => {
                findings.push("Missing design/game_design_bible.jsonb for EconomyAndLiveOps simulation".to_string());
                (None, None, None, ctx.genre.clone().unwrap_or_else(|| "gacha_liveops_rpg".to_string()))
            }
        };
        let sweep = synthesize_game_director_sweep(self.domain().as_slug(), &genre_slug, gdd_audit.as_ref(), None, None, &findings);
        Ok(json!({
            "action": action,
            "domain": self.domain().as_slug(),
            "profile": self.profile_id(),
            "passed": findings.is_empty(),
            "gddFile": gdd_file,
            "directorSweep": sweep,
            "economySimulation": econ_sim,
            "gddAudit": gdd_audit,
            "findings": findings,
        }))
    }
}

/// 5. Tabletop, Board Game & Card Battler Domain Auditor (zero false 60fps blockers).
pub struct TabletopAndCardAuditor;

impl IGameDirectorAuditor for TabletopAndCardAuditor {
    fn domain(&self) -> GameDomain { GameDomain::TabletopAndCard }
    fn profile_id(&self) -> &'static str { "tabletop_card_ergonomics_v2" }
    fn target_frame_budget_ms(&self) -> Option<f64> { None }
    fn audit_project(&self, ctx: &GameAuditContext) -> Result<Value, String> { self.run_scoped(ctx, "audit_project") }
    fn director_sweep(&self, ctx: &GameAuditContext) -> Result<Value, String> { self.run_scoped(ctx, "director_sweep") }
}

impl TabletopAndCardAuditor {
    fn run_scoped(&self, ctx: &GameAuditContext, action: &str) -> Result<Value, String> {
        let mut findings = Vec::new();
        let genre_override = ctx.genre.as_deref().or(Some("tabletop_card_battler"));
        let (gdd_file, gdd_audit) = match load_gdd_if_present(ctx)? {
            Some((rel, val)) => {
                let rep = audit_gdd_bible(&val, genre_override, ctx.strict_ethics);
                if let Some(arr) = rep["findings"].as_array() {
                    for f in arr.iter().filter_map(Value::as_str) { findings.push(f.to_string()); }
                }
                (Some(rel), Some(rep))
            }
            None => {
                findings.push("Missing design/game_design_bible.jsonb in TabletopAndCard workspace".to_string());
                (None, None)
            }
        };
        let sweep = synthesize_game_director_sweep(
            self.domain().as_slug(),
            genre_override.unwrap_or("tabletop_card_battler"),
            gdd_audit.as_ref(),
            None,
            None,
            &findings,
        );
        Ok(json!({
            "action": action,
            "domain": self.domain().as_slug(),
            "profile": self.profile_id(),
            "passed": findings.is_empty(),
            "gddFile": gdd_file,
            "directorSweep": sweep,
            "gddAudit": gdd_audit,
            "findings": findings,
        }))
    }
}
