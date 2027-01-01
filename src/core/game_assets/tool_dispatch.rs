// [LAYER: CORE]
//! Native read-only Factory-Pattern `game_asset_audit` tool dispatcher for `game-asset-creator`,
//! `game-director`, `arbiter`, `looping-engineer`, `desktop-automator`, and MCP clients.
//! Operates on GLXB `.jsonb` manifests (`assets/game_asset_manifest.jsonb`), compiles tandem
//! Google Flow (`https://flow.google.com`) + Flow Music (`https://www.flowmusic.app/`) +
//! `xai_native` runbooks, reconciles `asset:*` facts into `IProjectContextBridge`, and provides
//! Levenshtein fuzzy error recovery + `view='summary'` progressive disclosure.

use crate::core::game_assets::auditor_factory::GameAssetAuditorFactory;
use crate::domain::interfaces::game_assets::{GameAssetAuditContext, GameAssetDomain};
use crate::domain::interfaces::IProjectContextBridge;
use crate::domain::types::context_bridge_ledger_types::KnowledgeStatus;
use crate::domain::types::tool_types::{ParamSchema, ParamType, ToolSpec};
use crate::plumbing::game_assets::{audit_asset_manifest, audit_game_audio_asset, audit_game_image_asset, compare_asset_sweeps, compile_art_bible_markdown, compile_asset_catalog_html, compile_tandem_prompt_pack, list_concepts_compact, list_storefront_presets_json, plan_asset_swarm_waves, plan_sprite_atlas, resolve_tandem_provider_route, scaffold_asset_manifest, search_concepts, verify_storefront_asset, GameArtStyleFactory, FLOW_MUSIC_URL, GOOGLE_FLOW_URL};
use crate::plumbing::hash_and_math::levenshtein;
use crate::plumbing::secret_redactor::{CredentialDenyScope, DeterministicSecretRedactor};
use crate::plumbing::titan_firewall::sha256_hex;
use meow_joy::plumbing::jsonb::{decode_jsonb_or_json, encode_jsonb_document};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

const DEFAULT_MANIFEST_PATH: &str = "assets/game_asset_manifest.jsonb";
const DEFAULT_GDD_PATH: &str = "design/game_design_bible.jsonb";
const KNOWN_ACTIONS: &[&str] = &[
    "quickstart",
    "help",
    "director_sweep",
    "audit_project",
    "detect_domain",
    "list_domains",
    "search_styles",
    "explain_concept",
    "route_provider",
    "scaffold_manifest",
    "compile_prompt_pack",
    "audit_manifest",
    "audit_image_asset",
    "audit_audio_asset",
    "verify_storefront_asset",
    "list_storefront_presets",
    "plan_sprite_atlas",
    "compile_art_bible_markdown",
    "compile_asset_catalog_html",
    "plan_asset_swarm",
    "compare_sweeps",
];
const KNOWN_DOMAINS: &[&str] = &[
    "auto",
    "pixel_sprite_2d",
    "illustration_key_art",
    "audio_music",
    "ui_hud_icons",
    "pbr_3d_materials",
];

fn suggest_closest<'a>(needle: &str, candidates: &[&'a str]) -> Option<&'a str> {
    let q = needle.trim().to_ascii_lowercase();
    candidates
        .iter()
        .map(|&c| (levenshtein(&q, c), c))
        .min_by_key(|(d, _)| *d)
        .filter(|(d, _)| *d <= 5)
        .map(|(_, c)| c)
}

fn resolve_confined_file(cwd: &Path, raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("game_asset_audit requires non-empty 'path'".to_string());
    }
    let rel = Path::new(trimmed);
    if rel.is_absolute() || trimmed.starts_with('~') {
        return Err(format!("GAME_ASSET_OUTSIDE_WORKSPACE: path must be workspace-relative: '{trimmed}'"));
    }
    for comp in rel.components() {
        if matches!(comp, Component::ParentDir | Component::RootDir | Component::Prefix(_)) {
            return Err(format!("GAME_ASSET_TRAVERSAL_BLOCKED: '{trimmed}'"));
        }
    }
    if let Some(label) = DeterministicSecretRedactor::classify_sensitive_path(trimmed, CredentialDenyScope::ModelContext) {
        return Err(format!("GAME_ASSET_SENSITIVE_BLOCKED: {label}"));
    }
    let canon_ws = fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    let full = canon_ws.join(rel);
    if !full.starts_with(&canon_ws) {
        return Err(format!("GAME_ASSET_OUTSIDE_WORKSPACE: '{trimmed}'"));
    }
    Ok(full)
}

