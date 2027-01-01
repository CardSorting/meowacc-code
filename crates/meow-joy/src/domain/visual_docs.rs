// [LAYER: DOMAIN]
//! Pure Domain visual documentation pedagogy evaluator, post-doc-phase trigger planner,
//! and grounded prompt synthesizer ("Show, Less Tell").
//! Hard Invariant: 0% I/O. Imports only from `crate::plumbing` and `std`/`serde`.

use crate::plumbing::rot_healer::blake3_hex;
pub use crate::plumbing::visual_svg::{
    ArenaCard, KpiCard, LanePanel, ScoreboardRow, VisualPlateKind, VisualPlateSpec, VisualTheme,
    render_mermaid_fallback, render_svg_plate,
};
pub use crate::plumbing::visual_types::{
    ArchiveBundleStatus, ArchiveSealManifest, ArchiveVerifyReport, ArchivedAssetEntry, SemVersion,
    SweepCandidateKind, SweepCandidateReason, VisualSweepCandidate, VisualSweepReport,
    apply_version_to_filename, default_visual_version, extract_doc_version_header,
    split_versioned_filename,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

/// Minimum non-empty prose lines before a visual-free document is flagged as a candidate
/// for "Show, Less Tell" visual grounding.
pub const PROSE_HEAVY_LINE_THRESHOLD: usize = 40;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisualReadiness {
    pub visual_assets_found: usize,
    pub mermaid_blocks_found: usize,
    #[serde(default)]
    pub versioned_docs_found: usize,
    #[serde(default)]
    pub versioned_visuals_found: usize,
    #[serde(default)]
    pub superseded_candidates_count: usize,
    #[serde(default)]
    pub archive_sweep_recommended: bool,
    pub missing_alt_text: Vec<String>,
    pub docs_needing_visuals: Vec<String>,
    pub visual_trigger_ready: bool,
    pub recommended_skill: String,
    pub fallback_order: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisualPlatePlan {
    pub spec: VisualPlateSpec,
    pub image_generator_prompt: String,
    pub mermaid_fallback: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisualPlan {
    pub root_dir: String,
    pub docs_passed: bool,
    pub trigger_ready: bool,
    pub strategy: String,
    pub fallback_ladder: Vec<String>,
    pub readiness: VisualReadiness,
    pub plates: Vec<VisualPlatePlan>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisualRenderReport {
    pub out_dir: String,
    pub theme: VisualTheme,
    pub plates_rendered: usize,
    pub files_written: Vec<String>,
    pub guide_written: Option<String>,
}

pub fn default_fallback_ladder() -> Vec<String> {
    vec![
        "tier1:image-generator (sequential, max 1-2 in-flight, visual QA via read_file)"
            .to_string(),
        "tier2:meow-joy-visual-svg (deterministic 16:9 zero-dependency SVG plates)".to_string(),
        "tier3:generative-ui (interactive HTML/Tailwind/SVG widget when in chat)".to_string(),
        "tier4:verified-mermaid (strictly quoted supported Mermaid blocks)".to_string(),
    ]
}

fn extract_line_images(
    rel: &str,
    line_idx: usize,
    raw_line: &str,
    missing_alt: &mut Vec<String>,
) -> usize {
    let bytes = raw_line.as_bytes();
    let mut found = 0usize;
    let mut i = 0usize;
    while i + 1 < bytes.len() {
        if bytes[i] == b'!' && bytes[i + 1] == b'[' {
            if let Some(close_br) = raw_line[i + 2..].find(']') {
                let alt = raw_line[i + 2..i + 2 + close_br].trim();
                let br_end = i + 2 + close_br;
                if br_end + 1 < bytes.len() && bytes[br_end + 1] == b'(' {
                    if let Some(close_par) = raw_line[br_end + 2..].find(')') {
                        let target = raw_line[br_end + 2..br_end + 2 + close_par].trim();
                        if !target.is_empty() {
                            found += 1;
                            if alt.is_empty() {
                                missing_alt.push(format!(
                                    "{}:{} empty image alt-text for `{target}`",
                                    rel,
                                    line_idx + 1
                                ));
                            }
                        }
                        i = br_end + 2 + close_par + 1;
                        continue;
                    }
                }
            }
        }
        let ch = raw_line[i..].chars().next().unwrap();
        i += ch.len_utf8();
    }
    found
}

fn scan_markdown_visual_metrics(
    rel: &str,
    content: &str,
    missing_alt_text: &mut Vec<String>,
) -> (usize, usize, usize) {
    let mut file_images = 0usize;
    let mut file_mermaid = 0usize;
    let mut prose_lines = 0usize;
    let mut in_fence = false;
    for (line_idx, raw_line) in content.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with("```") {
            if !in_fence && trimmed.starts_with("```mermaid") {
                file_mermaid += 1;
            }
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        file_images += extract_line_images(rel, line_idx, raw_line, missing_alt_text);
        if !trimmed.is_empty()
            && !trimmed.starts_with("<!--")
            && !trimmed.starts_with("---")
            && !trimmed.starts_with("|---")
        {
            prose_lines += 1;
        }
    }
    (file_images, file_mermaid, prose_lines)
}

/// Evaluates visual pedagogy and version hygiene across scanned markdown & workspace files purely in-memory.
pub fn evaluate_visual_readiness(
    markdown_files: &[(String, String)],
    all_workspace_paths: &HashSet<String>,
    docs_passed: bool,
) -> VisualReadiness {
    let mut visual_assets_found = 0usize;
    let mut mermaid_blocks_found = 0usize;
    let mut versioned_docs_found = 0usize;
    let mut missing_alt_text = Vec::new();
    let mut docs_needing_visuals = Vec::new();

    for (rel, content) in markdown_files {
        let base_name = rel.rsplit('/').next().unwrap_or(rel);
        if extract_doc_version_header(content).is_some()
            || split_versioned_filename(base_name).is_some()
        {
            versioned_docs_found += 1;
        }
        let (file_images, file_mermaid, prose_lines) =
            scan_markdown_visual_metrics(rel, content, &mut missing_alt_text);

        visual_assets_found += file_images;
        mermaid_blocks_found += file_mermaid;

        let is_high_leverage_doc = rel.eq_ignore_ascii_case("README.md")
            || rel.ends_with("/README.md")
            || rel.contains("BENCHMARK")
            || rel.contains("ARCHITECTURE")
            || rel.contains("docs/");

        if file_images == 0
            && file_mermaid == 0
            && (prose_lines >= PROSE_HEAVY_LINE_THRESHOLD
                || (is_high_leverage_doc && prose_lines >= 20))
        {
            docs_needing_visuals.push(rel.clone());
        }
    }

    let all_paths_vec: Vec<String> = all_workspace_paths.iter().cloned().collect();
    let versioned_visuals_found = all_paths_vec
        .iter()
        .filter(|p| {
            let base = p.rsplit('/').next().unwrap_or(p);
            is_visual_ext(base) && split_versioned_filename(base).is_some()
        })
        .count();
    let (superseded, _) = plan_visual_doc_sweep(&all_paths_vec, &HashSet::new(), false);
    let superseded_candidates_count = superseded.len();
    let archive_sweep_recommended = superseded_candidates_count > 0;
    let visual_trigger_ready =
        docs_passed && (!docs_needing_visuals.is_empty() || visual_assets_found == 0);

    VisualReadiness {
        visual_assets_found,
        mermaid_blocks_found,
        versioned_docs_found,
        versioned_visuals_found,
        superseded_candidates_count,
        archive_sweep_recommended,
        missing_alt_text,
        docs_needing_visuals,
        visual_trigger_ready,
        recommended_skill: "visual-docs".to_string(),
        fallback_order: default_fallback_ladder(),
    }
}

fn build_overview_plate(
    project_name: &str,
    docs_passed: bool,
    markdown_files_scanned: usize,
    links_checked: usize,
    taxonomy_counts: &BTreeMap<String, usize>,
    readiness: &VisualReadiness,
) -> VisualPlateSpec {
    let mut cards: Vec<ArenaCard> = taxonomy_counts
        .iter()
        .take(6)
        .enumerate()
        .map(|(idx, (k, v))| ArenaCard {
            index: format!("{:02}", idx + 1),
            title: k.clone(),
            detail: format!("{v} verified document(s) indexed"),
            status: Some("VERIFIED".to_string()),
        })
        .collect();
    if cards.is_empty() {
        cards = readiness
            .docs_needing_visuals
            .iter()
            .take(6)
            .enumerate()
            .map(|(idx, doc)| ArenaCard {
                index: format!("{:02}", idx + 1),
                title: doc.clone(),
                detail: "High-leverage doc ready for visual grounding".to_string(),
                status: Some("CANDIDATE".to_string()),
            })
            .collect();
    }
    if cards.is_empty() {
        cards.push(ArenaCard {
            index: "01".to_string(),
            title: "Documentation Corpus".to_string(),
            detail: format!("{markdown_files_scanned} markdown file(s), {links_checked} links"),
            status: Some(if docs_passed { "PASS" } else { "CHECK" }.to_string()),
        });
    }
    VisualPlateSpec {
        id: "01-docs-architecture".to_string(),
        filename: "01_docs_architecture_v1.0.0.svg".to_string(),
        version: default_visual_version(),
        title: format!("{} — DOCUMENTATION MAP", project_name.to_ascii_uppercase()),
        subtitle: format!(
            "{markdown_files_scanned} Markdown Docs · {links_checked} Verified Links · Show, Less Tell"
        ),
        badge: Some(
            if docs_passed {
                "DOCS PASS"
            } else {
                "NEEDS FIX"
            }
            .to_string(),
        ),
        badge_sublabel: Some(format!(
            "{} visuals · {} mermaid",
            readiness.visual_assets_found, readiness.mermaid_blocks_found
        )),
        takeaway: format!(
            "{project_name} documentation architecture verified ({markdown_files_scanned} docs, {links_checked} relative links); use 1 plate per mental model."
        ),
        kind: VisualPlateKind::Arena {
            cards,
            pipeline_steps: vec![
                "Author Docs".to_string(),
                "Tag [LAYER]".to_string(),
                "Verify Links".to_string(),
                "Trigger Visuals".to_string(),
                "Visual QA".to_string(),
                "Docs Pass".to_string(),
            ],
        },
    }
}

fn build_fallback_gate_plate() -> VisualPlateSpec {
    VisualPlateSpec {
        id: "02-visual-fallback-ladder".to_string(),
        filename: "02_visual_fallback_ladder_v1.0.0.svg".to_string(),
        version: default_visual_version(),
        title: "VISUAL DOCS: TIERED FALLBACK GATE".to_string(),
        subtitle: "Zero-Stall Pedagogical Visual Generation · AI Image -> SVG -> Mermaid".to_string(),
        badge: Some("RESILIENT".to_string()),
        badge_sublabel: Some("4-Tier Fallback".to_string()),
        takeaway: "Always attempt sequential AI visual generation first; on 503/quota/headless failure, fall back automatically to deterministic 16:9 SVG plates."
            .to_string(),
        kind: VisualPlateKind::DecisionGate {
            baseline_bug_steps: vec![
                "Doc Phase Completes".to_string(),
                "Wall of Text Only".to_string(),
                "or 503 Image Fail -> Blank".to_string(),
            ],
            entry_label: "docs-check PASS".to_string(),
            gate_label: "Image-Gen Ready?".to_string(),
            gate_sublabel: "seq <= 2 + QA".to_string(),
            fast_path_label: "TIER 1 AVAILABLE".to_string(),
            fast_path_title: "AI Visual Plate + Visual QA".to_string(),
            fast_path_pills: vec![
                "1 Plate = 1 Model".to_string(),
                "Exact Verified Data".to_string(),
                "read_file QA Gate".to_string(),
            ],
            slow_path_label: "503 / OFFLINE / HEADLESS".to_string(),
            slow_path_steps: vec![
                "Tier 2: Native SVG".to_string(),
                "Tier 3/4: UI / Mermaid".to_string(),
                "docs-check Verified".to_string(),
            ],
        },
    }
}

/// Synthesizes a grounded `VisualPlan` from a completed docs audit so an agent can immediately
/// execute Tier-1 AI image generation or fall back deterministically to Tier-2 SVG / Tier-4 Mermaid.
pub fn synthesize_visual_plan(
    root_dir: &str,
    project_name: &str,
    docs_passed: bool,
    markdown_files_scanned: usize,
    links_checked: usize,
    taxonomy_counts: &BTreeMap<String, usize>,
    readiness: VisualReadiness,
) -> VisualPlan {
    let overview_spec = build_overview_plate(
        project_name,
        docs_passed,
        markdown_files_scanned,
        links_checked,
        taxonomy_counts,
        &readiness,
    );
    let gate_spec = build_fallback_gate_plate();

    let plates = vec![overview_spec, gate_spec]
        .into_iter()
        .map(|spec| {
            let prompt = synthesize_image_generator_prompt(&spec);
            let mermaid = render_mermaid_fallback(&spec);
            VisualPlatePlan {
                spec,
                image_generator_prompt: prompt,
                mermaid_fallback: mermaid,
            }
        })
        .collect();

    VisualPlan {
        root_dir: root_dir.to_string(),
        docs_passed,
        trigger_ready: readiness.visual_trigger_ready,
        strategy: "show-less-tell-clear-pedagogy".to_string(),
        fallback_ladder: default_fallback_ladder(),
        readiness,
        plates,
    }
}

/// Generates a deterministic, publication-grade Nano Banana / `image-generator` prompt
/// from any grounded `VisualPlateSpec`.
pub fn synthesize_image_generator_prompt(spec: &VisualPlateSpec) -> String {
    let mut prompt = format!(
        "Generate a crisp, publication-grade 16:9 widescreen technical infographic illustration.\n\
         Visual Design System: Deep midnight-slate background (#0B1220), subtle blueprint grid, \
         clean flat-isometric vector style, generous whitespace, legible geometric sans-serif typography, \
         luminous cyan (#38BDF8), emerald (#10B981), amber (#F59E0B), coral (#F43F5E), white (#F8FAFC) text.\n\
         Pedagogical Goal (Show, Less Tell): 1 mental model, scannable in 3 seconds, zero prose paragraphs.\n\
         Title: \"{}\" | Subtitle: \"{}\"",
        spec.title, spec.subtitle
    );
    if let Some(badge) = &spec.badge {
        prompt.push_str(&format!(" | Top-right badge: \"{badge}\""));
    }
    prompt.push('\n');
    match &spec.kind {
        VisualPlateKind::Arena {
            cards,
            pipeline_steps,
        } => {
            prompt.push_str("Layout: Clean grid of rounded isometric mini-cards flowing down into a horizontal pipeline:\n");
            for c in cards.iter().take(6) {
                prompt.push_str(&format!("- {} · {}: {}\n", c.index, c.title, c.detail));
            }
            if !pipeline_steps.is_empty() {
                prompt.push_str(&format!("Pipeline: {}\n", pipeline_steps.join(" -> ")));
            }
        }
        VisualPlateKind::BeforeAfter { before, after } => {
            prompt.push_str(&format!(
                "Layout: Side-by-side split comparison.\n\
                 LEFT (Coral BEFORE — {}): {} | Items: {} | Metrics: {} / {}\n\
                 RIGHT (Emerald AFTER — {}): {} | Items: {} | Metrics: {} / {}\n",
                before.header,
                before.lane_title,
                before.items.join(", "),
                before.metric_primary,
                before.metric_secondary,
                after.header,
                after.lane_title,
                after.items.join(", "),
                after.metric_primary,
                after.metric_secondary
            ));
        }
        VisualPlateKind::DecisionGate {
            baseline_bug_steps,
            entry_label,
            gate_label,
            gate_sublabel,
            fast_path_label,
            fast_path_title,
            fast_path_pills,
            slow_path_label,
            slow_path_steps,
        } => {
            prompt.push_str(&format!(
                "Layout: Top coral BASELINE BUG strip ({}) above a cyan diamond decision gate ({} / {}) fed by '{}'.\n\
                 Upper emerald branch ({}): {} with badges [{}].\n\
                 Lower amber-to-emerald branch ({}): {}.\n",
                baseline_bug_steps.join(" -> "),
                gate_label,
                gate_sublabel,
                entry_label,
                fast_path_label,
                fast_path_title,
                fast_path_pills.join(", "),
                slow_path_label,
                slow_path_steps.join(" -> ")
            ));
        }
        VisualPlateKind::Scoreboard {
            rows, kpi_cards, ..
        } => {
            prompt.push_str("Layout: Left 70% paired horizontal bar chart (coral Baseline vs emerald Zenith, lower is better) + Right 28% stacked KPI cards:\n");
            for r in rows.iter().take(6) {
                prompt.push_str(&format!(
                    "- {}: {:.1} {} -> {:.2} {} ({})\n",
                    r.label, r.baseline_value, r.unit, r.zenith_value, r.unit, r.speedup_badge
                ));
            }
            for k in kpi_cards.iter().take(3) {
                prompt.push_str(&format!("- KPI {}: {} ({})\n", k.label, k.value, k.detail));
            }
        }
    }
    prompt.push_str(
        "Verify every label and number is accurately spelled with zero overlapping text.",
    );
    prompt
}

/// Builds a Joyzoned, version-stamped Markdown `VISUAL_GUIDE.md` linking all rendered plates
/// with relative paths and single-sentence pedagogical takeaways.
pub fn render_visual_guide_markdown(
    specs: &[VisualPlateSpec],
    relative_filenames: &[String],
    guide_version: &str,
) -> String {
    let ver_tag = SemVersion::parse(guide_version)
        .map(|v| v.format_tag())
        .unwrap_or_else(default_visual_version);
    let mut md = format!(
        "<!-- [LAYER: UI] -->\n<!-- [DOC-VERSION: {ver_tag}] -->\n# Visual Documentation Guide ({ver_tag})\n\n"
    );
    for (idx, (spec, fname)) in specs.iter().zip(relative_filenames.iter()).enumerate() {
        md.push_str(&format!(
            "## {} · {} (`{}`)\n\n",
            idx + 1,
            spec.title,
            spec.version
        ));
        md.push_str(&format!(
            "![Plate {} — {}](./{fname})\n\n",
            idx + 1,
            spec.title
        ));
        md.push_str(&format!("{}\n\n", spec.takeaway));
    }
    md
}

pub fn is_visual_ext(filename: &str) -> bool {
    let lower = filename.to_ascii_lowercase();
    lower.ends_with(".svg")
        || lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".webp")
}

pub fn is_doc_ext(filename: &str) -> bool {
    filename.to_ascii_lowercase().ends_with(".md")
}

/// Pure Domain non-destructive sweep planner:
/// Groups versioned docs (`*.md`) and visuals (`*.svg|png|jpg|jpeg|webp`) by `(parent_dir, stem, ext)`.
/// Always preserves the strictly highest `SemVersion` in each family, marking older versions as
/// `SupersededVersion` for archival & cryptographic sealing (NEVER deletion).
/// When `include_orphans` is true, also flags visual assets inside visual/results directories that
/// are not referenced by any active Markdown document.
pub fn plan_visual_doc_sweep(
    workspace_paths: &[String],
    referenced_paths: &HashSet<String>,
    include_orphans: bool,
) -> (Vec<VisualSweepCandidate>, usize) {
    type FamilyKey = (String, String, String);
    type VersionedAsset = (SemVersion, String, SweepCandidateKind);
    let mut families: BTreeMap<FamilyKey, Vec<VersionedAsset>> = BTreeMap::new();
    let mut visual_files: Vec<String> = Vec::new();

    for rel in workspace_paths {
        if rel.starts_with('.') || rel.contains("/.") {
            continue;
        }
        let (dir, base) = match rel.rsplit_once('/') {
            Some((d, b)) => (d.to_string(), b),
            None => (String::new(), rel.as_str()),
        };
        let kind = if is_doc_ext(base) {
            SweepCandidateKind::Doc
        } else if is_visual_ext(base) {
            visual_files.push(rel.clone());
            SweepCandidateKind::Visual
        } else {
            continue;
        };

        if let Some((stem, ver, ext)) = split_versioned_filename(base) {
            families
                .entry((dir, stem, ext))
                .or_default()
                .push((ver, rel.clone(), kind));
        }
    }

    let mut candidates = Vec::new();
    let mut superseded_set: HashSet<String> = HashSet::new();
    let mut preserved_active_count = 0usize;

    for ((dir, stem, ext), mut versions) in families {
        versions.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        preserved_active_count += 1; // Highest version is strictly preserved!
        if versions.len() <= 1 {
            continue;
        }
        let latest = versions.last().unwrap().1.clone();
        let family = if dir.is_empty() {
            format!("{stem}.{ext}")
        } else {
            format!("{dir}/{stem}.{ext}")
        };
        for (ver, path, kind) in &versions[..versions.len() - 1] {
            superseded_set.insert(path.clone());
            candidates.push(VisualSweepCandidate {
                path: path.clone(),
                kind: kind.clone(),
                reason: SweepCandidateReason::SupersededVersion,
                version: Some(ver.format_tag()),
                superseded_by: Some(latest.clone()),
                family: family.clone(),
            });
        }
    }

    if include_orphans {
        append_orphan_visuals(
            &visual_files,
            &superseded_set,
            referenced_paths,
            &mut candidates,
        );
    }

    candidates.sort_by(|a, b| a.path.cmp(&b.path));
    (candidates, preserved_active_count)
}

fn append_orphan_visuals(
    visual_files: &[String],
    superseded_set: &HashSet<String>,
    referenced_paths: &HashSet<String>,
    candidates: &mut Vec<VisualSweepCandidate>,
) {
    for rel in visual_files {
        if superseded_set.contains(rel) {
            continue;
        }
        let in_visual_zone =
            rel.contains("visuals/") || rel.contains("docs/") || rel.contains("results/");
        if in_visual_zone && !referenced_paths.contains(rel) {
            candidates.push(VisualSweepCandidate {
                path: rel.clone(),
                kind: SweepCandidateKind::Visual,
                reason: SweepCandidateReason::OrphanVisual,
                version: rel
                    .rsplit('/')
                    .next()
                    .and_then(split_versioned_filename)
                    .map(|(_, v, _)| v.format_tag()),
                superseded_by: None,
                family: rel.clone(),
            });
        }
    }
}

/// Computes a deterministic BLAKE3 Merkle root over sorted archived entries.
pub fn compute_archive_merkle_root(entries: &[ArchivedAssetEntry]) -> String {
    let mut sorted: Vec<&ArchivedAssetEntry> = entries.iter().collect();
    sorted.sort_by(|a, b| a.original_path.cmp(&b.original_path));
    let mut acc = String::new();
    for e in sorted {
        acc.push_str(&format!(
            "{}|{}|{}|{}\n",
            e.original_path, e.archived_rel_path, e.bytes, e.blake3
        ));
    }
    blake3_hex(acc.as_bytes())
}

/// Strictly validates a flat relative output filename for visual assets (blocks traversal & separators).
pub fn sanitize_visual_filename(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
        || trimmed.starts_with('.')
    {
        return Err(format!(
            "Unsafe visual output filename `{raw}` (must be a flat relative filename without path separators)"
        ));
    }
    let stem = trimmed
        .strip_suffix(".svg")
        .or_else(|| trimmed.strip_suffix(".png"))
        .or_else(|| trimmed.strip_suffix(".jpg"))
        .or_else(|| trimmed.strip_suffix(".jpeg"))
        .unwrap_or(trimmed);
    if stem.is_empty() {
        return Err(format!("Empty visual filename stem in `{raw}`"));
    }
    Ok(format!("{stem}.svg"))
}
