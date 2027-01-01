// [LAYER: INFRASTRUCTURE]
//! Binary-safe, symlink-safe, size-capped filesystem scanner for Documentation Sovereignty checks.
//! Never reads non-markdown or binary blobs into memory (fixing `bin/docs-check.mjs` OOM risks).

use crate::domain::docs_rules::{
    DocsCheckConfig, DocsCheckReport, DocsWorkspaceSnapshot, evaluate_docs_sovereignty,
};
use crate::domain::visual_docs::{
    SemVersion, VisualPlan, VisualPlateSpec, VisualRenderReport, VisualTheme,
    apply_version_to_filename, default_visual_version, render_svg_plate,
    render_visual_guide_markdown, sanitize_visual_filename, synthesize_visual_plan,
};
use crate::infrastructure::workspace_fs::{atomic_write_file_raw, read_text_file_bounded};
use crate::plumbing::path_utils::normalize_slashes;
use crate::plumbing::traversal_guard::is_ignored_workspace_dir;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

const MAX_MARKDOWN_BYTES: u64 = 4 * 1024 * 1024;
const MAX_DOCS_SCAN_ENTRIES: usize = 50_000;
const MAX_DOCS_SCAN_DEPTH: usize = 16;

pub fn load_docs_check_config(
    root_dir: &str,
    explicit_config: Option<&Path>,
) -> Result<DocsCheckConfig, String> {
    let root = Path::new(root_dir);
    let chosen: Option<PathBuf> = if let Some(p) = explicit_config {
        if !p.exists() {
            return Err(format!("Docs check config file not found: {}", p.display()));
        }
        Some(p.to_path_buf())
    } else {
        [
            root.join(".meow-joy").join("docs.config.json"),
            root.join("docs.config.json"),
        ]
        .into_iter()
        .find(|p| p.is_file())
    };

    let Some(cfg_path) = chosen else {
        return Ok(DocsCheckConfig::default());
    };
    let raw = read_text_file_bounded(&cfg_path, 1024 * 1024)
        .map_err(|e| format!("Failed to read docs config '{}': {e}", cfg_path.display()))?;
    serde_json::from_str::<DocsCheckConfig>(&raw)
        .map_err(|e| format!("Invalid JSON in docs config '{}': {e}", cfg_path.display()))
}