fn read_manifest_jsonb(cwd: &Path, args: &Value) -> Result<Value, String> {
    if let Some(inline) = args.get("manifest").filter(|v| v.is_object()) {
        return Ok(inline.clone());
    }
    let raw = args.get("path").and_then(Value::as_str).unwrap_or(DEFAULT_MANIFEST_PATH);
    let full = resolve_confined_file(cwd, raw)?;
    let bytes = fs::read(&full).map_err(|e| format!("Failed to read asset manifest '{raw}': {e}"))?;
    decode_jsonb_or_json(&bytes).map_err(|e| format!("Invalid GLXB JSONB asset manifest '{raw}': {e}"))
}

fn read_optional_gdd_jsonb(cwd: &Path) -> Option<Value> {
    let p = cwd.join(DEFAULT_GDD_PATH);
    let bytes = fs::read(p).ok()?;
    decode_jsonb_or_json::<Value>(&bytes).ok()
}

fn scoped_project_id(scope_key: Option<&str>) -> Option<&str> {
    scope_key
        .map(str::trim)
        .and_then(|k| k.strip_prefix("project:"))
        .filter(|id| !id.is_empty())
}

fn locked_project_asset_domain(
    bridge: &Arc<dyn IProjectContextBridge>,
    project_id: &str,
) -> Option<GameAssetDomain> {
    let snap = bridge.snapshot_for_project(project_id);
    let active = snap.knowledge_entries.iter().rev().find(|e| {
        e.fact_key == "asset:domain" && e.status == KnowledgeStatus::Active
    })?;
    GameAssetDomain::from_slug(&active.value).filter(|d| *d != GameAssetDomain::Auto)
}

fn reconcile_asset_outcome_to_bridge(
    bridge: &Arc<dyn IProjectContextBridge>,
    project_id: &str,
    domain_slug: &str,
    out: &mut Value,
) {
    let passed = out.get("passed").and_then(Value::as_bool).unwrap_or(false);
    let style = out
        .pointer("/directorSweep/style")
        .or_else(|| out.get("style"))
        .and_then(Value::as_str)
        .unwrap_or("hand_painted_isometric_hades")
        .to_string();
    let grade = out
        .pointer("/directorSweep/directorGrade")
        .and_then(Value::as_str)
        .unwrap_or(if passed { "A+ SHIP_READY" } else { "C REWORK_REQUIRED" })
        .to_string();
    let score = out
        .pointer("/directorSweep/overallAssetScore")
        .and_then(Value::as_i64)
        .unwrap_or(if passed { 90 } else { 50 });
    let findings: Vec<String> = out
        .get("findings")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).take(3).map(String::from).collect())
        .unwrap_or_default();
    let blockers_val = if findings.is_empty() { "none".to_string() } else { findings.join("; ") };
    let grade_val = format!("{grade} (score={score}/100, passed={passed})");
    let evidence_hash = sha256_hex(format!("{domain_slug}|{style}|{grade_val}|{blockers_val}").as_bytes());
    let ev = evidence_hash[..16].to_string();

    let _ = bridge.upsert_knowledge_fact(project_id, "asset:domain", domain_slug, "game-asset-creator", None, Some(&ev));
    let _ = bridge.upsert_knowledge_fact(project_id, "asset:style", &style, "game-asset-creator", None, Some(&ev));
    let _ = bridge.upsert_knowledge_fact(project_id, "asset:grade", &grade_val, "game-asset-creator", None, Some(&ev));
    let _ = bridge.upsert_knowledge_fact(project_id, "asset:blockers", &blockers_val, "game-asset-creator", None, Some(&ev));

    if let Some(obj) = out.as_object_mut() {
        obj.insert(
            "bridgeReconciled".to_string(),
            json!({
                "projectId": project_id,
                "domainLocked": domain_slug,
                "style": style,
                "evidenceHash": ev,
                "reconciledFacts": ["asset:domain", "asset:style", "asset:grade", "asset:blockers"],
            }),
        );
    }
}

