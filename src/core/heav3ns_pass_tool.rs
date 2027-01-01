// [LAYER: CORE]
//! Native Rust `heav3ns_pass` Design Quality, WCAG 2.1 Contrast (CSS `var(--*)` + Tailwind + OKLCH + Alpha),
//! 60-rule Anti-Slop, Motion, DESIGN.md Token Drift, 7-rule Auto-Fixer, SARIF 2.1.0, Doctor,
//! In-Memory SHA-256 Incremental Scan Cache, `changed_only` Diff Scope, & Stateless Git-`HEAD` Ratchet.
//! Powers both standalone `heav3ns_pass` tool calls (`check | fix | rules | explain | score | doctor | compare | ratchet | sarif`)
//! and `editorial_audit(action="director_sweep")` for `editorial-director` and `arbiter`.

use crate::plumbing::heav3ns_pass_config::{extract_css_custom_properties, DesignTokens, Heav3nsPassConfig, IgnoreDirective};
use crate::plumbing::heav3ns_pass_rules::{apply_safe_design_fixes, scan_design_content_with_vars, DesignFinding, FileScanOutcome, RULE_CATALOG};
use crate::plumbing::heav3ns_pass_scoring::{compare_design_scores, compute_design_health_score_full, format_sarif_report, ScoreContextMeta};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};

const SKIP_DIRS: &[&str] = &[
    ".git", "node_modules", "target", ".build", ".next", ".nuxt", ".svelte-kit", ".astro",
    "coverage", "__pycache__", ".cache", ".turbo", ".vercel", ".output", ".heav3ns", ".impeccable",
];
const DESIGN_EXTS: &[&str] = &[
    "html", "htm", "xhtml", "css", "scss", "sass", "less", "jsx", "tsx", "vue", "svelte", "astro", "mdx",
];
const MAX_SCAN_FILES: usize = 320;
const MAX_FILE_BYTES: u64 = 512 * 1024;
const MAX_SCAN_CACHE_ENTRIES: usize = 1024;

static SCAN_CACHE: OnceLock<Mutex<HashMap<String, FileScanOutcome>>> = OnceLock::new();

fn scan_cache() -> &'static Mutex<HashMap<String, FileScanOutcome>> {
    SCAN_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut s = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(s, "{b:02x}");
    }
    s
}

fn is_design_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| DESIGN_EXTS.contains(&ext.to_ascii_lowercase().as_str()))
}