pub fn run_docs_check(
    root_dir: &str,
    explicit_config: Option<&Path>,
) -> Result<DocsCheckReport, String> {
    let start = Instant::now();
    let root = Path::new(root_dir);
    if !root.exists() {
        return Err(format!("Target directory does not exist: {root_dir}"));
    }
    if !root.is_dir() {
        return Err(format!("Target path is not a directory: {root_dir}"));
    }

    let canon_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let cache_key = format!(
        "docs:{}:{}",
        canon_root.to_string_lossy(),
        explicit_config
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    );
    if let Some(mut cached) = crate::infrastructure::disk_cache::lookup_hot_docs_report(
        &cache_key,
        &canon_root,
        explicit_config,
    ) {
        cached.duration_ms = (start.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
        return Ok(cached);
    }

    let config = load_docs_check_config(root_dir, explicit_config)?;
    let mut all_paths = HashSet::new();
    let mut all_dirs = HashSet::new();
    all_dirs.insert(String::new());
    all_dirs.insert(".".to_string());
    let mut markdown_files = Vec::new();

    let mut budget = MAX_DOCS_SCAN_ENTRIES;
    let mut stack = vec![(root.to_path_buf(), String::new(), 0usize)];
    while let Some((dir, rel_base, depth)) = stack.pop() {
        if budget == 0 {
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if budget == 0 {
                break;
            }
            budget = budget.saturating_sub(1);
            let name_os = entry.file_name();
            let name = name_os.to_string_lossy();
            if name.starts_with('.') || name == "out" || is_ignored_workspace_dir(&name) {
                continue;
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            let rel = if rel_base.is_empty() {
                normalize_slashes(&name)
            } else {
                format!("{rel_base}/{}", normalize_slashes(&name))
            };
            if ft.is_dir() {
                all_dirs.insert(rel.clone());
                if depth < MAX_DOCS_SCAN_DEPTH {
                    stack.push((entry.path(), rel, depth + 1));
                }
            } else if ft.is_file() {
                all_paths.insert(rel.clone());
                if rel.ends_with(".md")
                    && entry
                        .metadata()
                        .map(|m| m.len() <= MAX_MARKDOWN_BYTES)
                        .unwrap_or(false)
                {
                    if let Ok(content) =
                        read_text_file_bounded(&entry.path(), MAX_MARKDOWN_BYTES as usize)
                    {
                        markdown_files.push((rel, content));
                    }
                }
            }
        }
    }
    markdown_files.sort_by(|a, b| a.0.cmp(&b.0));

    let snapshot = DocsWorkspaceSnapshot {
        all_paths,
        all_dirs,
        markdown_files,
    };
    let duration_ms = (start.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
    let report = evaluate_docs_sovereignty(root_dir, &snapshot, &config, duration_ms, |resolved| {
        // Strictly confined, fail-closed fallback for files inside dot-directories (e.g. `.agents/...`)
        if resolved.is_empty()
            || resolved.starts_with('/')
            || resolved.split('/').any(|seg| seg == "..")
        {
            return false;
        }
        let candidate = root.join(resolved);
        if candidate.exists() {
            return candidate
                .canonicalize()
                .is_ok_and(|canon| canon.starts_with(&canon_root));
        }
        let md_candidate = root.join(format!("{resolved}.md"));
        if md_candidate.exists() {
            return md_candidate
                .canonicalize()
                .is_ok_and(|canon| canon.starts_with(&canon_root));
        }
        false
    });
    crate::infrastructure::disk_cache::store_hot_docs_report(
        cache_key,
        &canon_root,
        explicit_config,
        &report,
    );
    Ok(report)
}

/// Evaluates docs sovereignty and synthesizes a grounded "Show, Less Tell" visual plan
/// (AI image-generation briefs + deterministic Tier-2 SVG specs + Tier-4 Mermaid fallbacks).
pub fn build_visual_plan(
    root_dir: &str,
    explicit_config: Option<&Path>,
) -> Result<VisualPlan, String> {
    let report = run_docs_check(root_dir, explicit_config)?;
    let canon = Path::new(root_dir)
        .canonicalize()
        .unwrap_or_else(|_| Path::new(root_dir).to_path_buf());
    let project_name = canon
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Workspace");
    Ok(synthesize_visual_plan(
        root_dir,
        project_name,
        report.passed,
        report.markdown_files_scanned,
        report.links_checked,
        &report.taxonomy_counts,
        report.visual_readiness,
    ))
}

/// Deterministic Tier-2 fallback renderer: atomically writes versioned 16:9 SVG plates
/// (and optional `VISUAL_GUIDE.md` stamped with `<!-- [DOC-VERSION: ...] -->`) into `out_dir`,
/// rejecting unsafe filenames and evicting docs caches.
pub fn render_visual_plates(
    specs: &[VisualPlateSpec],
    out_dir: &Path,
    theme: VisualTheme,
    write_guide: bool,
    version_override: Option<&str>,
) -> Result<VisualRenderReport, String> {
    if specs.is_empty() {
        return Err("No visual plate specs provided to render".to_string());
    }
    let normalized_override = match version_override {
        Some(raw) => {
            let parsed = SemVersion::parse(raw).ok_or_else(|| {
                format!("Invalid visual version `{raw}` (expected SemVer like `v1.0.0` or `v2`)")
            })?;
            Some(parsed.format_tag())
        }
        None => None,
    };
    fs::create_dir_all(out_dir).map_err(|e| {
        format!(
            "Failed to create visual output directory '{}': {e}",
            out_dir.display()
        )
    })?;

    let mut effective_specs = Vec::with_capacity(specs.len());
    let mut written_paths = Vec::with_capacity(specs.len());
    let mut relative_names = Vec::with_capacity(specs.len());
    for spec in specs {
        let mut eff = spec.clone();
        if let Some(ref v) = normalized_override {
            eff.version = v.clone();
            eff.filename = apply_version_to_filename(&eff.filename, v);
        } else {
            eff.filename = apply_version_to_filename(&eff.filename, &eff.version);
        }
        let safe_name = sanitize_visual_filename(&eff.filename)?;
        let svg = render_svg_plate(&eff, theme);
        let dest = out_dir.join(&safe_name);
        atomic_write_file_raw(&dest, svg.as_bytes())?;
        written_paths.push(dest.to_string_lossy().to_string());
        relative_names.push(safe_name);
        effective_specs.push(eff);
    }

    let guide_version = normalized_override
        .as_deref()
        .or_else(|| effective_specs.first().map(|s| s.version.as_str()))
        .unwrap_or("v1.0.0");
    let guide_written = if write_guide {
        let guide_md =
            render_visual_guide_markdown(&effective_specs, &relative_names, guide_version);
        let guide_path = out_dir.join("VISUAL_GUIDE.md");
        atomic_write_file_raw(&guide_path, guide_md.as_bytes())?;
        Some(guide_path.to_string_lossy().to_string())
    } else {
        let _ = default_visual_version();
        None
    };

    crate::infrastructure::disk_cache::evict_hot_reports_for_path(out_dir);
    Ok(VisualRenderReport {
        out_dir: out_dir.to_string_lossy().to_string(),
        theme,
        plates_rendered: written_paths.len(),
        files_written: written_paths,
        guide_written,
    })
}

/// Loads one or more `VisualPlateSpec` entries from a JSON file (accepts an array of specs,
/// a full `VisualPlan` object, or a single `VisualPlateSpec` object).
pub fn load_visual_specs_from_file(path: &Path) -> Result<Vec<VisualPlateSpec>, String> {
    let raw = read_text_file_bounded(path, 4 * 1024 * 1024)
        .map_err(|e| format!("Failed to read visual spec '{}': {e}", path.display()))?;
    if let Ok(arr) = serde_json::from_str::<Vec<VisualPlateSpec>>(&raw) {
        return Ok(arr);
    }
    if let Ok(plan) = serde_json::from_str::<VisualPlan>(&raw) {
        return Ok(plan.plates.into_iter().map(|p| p.spec).collect());
    }
    if let Ok(single) = serde_json::from_str::<VisualPlateSpec>(&raw) {
        return Ok(vec![single]);
    }
    Err(format!(
        "Invalid visual spec JSON in '{}' (expected VisualPlateSpec[], VisualPlan, or VisualPlateSpec)",
        path.display()
    ))
}
