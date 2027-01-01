// [LAYER: CORE]
//! Native read-only Factory-Pattern `game_director_audit` tool dispatcher for `game-director`,
//! `arbiter`, `looping-engineer`, `code-architect`, `project-manager`, and MCP clients.
//! Routes sweeps through `GameDirectorAuditorFactory`, enforces strict workspace confinement,
//! reconciles canonical `game:*` facts into `IProjectContextBridge` for `project:*` scopes,
//! and provides Stripe/Linear/Cargo-grade ergonomics (`statusBanner`, `breadcrumbs`, `nextActions`,
//! and Levenshtein "Did you mean...?" error recovery).

use crate::core::game_director::auditor_factory::GameDirectorAuditorFactory;
use crate::domain::interfaces::game_director::{GameAuditContext, GameDomain};
use crate::domain::interfaces::IProjectContextBridge;
use crate::domain::types::context_bridge_ledger_types::KnowledgeStatus;
use crate::domain::types::tool_types::{ParamSchema, ParamType, ToolSpec};
use crate::plumbing::game_director::{analyze_combat_ttk_matrix, audit_combat_and_spatial, audit_game_psychology, audit_gdd_bible, compare_director_sweeps, compile_gdd_blueprint, compile_gdd_html, compile_gdd_markdown, compute_rng_pity_math, generate_playtest_plan, ingest_markdown_to_gdd, list_concepts_compact, plan_game_swarm_waves, run_cohort_economy_stress_test, scaffold_gdd_template, search_concepts, simulate_machinations_economy, GameGenreFactory};
use crate::plumbing::hash_and_math::levenshtein;
use crate::plumbing::secret_redactor::{CredentialDenyScope, DeterministicSecretRedactor};
use crate::plumbing::titan_firewall::sha256_hex;
use meow_joy::plumbing::jsonb::{decode_jsonb_or_json, encode_jsonb_document};
use serde_json::{json, Value};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

const MAX_BOUNDED_GAME_AUDIT_ITEMS: usize = 64;
const DEFAULT_GDD_PATH: &str = "design/game_design_bible.jsonb";
const KNOWN_ACTIONS: &[&str] = &[
    "quickstart",
    "help",
    "director_sweep",
    "audit_project",
    "detect_domain",
    "list_domains",
    "search_genres",
    "explain_concept",
    "scaffold_gdd",
    "audit_gdd",
    "audit_psychology",
    "audit_combat_spatial",
    "simulate_economy",
    "stress_test_economy",
    "simulate_rng_pity",
    "analyze_combat_ttk",
    "generate_playtest_plan",
    "ingest_markdown_gdd",
    "compile_gdd_blueprint",
    "compile_gdd_markdown",
    "compile_gdd_html",
    "plan_game_swarm",
    "compare_sweeps",
];
const KNOWN_DOMAINS: &[&str] = &[
    "auto",
    "design_bible",
    "web_game",
    "engine_native",
    "economy_liveops",
    "tabletop_card",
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
        return Err("game_director_audit requires non-empty 'path'".to_string());
    }
    let rel = Path::new(trimmed);
    if rel.is_absolute() || trimmed.starts_with('~') {
        return Err(format!("GAME_DIRECTOR_OUTSIDE_WORKSPACE: path must be workspace-relative: '{trimmed}'"));
    }
    for comp in rel.components() {
        if matches!(comp, Component::ParentDir | Component::RootDir | Component::Prefix(_)) {
            return Err(format!("GAME_DIRECTOR_TRAVERSAL_BLOCKED: '{trimmed}'"));
        }
    }
    if let Some(label) = DeterministicSecretRedactor::classify_sensitive_path(trimmed, CredentialDenyScope::ModelContext) {
        return Err(format!("GAME_DIRECTOR_SENSITIVE_BLOCKED: {label}"));
    }
    let canon_ws = fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    let full = canon_ws.join(rel);
    if !full.starts_with(&canon_ws) {
        return Err(format!("GAME_DIRECTOR_OUTSIDE_WORKSPACE: '{trimmed}'"));
    }
    Ok(full)
}