fn attach_navigation_hints(out: &mut Value) {
    let passed = out.get("passed").and_then(Value::as_bool).unwrap_or(false);
    let has_manifest = out.get("manifestFile").and_then(Value::as_str).is_some()
        || out.get("manifestAudit").is_some_and(|v| !v.is_null());
    let mut next_actions = Vec::new();
    if !has_manifest {
        next_actions.push(json!({
            "step": "Scaffold GLXB Asset Manifest",
            "command": "game_asset_audit(action='scaffold_manifest', style='<style>')",
            "why": "Locks Art Bible palette/camera + Audio Bible BPM/key & auto-syncs slots from design/game_design_bible.jsonb"
        }));
    }
    next_actions.push(json!({
        "step": "Compile Tandem Prompt Pack",
        "command": "game_asset_audit(action='compile_prompt_pack')",
        "why": format!("Generates ready-to-run Google Flow ({GOOGLE_FLOW_URL}), Flow Music ({FLOW_MUSIC_URL}) & xai_native execution jobs")
    }));
    if !passed {
        next_actions.push(json!({
            "step": "Remediate & Prove Lift",
            "command": "game_asset_audit(action='compare_sweeps', before=<baseline>)",
            "why": "Verifies alpha, POT, entropy, VRAM & adaptive stem parity non-regression"
        }));
    } else {
        next_actions.push(json!({
            "step": "Export Interactive Asset Contact Sheet",
            "command": "game_asset_audit(action='compile_asset_catalog_html')",
            "why": "Generates Figma/Notion-style HTML5 Contact Sheet with copyable swatches & studio filters"
        }));
    }
    if let Some(obj) = out.as_object_mut() {
        let stage = if !has_manifest {
            "2_lock_bible"
        } else if !passed {
            "3_produce_tandem"
        } else {
            "4_verify_binaries"
        };
        obj.insert(
            "breadcrumbs".to_string(),
            json!({
                "lifecycle": ["1_discover", "2_lock_bible", "3_produce_tandem", "4_verify_binaries", "5_arbiter_ship_gate"],
                "currentStage": stage,
            }),
        );
        obj.insert("nextActions".to_string(), json!(next_actions));
    }
}

pub fn dispatch_game_asset_tool(args: &Value, cwd: &Path) -> Result<(Value, bool), String> {
    dispatch_game_asset_tool_with_bridge(args, cwd, None, None)
}

