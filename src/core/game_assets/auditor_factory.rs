// [LAYER: CORE]
//! Factory-Pattern `GameAssetAuditorFactory` producing strictly domain-isolated
//! `IGameAssetAuditor` instances (`PixelAndSprite2DAuditor`, `IllustrationAndKeyArtAuditor`,
//! `AudioAndAdaptiveMusicAuditor`, `UiHudAndIconographyAuditor`, `ShaderAndPbr3DAuditor`).
//! Decodes GLXB `.jsonb` manifests (`assets/game_asset_manifest.jsonb`) and cross-checks
//! `design/game_design_bible.jsonb` while auditing real PNG/JPEG/WebP & WAV/OGG/MP3/FLAC bytes.

use crate::domain::interfaces::game_assets::{GameAssetAuditContext, GameAssetDomain, IGameAssetAuditor};
use crate::plumbing::game_assets::{audit_adaptive_stem_parity, audit_asset_manifest, audit_game_audio_asset, audit_game_image_asset, list_concepts_compact, synthesize_game_asset_sweep, GameArtStyleFactory, FLOW_MUSIC_URL, GOOGLE_FLOW_URL};
use meow_joy::plumbing::jsonb::decode_jsonb_or_json;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const MANIFEST_CANDIDATES: &[&str] = &[
    "assets/game_asset_manifest.jsonb",
    "assets/asset_manifest.jsonb",
    "game_asset_manifest.jsonb",
];

const GDD_CANDIDATES: &[&str] = &[
    "design/game_design_bible.jsonb",
    "design/gdd.jsonb",
    "game_design_bible.jsonb",
];

fn find_first_existing(cwd: &Path, candidates: &[&str]) -> Option<PathBuf> {
    candidates.iter().map(|rel| cwd.join(rel)).find(|p| p.is_file())
}

fn load_jsonb_opt(cwd: &Path, explicit: Option<&str>, candidates: &[&str]) -> Result<Option<(String, Value)>, String> {
    let target = explicit
        .map(|p| cwd.join(p))
        .filter(|p| p.is_file())
        .or_else(|| find_first_existing(cwd, candidates));
    let Some(path) = target else { return Ok(None) };
    let rel = path.strip_prefix(cwd).unwrap_or(&path).to_string_lossy().replace('\\', "/");
    let bytes = fs::read(&path).map_err(|e| format!("Failed to read '{rel}': {e}"))?;
    let val: Value = decode_jsonb_or_json(&bytes).map_err(|e| format!("Invalid GLXB JSONB '{rel}': {e}"))?;
    Ok(Some((rel, val)))
}

