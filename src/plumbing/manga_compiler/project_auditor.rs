// [LAYER: PLUMBING]
//! Style-parameterized `MangaProject` auditor, 2D eye-scan reading-order verifier, and 6-pillar
//! Sequential Director Sweep synthesizer driven by `MangaStyleFactory`. Zero filesystem I/O.

use crate::plumbing::manga_compiler::geometry_solver::{compute_best_manga_page_ratio_for_grid, compute_vector_lettering_boxes};
use crate::plumbing::manga_compiler::style_factory::{MangaStyleFactory, MangaStyleProfile};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const VALID_LINEWORK: &[&str] = &["clean", "rough", "expressive", "editorial"];
const VALID_SHADING: &[&str] = &["screentone", "soft", "high-contrast", "painterly"];
const VALID_PALETTE: &[&str] = &["monochrome", "limited accent color", "pastel", "full-color"];
const VALID_PANEL_TYPES: &[&str] = &["environmental", "action", "reaction", "silent"];
const VALID_CAMERAS: &[&str] = &["wide", "medium", "close-up", "extreme"];
const VALID_FOCUS: &[&str] = &["character", "object", "environment", "absence"];
const VALID_MOTION: &[&str] = &["static", "implied", "dynamic"];
const VALID_DIALOGUE_TYPES: &[&str] = &["spoken", "thought", "caption", "none"];
const VALID_DIALOGUE_TONES: &[&str] = &["neutral", "ironic", "flat", "tense"];
const VALID_PAGE_TYPES: &[&str] = &["composite", "single-panel", "splash"];

fn non_empty_str<'a>(val: &'a Value, key: &str) -> Option<&'a str> {
    val.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

fn non_empty_str_any<'a>(val: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| non_empty_str(val, k))
}

fn get_any<'a>(val: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|k| val.get(*k))
}

fn grade_from_score(passed: bool, score: i32) -> &'static str {
    if passed && score >= 92 { "A+ PUBLICATION_READY" }
    else if passed && score >= 82 { "A STRONG_DRAFT" }
    else if passed && score >= 70 { "B NEEDS_EDITORIAL_POLISH" }
    else { "C REWORK_REQUIRED" }
}

fn contains_baked_text_leak(desc: &str) -> bool {
    let lower = desc.to_ascii_lowercase();
    lower.contains("speech bubble") || lower.contains("thought bubble") || lower.contains("word balloon")
        || lower.contains("text box reading") || lower.contains("caption reading")
}

fn verify_reading_order_geometry(
    reading_order: &[String],
    rect_map: &BTreeMap<String, (i64, i64, i64, i64)>,
    is_rtl: bool,
) -> (Vec<String>, Vec<String>) {
    type PanelRect<'a> = (&'a String, (i64, i64, i64, i64));
    let mut canonical: Vec<PanelRect<'_>> = rect_map.iter().map(|(k, &v)| (k, v)).collect();
    canonical.sort_by(|a, b| {
        let (ax, ay, aw, _) = a.1;
        let (bx, by, bw, _) = b.1;
        ay.cmp(&by).then_with(|| if is_rtl { (bx + bw).cmp(&(ax + aw)) } else { ax.cmp(&bx) })
    });
    let canonical_ids: Vec<String> = canonical.into_iter().map(|(k, _)| k.clone()).collect();
    let mut anomalies = Vec::new();
    for pair in reading_order.windows(2) {
        let (Some(&(ax, ay, aw, _ah)), Some(&(bx, by, bw, bh))) = (rect_map.get(&pair[0]), rect_map.get(&pair[1])) else { continue };
        if by + bh <= ay {
            anomalies.push(format!("vertical eye-scan regression: '{}' (y={ay}) jumps upward to '{}' (y={by})", pair[0], pair[1]));
        } else if ay == by {
            let inverted = if is_rtl { (bx + bw) > (ax + aw) } else { bx < ax };
            if inverted {
                let dir_lbl = if is_rtl { "RTL" } else { "LTR" };
                anomalies.push(format!("{dir_lbl} horizontal flow inversion on row {ay}: '{}' (x={ax}) precedes '{}' (x={bx})", pair[0], pair[1]));
            }
        }
    }
    (canonical_ids, anomalies)
}

/// Backward-compatible entrypoint auto-resolving the sequential style from project metadata/canvas.
pub fn audit_manga_project(val: &Value) -> Value {
    audit_manga_project_for_style(val, None)
}

#[derive(Default)]
struct MangaAuditAcc {
    findings: Vec<String>,
    critique: Vec<String>,
    score: i32,
    chapter_count: usize,
    page_count: usize,
    panel_count: usize,
    dialogue_panels: usize,
    symbolic_panels: usize,
    grid_overlaps: usize,
    grid_oob: usize,
    flow_mismatches: usize,
    reading_order_anomalies: usize,
    low_coverage_pages: usize,
    baked_text_leaks: usize,
    overflow_bubbles: usize,
    flat_rhythm_pages: usize,
    page_ratios: Vec<Value>,
}