pub fn dispatch_game_asset_tool_with_bridge(
    args: &Value,
    cwd: &Path,
    bridge: Option<&Arc<dyn IProjectContextBridge>>,
    scope_key: Option<&str>,
) -> Result<(Value, bool), String> {
    let action = args
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("director_sweep")
        .trim()
        .to_ascii_lowercase();
    let explicit_style = args.get("style").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let pref = args.get("provider_preference").or_else(|| args.get("providerPreference")).and_then(Value::as_str);

    match action.as_str() {
        "quickstart" | "help" => {
            let (domain, signals) = GameAssetAuditorFactory::detect_domain(cwd);
            Ok((
                json!({
                    "action": "quickstart",
                    "statusBanner": format!("[GAME ASSET CREATOR READY] Domain '{}' — 5 domains · 24 styles · Tandem Google Flow + Flow Music + xai_native", domain.as_slug()),
                    "detectedDomain": domain.as_slug(),
                    "detectionSignals": signals,
                    "tandemStudios": { "googleFlow": GOOGLE_FLOW_URL, "flowMusic": FLOW_MUSIC_URL, "native": "xai_native" },
                    "navigationMenu": {
                        "1_discover": ["detect_domain", "list_domains", "search_styles", "explain_concept", "route_provider"],
                        "2_author": ["scaffold_manifest", "compile_prompt_pack", "compile_asset_catalog_html"],
                        "3_audit_binaries": ["director_sweep", "audit_manifest", "audit_image_asset", "audit_audio_asset"],
                        "4_iterate_and_swarm": ["compare_sweeps", "plan_asset_swarm"]
                    },
                    "conceptsAvailable": list_concepts_compact(),
                    "recommendedFirstCall": format!("game_asset_audit(action='director_sweep', domain='{}')", domain.as_slug()),
                }),
                false,
            ))
        }
        "list_domains" => Ok((GameAssetAuditorFactory::list_domains(), false)),
        "detect_domain" => {
            let (domain, signals) = GameAssetAuditorFactory::detect_domain(cwd);
            let (auditor, _) = GameAssetAuditorFactory::create(domain, cwd);
            Ok((
                json!({
                    "action": "detect_domain",
                    "domain": domain.as_slug(),
                    "profile": auditor.profile_id(),
                    "defaultVramBudgetMb": auditor.default_vram_budget_mb(),
                    "detectionSignals": signals,
                }),
                false,
            ))
        }
        "search_styles" => {
            let query = args.get("query").and_then(Value::as_str).unwrap_or("");
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(6).clamp(1, 24) as usize;
            Ok((json!({ "action": "search_styles", "query": query, "styles": GameArtStyleFactory::search(query, limit) }), false))
        }
        "explain_concept" => {
            let query = args.get("query").or_else(|| args.get("concept")).and_then(Value::as_str).unwrap_or("");
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(5).clamp(1, 12) as usize;
            Ok((json!({ "action": "explain_concept", "query": query, "concepts": search_concepts(query, limit) }), false))
        }
        "route_provider" => {
            let kind = args.get("asset_kind").or_else(|| args.get("assetKind")).and_then(Value::as_str).unwrap_or("sprite");
            Ok((resolve_tandem_provider_route(kind, pref), false))
        }
        "scaffold_manifest" => {
            let title = args.get("title").and_then(Value::as_str);
            let gdd_opt = read_optional_gdd_jsonb(cwd);
            let manifest = scaffold_asset_manifest(explicit_style, title, gdd_opt.as_ref());
            let audit = audit_asset_manifest(&manifest, explicit_style, gdd_opt.as_ref());
            let jsonb_bytes = encode_jsonb_document(&manifest).map(|(b, _)| b.len()).unwrap_or(0);
            Ok((
                json!({
                    "action": "scaffold_manifest",
                    "recommendedPath": DEFAULT_MANIFEST_PATH,
                    "storageFormat": "jsonb (GLXB)",
                    "jsonbSizeBytes": jsonb_bytes,
                    "syncedFromGdd": gdd_opt.is_some(),
                    "manifest": manifest,
                    "baselineAuditPassed": audit["passed"],
                    "baselineScores": audit["scores"],
                }),
                false,
            ))
        }
        "compile_prompt_pack" => {
            let gdd_opt = read_optional_gdd_jsonb(cwd);
            let manifest = read_manifest_jsonb(cwd, args)
                .unwrap_or_else(|_| scaffold_asset_manifest(explicit_style, None, gdd_opt.as_ref()));
            let only_missing = args.get("only_missing").or_else(|| args.get("onlyMissing")).and_then(Value::as_bool).unwrap_or(false);
            let existing: BTreeSet<String> = if only_missing {
                manifest
                    .get("assets")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|s| s.get("targetPath").and_then(Value::as_str))
                            .filter(|tp| cwd.join(tp).is_file())
                            .map(String::from)
                            .collect()
                    })
                    .unwrap_or_default()
            } else {
                BTreeSet::new()
            };
            let skip_opt = only_missing.then_some(&existing);
            Ok((compile_tandem_prompt_pack(&manifest, explicit_style, pref, skip_opt), false))
        }
        "list_storefront_presets" => Ok((json!({ "action": "list_storefront_presets", "presets": list_storefront_presets_json() }), false)),
        "verify_storefront_asset" => {
            let raw = args.get("path").and_then(Value::as_str).unwrap_or("");
            let preset = args.get("preset").or_else(|| args.get("storefront_preset")).and_then(Value::as_str).unwrap_or("steam_main_capsule");
            let full = resolve_confined_file(cwd, raw)?;
            let bytes = fs::read(&full).map_err(|e| format!("Failed to read storefront image '{raw}': {e}"))?;
            Ok((verify_storefront_asset(&bytes, preset)?, false))
        }
        "plan_sprite_atlas" => {
            let max_dim = args.get("max_atlas_dim").and_then(Value::as_u64).unwrap_or(2048) as u32;
            let pad = args.get("padding_px").and_then(Value::as_u64).unwrap_or(2) as u32;
            let gdd_opt = read_optional_gdd_jsonb(cwd);
            let manifest = read_manifest_jsonb(cwd, args)
                .unwrap_or_else(|_| scaffold_asset_manifest(explicit_style, None, gdd_opt.as_ref()));
            let mut sprites: Vec<(String, u32, u32)> = Vec::new();
            if let Some(arr) = manifest.get("assets").and_then(Value::as_array) {
                for s in arr {
                    let kind = s["kind"].as_str().unwrap_or("");
                    if matches!(kind, "sprite" | "icon" | "hud" | "ui") {
                        let name = s["id"].as_str().unwrap_or("sprite").to_string();
                        let dims = s.get("targetDimensions").and_then(Value::as_array);
                        let w = dims.and_then(|d| d.first()).and_then(Value::as_u64).unwrap_or(128) as u32;
                        let h = dims.and_then(|d| d.get(1)).and_then(Value::as_u64).unwrap_or(128) as u32;
                        sprites.push((name, w, h));
                    }
                }
            }
            Ok((plan_sprite_atlas(&sprites, max_dim, pad), false))
        }
        "compile_art_bible_markdown" => {
            let gdd_opt = read_optional_gdd_jsonb(cwd);
            let manifest = read_manifest_jsonb(cwd, args)
                .unwrap_or_else(|_| scaffold_asset_manifest(explicit_style, None, gdd_opt.as_ref()));
            let md = compile_art_bible_markdown(&manifest, explicit_style);
            Ok((json!({ "action": "compile_art_bible_markdown", "sizeBytes": md.len(), "markdown": md }), false))
        }
        "audit_manifest" => {
            let manifest = read_manifest_jsonb(cwd, args)?;
            let gdd_opt = read_optional_gdd_jsonb(cwd);
            let mut out = audit_asset_manifest(&manifest, explicit_style, gdd_opt.as_ref());
            attach_navigation_hints(&mut out);
            Ok((out, false))
        }
        "audit_image_asset" => {
            let raw = args.get("path").and_then(Value::as_str).unwrap_or("");
            let full = resolve_confined_file(cwd, raw)?;
            let bytes = fs::read(&full).map_err(|e| format!("Failed to read image '{raw}': {e}"))?;
            let req_alpha = args.get("require_alpha").or_else(|| args.get("requireAlpha")).and_then(Value::as_bool).unwrap_or(false);
            let req_pot = args.get("require_pot").or_else(|| args.get("requirePot")).and_then(Value::as_bool).unwrap_or(false);
            let grid = match (args.get("grid_cols").and_then(Value::as_u64), args.get("grid_rows").and_then(Value::as_u64)) {
                (Some(c), Some(r)) if c > 0 && r > 0 => Some((c as u32, r as u32)),
                _ => None,
            };
            Ok((audit_game_image_asset(&bytes, req_alpha, req_pot, grid), false))
        }
        "audit_audio_asset" => {
            let raw = args.get("path").and_then(Value::as_str).unwrap_or("");
            let full = resolve_confined_file(cwd, raw)?;
            let bytes = fs::read(&full).map_err(|e| format!("Failed to read audio '{raw}': {e}"))?;
            let role = args.get("audio_role").or_else(|| args.get("audioRole")).and_then(Value::as_str).unwrap_or("bgm");
            Ok((audit_game_audio_asset(&bytes, role), false))
        }
        "compile_asset_catalog_html" => {
            let gdd_opt = read_optional_gdd_jsonb(cwd);
            let manifest = read_manifest_jsonb(cwd, args)
                .unwrap_or_else(|_| scaffold_asset_manifest(explicit_style, None, gdd_opt.as_ref()));
            let html = compile_asset_catalog_html(&manifest, explicit_style);
            Ok((json!({ "action": "compile_asset_catalog_html", "sizeBytes": html.len(), "html": html }), false))
        }
        "plan_asset_swarm" => {
            let (domain, _) = GameAssetAuditorFactory::detect_domain(cwd);
            let gdd_opt = read_optional_gdd_jsonb(cwd);
            let manifest = read_manifest_jsonb(cwd, args)
                .unwrap_or_else(|_| scaffold_asset_manifest(explicit_style, None, gdd_opt.as_ref()));
            Ok((plan_asset_swarm_waves(&manifest, explicit_style, domain.as_slug()), false))
        }
        "compare_sweeps" => {
            let Some(before) = args.get("before") else {
                return Err("compare_sweeps requires 'before' sweep object".to_string());
            };
            let after = if let Some(a) = args.get("after") {
                a.clone()
            } else {
                let (live, _) = dispatch_game_asset_tool_with_bridge(&json!({"action": "director_sweep"}), cwd, bridge, scope_key)?;
                live
            };
            Ok((compare_asset_sweeps(before, &after), false))
        }
        "audit_project" | "director_sweep" => {
            let raw_domain = args.get("domain").and_then(Value::as_str).unwrap_or("auto");
            let mut requested = GameAssetDomain::from_slug(raw_domain).ok_or_else(|| {
                let hint = suggest_closest(raw_domain, KNOWN_DOMAINS)
                    .map(|s| format!(" Did you mean '{s}'?"))
                    .unwrap_or_default();
                format!("Unknown game asset domain '{raw_domain}'.{hint} Expected: auto | pixel_sprite_2d | illustration_key_art | audio_music | ui_hud_icons | pbr_3d_materials")
            })?;
            let mut locked_from_bridge = false;
            if requested == GameAssetDomain::Auto {
                if let (Some(b), Some(pid)) = (bridge, scoped_project_id(scope_key)) {
                    if let Some(locked) = locked_project_asset_domain(b, pid) {
                        requested = locked;
                        locked_from_bridge = true;
                    }
                }
            }
            let path_opt = match args.get("path").and_then(Value::as_str) {
                Some(raw) if !raw.trim().is_empty() => {
                    resolve_confined_file(cwd, raw)?;
                    Some(raw.trim().to_string())
                }
                _ => None,
            };
            let ctx = GameAssetAuditContext {
                cwd: cwd.to_path_buf(),
                requested_domain: requested,
                style: explicit_style.map(String::from),
                provider_preference: pref.map(String::from),
                path: path_opt,
                vram_budget_mb: args.get("vram_budget_mb").or_else(|| args.get("vramBudgetMb")).and_then(Value::as_f64).unwrap_or(0.0),
                include_raw_items: args.get("include_raw_items").or_else(|| args.get("includeRawItems")).and_then(Value::as_bool).unwrap_or(false),
                max_items: 64,
            };
            let (auditor, mut signals) = GameAssetAuditorFactory::create(requested, cwd);
            if locked_from_bridge {
                signals.push("honored locked asset:domain from ProjectContextBridge (zero cross-turn domain drift)".to_string());
            }
            let mut out = if action == "director_sweep" {
                auditor.director_sweep(&ctx)?
            } else {
                auditor.audit_project(&ctx)?
            };
            if let Some(obj) = out.as_object_mut() {
                obj.insert("detectionSignals".to_string(), json!(signals));
            }
            if let (Some(b), Some(pid)) = (bridge, scoped_project_id(scope_key)) {
                reconcile_asset_outcome_to_bridge(b, pid, auditor.domain().as_slug(), &mut out);
            }
            attach_navigation_hints(&mut out);
            if args.get("view").and_then(Value::as_str).is_some_and(|v| v.eq_ignore_ascii_case("summary")) {
                return Ok((
                    json!({
                        "action": action,
                        "view": "summary",
                        "domain": out["domain"],
                        "passed": out["passed"],
                        "statusBanner": out["directorSweep"]["statusBanner"],
                        "directorGrade": out["directorSweep"]["directorGrade"],
                        "assetReadinessGate": out["directorSweep"]["assetReadinessGate"],
                        "overallAssetScore": out["directorSweep"]["overallAssetScore"],
                        "pillars": out["directorSweep"]["pillars"],
                        "topRemediationImpact": out["directorSweep"]["topRemediationImpact"],
                        "findings": out["findings"],
                        "nextActions": out["nextActions"],
                    }),
                    false,
                ));
            }
            Ok((out, false))
        }
        other => {
            let hint = suggest_closest(other, KNOWN_ACTIONS)
                .map(|s| format!(" Did you mean action='{s}'?"))
                .unwrap_or_default();
            Err(format!("Unknown game_asset_audit action '{other}'.{hint} Try action='quickstart' for the guided menu."))
        }
    }
}