fn read_gdd_json(cwd: &Path, args: &Value) -> Result<Value, String> {
    if let Some(inline) = args.get("gdd").filter(|v| v.is_object()) {
        return Ok(inline.clone());
    }
    let raw = args.get("path").and_then(Value::as_str).unwrap_or(DEFAULT_GDD_PATH);
    let full = resolve_confined_file(cwd, raw)?;
    let bytes = fs::read(&full).map_err(|e| format!("Failed to read GDD '{raw}': {e}"))?;
    decode_jsonb_or_json(&bytes).map_err(|e| format!("Invalid GDD JSONB '{raw}': {e}"))
}

fn scoped_project_id(scope_key: Option<&str>) -> Option<&str> {
    scope_key
        .map(str::trim)
        .and_then(|k| k.strip_prefix("project:"))
        .filter(|id| !id.is_empty())
}

fn locked_project_game_domain(
    bridge: &Arc<dyn IProjectContextBridge>,
    project_id: &str,
) -> Option<GameDomain> {
    let snap = bridge.snapshot_for_project(project_id);
    let active = snap.knowledge_entries.iter().rev().find(|e| {
        e.fact_key == "game:domain" && e.status == KnowledgeStatus::Active
    })?;
    GameDomain::from_slug(&active.value).filter(|d| *d != GameDomain::Auto)
}

fn reconcile_game_outcome_to_bridge(
    bridge: &Arc<dyn IProjectContextBridge>,
    project_id: &str,
    domain_slug: &str,
    out: &mut Value,
) {
    let passed = out.get("passed").and_then(Value::as_bool).unwrap_or(false);
    let genre = out
        .pointer("/directorSweep/genre")
        .or_else(|| out.get("genre"))
        .and_then(Value::as_str)
        .unwrap_or("roguelike_action")
        .to_string();
    let grade = out
        .pointer("/directorSweep/directorGrade")
        .and_then(Value::as_str)
        .unwrap_or(if passed { "A+ SHIP_READY" } else { "C REWORK_REQUIRED" })
        .to_string();
    let readiness = out
        .pointer("/directorSweep/playtestReadinessGate")
        .and_then(Value::as_str)
        .unwrap_or("PREPRODUCTION_DRAFT")
        .to_string();
    let score = out
        .pointer("/directorSweep/overallGameScore")
        .and_then(Value::as_i64)
        .unwrap_or(if passed { 90 } else { 50 });
    let findings: Vec<String> = out
        .get("findings")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).take(3).map(String::from).collect())
        .unwrap_or_default();
    let blockers_val = if findings.is_empty() { "none".to_string() } else { findings.join("; ") };
    let grade_val = format!("{grade} (score={score}/100, gate={readiness}, passed={passed})");
    let evidence_hash = sha256_hex(format!("{domain_slug}|{genre}|{grade_val}|{blockers_val}").as_bytes());
    let ev = evidence_hash[..16].to_string();

    let _ = bridge.upsert_knowledge_fact(project_id, "game:domain", domain_slug, "game-director", None, Some(&ev));
    let _ = bridge.upsert_knowledge_fact(project_id, "game:genre", &genre, "game-director", None, Some(&ev));
    let _ = bridge.upsert_knowledge_fact(project_id, "game:grade", &grade_val, "game-director", None, Some(&ev));
    let _ = bridge.upsert_knowledge_fact(project_id, "game:blockers", &blockers_val, "game-director", None, Some(&ev));

    if let Some(obj) = out.as_object_mut() {
        obj.insert(
            "bridgeReconciled".to_string(),
            json!({
                "projectId": project_id,
                "domainLocked": domain_slug,
                "genre": genre,
                "evidenceHash": ev,
                "reconciledFacts": ["game:domain", "game:genre", "game:grade", "game:blockers"],
            }),
        );
    }
}