fn audit_manga_header_and_cast<'a>(
    val: &'a Value,
    metadata: &'a Value,
    style: &dyn MangaStyleProfile,
    acc: &mut MangaAuditAcc,
) -> (&'a str, &'a str, bool, usize) {
    let title = non_empty_str(metadata, "title").unwrap_or("");
    if title.is_empty() || title.eq_ignore_ascii_case("Untitled Project") {
        acc.findings.push("metadata.title is missing or still set to 'Untitled Project'".to_string());
        acc.score -= 12;
    }
    let reading_dir = non_empty_str_any(metadata, &["readingDirection", "reading_direction"])
        .unwrap_or(style.default_reading_direction());
    let is_rtl = reading_dir == "right-to-left";
    if !matches!(reading_dir, "right-to-left" | "left-to-right") {
        acc.findings.push("metadata.readingDirection must be 'right-to-left' or 'left-to-right'".to_string());
        acc.score -= 10;
    }
    if let Some(vt) = get_any(metadata, &["visualTone", "visual_tone"]).filter(|v| v.is_object()) {
        let lw = non_empty_str(vt, "linework").unwrap_or("");
        let sh = non_empty_str(vt, "shading").unwrap_or("");
        let pa = non_empty_str(vt, "palette").unwrap_or("");
        if lw.is_empty() || sh.is_empty() || pa.is_empty() {
            acc.findings.push("metadata.visualTone must specify linework, shading, and palette".to_string());
            acc.score -= 10;
        } else {
            if !VALID_LINEWORK.contains(&lw) { acc.critique.push(format!("[P1 POLISH · VisualTone] Unknown linework '{lw}'")); acc.score -= 3; }
            if !VALID_SHADING.contains(&sh) { acc.critique.push(format!("[P1 POLISH · VisualTone] Unknown shading '{sh}'")); acc.score -= 3; }
            if !VALID_PALETTE.contains(&pa) { acc.critique.push(format!("[P1 POLISH · VisualTone] Unknown palette '{pa}'")); acc.score -= 3; }
        }
    } else {
        acc.findings.push("metadata.visualTone contract is missing".to_string());
        acc.score -= 12;
    }
    if let Some(assertion) = val.get("assertion").filter(|v| v.is_object()) {
        let claim = non_empty_str(assertion, "claim").unwrap_or("");
        if claim.is_empty() || claim.starts_with("A single falsifiable statement") {
            acc.critique.push("[P1 POLISH · Thesis] Replace placeholder project assertion.claim with a concrete falsifiable thesis".to_string());
            acc.score -= 8;
        }
    } else {
        acc.findings.push("Missing top-level 'assertion' thesis contract".to_string());
        acc.score -= 12;
    }
    let mut character_count = 0usize;
    if let Some(chars) = val.get("characters").and_then(Value::as_array) {
        character_count = chars.len();
        for ch in chars {
            let cname = non_empty_str(ch, "name").unwrap_or("unnamed");
            let vp = get_any(ch, &["visualProfile", "visual_profile"]);
            if vp.and_then(|v| non_empty_str(v, "features")).is_none() {
                acc.critique.push(format!("[P1 POLISH · Identity Lock] Character '{cname}' missing visualProfile.features"));
                acc.score -= 5;
            }
        }
    }
    if character_count == 0 {
        acc.critique.push("[P2 ELEVATION · Identity Lock] Define characters[] visualProfile entries for cross-panel consistency".to_string());
        acc.score -= 4;
    }
    (title, reading_dir, is_rtl, character_count)
}

fn audit_manga_single_panel(
    ch_id: &str,
    page_no: u64,
    pan: &Value,
    style: &dyn MangaStyleProfile,
    panel_ids: &mut BTreeSet<String>,
    camera_motion_pairs: &mut BTreeSet<String>,
    acc: &mut MangaAuditAcc,
) {
    if let Some(pid) = non_empty_str_any(pan, &["panelId", "panel_id"]) {
        if !panel_ids.insert(pid.to_string()) {
            acc.findings.push(format!("Chapter '{ch_id}' page {page_no}: duplicate panelId '{pid}'"));
            acc.score -= 8;
        }
    } else {
        acc.findings.push(format!("Chapter '{ch_id}' page {page_no}: panel missing panelId"));
        acc.score -= 8;
    }
    let ptype = non_empty_str_any(pan, &["panelType", "panel_type"]).unwrap_or("action");
    let cam = non_empty_str(pan, "camera").unwrap_or("medium");
    let foc = non_empty_str(pan, "focus").unwrap_or("character");
    let mot = non_empty_str(pan, "motion").unwrap_or("static");
    if !VALID_PANEL_TYPES.contains(&ptype) || !VALID_CAMERAS.contains(&cam) || !VALID_FOCUS.contains(&foc) || !VALID_MOTION.contains(&mot) {
        acc.critique.push(format!("[P1 POLISH · Grammar] Page {page_no} panel has non-canonical enum ({ptype}/{cam}/{foc}/{mot})"));
        acc.score -= 3;
    }
    camera_motion_pairs.insert(format!("{cam}:{mot}"));
    match non_empty_str_any(pan, &["visualDescription", "visual_description"]) {
        None => { acc.critique.push(format!("[P1 POLISH · Storyboard] Page {page_no} has a panel with empty visualDescription")); acc.score -= 3; }
        Some(desc) if contains_baked_text_leak(desc) => {
            acc.baked_text_leaks += 1;
            acc.critique.push(format!("[P1 POLISH · Text-Free Law] Page {page_no} visualDescription mentions speech/caption bubbles; move text strictly to dialogue{{}}"));
            acc.score -= 5;
        }
        Some(_) => {}
    }
    if let Some(d) = pan.get("dialogue").filter(|v| v.is_object()) {
        audit_manga_panel_dialogue(page_no, ptype, d, style, acc);
    }
    if let Some(sym) = get_any(pan, &["symbolicLayer", "symbolic_layer"]).filter(|v| v.is_object()) {
        if sym.get("present").and_then(Value::as_bool) == Some(true) {
            acc.symbolic_panels += 1;
            if non_empty_str(sym, "notes").is_none() {
                acc.critique.push(format!("[P2 ELEVATION · Symbolism] Page {page_no} sets symbolicLayer.present=true with empty notes"));
            }
        }
    }
}