/// Self-contained `ToolSpec` definition for `game_asset_audit` so `tool_specs.rs` stays lean.
pub fn game_asset_tool_spec() -> ToolSpec {
    use ParamType::*;
    ToolSpec {
        name: "game_asset_audit",
        description: "Read-only Factory-Pattern Game Asset Creator & Tandem Pipeline engine (quickstart | director_sweep | audit_project | detect_domain | list_domains | search_styles | explain_concept | route_provider | scaffold_manifest | compile_prompt_pack | audit_manifest | audit_image_asset | audit_audio_asset | compile_asset_catalog_html | plan_asset_swarm | compare_sweeps): isolates context across 5 asset domains (pixel_sprite_2d | illustration_key_art | audio_music | ui_hud_icons | pbr_3d_materials), uses GLXB .jsonb manifests synced with design/game_design_bible.jsonb, routes tandem Google Flow (flow.google.com) + Flow Music (flowmusic.app) + native xai_native pipelines, and audits PNG/WebP alpha/POT/sprite-grids/VRAM & WAV/OGG/MP3/FLAC adaptive stem parity",
        is_mutating: false,
        is_core: false,
        parameters: vec![
            ("action", ParamSchema::opt(String, "Action: director_sweep (default) | quickstart | audit_project | detect_domain | list_domains | search_styles | explain_concept | route_provider | scaffold_manifest | compile_prompt_pack | audit_manifest | audit_image_asset | audit_audio_asset | verify_storefront_asset | list_storefront_presets | plan_sprite_atlas | compile_art_bible_markdown | compile_asset_catalog_html | plan_asset_swarm | compare_sweeps")),
            ("only_missing", ParamSchema::opt(Boolean, "For compile_prompt_pack: skip asset slots whose targetPath already exists on disk")),
            ("preset", ParamSchema::opt(String, "Storefront capsule/icon preset for verify_storefront_asset (e.g. steam_header | steam_main_capsule | steam_library_logo | itch_cover | app_store_icon | play_store_feature)")),
            ("max_atlas_dim", ParamSchema::opt(Integer, "Max POT atlas dimension (256..4096, default 2048) for plan_sprite_atlas")),
            ("padding_px", ParamSchema::opt(Integer, "Extrude/padding pixels between packed atlas frames (default 2)")),
            ("domain", ParamSchema::opt(String, "Asset factory domain: auto (default) | pixel_sprite_2d | illustration_key_art | audio_music | ui_hud_icons | pbr_3d_materials")),
            ("style", ParamSchema::opt(String, "Art/Audio style profile (24 styles, e.g. hi_bit_pixel_16 | hand_painted_isometric_hades | ink_wash_metroidvania | orchestral_adaptive_stems; use search_styles)")),
            ("provider_preference", ParamSchema::opt(String, "Tandem routing bias: tandem (default) | flow | native")),
            ("asset_kind", ParamSchema::opt(String, "Asset kind for route_provider: sprite | key_art | cutscene | icon | bgm_stem | sfx | voice")),
            ("query", ParamSchema::opt(String, "Keyword filter for search_styles or explain_concept")),
            ("title", ParamSchema::opt(String, "Project title when running action='scaffold_manifest'")),
            ("path", ParamSchema::opt(String, "Workspace-relative path to GLXB asset manifest (assets/game_asset_manifest.jsonb), image, or audio file")),
            ("manifest", ParamSchema::opt(Object, "Optional inline GameAssetManifest object for stateless audit/compile")),
            ("require_alpha", ParamSchema::opt(Boolean, "Enforce RGBA alpha transparency on audit_image_asset")),
            ("require_pot", ParamSchema::opt(Boolean, "Enforce Power-of-Two dimensions on audit_image_asset")),
            ("grid_cols", ParamSchema::opt(Integer, "Sprite-sheet column count for divisibility check on audit_image_asset")),
            ("grid_rows", ParamSchema::opt(Integer, "Sprite-sheet row count for divisibility check on audit_image_asset")),
            ("audio_role", ParamSchema::opt(String, "Role for audit_audio_asset: bgm (default) | sfx | voice")),
            ("vram_budget_mb", ParamSchema::opt(Number, "Optional custom GPU VRAM budget ceiling in MB")),
            ("view", ParamSchema::opt(String, "Progressive-disclosure density: standard (default) | summary | deep")),
            ("before", ParamSchema::opt(Object, "Baseline sweep object for action='compare_sweeps'")),
            ("after", ParamSchema::opt(Object, "Optional post-edit sweep object for action='compare_sweeps'")),
        ],
    }
}