fn collect_media_files(root: &Path, subdirs: &[&str], exts: &[&str], limit: usize) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut queue: Vec<PathBuf> = subdirs.iter().map(|d| root.join(d)).filter(|p| p.is_dir()).collect();
    while let Some(dir) = queue.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if out.len() >= limit {
                return out;
            }
            if p.is_dir() {
                if queue.len() < 32 {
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

/// Shared scoped runner parameterized by concrete domain policy so zero cross-domain poisoning occurs.
#[allow(clippy::too_many_arguments)]
fn run_domain_asset_sweep(
    domain: GameAssetDomain,
    profile_id: &'static str,
    default_vram_mb: f64,
    ctx: &GameAssetAuditContext,
    action: &str,
    scan_dirs: &[&str],
    require_alpha: bool,
    require_pot: bool,
    scan_audio: bool,
    couple_heav3ns_pass: bool,
) -> Result<Value, String> {
    let mut findings = Vec::new();
    let gdd_opt = load_jsonb_opt(&ctx.cwd, None, GDD_CANDIDATES)?.map(|(_, v)| v);
    let mut declared_targets: Vec<String> = Vec::new();
    let (manifest_file, manifest_audit, style_slug) = match load_jsonb_opt(&ctx.cwd, ctx.path.as_deref(), MANIFEST_CANDIDATES)? {
        Some((rel, val)) => {
            if let Some(arr) = val.get("assets").and_then(Value::as_array) {
                for s in arr {
                    if let Some(tp) = s.get("targetPath").and_then(Value::as_str) {
                        declared_targets.push(tp.trim().to_string());
                    }
                }
            }
            let rep = audit_asset_manifest(&val, ctx.style.as_deref(), gdd_opt.as_ref());
            let st = rep["style"].as_str().unwrap_or("hand_painted_isometric_hades").to_string();
            if let Some(arr) = rep["findings"].as_array() {
                for f in arr.iter().filter_map(Value::as_str) {
                    findings.push(f.to_string());
                }
            }
            (Some(rel), Some(rep), st)
        }
        None => {
            let st = ctx.style.clone().unwrap_or_else(|| "hand_painted_isometric_hades".to_string());
            (None, None, st)
        }
    };
    let mut produced_targets = 0usize;
    let mut missing_target_paths: Vec<String> = Vec::new();
    for tp in &declared_targets {
        if ctx.cwd.join(tp).is_file() {
            produced_targets += 1;
        } else {
            missing_target_paths.push(tp.clone());
        }
    }
    let completion_pct = if declared_targets.is_empty() {
        100.0
    } else {
        ((produced_targets as f64 / declared_targets.len() as f64) * 1000.0).round() / 10.0
    };

    let mut image_samples = Vec::new();
    let mut image_count = 0usize;
    let mut flat_count = 0usize;
    let mut non_pot_count = 0usize;
    let mut missing_alpha_count = 0usize;
    let mut total_vram_mb = 0.0f64;

    if domain != GameAssetDomain::AudioAndAdaptiveMusic {
        for (rel, path) in collect_media_files(&ctx.cwd, scan_dirs, &["png", "jpg", "jpeg", "webp"], ctx.max_items.min(32)) {
            if let Ok(bytes) = fs::read(&path) {
                image_count += 1;
                let rep = audit_game_image_asset(&bytes, require_alpha, require_pot, None);
                total_vram_mb += rep["estimatedVramMb"].as_f64().unwrap_or(0.0);
                if rep["likelyFlatPlaceholder"].as_bool() == Some(true) {
                    flat_count += 1;
                }
                if rep["isPowerOfTwo"].as_bool() == Some(false) {
                    non_pot_count += 1;
                }
                if require_alpha && rep["hasAlphaChannel"].as_bool() == Some(false) {
                    missing_alpha_count += 1;
                }
                if rep["passed"].as_bool() != Some(true) {
                    if let Some(arr) = rep["findings"].as_array() {
                        for f in arr.iter().filter_map(Value::as_str) {
                            findings.push(format!("{rel}: {f}"));
                        }
                    }
                }
                if ctx.include_raw_items || rep["passed"].as_bool() != Some(true) || image_samples.len() < 10 {
                    image_samples.push(json!({ "file": rel, "audit": rep }));
                }
            }
        }
    }

    let mut audio_samples = Vec::new();
    let mut audio_count = 0usize;
    if scan_audio {
        for (rel, path) in collect_media_files(&ctx.cwd, &["assets/audio", "assets", "audio", "sfx", "sounds"], &["wav", "ogg", "mp3", "flac"], ctx.max_items.min(32)) {
            if let Ok(bytes) = fs::read(&path) {
                audio_count += 1;
                let role = if rel.to_ascii_lowercase().contains("sfx") { "sfx" } else { "bgm" };
                let rep = audit_game_audio_asset(&bytes, role);
                if rep["passed"].as_bool() != Some(true) {
                    findings.push(format!("{rel}: corrupt or unreadable audio binary"));
                }
                if ctx.include_raw_items || rep["passed"].as_bool() != Some(true) || audio_samples.len() < 10 {
                    audio_samples.push(json!({ "file": rel, "audit": rep }));
                }
            }
        }
        if domain == GameAssetDomain::AudioAndAdaptiveMusic && audio_count == 0 && manifest_file.is_none() {
            findings.push("No audio assets or assets/game_asset_manifest.jsonb found in AudioAndAdaptiveMusic workspace".to_string());
        }
    }

    let stem_parity = if audio_count > 0 { Some(audit_adaptive_stem_parity(&audio_samples)) } else { None };
    let design_audit = if couple_heav3ns_pass {
        crate::core::heav3ns_pass_tool::run_workspace_design_audit(&ctx.cwd, None, false).ok()
    } else {
        None
    };
    let design_health = design_audit.as_ref().map(|d| &d["health"]);
    let budget = if ctx.vram_budget_mb > 0.0 { ctx.vram_budget_mb } else { default_vram_mb };

    let sweep = synthesize_game_asset_sweep(
        domain.as_slug(),
        &style_slug,
        manifest_audit.as_ref(),
        image_count,
        flat_count,
        non_pot_count,
        missing_alpha_count,
        audio_count,
        stem_parity.as_ref(),
        total_vram_mb,
        budget,
        design_health,
        &findings,
    );

    Ok(json!({
        "action": action,
        "domain": domain.as_slug(),
        "profile": profile_id,
        "passed": findings.is_empty() && design_health.and_then(|h| h["errorCount"].as_u64()).unwrap_or(0) == 0,
        "manifestFile": manifest_file,
        "gddSynced": gdd_opt.is_some(),
        "diskCoverage": {
            "declaredSlots": declared_targets.len(),
            "producedOnDisk": produced_targets,
            "completionPercent": completion_pct,
            "missingTargetPaths": missing_target_paths,
        },
        "directorSweep": sweep,
        "manifestAudit": manifest_audit,
        "imageAudits": image_samples,
        "audioAudits": audio_samples,
        "findings": findings,
    }))
}

/// Factory classifying the workspace's asset production domain and creating the isolated auditor.
pub struct GameAssetAuditorFactory;

impl GameAssetAuditorFactory {
    pub fn detect_domain(cwd: &Path) -> (GameAssetDomain, Vec<String>) {
        let mut signals = Vec::new();
        if cwd.join("assets/audio").is_dir() && !cwd.join("assets/sprites").is_dir() && !cwd.join("assets/key_art").is_dir() {
            signals.push("found assets/audio/ stem directory".to_string());
            return (GameAssetDomain::AudioAndAdaptiveMusic, signals);
        }
        if cwd.join("assets/materials").is_dir() || cwd.join("assets/pbr").is_dir() {
            signals.push("found 3D PBR materials directory (assets/materials|pbr)".to_string());
            return (GameAssetDomain::ShaderAndPbr3D, signals);
        }
        if cwd.join("assets/ui").is_dir() && !cwd.join("assets/sprites").is_dir() {
            signals.push("found assets/ui/ HUD & iconography directory".to_string());
            return (GameAssetDomain::UiHudAndIconography, signals);
        }
        if cwd.join("assets/sprites").is_dir() || cwd.join("assets/tilesets").is_dir() {
            signals.push("found 2D sprites/tilesets directory (assets/sprites|tilesets)".to_string());
            return (GameAssetDomain::PixelAndSprite2D, signals);
        }
        if cwd.join("assets/key_art").is_dir() || find_first_existing(cwd, MANIFEST_CANDIDATES).is_some() {
            signals.push("found key art or GLXB game_asset_manifest.jsonb".to_string());
            return (GameAssetDomain::IllustrationAndKeyArt, signals);
        }
        signals.push("defaulting to pixel_sprite_2d asset production profile".to_string());
        (GameAssetDomain::PixelAndSprite2D, signals)
    }

    pub fn create(requested: GameAssetDomain, cwd: &Path) -> (Box<dyn IGameAssetAuditor>, Vec<String>) {
        let (resolved, signals) = match requested {
            GameAssetDomain::Auto => Self::detect_domain(cwd),
            explicit => (explicit, vec![format!("explicit domain='{}' selected", explicit.as_slug())]),
        };
        let auditor: Box<dyn IGameAssetAuditor> = match resolved {
            GameAssetDomain::PixelAndSprite2D | GameAssetDomain::Auto => Box::new(PixelAndSprite2DAuditor),
            GameAssetDomain::IllustrationAndKeyArt => Box::new(IllustrationAndKeyArtAuditor),
            GameAssetDomain::AudioAndAdaptiveMusic => Box::new(AudioAndAdaptiveMusicAuditor),
            GameAssetDomain::UiHudAndIconography => Box::new(UiHudAndIconographyAuditor),
            GameAssetDomain::ShaderAndPbr3D => Box::new(ShaderAndPbr3DAuditor),
        };
        (auditor, signals)
    }

    pub fn list_domains() -> Value {
        json!({
            "domains": [
                { "domain": "pixel_sprite_2d", "profile": "pixel_sprite_2d_v2", "defaultVramBudgetMb": 64.0, "focus": "RGBA sprites, POT tilesets, sprite-sheet divisibility, crisp silhouettes & multi-ref xai_native + Google Flow" },
                { "domain": "illustration_key_art", "profile": "illustration_key_art_v2", "defaultVramBudgetMb": 128.0, "focus": "Steam/itch capsules, character portraits, key art & cutscenes via Google Flow (flow.google.com) + xai_native" },
                { "domain": "audio_music", "profile": "audio_adaptive_music_v2", "defaultVramBudgetMb": 32.0, "focus": "Flow Music (flowmusic.app) adaptive BGM stems, WAV/OGG/MP3/FLAC header integrity, stem sync parity & xai_native TTS" },
                { "domain": "ui_hud_icons", "profile": "ui_hud_icons_v2", "defaultVramBudgetMb": 32.0, "focus": "Transparent RGBA icons, 9-slice frames, controller/KBM glyphs & live heav3ns_pass WCAG HUD contrast" },
                { "domain": "pbr_3d_materials", "profile": "pbr_3d_materials_v2", "defaultVramBudgetMb": 256.0, "focus": "POT PBR Albedo/Normal/ORM channel-packed materials, seamless tiling & VRAM budgets" }
            ],
            "tandemStudios": { "googleFlow": GOOGLE_FLOW_URL, "flowMusic": FLOW_MUSIC_URL, "native": "xai_native" },
            "styleCount": GameArtStyleFactory::list_styles_compact().len(),
            "conceptCount": list_concepts_compact().len(),
            "styles": GameArtStyleFactory::list_styles_compact(),
            "concepts": list_concepts_compact(),
        })
    }
}

pub struct PixelAndSprite2DAuditor;
impl IGameAssetAuditor for PixelAndSprite2DAuditor {
    fn domain(&self) -> GameAssetDomain { GameAssetDomain::PixelAndSprite2D }
    fn profile_id(&self) -> &'static str { "pixel_sprite_2d_v2" }
    fn default_vram_budget_mb(&self) -> f64 { 64.0 }
    fn audit_project(&self, ctx: &GameAssetAuditContext) -> Result<Value, String> {
        run_domain_asset_sweep(self.domain(), self.profile_id(), self.default_vram_budget_mb(), ctx, "audit_project", &["assets/sprites", "assets/tilesets", "assets"], true, true, true, false)
    }
    fn director_sweep(&self, ctx: &GameAssetAuditContext) -> Result<Value, String> {
        run_domain_asset_sweep(self.domain(), self.profile_id(), self.default_vram_budget_mb(), ctx, "director_sweep", &["assets/sprites", "assets/tilesets", "assets"], true, true, true, false)
    }
}

pub struct IllustrationAndKeyArtAuditor;
impl IGameAssetAuditor for IllustrationAndKeyArtAuditor {
    fn domain(&self) -> GameAssetDomain { GameAssetDomain::IllustrationAndKeyArt }
    fn profile_id(&self) -> &'static str { "illustration_key_art_v2" }
    fn default_vram_budget_mb(&self) -> f64 { 128.0 }
    fn audit_project(&self, ctx: &GameAssetAuditContext) -> Result<Value, String> {
        run_domain_asset_sweep(self.domain(), self.profile_id(), self.default_vram_budget_mb(), ctx, "audit_project", &["assets/key_art", "assets/portraits", "assets"], false, false, true, false)
    }
    fn director_sweep(&self, ctx: &GameAssetAuditContext) -> Result<Value, String> {
        run_domain_asset_sweep(self.domain(), self.profile_id(), self.default_vram_budget_mb(), ctx, "director_sweep", &["assets/key_art", "assets/portraits", "assets"], false, false, true, false)
    }
}

pub struct AudioAndAdaptiveMusicAuditor;
impl IGameAssetAuditor for AudioAndAdaptiveMusicAuditor {
    fn domain(&self) -> GameAssetDomain { GameAssetDomain::AudioAndAdaptiveMusic }
    fn profile_id(&self) -> &'static str { "audio_adaptive_music_v2" }
    fn default_vram_budget_mb(&self) -> f64 { 32.0 }
    fn audit_project(&self, ctx: &GameAssetAuditContext) -> Result<Value, String> {
        run_domain_asset_sweep(self.domain(), self.profile_id(), self.default_vram_budget_mb(), ctx, "audit_project", &[], false, false, true, false)
    }
    fn director_sweep(&self, ctx: &GameAssetAuditContext) -> Result<Value, String> {
        run_domain_asset_sweep(self.domain(), self.profile_id(), self.default_vram_budget_mb(), ctx, "director_sweep", &[], false, false, true, false)
    }
}

pub struct UiHudAndIconographyAuditor;
impl IGameAssetAuditor for UiHudAndIconographyAuditor {
    fn domain(&self) -> GameAssetDomain { GameAssetDomain::UiHudAndIconography }
    fn profile_id(&self) -> &'static str { "ui_hud_icons_v2" }
    fn default_vram_budget_mb(&self) -> f64 { 32.0 }
    fn audit_project(&self, ctx: &GameAssetAuditContext) -> Result<Value, String> {
        run_domain_asset_sweep(self.domain(), self.profile_id(), self.default_vram_budget_mb(), ctx, "audit_project", &["assets/ui", "assets/icons", "assets"], true, true, false, true)
    }
    fn director_sweep(&self, ctx: &GameAssetAuditContext) -> Result<Value, String> {
        run_domain_asset_sweep(self.domain(), self.profile_id(), self.default_vram_budget_mb(), ctx, "director_sweep", &["assets/ui", "assets/icons", "assets"], true, true, false, true)
    }
}

pub struct ShaderAndPbr3DAuditor;
impl IGameAssetAuditor for ShaderAndPbr3DAuditor {
    fn domain(&self) -> GameAssetDomain { GameAssetDomain::ShaderAndPbr3D }
    fn profile_id(&self) -> &'static str { "pbr_3d_materials_v2" }
    fn default_vram_budget_mb(&self) -> f64 { 256.0 }
    fn audit_project(&self, ctx: &GameAssetAuditContext) -> Result<Value, String> {
        run_domain_asset_sweep(self.domain(), self.profile_id(), self.default_vram_budget_mb(), ctx, "audit_project", &["assets/materials", "assets/pbr", "assets/textures", "assets"], false, true, false, false)
    }
    fn director_sweep(&self, ctx: &GameAssetAuditContext) -> Result<Value, String> {
        run_domain_asset_sweep(self.domain(), self.profile_id(), self.default_vram_budget_mb(), ctx, "director_sweep", &["assets/materials", "assets/pbr", "assets/textures", "assets"], false, true, false, false)
    }
}