/// Attaches Stripe/Linear-style `breadcrumbs` + `nextActions` so navigation is always crystal clear.
fn attach_navigation_hints(out: &mut Value) {
    let passed = out.get("passed").and_then(Value::as_bool).unwrap_or(false);
    let has_gdd = out.get("gddFile").and_then(Value::as_str).is_some()
        || out.get("gddAudit").is_some_and(|v| !v.is_null());
    let mut next_actions: Vec<Value> = Vec::new();
    let (stage, next_stage) = if !has_gdd {
        next_actions.push(json!({
            "step": "Create Living GDD",
            "command": "game_director_audit(action='scaffold_gdd', genre='<genre>', title='<title>')",
            "why": "Anchors Pillars, Anti-Pillars, MDA, 3-Tier Loops, Flow Channel & Economy in 1 step"
        }));
        ("2_author", "3_audit_and_simulate")
    } else if !passed {
        next_actions.push(json!({
            "step": "Remediate Top Impact Items",
            "command": "Inspect directorSweep.topRemediationImpact[0..3] and dispatch via plan_game_swarm",
            "why": "Highest point-gain P0/P1 fixes ranked with explicit owner bot"
        }));
        next_actions.push(json!({
            "step": "Verify Non-Regression",
            "command": "game_director_audit(action='compare_sweeps', before=<baseline>)",
            "why": "Proves exact pillar score lift and zero regressions"
        }));
        ("3_audit_and_simulate", "4_iterate_and_playtest")
    } else {
        next_actions.push(json!({
            "step": "Generate Blind Playtest Protocol",
            "command": "game_director_audit(action='generate_playtest_plan')",
            "why": "Produces Valve/Riot-grade silent observer script, FTUE KPIs & PENS micro-survey"
        }));
        next_actions.push(json!({
            "step": "Export Interactive GDD Dashboard",
            "command": "game_director_audit(action='compile_gdd_html')",
            "why": "Generates a Notion/Linear-style single-file HTML5 Bible with ⌘K filter, Flow & Economy SVGs"
        }));
        next_actions.push(json!({
            "step": "Plan Parallel Production Swarm",
            "command": "game_director_audit(action='plan_game_swarm')",
            "why": "Generates 5 zero-overlap bot waves through Arbiter finality sign-off"
        }));
        ("4_iterate_and_playtest", "5_arbiter_ship_gate")
    };
    if let Some(obj) = out.as_object_mut() {
        obj.insert(
            "breadcrumbs".to_string(),
            json!({
                "lifecycle": ["1_discover", "2_author", "3_audit_and_simulate", "4_iterate_and_playtest", "5_arbiter_ship_gate"],
                "currentStage": stage,
                "nextStage": next_stage,
            }),
        );
        obj.insert("nextActions".to_string(), json!(next_actions));
    }
}

/// Dispatches native `game_director_audit` actions without an attached project bridge.
pub fn dispatch_game_director_tool(args: &Value, cwd: &Path) -> Result<(Value, bool), String> {
    dispatch_game_director_tool_with_bridge(args, cwd, None, None)
}