fn audit_manga_panel_dialogue(
    page_no: u64,
    ptype: &str,
    d: &Value,
    style: &dyn MangaStyleProfile,
    acc: &mut MangaAuditAcc,
) {
    let dtype = non_empty_str(d, "type").unwrap_or("none");
    let dtone = non_empty_str(d, "tone").unwrap_or("neutral");
    if !VALID_DIALOGUE_TYPES.contains(&dtype) || !VALID_DIALOGUE_TONES.contains(&dtone) {
        acc.critique.push(format!("[P1 POLISH · Lettering] Page {page_no} has unknown dialogue enum ({dtype}/{dtone})"));
        acc.score -= 2;
    }
    if dtype == "none" {
        return;
    }
    if ptype == "silent" {
        acc.critique.push(format!("[P1 POLISH · Grammar] Page {page_no} marks panelType='silent' but includes '{dtype}' dialogue"));
        acc.score -= 4;
    }
    let max_bubble_words = style.max_words_per_bubble();
    match non_empty_str(d, "text") {
        Some(txt) => {
            acc.dialogue_panels += 1;
            let wc = txt.split_whitespace().count();
            if wc > max_bubble_words {
                acc.overflow_bubbles += 1;
                acc.critique.push(format!("[P1 POLISH · Lettering ({})] Page {page_no} {dtype} bubble has {wc} words (>{max_bubble_words}); split across panels", style.style_id()));
                acc.score -= 4;
            }
        }
        None => { acc.critique.push(format!("[P1 POLISH · Lettering] Page {page_no} dialogue.type='{dtype}' has empty text")); acc.score -= 3; }
    }
}

struct MangaPageCtx<'a> {
    ch_id: &'a str,
    page_no: u64,
    page_type: &'a str,
    page_panels_n: usize,
    is_rtl: bool,
    reading_dir: &'a str,
}

fn audit_manga_page_assembly(
    ctx: &MangaPageCtx<'_>,
    page: &Value,
    style: &dyn MangaStyleProfile,
    panel_ids: &BTreeSet<String>,
    acc: &mut MangaAuditAcc,
) {
    let (ch_id, page_no, page_type, page_panels_n, is_rtl, reading_dir) = (
        ctx.ch_id,
        ctx.page_no,
        ctx.page_type,
        ctx.page_panels_n,
        ctx.is_rtl,
        ctx.reading_dir,
    );
    let Some(assembly) = get_any(page, &["pageAssembly", "page_assembly"]).filter(|v| v.is_object()) else {
        acc.findings.push(format!("Chapter '{ch_id}' page {page_no}: missing pageAssembly contract"));
        acc.score -= 12;
        return;
    };
    let (def_cols, def_rows) = style.default_grid();
    let grid = assembly.get("layout").and_then(|l| l.get("grid"));
    let cols = grid.and_then(|g| g.get("columns")).and_then(Value::as_i64).unwrap_or(def_cols).max(1);
    let rows = grid.and_then(|g| g.get("rows")).and_then(Value::as_i64).unwrap_or(def_rows).max(1);
    if let Some(flow) = grid.and_then(|g| non_empty_str(g, "flow")) {
        let fl = flow.to_ascii_lowercase();
        let says_rtl = fl.contains("right-to-left") || fl.contains("rtl");
        let says_ltr = fl.contains("left-to-right") || fl.contains("ltr");
        if (is_rtl && says_ltr && !says_rtl) || (!is_rtl && says_rtl && !says_ltr) {
            acc.flow_mismatches += 1;
            acc.findings.push(format!("Chapter '{ch_id}' page {page_no}: grid.flow '{flow}' contradicts metadata.readingDirection '{reading_dir}'"));
            acc.score -= 12;
        }
    }
    let placements = assembly.pointer("/layout/placements").and_then(Value::as_array).map(|v| v.as_slice()).unwrap_or(&[]);
    let (rect_map, coverage_pct) = audit_manga_placements(ch_id, page_no, cols, rows, placements, panel_ids, acc);
    let min_cov_pct = style.min_grid_coverage_pct();
    if page_type == "composite" && page_panels_n >= 2 && coverage_pct < min_cov_pct {
        acc.low_coverage_pages += 1;
        acc.critique.push(format!("[P1 POLISH · Grid Coverage ({})] Page {page_no} covers only {coverage_pct}% (<{min_cov_pct}%) of {cols}x{rows} grid", style.style_id()));
        acc.score -= 4;
    }
    let reading_vec: Vec<String> = get_any(assembly, &["readingOrder", "reading_order"]).and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default();
    let mut reading_ids = BTreeSet::new();
    for rid in &reading_vec {
        if !reading_ids.insert(rid.clone()) { acc.findings.push(format!("Chapter '{ch_id}' page {page_no}: duplicate panel '{rid}' in readingOrder")); acc.score -= 6; }
        if !panel_ids.contains(rid) { acc.findings.push(format!("Chapter '{ch_id}' page {page_no}: ghost panel '{rid}' in readingOrder")); acc.score -= 6; }
    }
    for pid in panel_ids {
        if !reading_ids.contains(pid) { acc.findings.push(format!("Chapter '{ch_id}' page {page_no}: panel '{pid}' missing from pageAssembly.readingOrder")); acc.score -= 6; }
    }
    let (canonical_order, order_anomalies) = verify_reading_order_geometry(&reading_vec, &rect_map, is_rtl);
    for anom in order_anomalies {
        acc.reading_order_anomalies += 1;
        acc.findings.push(format!("Chapter '{ch_id}' page {page_no}: {anom}"));
        acc.score -= 10;
    }
    if style.requires_print_bleed() {
        let bleed = assembly.pointer("/canvas/bleed").and_then(Value::as_str).map(str::trim).unwrap_or("");
        if !matches!(bleed, "3mm" | "3.175mm" | "full") {
            acc.critique.push(format!("[P1 POLISH · Bleed ({})] Page {page_no} canvas.bleed should be '3mm', '3.175mm', or 'full'", style.style_id()));
            acc.score -= 4;
        }
    }
    let ratio = compute_best_manga_page_ratio_for_grid(placements, cols, rows);
    let lettering_boxes = compute_vector_lettering_boxes(page, style);
    acc.page_ratios.push(json!({
        "chapterId": ch_id,
        "pageNumber": page_no,
        "panelCount": panel_ids.len(),
        "gridCoveragePct": coverage_pct,
        "recommendedAspectRatio": ratio,
        "canonicalReadingOrder": canonical_order,
        "vectorLetteringBoxes": lettering_boxes,
    }));
}