fn collect_design_files(dir: &Path, extra_ignores: &[String], out: &mut Vec<PathBuf>) {
    if out.len() >= MAX_SCAN_FILES {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut items: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    items.sort();
    for path in items {
        if out.len() >= MAX_SCAN_FILES {
            break;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else { continue };
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if extra_ignores.iter().any(|ig| ig == name) {
            continue;
        }
        if meta.is_dir() {
            if !name.is_empty() && !SKIP_DIRS.contains(&name) {
                collect_design_files(&path, extra_ignores, out);
            }
        } else if meta.is_file() && meta.len() <= MAX_FILE_BYTES && is_design_ext(&path) {
            out.push(path);
        }
    }
}

fn collect_git_changed_design_files(ws: &Path) -> Option<Vec<PathBuf>> {
    let output = Command::new("git")
        .args(["status", "--porcelain", "-uall"])
        .current_dir(ws)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut set = BTreeSet::new();
    for line in stdout.lines() {
        if line.len() < 4 {
            continue;
        }
        let status = &line[0..2];
        if status.contains('D') {
            continue;
        }
        let raw_path = line[3..].trim();
        let rel = raw_path.rsplit(" -> ").next().unwrap_or(raw_path).trim_matches('"');
        let full = ws.join(rel);
        if full.is_file() && is_design_ext(&full) {
            set.insert(full);
        }
    }
    Some(set.into_iter().take(MAX_SCAN_FILES).collect())
}

fn resolve_scan_target(cwd: &Path, rel_target: Option<&str>) -> Result<PathBuf, String> {
    let canon_ws = fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    let Some(raw) = rel_target.map(str::trim).filter(|s| !s.is_empty() && *s != ".") else {
        return Ok(canon_ws);
    };
    let rel = Path::new(raw);
    if rel.is_absolute() || raw.starts_with('~') {
        return Err(format!("HEAV3NS_PASS_OUTSIDE_WORKSPACE: '{raw}'"));
    }
    for comp in rel.components() {
        if matches!(comp, Component::ParentDir | Component::RootDir | Component::Prefix(_)) {
            return Err(format!("HEAV3NS_PASS_TRAVERSAL_BLOCKED: '{raw}'"));
        }
    }
    let full = canon_ws.join(rel);
    if !full.starts_with(&canon_ws) {
        return Err(format!("HEAV3NS_PASS_OUTSIDE_WORKSPACE: '{raw}'"));
    }
    Ok(full)
}

fn load_workspace_config(ws: &Path) -> (Heav3nsPassConfig, Option<String>) {
    for rel in [".heav3ns.json", "heav3ns.config.json", ".impeccable/config.json"] {
        let p = ws.join(rel);
        if p.is_file() {
            if let Ok(raw) = fs::read_to_string(&p) {
                if let Ok(cfg) = Heav3nsPassConfig::parse_json(&raw) {
                    return (cfg, Some(rel.to_string()));
                }
            }
        }
    }
    (Heav3nsPassConfig::default(), None)
}

fn load_workspace_design_tokens(ws: &Path, cfg: &Heav3nsPassConfig) -> (Option<DesignTokens>, Option<String>) {
    let mut candidates: Vec<String> = Vec::new();
    if let Some(ref explicit) = cfg.design_doc {
        if !explicit.is_empty() && !explicit.contains("..") && !Path::new(explicit).is_absolute() {
            candidates.push(explicit.clone());
        }
    }
    candidates.push("DESIGN.md".to_string());
    candidates.push("docs/DESIGN.md".to_string());
    for rel in candidates {
        let p = ws.join(&rel);
        if p.is_file() {
            if let Ok(raw) = fs::read_to_string(&p) {
                let toks = DesignTokens::parse_design_md(&raw);
                return (Some(toks), Some(rel));
            }
        }
    }
    (None, None)
}

#[derive(Default)]
pub struct DesignAuditOptions {
    pub apply_fixes: bool,
    pub immediate_only: bool,
    pub changed_only: bool,
    pub min_score: Option<i32>,
    pub report_unused_ignores: bool,
}


fn compute_context_digest(
    tokens: Option<&DesignTokens>,
    cfg: &Heav3nsPassConfig,
    ws_vars: &BTreeMap<String, String>,
    immediate_only: bool,
) -> String {
    let payload = json!({
        "cfg": cfg,
        "tokens": tokens,
        "wsVars": ws_vars,
        "imm": immediate_only,
    });
    sha256_hex(payload.to_string().as_bytes())
}

fn scan_with_cache(
    content: &str,
    rel: &str,
    tokens: Option<&DesignTokens>,
    cfg: &Heav3nsPassConfig,
    ws_vars: &BTreeMap<String, String>,
    ctx_digest: &str,
    immediate_only: bool,
) -> (FileScanOutcome, bool) {
    let key = format!("{rel}:{}:{ctx_digest}", sha256_hex(content.as_bytes()));
    if let Ok(guard) = scan_cache().lock() {
        if let Some(cached) = guard.get(&key) {
            return (cached.clone(), true);
        }
    }
    let outcome = scan_design_content_with_vars(content, rel, tokens, cfg, Some(ws_vars), immediate_only);
    if let Ok(mut guard) = scan_cache().lock() {
        if guard.len() >= MAX_SCAN_CACHE_ENTRIES {
            guard.clear();
        }
        guard.insert(key, outcome.clone());
    }
    (outcome, false)
}

/// Runs the full native Rust 60-rule `heav3ns-pass` scanner with static CSS `var(--*)` cascade
/// resolution, bounded SHA-256 incremental caching, optional `changed_only` git scoping, and Pass-5 scoring.
pub fn run_workspace_design_audit_with_options(
    cwd: &Path,
    rel_target: Option<&str>,
    opts: &DesignAuditOptions,
) -> Result<(Value, Vec<DesignFinding>), String> {
    let target = resolve_scan_target(cwd, rel_target)?;
    let canon_ws = fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    let (cfg, config_path) = load_workspace_config(&canon_ws);
    let (tokens, design_doc_path) = load_workspace_design_tokens(&canon_ws, &cfg);
    let has_design_tokens = tokens.as_ref().is_some_and(DesignTokens::has_tokens);

    let mut files = Vec::new();
    let mut scoped_changed = false;
    if opts.changed_only && rel_target.is_none() {
        if let Some(changed) = collect_git_changed_design_files(&canon_ws) {
            files = changed;
            scoped_changed = true;
        }
    }
    if !scoped_changed {
        if target.is_file() {
            files.push(target);
        } else if target.is_dir() {
            collect_design_files(&target, &cfg.ignore, &mut files);
        } else {
            return Err(format!("HEAV3NS_PASS_TARGET_NOT_FOUND: '{}'", target.display()));
        }
    }

    // Pass 1: Read files & build workspace-wide CSS custom property table (`--*`) for zero-Chrome `var(--*)` resolution
    let mut loaded: Vec<(PathBuf, String, String)> = Vec::with_capacity(files.len());
    let mut ws_vars: BTreeMap<String, String> = BTreeMap::new();
    for fpath in files {
        let Ok(content) = fs::read_to_string(&fpath) else { continue };
        let rel = fpath
            .strip_prefix(&canon_ws)
            .unwrap_or(&fpath)
            .to_string_lossy()
            .replace('\\', "/");
        if content.contains("--") {
            extract_css_custom_properties(&content, &mut ws_vars);
        }
        loaded.push((fpath, rel, content));
    }

    let ctx_digest = compute_context_digest(tokens.as_ref(), &cfg, &ws_vars, opts.immediate_only);
    let mut all_findings: Vec<DesignFinding> = Vec::new();
    let mut file_lines: Vec<(String, usize)> = Vec::new();
    let mut unused_ignores: Vec<(String, IgnoreDirective)> = Vec::new();
    let mut meta = ScoreContextMeta {
        has_design_tokens,
        ..ScoreContextMeta::default()
    };
    let mut fixes_applied = 0usize;
    let mut files_fixed = 0usize;
    let mut cache_hits = 0usize;
    let mut cache_misses = 0usize;

    for (fpath, rel, mut content) in loaded {
        if opts.apply_fixes {
            let (updated, n) = apply_safe_design_fixes(&content);
            if n > 0 && fs::write(&fpath, &updated).is_ok() {
                content = updated;
                fixes_applied += n;
                files_fixed += 1;
            }
        }
        let (outcome, hit) = scan_with_cache(
            &content,
            &rel,
            tokens.as_ref(),
            &cfg,
            &ws_vars,
            &ctx_digest,
            opts.immediate_only,
        );
        if hit { cache_hits += 1; } else { cache_misses += 1; }
        file_lines.push((rel.clone(), outcome.line_count));
        meta.suppressed_count += outcome.suppressed_count;
        meta.suppressed_errors += outcome.suppressed_errors;
        meta.blanket_waivers += outcome.blanket_waivers;
        meta.unused_ignores += outcome.unused_ignores.len();
        for u in outcome.unused_ignores {
            unused_ignores.push((rel.clone(), u));
        }
        all_findings.extend(outcome.findings);
    }

    let health = compute_design_health_score_full(&all_findings, &file_lines, &meta);
    let eff_min = opts.min_score.or(cfg.min_score);
    let score = health["score"].as_i64().unwrap_or(100) as i32;
    let passed_min_score = eff_min.is_none_or(|m| score >= m);

    let truncated = all_findings.len() > 80;
    let shown: Vec<DesignFinding> = all_findings.iter().take(80).cloned().collect();
    let unused_json: Vec<Value> = if opts.report_unused_ignores {
        unused_ignores
            .iter()
            .take(30)
            .map(|(file, d)| json!({ "file": file, "line": d.line, "kind": d.kind, "reason": d.reason }))
            .collect()
    } else {
        Vec::new()
    };

    let report = json!({
        "engine": "heav3ns-pass-native-rust-zenith",
        "ruleCount": RULE_CATALOG.len(),
        "configPath": config_path,
        "designDocPath": design_doc_path,
        "hasDesignTokens": has_design_tokens,
        "cssVarsResolved": ws_vars.len(),
        "changedOnly": scoped_changed,
        "immediateOnly": opts.immediate_only,
        "cacheHits": cache_hits,
        "cacheMisses": cache_misses,
        "minScore": eff_min,
        "passedMinScore": passed_min_score,
        "fixesApplied": fixes_applied,
        "filesFixed": files_fixed,
        "health": health,
        "unusedIgnores": unused_json,
        "findingsTruncated": truncated,
        "findings": shown,
    });
    Ok((report, all_findings))
}

/// Stateless Git-`HEAD` Non-Regression Ratchet: compares `git show HEAD:<file>` vs. working-tree
/// content in-process with zero baseline files, zero `.heav3ns/` disk pollution, and zero CI bloat.
fn run_stateless_git_ratchet(cwd: &Path, base_ref: &str) -> Result<Value, String> {
    let canon_ws = fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    let (cfg, _) = load_workspace_config(&canon_ws);
    let (tokens, _) = load_workspace_design_tokens(&canon_ws, &cfg);
    let has_design_tokens = tokens.as_ref().is_some_and(DesignTokens::has_tokens);

    let Some(changed) = collect_git_changed_design_files(&canon_ws) else {
        return Err("HEAV3NS_PASS_RATCHET_NO_GIT: workspace is not a git repository".to_string());
    };
    if changed.is_empty() {
        return Ok(json!({
            "action": "ratchet",
            "baseRef": base_ref,
            "filesCompared": 0,
            "verdict": "unchanged",
            "regressed": false,
            "scoreDelta": 0,
        }));
    }

    let mut before_findings = Vec::new();
    let mut before_lines = Vec::new();
    let mut before_meta = ScoreContextMeta { has_design_tokens, ..ScoreContextMeta::default() };
    let mut after_findings = Vec::new();
    let mut after_lines = Vec::new();
    let mut after_meta = ScoreContextMeta { has_design_tokens, ..ScoreContextMeta::default() };

    let mut ws_vars = BTreeMap::new();
    let mut after_loaded = Vec::new();
    for fpath in &changed {
        if let Ok(text) = fs::read_to_string(fpath) {
            if text.contains("--") {
                extract_css_custom_properties(&text, &mut ws_vars);
            }
            let rel = fpath.strip_prefix(&canon_ws).unwrap_or(fpath).to_string_lossy().replace('\\', "/");
            after_loaded.push((rel, text));
        }
    }

    for (rel, after_text) in &after_loaded {
        let a_out = scan_design_content_with_vars(after_text, rel, tokens.as_ref(), &cfg, Some(&ws_vars), false);
        after_lines.push((rel.clone(), a_out.line_count));
        after_meta.suppressed_count += a_out.suppressed_count;
        after_meta.suppressed_errors += a_out.suppressed_errors;
        after_meta.blanket_waivers += a_out.blanket_waivers;
        after_findings.extend(a_out.findings);

        let spec = format!("{base_ref}:{rel}");
        if let Ok(out) = Command::new("git").args(["show", &spec]).current_dir(&canon_ws).output() {
            if out.status.success() {
                let before_text = String::from_utf8_lossy(&out.stdout);
                let b_out = scan_design_content_with_vars(&before_text, rel, tokens.as_ref(), &cfg, Some(&ws_vars), false);
                before_lines.push((rel.clone(), b_out.line_count));
                before_meta.suppressed_count += b_out.suppressed_count;
                before_meta.suppressed_errors += b_out.suppressed_errors;
                before_meta.blanket_waivers += b_out.blanket_waivers;
                before_findings.extend(b_out.findings);
            }
        }
    }

    let before_health = compute_design_health_score_full(&before_findings, &before_lines, &before_meta);
    let after_health = compute_design_health_score_full(&after_findings, &after_lines, &after_meta);
    let mut cmp = compare_design_scores(&before_health, &after_health);
    if let Some(obj) = cmp.as_object_mut() {
        obj.insert("action".to_string(), json!("ratchet"));
        obj.insert("baseRef".to_string(), json!(base_ref));
        obj.insert("filesCompared".to_string(), json!(after_loaded.len()));
        obj.insert("beforeHealth".to_string(), before_health);
        obj.insert("afterHealth".to_string(), after_health);
    }
    Ok(cmp)
}

/// Convenience entrypoint used by `editorial_audit(action="director_sweep")`.
pub fn run_workspace_design_audit(cwd: &Path, rel_target: Option<&str>, apply_fixes: bool) -> Result<Value, String> {
    let opts = DesignAuditOptions {
        apply_fixes,
        ..DesignAuditOptions::default()
    };
    run_workspace_design_audit_with_options(cwd, rel_target, &opts).map(|(rep, _)| rep)
}

/// Dispatches native `heav3ns_pass` tool actions (`check | fix | rules | explain | score | doctor | compare | ratchet | sarif`).
pub fn dispatch_heav3ns_pass_tool(args: &Value, cwd: &Path) -> Result<(Value, bool), String> {
    let action = args
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("check")
        .trim()
        .to_ascii_lowercase();
    let target = args.get("path").and_then(Value::as_str);
    let immediate_only = args.get("immediate_only").or_else(|| args.get("immediateOnly")).and_then(Value::as_bool).unwrap_or(false);
    let changed_only = args.get("changed_only").or_else(|| args.get("changedOnly")).and_then(Value::as_bool).unwrap_or(false);
    let min_score = args.get("min_score").or_else(|| args.get("minScore")).and_then(Value::as_i64).map(|n| n as i32);
    let report_unused = args.get("report_unused_ignores").or_else(|| args.get("reportUnusedIgnores")).and_then(Value::as_bool).unwrap_or(false);

    match action.as_str() {
        "check" | "score" => {
            let opts = DesignAuditOptions {
                apply_fixes: false,
                immediate_only,
                changed_only,
                min_score,
                report_unused_ignores: report_unused,
            };
            let (rep, _) = run_workspace_design_audit_with_options(cwd, target, &opts)?;
            Ok((rep, false))
        }
        "fix" => {
            let opts = DesignAuditOptions {
                apply_fixes: true,
                immediate_only,
                changed_only,
                min_score,
                report_unused_ignores: report_unused,
            };
            let (rep, _) = run_workspace_design_audit_with_options(cwd, target, &opts)?;
            Ok((rep, false))
        }
        "ratchet" => {
            let base_ref = args.get("base_ref").or_else(|| args.get("baseRef")).and_then(Value::as_str).unwrap_or("HEAD").trim();
            if base_ref.is_empty() || base_ref.starts_with('-') || base_ref.contains("..") {
                return Err(format!("HEAV3NS_PASS_INVALID_BASE_REF: '{base_ref}'"));
            }
            let rep = run_stateless_git_ratchet(cwd, base_ref)?;
            Ok((rep, false))
        }
        "sarif" => {
            let opts = DesignAuditOptions {
                apply_fixes: false,
                immediate_only,
                changed_only,
                min_score,
                report_unused_ignores: false,
            };
            let (rep, all_findings) = run_workspace_design_audit_with_options(cwd, target, &opts)?;
            Ok((
                json!({
                    "sarif": format_sarif_report(&all_findings),
                    "health": rep["health"],
                }),
                false,
            ))
        }
        "doctor" => {
            let canon_ws = fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
            let (cfg, cfg_path) = load_workspace_config(&canon_ws);
            let (toks, doc_path) = load_workspace_design_tokens(&canon_ws, &cfg);
            let has_product_md = canon_ws.join("PRODUCT.md").is_file();
            let opts = DesignAuditOptions {
                apply_fixes: false,
                immediate_only: false,
                changed_only: false,
                min_score,
                report_unused_ignores: true,
            };
            let (rep, _) = run_workspace_design_audit_with_options(cwd, target, &opts)?;
            let mut recommendations: Vec<String> = Vec::new();
            if cfg_path.is_none() {
                recommendations.push("Add `.heav3ns.json` to pin `minScore`, rule overrides, and brand `allowValues`.".to_string());
            }
            if doc_path.is_none() {
                recommendations.push("Add `DESIGN.md` with palette hex/OKLCH tokens and typography to enable the 10% Token Drift pillar.".to_string());
            }
            if !has_product_md {
                recommendations.push("Add `PRODUCT.md` to declare surface Mode (Persuade/Operate/Read/Experience) and audience.".to_string());
            }
            if let Some(arr) = rep["unusedIgnores"].as_array() {
                if !arr.is_empty() {
                    recommendations.push(format!("Remove {} stale `heav3ns-disable` ignore directive(s).", arr.len()));
                }
            }
            Ok((
                json!({
                    "action": "doctor",
                    "ruleCatalogSize": RULE_CATALOG.len(),
                    "configPath": cfg_path,
                    "designDocPath": doc_path,
                    "hasProductMd": has_product_md,
                    "designTokens": toks.map(|t| json!({
                        "colors": t.colors.len(),
                        "fonts": t.fonts.len(),
                        "radii": t.radii.len(),
                        "fontSizes": t.font_sizes.len(),
                    })),
                    "health": rep["health"],
                    "unusedIgnores": rep["unusedIgnores"],
                    "recommendations": recommendations,
                }),
                false,
            ))
        }
        "compare" => {
            let Some(before) = args.get("before") else {
                return Err("heav3ns_pass action='compare' requires 'before' health object".to_string());
            };
            let after_val = if let Some(a) = args.get("after") {
                a.clone()
            } else {
                let rep = run_workspace_design_audit(cwd, target, false)?;
                rep["health"].clone()
            };
            Ok((compare_design_scores(before, &after_val), false))
        }
        "rules" => {
            let cat = args.get("category").and_then(Value::as_str).map(|s| s.trim().to_ascii_lowercase());
            let fixable_only = args.get("fixable_only").and_then(Value::as_bool).unwrap_or(false);
            let immediate_filter = args.get("immediate_only").and_then(Value::as_bool).unwrap_or(false);
            let list: Vec<&crate::plumbing::heav3ns_pass_rules::RuleCatalogEntry> = RULE_CATALOG
                .iter()
                .filter(|r| cat.as_deref().is_none_or(|c| c.is_empty() || r.category == c))
                .filter(|r| !fixable_only || r.fixable)
                .filter(|r| !immediate_filter || r.immediate)
                .collect();
            Ok((json!({ "count": list.len(), "totalCatalog": RULE_CATALOG.len(), "rules": list }), false))
        }
        "explain" => {
            let rule_id = args.get("rule_id").or_else(|| args.get("ruleId")).and_then(Value::as_str).unwrap_or("").trim();
            let Some(entry) = RULE_CATALOG.iter().find(|r| r.id == rule_id) else {
                return Err(format!("Unknown heav3ns_pass rule '{rule_id}'"));
            };
            Ok((json!({ "rule": entry }), false))
        }
        other => Err(format!(
            "Unknown heav3ns_pass action '{other}'; expected check | fix | rules | explain | score | doctor | compare | ratchet | sarif"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plumbing::hash_and_math::now_ms;
    use crate::plumbing::heav3ns_pass_color::{parse_css_color, parse_tailwind_token};

    #[test]
    fn heav3ns_pass_native_zenith_full_60_rules_css_vars_cache_ratchet_and_fixes() {
        // 1. Alpha-composited WCAG 2.1 contrast + OKLCH + Tailwind tokens
        let fg_alpha = parse_css_color("rgba(0, 0, 0, 0.35)").expect("rgba parse");
        let white = parse_css_color("#ffffff").expect("hex parse");
        assert!(fg_alpha.contrast_ratio(&white) < 3.5, "alpha compositing must reduce contrast");

        let tw_bg = parse_tailwind_token("slate-100").expect("tw bg");
        let tw_fg = parse_tailwind_token("slate-400").expect("tw fg");
        assert!(tw_fg.contrast_ratio(&tw_bg) < 4.5);

        let dir = std::env::temp_dir().join(format!("heav3ns_pass_zenith_{}", now_ms()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();

        fs::write(
            dir.join("DESIGN.md"),
            "# Design System\n- Primary: #1a202c\n- Accent: #d97706\n- Display Font: Instrument Serif\n",
        )
        .unwrap();
        fs::write(dir.join(".heav3ns.json"), r#"{"minScore": 80}"#).unwrap();

        // Cross-file CSS custom properties (`tokens.css` -> `app.css`) resolved statically without Chrome!
        fs::write(
            dir.join("src/tokens.css"),
            ":root { --ink-muted: #b8b8b8; --surface-card: #ffffff; }\n",
        )
        .unwrap();
        let bad_html = concat!(
            "<html>\n",
            "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1, user-scalable=no\">\n",
            "<meta name=\"sauce-allow\" content=\"shout-exclamation-ui\">\n",
            "<h1>Welcome back, Maya!!</h1>\n",
            "<div class=\"bg-slate-100 text-slate-400 rounded-xl border-l-4 transition-all mt-[13px]\">Supercharge your workflow — $123,456</div>\n",
            "<div class=\"bg-blue-600 text-gray-300\">Muted</div>\n",
            "<span>[ Services ]</span><p>Thoughtfully crafted with no fluff.</p>\n",
            "<img src=\"/hero.webp\" alt=\"Studio\" />\n",
            "<button tabindex=\"5\">🚀 Go</button>\n",
            "</html>\n",
        );
        let bad_css = ".card { color: var(--ink-muted); background: var(--surface-card); transition: all 0.2s; height: 100vh; font-family: 'Montserrat', sans-serif; letter-spacing: -0.08em; }\n.hero { color: #7c3aed; }\n";
        fs::write(dir.join("src/index.html"), bad_html).unwrap();
        fs::write(dir.join("src/app.css"), bad_css).unwrap();

        let (rep, is_err) = dispatch_heav3ns_pass_tool(&json!({"action": "check"}), &dir).unwrap();
        assert!(!is_err);
        assert!(rep["ruleCount"].as_u64().unwrap() >= 70);
        assert!(rep["cssVarsResolved"].as_u64().unwrap() >= 2);
        let findings = rep["findings"].as_array().unwrap();
        assert!(
            findings.iter().any(|f| f["ruleId"] == "low-contrast" && f["file"] == "src/app.css"),
            "cross-file var(--ink-muted) on var(--surface-card) must trigger low-contrast: {findings:?}"
        );
        assert!(
            !findings.iter().any(|f| f["ruleId"] == "shout-exclamation-ui"),
            "<meta name=\"sauce-allow\" content=\"shout-exclamation-ui\"> must suppress shout-exclamation-ui"
        );
        for expected_rule in [
            "low-contrast",
            "gray-on-color",
            "side-tab",
            "marketing-buzzword",
            "zoom-disabled",
            "missing-lang-attr",
            "positive-tabindex",
            "transition-all",
            "viewport-vh-trap",
            "extreme-negative-tracking",
            "ai-color-palette",
            "design-system-font",
            "tasteful-default-font",
            "tasteful-slop-copy",
            "bracket-section-label",
            "emoji-in-ui-chrome",
            "greeting-page-title",
            "fake-placeholder-data",
            "img-missing-dimensions",
            "arbitrary-off-grid-spacing",
        ] {
            assert!(
                findings.iter().any(|f| f["ruleId"] == expected_rule),
                "expected rule '{expected_rule}' in findings: {findings:?}"
            );
        }

        // Second identical scan must hit SHA-256 incremental cache!
        let (rep2, _) = dispatch_heav3ns_pass_tool(&json!({"action": "check"}), &dir).unwrap();
        assert_eq!(rep2["cacheHits"].as_u64().unwrap(), 3);
        assert_eq!(rep2["cacheMisses"].as_u64().unwrap(), 0);

        // Apply all safe auto-fixes and verify regression ratchet improves
        let before_health = rep["health"].clone();
        let (fixed, _) = dispatch_heav3ns_pass_tool(&json!({"action": "fix"}), &dir).unwrap();
        assert!(fixed["fixesApplied"].as_u64().unwrap() >= 6);
        let (cmp, _) = dispatch_heav3ns_pass_tool(&json!({"action": "compare", "before": before_health}), &dir).unwrap();
        assert_eq!(cmp["regressed"], json!(false));

        // Stateless git-HEAD ratchet test (zero baseline files, zero CI bloat)
        let _ = Command::new("git").args(["init", "-q"]).current_dir(&dir).status();
        let _ = Command::new("git").args(["config", "user.email", "test@heav3ns.local"]).current_dir(&dir).status();
        let _ = Command::new("git").args(["config", "user.name", "heav3ns"]).current_dir(&dir).status();
        fs::write(dir.join("src/clean.css"), ".btn { color: #111111; background: #ffffff; }\n").unwrap();
        let _ = Command::new("git").args(["add", "src/clean.css"]).current_dir(&dir).status();
        let _ = Command::new("git").args(["commit", "-q", "-m", "baseline"]).current_dir(&dir).status();
        // Introduce a regression vs HEAD
        fs::write(dir.join("src/clean.css"), ".btn { color: #dddddd; background: #ffffff; transition: all 0.2s; }\n").unwrap();
        let (ratchet, _) = dispatch_heav3ns_pass_tool(&json!({"action": "ratchet"}), &dir).unwrap();
        assert_eq!(ratchet["regressed"], json!(true), "ratchet must detect regression vs HEAD: {ratchet}");

        let (sarif, _) = dispatch_heav3ns_pass_tool(&json!({"action": "sarif"}), &dir).unwrap();
        assert_eq!(sarif["sarif"]["version"], json!("2.1.0"));
        let (doc, _) = dispatch_heav3ns_pass_tool(&json!({"action": "doctor"}), &dir).unwrap();
        assert_eq!(doc["designDocPath"], json!("DESIGN.md"));
        let _ = fs::remove_dir_all(&dir);
    }
}