/// Dispatches native `game_director_audit` actions via `GameDirectorAuditorFactory` with strict
/// `ContextScope` isolation and `IProjectContextBridge` reconciliation for `project:*` scopes.
pub fn dispatch_game_director_tool_with_bridge(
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
    let explicit_genre = args.get("genre").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let strict_ethics = args.get("strict_ethics").or_else(|| args.get("strictEthics")).and_then(Value::as_bool).unwrap_or(true);

    match action.as_str() {
        "quickstart" | "help" => {
            let (domain, signals) = GameDirectorAuditorFactory::detect_domain(cwd);
            Ok((
                json!({
                    "action": "quickstart",
                    "statusBanner": format!("[GAME DIRECTOR READY] Detected domain '{}' — 5 domains · 28 genres · 18 studio frameworks", domain.as_slug()),
                    "detectedDomain": domain.as_slug(),
                    "detectionSignals": signals,
                    "navigationMenu": {
                        "1_discover": ["detect_domain", "list_domains", "search_genres", "explain_concept"],
                        "2_author": ["scaffold_gdd", "ingest_markdown_gdd", "compile_gdd_blueprint", "compile_gdd_markdown", "compile_gdd_html"],
                        "3_audit_and_simulate": ["director_sweep", "audit_gdd", "audit_psychology", "audit_combat_spatial", "analyze_combat_ttk", "simulate_economy", "stress_test_economy", "simulate_rng_pity"],
                        "4_iterate_and_playtest": ["compare_sweeps", "generate_playtest_plan", "plan_game_swarm"]
                    },
                    "conceptsAvailable": list_concepts_compact(),
                    "recommendedFirstCall": format!("game_director_audit(action='director_sweep', domain='{}')", domain.as_slug()),
                }),
                false,
            ))
        }
        "list_domains" => Ok((GameDirectorAuditorFactory::list_domains(), false)),
        "detect_domain" => {
            let (domain, signals) = GameDirectorAuditorFactory::detect_domain(cwd);
            let (auditor, _) = GameDirectorAuditorFactory::create(domain, cwd);
            Ok((
                json!({
                    "action": "detect_domain",
                    "domain": domain.as_slug(),
                    "profile": auditor.profile_id(),
                    "targetFrameBudgetMs": auditor.target_frame_budget_ms(),
                    "detectionSignals": signals,
                }),
                false,
            ))
        }
        "search_genres" | "search_profiles" => {
            let query = args.get("query").and_then(Value::as_str).unwrap_or("");
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(6).clamp(1, 28) as usize;
            Ok((json!({ "action": "search_genres", "query": query, "genres": GameGenreFactory::search(query, limit) }), false))
        }
        "explain_concept" => {
            let query = args.get("query").or_else(|| args.get("concept")).and_then(Value::as_str).unwrap_or("");
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(5).clamp(1, 18) as usize;
            Ok((json!({ "action": "explain_concept", "query": query, "concepts": search_concepts(query, limit) }), false))
        }
        "scaffold_gdd" => {
            let title = args.get("title").and_then(Value::as_str);
            let gdd = scaffold_gdd_template(explicit_genre, title);
            let audit = audit_gdd_bible(&gdd, explicit_genre, strict_ethics);
            let jsonb_bytes = encode_jsonb_document(&gdd).map(|(b, _)| b.len()).unwrap_or(0);
            Ok((
                json!({
                    "action": "scaffold_gdd",
                    "recommendedPath": DEFAULT_GDD_PATH,
                    "storageFormat": "jsonb (GLXB)",
                    "jsonbSizeBytes": jsonb_bytes,
                    "gdd": gdd,
                    "baselineAuditPassed": audit["passed"],
                    "baselineScores": audit["scores"],
                }),
                false,
            ))
        }
        "audit_gdd" => {
            let gdd = read_gdd_json(cwd, args)?;
            let mut out = audit_gdd_bible(&gdd, explicit_genre, strict_ethics);
            if let (Some(b), Some(pid)) = (bridge, scoped_project_id(scope_key)) {
                reconcile_game_outcome_to_bridge(b, pid, "design_bible", &mut out);
            }
            attach_navigation_hints(&mut out);
            // Progressive-disclosure view mode (`summary` compacts payload for ultra-lean handoffs)
            let view = args.get("view").and_then(Value::as_str).unwrap_or("standard").trim().to_ascii_lowercase();
            if view == "summary" {
                let compact = json!({
                    "action": action,
                    "view": "summary",
                    "domain": out["domain"],
                    "passed": out["passed"],
                    "statusBanner": out["directorSweep"]["statusBanner"],
                    "directorGrade": out["directorSweep"]["directorGrade"],
                    "playtestReadinessGate": out["directorSweep"]["playtestReadinessGate"],
                    "overallGameScore": out["directorSweep"]["overallGameScore"],
                    "pillars": out["directorSweep"]["pillars"],
                    "topRemediationImpact": out["directorSweep"]["topRemediationImpact"],
                    "findings": out["findings"],
                    "breadcrumbs": out["breadcrumbs"],
                    "nextActions": out["nextActions"],
                });
                return Ok((compact, false));
            }
            Ok((out, false))
        }
        "audit_psychology" => {
            let gdd = read_gdd_json(cwd, args)?;
            let profile = GameGenreFactory::resolve(explicit_genre, &gdd);
            Ok((audit_game_psychology(&gdd, profile, strict_ethics), false))
        }
        "audit_combat_spatial" => {
            let gdd = read_gdd_json(cwd, args)?;
            let profile = GameGenreFactory::resolve(explicit_genre, &gdd);
            Ok((audit_combat_and_spatial(&gdd, profile), false))
        }
        "simulate_economy" => {
            let gdd = read_gdd_json(cwd, args)?;
            let steps = args.get("steps").and_then(Value::as_u64).unwrap_or(30) as usize;
            Ok((simulate_machinations_economy(&gdd, steps), false))
        }
        "stress_test_economy" => {
            let gdd = read_gdd_json(cwd, args)?;
            let steps = args.get("steps").and_then(Value::as_u64).unwrap_or(30) as usize;
            Ok((run_cohort_economy_stress_test(&gdd, steps), false))
        }
        "analyze_combat_ttk" => {
            let gdd = read_gdd_json(cwd, args)?;
            let profile = GameGenreFactory::resolve(explicit_genre, &gdd);
            Ok((analyze_combat_ttk_matrix(&gdd, profile), false))
        }
        "simulate_rng_pity" => {
            let rate = args.get("base_rate").or_else(|| args.get("baseRate")).and_then(Value::as_f64).unwrap_or(0.01);
            let pulls = args.get("pulls").and_then(Value::as_u64).unwrap_or(50) as usize;
            let soft = args.get("soft_pity_start").or_else(|| args.get("softPityStart")).and_then(Value::as_u64).map(|n| n as usize);
            let hard = args.get("hard_pity").or_else(|| args.get("hardPity")).and_then(Value::as_u64).map(|n| n as usize);
            Ok((compute_rng_pity_math(rate, pulls, soft, hard), false))
        }
        "generate_playtest_plan" => {
            let gdd = read_gdd_json(cwd, args).unwrap_or_else(|_| scaffold_gdd_template(explicit_genre, None));
            let profile = GameGenreFactory::resolve(explicit_genre, &gdd);
            Ok((generate_playtest_plan(&gdd, profile), false))
        }
        "ingest_markdown_gdd" => {
            let raw = args.get("path").and_then(Value::as_str).unwrap_or("GDD.md");
            let full = resolve_confined_file(cwd, raw)?;
            let md = fs::read_to_string(&full).map_err(|e| format!("Failed to read Markdown GDD '{raw}': {e}"))?;
            let gdd = ingest_markdown_to_gdd(&md, explicit_genre);
            let audit = audit_gdd_bible(&gdd, explicit_genre, strict_ethics);
            let blueprint = compile_gdd_blueprint(&gdd, explicit_genre);
            Ok((json!({ "action": "ingest_markdown_gdd", "recommendedPath": DEFAULT_GDD_PATH, "gdd": gdd, "audit": audit, "blueprint": blueprint }), false))
        }
        "compile_gdd_blueprint" => {
            let gdd = read_gdd_json(cwd, args)?;
            Ok((compile_gdd_blueprint(&gdd, explicit_genre), false))
        }
        "compile_gdd_markdown" => {
            let gdd = read_gdd_json(cwd, args)?;
            let md = compile_gdd_markdown(&gdd, explicit_genre);
            Ok((json!({ "action": "compile_gdd_markdown", "sizeBytes": md.len(), "markdown": md }), false))
        }
        "compile_gdd_html" => {
            let gdd = read_gdd_json(cwd, args)?;
            let html = compile_gdd_html(&gdd, explicit_genre);
            Ok((json!({ "action": "compile_gdd_html", "sizeBytes": html.len(), "html": html }), false))
        }
        "plan_game_swarm" => {
            let (domain, _) = GameDirectorAuditorFactory::detect_domain(cwd);
            let gdd = read_gdd_json(cwd, args).unwrap_or_else(|_| scaffold_gdd_template(explicit_genre, None));
            Ok((plan_game_swarm_waves(&gdd, explicit_genre, domain.as_slug()), false))
        }
        "compare_sweeps" => {
            let Some(before) = args.get("before") else {
                return Err("compare_sweeps requires 'before' sweep object".to_string());
            };
            let after = if let Some(a) = args.get("after") {
                a.clone()
            } else {
                let (live, _) = dispatch_game_director_tool_with_bridge(&json!({"action": "director_sweep"}), cwd, bridge, scope_key)?;
                live
            };
            Ok((compare_director_sweeps(before, &after), false))
        }
        "audit_project" | "director_sweep" => {
            let raw_domain = args.get("domain").and_then(Value::as_str).unwrap_or("auto");
            let mut requested = GameDomain::from_slug(raw_domain).ok_or_else(|| {
                let hint = suggest_closest(raw_domain, KNOWN_DOMAINS)
                    .map(|s| format!(" Did you mean '{s}'?"))
                    .unwrap_or_default();
                format!("Unknown game domain '{raw_domain}'.{hint} Expected: auto | design_bible | web_game | engine_native | economy_liveops | tabletop_card")
            })?;
            let mut locked_from_bridge = false;
            if requested == GameDomain::Auto {
                if let (Some(b), Some(pid)) = (bridge, scoped_project_id(scope_key)) {
                    if let Some(locked) = locked_project_game_domain(b, pid) {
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
            let ctx = GameAuditContext {
                cwd: cwd.to_path_buf(),
                requested_domain: requested,
                genre: explicit_genre.map(String::from),
                target_platform: args.get("target_platform").or_else(|| args.get("targetPlatform")).and_then(Value::as_str).map(String::from),
                milestone_gate: args.get("milestone_gate").or_else(|| args.get("milestoneGate")).and_then(Value::as_str).map(String::from),
                path: path_opt,
                include_raw_items: args.get("include_raw_items").or_else(|| args.get("includeRawItems")).and_then(Value::as_bool).unwrap_or(false),
                strict_ethics,
                max_items: MAX_BOUNDED_GAME_AUDIT_ITEMS,
            };
            let (auditor, mut signals) = GameDirectorAuditorFactory::create(requested, cwd);
            if locked_from_bridge {
                signals.push("honored locked game:domain from ProjectContextBridge (zero cross-turn domain drift)".to_string());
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
                reconcile_game_outcome_to_bridge(b, pid, auditor.domain().as_slug(), &mut out);
            }
            attach_navigation_hints(&mut out);
            // Progressive-disclosure view mode (`summary` compacts payload for ultra-lean handoffs)
            let view = args.get("view").and_then(Value::as_str).unwrap_or("standard").trim().to_ascii_lowercase();
            if view == "summary" {
                let compact = json!({
                    "action": action,
                    "view": "summary",
                    "domain": out["domain"],
                    "passed": out["passed"],
                    "statusBanner": out["directorSweep"]["statusBanner"],
                    "directorGrade": out["directorSweep"]["directorGrade"],
                    "playtestReadinessGate": out["directorSweep"]["playtestReadinessGate"],
                    "overallGameScore": out["directorSweep"]["overallGameScore"],
                    "pillars": out["directorSweep"]["pillars"],
                    "topRemediationImpact": out["directorSweep"]["topRemediationImpact"],
                    "findings": out["findings"],
                    "breadcrumbs": out["breadcrumbs"],
                    "nextActions": out["nextActions"],
                });
                return Ok((compact, false));
            }
            Ok((out, false))
        }
        other => {
            let hint = suggest_closest(other, KNOWN_ACTIONS)
                .map(|s| format!(" Did you mean action='{s}'?"))
                .unwrap_or_default();
            Err(format!(
                "Unknown game_director_audit action '{other}'.{hint} Try action='quickstart' for the guided menu."
            ))
        }
    }
}

/// Self-contained `ToolSpec` definition for `game_director_audit` so `tool_specs.rs` stays lean.
pub fn game_director_tool_spec() -> ToolSpec {
    use ParamType::*;
    ToolSpec {
        name: "game_director_audit",
        description: "Read-only Factory-Pattern Game Director & Psychology auditor (quickstart | director_sweep | audit_project | detect_domain | list_domains | search_genres | explain_concept | scaffold_gdd | audit_gdd | audit_psychology | audit_combat_spatial | simulate_economy | simulate_rng_pity | generate_playtest_plan | ingest_markdown_gdd | compile_gdd_blueprint | compile_gdd_html | plan_game_swarm | compare_sweeps): isolates context by domain (design_bible | web_game | engine_native | economy_liveops | tabletop_card) and enforces 8-pillar GDD Bibles, MDA, graph-validated 3-tier loops, SDT/Flow/FTUE/Kishotenketsu psychology, nonlinear Machinations economy + RNG pity math, combat reaction floors, spatial wayfinding, UX ergonomics & anti-dark-pattern guardrails",
        is_mutating: false,
        is_core: false,
        parameters: vec![
            ("action", ParamSchema::opt(String, "Action: director_sweep (default) | quickstart | audit_project | detect_domain | list_domains | search_genres | explain_concept | scaffold_gdd | audit_gdd | audit_psychology | audit_combat_spatial | analyze_combat_ttk | simulate_economy | stress_test_economy | simulate_rng_pity | generate_playtest_plan | ingest_markdown_gdd | compile_gdd_blueprint | compile_gdd_markdown | compile_gdd_html | plan_game_swarm | compare_sweeps")),
            ("view", ParamSchema::opt(String, "Progressive-disclosure output density: standard (default) | summary (compact handoff card) | deep (full sub-audits)")),
            ("domain", ParamSchema::opt(String, "Game factory domain: auto (default) | design_bible | web_game | engine_native | economy_liveops | tabletop_card")),
            ("genre", ParamSchema::opt(String, "Canonical game genre (28 genres, e.g. roguelike_action | roguelike_deckbuilder | precision_platformer | metroidvania | soulslike_action_rpg | cozy_life_sim | automation_factory | tabletop_card_battler; use search_genres)")),
            ("query", ParamSchema::opt(String, "Keyword filter for search_genres or explain_concept (18 frameworks: gdd_bible | mda | core_loops | sdt | flow | kishotenketsu | machinations | three_cs | ethics | ergonomics | ftue | combat_telegraph | spatial_weenie | blind_playtest)")),
            ("title", ParamSchema::opt(String, "Project title when running action='scaffold_gdd'")),
            ("path", ParamSchema::opt(String, "Workspace-relative path to GDD JSONB (design/game_design_bible.jsonb) or Markdown file")),
            ("gdd", ParamSchema::opt(Object, "Optional inline GameDesignBible JSON object for stateless audit/simulation")),
            ("steps", ParamSchema::opt(Integer, "Number of cycles (5..120, default 30) for simulate_economy")),
            ("base_rate", ParamSchema::opt(Number, "Base drop rate (0.0001..1.0) for simulate_rng_pity")),
            ("pulls", ParamSchema::opt(Integer, "Number of attempts/pulls (1..2000) for simulate_rng_pity")),
            ("soft_pity_start", ParamSchema::opt(Integer, "Optional pull number where soft pity ramp begins")),
            ("hard_pity", ParamSchema::opt(Integer, "Optional guaranteed hard pity pull ceiling")),
            ("strict_ethics", ParamSchema::opt(Boolean, "Promote predatory dark patterns to blocking P0 findings (default true)")),
            ("before", ParamSchema::opt(Object, "Baseline director_sweep object for action='compare_sweeps'")),
            ("after", ParamSchema::opt(Object, "Optional post-edit director_sweep object for action='compare_sweeps' (defaults to live sweep)")),
            ("include_raw_items", ParamSchema::opt(Boolean, "Include full raw heav3ns_pass payload in web_game sweeps (default false)")),
        ],
    }
}