type PanelRectMap = BTreeMap<String, (i64, i64, i64, i64)>;

fn audit_manga_placements(
    ch_id: &str,
    page_no: u64,
    cols: i64,
    rows: i64,
    placements: &[Value],
    panel_ids: &BTreeSet<String>,
    acc: &mut MangaAuditAcc,
) -> (PanelRectMap, i64) {
    let mut rects: Vec<(String, i64, i64, i64, i64)> = Vec::new();
    let mut rect_map: BTreeMap<String, (i64, i64, i64, i64)> = BTreeMap::new();
    let mut placement_ids = BTreeSet::new();
    let mut covered_cells: i64 = 0;
    for pl in placements {
        let pid = non_empty_str_any(pl, &["panelId", "panel_id"]).unwrap_or("unknown").to_string();
        if !placement_ids.insert(pid.clone()) { acc.findings.push(format!("Chapter '{ch_id}' page {page_no}: duplicate placement for panel '{pid}'")); acc.score -= 8; }
        if !panel_ids.contains(&pid) { acc.findings.push(format!("Chapter '{ch_id}' page {page_no}: ghost placement references unknown panelId '{pid}'")); acc.score -= 8; }
        let x = pl.get("x").and_then(Value::as_i64).unwrap_or(1);
        let y = pl.get("y").and_then(Value::as_i64).unwrap_or(1);
        let w = pl.get("w").and_then(Value::as_i64).unwrap_or(1);
        let h = pl.get("h").and_then(Value::as_i64).unwrap_or(1);
        if x < 1 || y < 1 || w < 1 || h < 1 || (x + w - 1) > cols || (y + h - 1) > rows {
            acc.grid_oob += 1;
            acc.findings.push(format!("Chapter '{ch_id}' page {page_no}: panel '{pid}' placement ({x},{y},{w}x{h}) exceeds {cols}x{rows} grid"));
            acc.score -= 10;
        } else {
            covered_cells += w * h;
        }
        for (other_id, ox, oy, ow, oh) in &rects {
            if x < (*ox + *ow) && (*ox) < (x + w) && y < (*oy + *oh) && (*oy) < (y + h) {
                acc.grid_overlaps += 1;
                acc.findings.push(format!("Chapter '{ch_id}' page {page_no}: panels '{other_id}' and '{pid}' overlap on 2D grid"));
                acc.score -= 12;
            }
        }
        rects.push((pid.clone(), x, y, w, h));
        rect_map.insert(pid, (x, y, w, h));
    }
    for pid in panel_ids {
        if !placement_ids.contains(pid) {
            acc.findings.push(format!("Chapter '{ch_id}' page {page_no}: panel '{pid}' missing from pageAssembly.layout.placements"));
            acc.score -= 8;
        }
    }
    let coverage_pct = ((covered_cells as f64 / (cols * rows).max(1) as f64) * 100.0).round() as i64;
    (rect_map, coverage_pct)
}

fn audit_manga_chapters(
    val: &Value,
    style: &dyn MangaStyleProfile,
    is_rtl: bool,
    reading_dir: &str,
    acc: &mut MangaAuditAcc,
) {
    let Some(chapters) = val.get("chapters").and_then(Value::as_array) else {
        acc.findings.push("Missing top-level 'chapters' array".to_string());
        acc.score -= 20;
        return;
    };
    if chapters.is_empty() {
        acc.findings.push("MangaProject has 0 chapters".to_string());
        acc.score -= 20;
    }
    let mut seen_chapter_ids = BTreeSet::new();
    for ch in chapters {
        acc.chapter_count += 1;
        let ch_id = non_empty_str(ch, "id").unwrap_or("chapter");
        if !seen_chapter_ids.insert(ch_id.to_string()) {
            acc.findings.push(format!("Duplicate chapter id '{ch_id}'"));
            acc.score -= 8;
        }
        if get_any(ch, &["chapterAssertion", "chapter_assertion"]).and_then(|a| non_empty_str(a, "claim")).is_none() {
            acc.critique.push(format!("[P1 POLISH · Chapter Thesis] Chapter '{ch_id}' missing chapterAssertion.claim"));
            acc.score -= 5;
        }
        let mut seen_page_nums = BTreeSet::new();
        let Some(pages) = ch.get("pages").and_then(Value::as_array) else { continue };
        for page in pages {
            acc.page_count += 1;
            let page_no = get_any(page, &["pageNumber", "page_number"]).and_then(Value::as_u64).unwrap_or(acc.page_count as u64);
            if !seen_page_nums.insert(page_no) {
                acc.findings.push(format!("Chapter '{ch_id}': duplicate pageNumber {page_no}"));
                acc.score -= 6;
            }
            let page_type = non_empty_str_any(page, &["pageType", "page_type"]).unwrap_or("composite");
            if !VALID_PAGE_TYPES.contains(&page_type) {
                acc.critique.push(format!("[P1 POLISH · PageType] Page {page_no} has unknown pageType '{page_type}'"));
                acc.score -= 3;
            }
            let mut panel_ids = BTreeSet::new();
            let mut camera_motion_pairs = BTreeSet::new();
            let mut page_panels_n = 0usize;
            if let Some(pans) = page.get("panels").and_then(Value::as_array) {
                for pan in pans {
                    acc.panel_count += 1;
                    page_panels_n += 1;
                    audit_manga_single_panel(ch_id, page_no, pan, style, &mut panel_ids, &mut camera_motion_pairs, acc);
                }
            }
            if matches!(page_type, "splash" | "single-panel") && page_panels_n != 1 {
                acc.findings.push(format!("Chapter '{ch_id}' page {page_no}: pageType='{page_type}' requires exactly 1 panel (found {page_panels_n})"));
                acc.score -= 8;
            }
            if page_panels_n >= 3 && camera_motion_pairs.len() == 1 {
                acc.flat_rhythm_pages += 1;
                acc.critique.push(format!("[P1 POLISH · Pacing] Page {page_no} repeats identical camera+motion across all {page_panels_n} panels; vary framing for visual rhythm"));
                acc.score -= 4;
            }
            let page_ctx = MangaPageCtx {
                ch_id,
                page_no,
                page_type,
                page_panels_n,
                is_rtl,
                reading_dir,
            };
            audit_manga_page_assembly(&page_ctx, page, style, &panel_ids, acc);
        }
    }
}

/// Audits a `MangaProject` JSON using the active `MangaStyleProfile` from `MangaStyleFactory`.
pub fn audit_manga_project_for_style(val: &Value, explicit_style: Option<&str>) -> Value {
    let style = MangaStyleFactory::resolve(explicit_style, val);
    let Some(metadata) = val.get("metadata").filter(|m| m.is_object()) else {
        return json!({
            "passed": false,
            "schema": "MangaProject",
            "style": style.style_id(),
            "structuralScore": 0,
            "findings": ["Missing top-level 'metadata' object in MangaProject JSON"],
            "directorCritique": [],
        });
    };
    let mut acc = MangaAuditAcc { score: 100, ..Default::default() };
    let (title, reading_dir, is_rtl, character_count) = audit_manga_header_and_cast(val, metadata, style.as_ref(), &mut acc);
    audit_manga_chapters(val, style.as_ref(), is_rtl, reading_dir, &mut acc);
    if style.requires_saddle_stitch_mod4() && acc.page_count >= 4 && acc.page_count % 4 != 0 {
        acc.critique.push(format!("[P1 POLISH · Saddle-Stitch Parity ({})] Total page count ({}) is not divisible by 4; saddle-stitch zines/comics require mod-4 signatures", style.style_id(), acc.page_count));
        acc.score -= 5;
    } else if style.requires_even_spreads() && acc.page_count >= 4 && acc.page_count % 2 != 0 {
        acc.critique.push(format!("[P2 ELEVATION · Spread Parity ({})] Total page count ({}) is odd; printed volumes require even page counts", style.style_id(), acc.page_count));
        acc.score -= 3;
    }
    json!({
        "passed": acc.findings.is_empty(),
        "schema": "MangaProject",
        "style": style.style_id(),
        "styleProfile": style.descriptor_json(),
        "title": title,
        "readingDirection": reading_dir,
        "structuralScore": acc.score.clamp(0, 100),
        "stats": {
            "characters": character_count,
            "chapters": acc.chapter_count,
            "pages": acc.page_count,
            "panels": acc.panel_count,
            "vectorLetteringPanels": acc.dialogue_panels,
            "symbolicPanels": acc.symbolic_panels,
            "gridOverlaps": acc.grid_overlaps,
            "gridOutOfBounds": acc.grid_oob,
            "readingFlowMismatches": acc.flow_mismatches,
            "readingOrderAnomalies": acc.reading_order_anomalies,
            "lowCoveragePages": acc.low_coverage_pages,
            "bakedTextLeaks": acc.baked_text_leaks,
            "overflowBubbles": acc.overflow_bubbles,
            "flatRhythmPages": acc.flat_rhythm_pages,
        },
        "pageAspectRatios": acc.page_ratios,
        "letteringSeparationRule": "Generate text-free raster art ('Do NOT add text bubbles') and composite vector speech/thought/caption overlays per placement grid.",
        "directorCritique": acc.critique,
        "findings": acc.findings,
    })
}

/// Synthesizes a domain-native 6-pillar Director Sweep for `SequentialManga` (style-aware, zero KDP/CSS pollution).
pub fn synthesize_manga_director_sweep(
    manga_audit: Option<&Value>,
    rendered_pages_count: usize,
    rendered_pages_flat: usize,
    blocking_findings: &[String],
) -> Value {
    let mut notes: Vec<String> = Vec::new();
    let (mut p_thesis, mut p_tone, mut p_grid, mut p_pace, mut p_letter, mut p_bleed) = (100, 100, 100, 100, 100, 100);
    let mut active_style = "b5_manga".to_string();

    if let Some(mg) = manga_audit {
        if let Some(s) = mg.get("style").and_then(Value::as_str) { active_style = s.to_string(); }
        let stats = &mg["stats"];
        if stats["characters"].as_u64().unwrap_or(0) == 0 { p_tone -= 12; }
        let overlaps = stats["gridOverlaps"].as_u64().unwrap_or(0);
        let oob = stats["gridOutOfBounds"].as_u64().unwrap_or(0);
        let flow_bad = stats["readingFlowMismatches"].as_u64().unwrap_or(0);
        let order_bad = stats["readingOrderAnomalies"].as_u64().unwrap_or(0);
        let low_cov = stats["lowCoveragePages"].as_u64().unwrap_or(0);
        if overlaps > 0 { p_grid -= (overlaps as i32 * 25).min(60); }
        if oob > 0 { p_grid -= (oob as i32 * 20).min(50); }
        if flow_bad > 0 { p_grid -= 25; p_bleed -= 15; }
        if order_bad > 0 { p_grid -= (order_bad as i32 * 18).min(45); p_pace -= 15; }
        if low_cov > 0 { p_grid -= (low_cov as i32 * 8).min(24); }
        let flat_r = stats["flatRhythmPages"].as_u64().unwrap_or(0);
        if flat_r > 0 { p_pace -= (flat_r as i32 * 10).min(30); }
        let overflow = stats["overflowBubbles"].as_u64().unwrap_or(0);
        let leaks = stats["bakedTextLeaks"].as_u64().unwrap_or(0);
        if overflow > 0 { p_letter -= (overflow as i32 * 12).min(36); }
        if leaks > 0 { p_letter -= (leaks as i32 * 15).min(45); }
        if let Some(arr) = mg["directorCritique"].as_array() {
            for item in arr.iter().filter_map(Value::as_str) {
                if item.contains("Thesis") { p_thesis -= 12; }
                notes.push(item.to_string());
            }
        }
    } else {
        p_thesis -= 40;
        p_grid -= 40;
        notes.push("[P0 BLOCKER · Manga] No manuscript/manga_project.json found for SequentialManga domain".to_string());
    }

    if rendered_pages_flat > 0 {
        p_tone -= (rendered_pages_flat as i32 * 12).min(36);
        notes.push(format!("[P1 POLISH · Rendered Art] {rendered_pages_flat}/{rendered_pages_count} rendered pages appear flat/low-entropy"));
    }
    for f in blocking_findings {
        p_bleed -= 15;
        notes.insert(0, format!("[P0 BLOCKER · Sequential] {f}"));
    }

    let (p_thesis, p_tone, p_grid, p_pace, p_letter, p_bleed) = (
        p_thesis.clamp(0, 100), p_tone.clamp(0, 100), p_grid.clamp(0, 100),
        p_pace.clamp(0, 100), p_letter.clamp(0, 100), p_bleed.clamp(0, 100),
    );
    let mut final_score = ((p_thesis as f64 * 0.15) + (p_tone as f64 * 0.20) + (p_grid as f64 * 0.20) + (p_pace as f64 * 0.15) + (p_letter as f64 * 0.15) + (p_bleed as f64 * 0.15)).round() as i32;
    if !blocking_findings.is_empty() { final_score = final_score.min(68); }
    let final_score = final_score.clamp(0, 100);

    json!({
        "domain": "sequential_manga",
        "style": active_style,
        "directorGrade": grade_from_score(blocking_findings.is_empty(), final_score),
        "overallAestheticScore": final_score,
        "renderedPagesAudited": rendered_pages_count,
        "pillars": {
            "thesisAndAssertions": p_thesis,
            "visualToneAndIdentity": p_tone,
            "gridAndGeometry": p_grid,
            "cinematicPacing": p_pace,
            "letteringSeparation": p_letter,
            "printBleedFidelity": p_bleed,
        },
        "directorNotes": notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plumbing::book_compiler::{audit_workbook_registry_for_genre, BookGenreFactory};
    use crate::plumbing::manga_compiler::geometry_solver::build_text_free_page_prompt;

    #[test]
    fn manga_style_factory_isolates_webtoon_vs_b5_manga_and_book_genre_factory_isolates_cookbook_vs_workbook() {
        // 1. Vertical Webtoon: 0mm bleed, 1x4 grid, <=25-word mobile bubble cap, zero false print-bleed errors!
        let webtoon = json!({
            "metadata": {
                "title": "Neon Elevator",
                "format": "vertical_webtoon",
                "readingDirection": "left-to-right",
                "visualTone": { "linework": "clean", "shading": "painterly", "palette": "full-color", "aestheticNotes": "Luminous" }
            },
            "assertion": { "claim": "Distance amplifies longing.", "scope": "Vertical scroll romance" },
            "characters": [{ "id": "c1", "name": "Min", "role": "protagonist", "visualProfile": { "ageAppearance": "20s", "features": "Long coat", "styleNotes": "Soft glow" } }],
            "chapters": [{
                "id": "ep1", "title": "Episode 1",
                "chapterAssertion": { "claim": "First glance.", "relationshipToMainAssertion": "Hook" },
                "pages": [{
                    "pageNumber": 1, "pageType": "composite", "pageIntent": "establish",
                    "panels": [
                        { "panelId": "p1", "panelType": "environmental", "visualDescription": "Glass elevator ascending", "camera": "wide", "focus": "environment", "motion": "implied", "dialogue": { "type": "spoken", "text": "One two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty twenty-one twenty-two twenty-three twenty-four twenty-five twenty-six words.", "tone": "neutral" }, "symbolicLayer": { "present": false, "notes": "" } },
                        { "panelId": "p2", "panelType": "reaction", "visualDescription": "Min looks down", "camera": "close-up", "focus": "character", "motion": "static", "dialogue": { "type": "none", "text": "", "tone": "neutral" }, "symbolicLayer": { "present": false, "notes": "" } }
                    ],
                    "pageAssembly": {
                        "mode": "merge",
                        "canvas": { "aspectRatio": "webtoon_scroll", "bleed": "none" },
                        "readingOrder": ["p1", "p2"],
                        "layout": {
                            "grid": { "columns": 1, "rows": 4, "flow": "left-to-right, top-to-bottom" },
                            "placements": [
                                { "panelId": "p1", "x": 1, "y": 1, "w": 1, "h": 1 },
                                { "panelId": "p2", "x": 1, "y": 3, "w": 1, "h": 1 }
                            ]
                        }
                    }
                }]
            }]
        });
        let wt_rep = audit_manga_project(&webtoon);
        assert_eq!(wt_rep["style"], json!("vertical_webtoon"));
        assert_eq!(wt_rep["passed"], json!(true), "webtoon with 0mm bleed & 50% scroll spacing must pass: {wt_rep}");
        assert_eq!(wt_rep["stats"]["overflowBubbles"], json!(1), "26 words must trip webtoon's 25-word mobile cap");

        // Prompt compiler injects the active style's visual guide!
        let style = MangaStyleFactory::resolve(None, &webtoon);
        let prompt = build_text_free_page_prompt(
            &webtoon["chapters"][0]["pages"][0], &webtoon["metadata"]["visualTone"],
            webtoon["characters"].as_array().unwrap(), Some(&webtoon["assertion"]), "left-to-right", style.as_ref(),
        );
        assert!(prompt.contains("Vertical Scroll Webtoon"));
        assert!(prompt.contains("Do NOT add text bubbles"));

        // 2. BookGenreFactory: CookbookGuide does NOT require epistemic_status, exercises, glossary, or references!
        let cookbook = json!({
            "manifest": {
                "workbook_id": "ck_01",
                "genre": "cookbook_guide",
                "title": "Artisan Sourdough",
                "subtitle": "Weekend Loaves",
                "front_matter": { "preface": "Bake with joy.", "learning_objectives": [], "usage_instructions": "Measure by weight." },
                "chapter_order": ["ch_1"],
                "glossary_ids": [],
                "reference_ids": []
            },
            "chapters": { "ch_1": { "chapter_id": "ch_1", "chapter_number": 1, "title": "Starters", "chapter_objectives": [], "section_order": ["s_1"], "chapter_exercise_ids": [], "review_question_ids": [], "status": "final" } },
            "sections": { "s_1": { "section_id": "s_1", "chapter_id": "ch_1", "section_number": "1.1", "title": "Levain", "subsection_order": ["sub_1"], "summary": "Wild yeast." } },
            "subsections": { "sub_1": { "subsection_id": "sub_1", "section_id": "s_1", "subsection_number": "1.1.1", "title": "Country Loaf", "summary": "Basic boule.", "pages": [{ "page_id": "p1", "content": "Mix 500g flour, 375g water, 100g levain, and 10g salt." }], "exercise_ids": [] } }
        });
        let ck_rep = audit_workbook_registry_for_genre(&cookbook, None);
        assert_eq!(ck_rep["genre"], json!("cookbook_guide"));
        assert_eq!(ck_rep["passed"], json!(true), "cookbook without academic epistemic_status must pass: {ck_rep}");
        assert_eq!(ck_rep["structuralScore"], json!(100));
        assert_eq!(BookGenreFactory::list_genres().len(), 40);
        assert_eq!(MangaStyleFactory::list_styles().len(), 24);

        // 3. snake_case MangaProject JSON compatibility + zine_minicomic mod-4 saddle-stitch check
        let snake_zine = json!({
            "metadata": {
                "title": "Riso Underground",
                "format": "zine_minicomic",
                "reading_direction": "left-to-right",
                "visual_tone": { "linework": "rough", "shading": "high-contrast", "palette": "limited accent color", "aestheticNotes": "Risograph red/black" }
            },
            "assertion": { "claim": "DIY print stays alive.", "scope": "6-page test" },
            "characters": [{ "id": "c1", "name": "Zed", "role": "protagonist", "visual_profile": { "ageAppearance": "20s", "features": "Beanie", "styleNotes": "Bold ink" } }],
            "chapters": [{
                "id": "z1", "title": "Issue 1",
                "chapter_assertion": { "claim": "Ink hits paper.", "relationshipToMainAssertion": "Core" },
                "pages": (1..=6).map(|n| json!({
                    "page_number": n, "page_type": "single-panel", "page_intent": "establish",
                    "panels": [{ "panel_id": format!("p{n}"), "panel_type": "environmental", "visual_description": "Zine press", "camera": "wide", "focus": "environment", "motion": "static", "dialogue": { "type": "none", "text": "", "tone": "neutral" }, "symbolic_layer": { "present": false, "notes": "" } }],
                    "page_assembly": {
                        "mode": "merge", "canvas": { "aspect_ratio": "a5_zine", "bleed": "3mm" },
                        "reading_order": [format!("p{n}")],
                        "layout": { "grid": { "columns": 2, "rows": 2, "flow": "left-to-right" }, "placements": [{ "panel_id": format!("p{n}"), "x": 1, "y": 1, "w": 2, "h": 2 }] }
                    }
                })).collect::<Vec<_>>()
            }]
        });
        let zine_rep = audit_manga_project(&snake_zine);
        assert_eq!(zine_rep["style"], json!("zine_minicomic"));
        assert_eq!(zine_rep["passed"], json!(true), "snake_case zine must parse cleanly: {zine_rep}");
        assert!(zine_rep["directorCritique"].as_array().unwrap().iter().any(|c| c.as_str().unwrap().contains("divisible by 4")));

        // 4. Children's picture book & poetry anthology genre inference
        let pic_book = json!({
            "manifest": { "title": "The Sleepy Cloud: A Children's Picture Book", "front_matter": { "preface": "For bedtime." }, "chapter_order": ["c1"] },
            "chapters": { "c1": { "chapter_id": "c1", "section_order": ["s1"] } },
            "sections": { "s1": { "section_id": "s1", "chapter_id": "c1", "subsection_order": ["sub1"] } },
            "subsections": { "sub1": { "subsection_id": "sub1", "section_id": "s1", "summary": "Cloud drifts.", "pages": [{ "page_id": "p1", "content": "Up floated the sleepy little cloud over the hills." }] } }
        });
        let pic_rep = audit_workbook_registry_for_genre(&pic_book, None);
        assert_eq!(pic_rep["genre"], json!("children_picture_book"));
        assert_eq!(pic_rep["passed"], json!(true));

        // 5. Book Blueprint Compiler & Vector Lettering SVG Overlay
        let bp = crate::plumbing::book_compiler::compile_book_blueprint(&pic_book, Some("rpg_sourcebook"));
        assert_eq!(bp["genre"], json!("rpg_sourcebook"));
        assert_eq!(bp["estimatedEvenPages"].as_u64().unwrap() % 2, 0);
        assert!(bp["tocOutlineTree"].as_array().unwrap().len() == 1);
        let svg = crate::plumbing::manga_compiler::render_vector_lettering_svg_overlay(
            &webtoon["chapters"][0]["pages"][0],
            style.as_ref(),
        );
        assert!(svg.starts_with("<svg ") && svg.contains("<ellipse") && svg.contains("</svg>"));

        // 6. Markdown-to-WorkbookRegistry ingestor -> auditor -> blueprint pipeline
        let md = "# Field Guide to Alpine Birds\n*A Portable Pocket Edition*\nFor hikers and naturalists.\n## Chapter 1: High Peaks\n### 1.1 Raptors\n#### 1.1.1 Golden Eagle\nSpotted soaring above granite ridges at dawn.\n> Exercise: Sketch the wing silhouette.\n";
        let ingested = crate::plumbing::book_compiler::ingest_markdown_to_workbook_registry(md, None);
        let ing_audit = audit_workbook_registry_for_genre(&ingested, None);
        assert_eq!(ing_audit["genre"], json!("travel_field_guide"));
        assert_eq!(ing_audit["passed"], json!(true), "ingested markdown must pass: {ing_audit}");

        // 7. EPUB 3.0 Fixed-Layout (FXL) manifest + silent_wordless_book zero-dialogue enforcement
        let fxl = crate::plumbing::manga_compiler::compile_manga_fxl_manifest(&webtoon, style.as_ref());
        assert_eq!(fxl["renditionLayout"], json!("pre-paginated"));
        assert_eq!(fxl["pageProgressionDirection"], json!("ltr"));
        assert_eq!(fxl["spine"].as_array().unwrap().len(), 1);
        let silent_rep = audit_manga_project_for_style(&webtoon, Some("silent_wordless_book"));
        assert_eq!(silent_rep["stats"]["overflowBubbles"], json!(1), "silent_wordless_book enforces 0 words/bubble");

        // 8. Print CSS3 @page emitter + Markdown-Script-to-MangaProject ingestor (zero RTL inversions!)
        let poetry_bp = crate::plumbing::book_compiler::compile_book_blueprint(&pic_book, Some("poetry_anthology"));
        let css = poetry_bp["printCss"].as_str().unwrap();
        assert!(css.contains("@page :right") && css.contains("text-align: left;"));

        let script = "# Rain Courier\n> Assertion: Motion speaks louder than dialogue.\n> Character: Ren: Short dark hair, wet trenchcoat\n## Chapter 1: Rooftops\n### Page 1 (establish)\n- Panel 1: Heavy rain falls across neon towers. | Caption: 20XX.\n- Panel 2: Ren leaps across the wet alley. | Spoken: Too late.\n- Panel 3: Close-up of rain hitting steel.\n";
        let mg_proj = crate::plumbing::manga_compiler::ingest_markdown_to_manga_project(script, Some("b5_manga"));
        let mg_audit = audit_manga_project_for_style(&mg_proj, Some("b5_manga"));
        assert_eq!(mg_audit["passed"], json!(true), "ingested RTL manga script must pass 2D eye-scan & grid checks: {mg_audit}");
        assert_eq!(mg_audit["stats"]["gridOverlaps"], json!(0));
        assert_eq!(mg_audit["stats"]["readingOrderAnomalies"], json!(0));

        // 9. Semantic HTML5 Book Emitter + Composite Manga HTML Page Renderer + camelCase Book Registry
        let book_html = crate::plumbing::book_compiler::compile_book_html(&ingested, None);
        assert!(book_html.starts_with("<!DOCTYPE html>") && book_html.contains("<nav id=\"front-toc\"") && book_html.contains("exercise-card"));
        let page_html = crate::plumbing::manga_compiler::compile_manga_page_html(&webtoon["chapters"][0]["pages"][0], style.as_ref(), "assets/pages/p001.png");
        assert!(page_html.contains("class=\"manga-page\"") && page_html.contains("<svg ") && page_html.contains("assets/pages/p001.png"));
        let camel_book = json!({
            "manifest": { "title": "Q4 Annual Report", "frontMatter": { "preface": "Overview." }, "chapterOrder": ["c1"], "referenceIds": ["r1"] },
            "chapters": { "c1": { "chapter_id": "c1", "sectionOrder": ["s1"] } },
            "sections": { "s1": { "section_id": "s1", "chapter_id": "c1", "subsectionOrder": ["sub1"] } },
            "subsections": { "sub1": { "subsection_id": "sub1", "section_id": "s1", "summary": "Summary.", "pages": [{ "page_id": "p1", "content": "Revenue grew steadily across all segments." }] } },
            "references": { "r1": { "reference_id": "r1", "citation": "Audited FY2026 Filing." } }
        });
        let camel_rep = audit_workbook_registry_for_genre(&camel_book, None);
        assert_eq!(camel_rep["genre"], json!("financial_annual_report"));
        assert_eq!(camel_rep["passed"], json!(true), "camelCase WorkbookRegistry must pass: {camel_rep}");

        // 10. Fast O(1) profile search + Zero-Overlap Parallel Swarm Wave Planner (Book & Manga)
        let hits = BookGenreFactory::search("woodworking", 4);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["genre"], json!("diy_craft_woodworking"));
        let book_plan = crate::plumbing::book_compiler::plan_book_swarm_waves(&ingested, None);
        assert_eq!(book_plan["zeroOverlapGuaranteed"], json!(true));
        assert_eq!(book_plan["waves"].as_array().unwrap().len(), 4);
        let manga_plan = crate::plumbing::book_compiler::plan_manga_swarm_waves(&mg_proj, Some("b5_manga"));
        assert_eq!(manga_plan["zeroOverlapGuaranteed"], json!(true));
        assert_eq!(manga_plan["waves"].as_array().unwrap().len(), 4);
    }
}
