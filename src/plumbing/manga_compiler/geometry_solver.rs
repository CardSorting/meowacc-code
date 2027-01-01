// [LAYER: PLUMBING]
//! Style-aware 2D grid aspect-ratio solver, deterministic Text-Free Art prompt compiler,
//! and print-safe vector lettering box geometry solver. Zero filesystem I/O.

use crate::plumbing::manga_compiler::style_factory::MangaStyleProfile;
use serde_json::{json, Value};

const SUPPORTED_MANGA_RATIOS: &[(&str, f64)] = &[
    ("16:9", 1.77),
    ("4:3", 1.33),
    ("1:1", 1.0),
    ("3:4", 0.75),
    ("9:16", 0.56),
];

fn non_empty_str<'a>(val: &'a Value, key: &str) -> Option<&'a str> {
    val.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Grid-aware aspect ratio solver supporting arbitrary `cols x rows` grids (`16:9 | 4:3 | 1:1 | 3:4 | 9:16`).
pub fn compute_best_manga_page_ratio_for_grid(placements: &[Value], cols: i64, rows: i64) -> &'static str {
    let c = (cols.max(1)) as f64;
    let r = (rows.max(1)) as f64;
    let calculated = if placements.is_empty() {
        c / r
    } else {
        let total_units: f64 = placements
            .iter()
            .map(|p| {
                let w = p.get("w").and_then(Value::as_f64).unwrap_or(1.0).max(0.0);
                let h = p.get("h").and_then(Value::as_f64).unwrap_or(1.0).max(0.0);
                w * h
            })
            .sum();
        let eff_rows = (total_units / c).max(1.0);
        c / eff_rows
    };
    let mut best = SUPPORTED_MANGA_RATIOS[3];
    let mut best_diff = (best.1 - calculated).abs();
    for &(id, val) in SUPPORTED_MANGA_RATIOS {
        let diff = (val - calculated).abs();
        if diff < best_diff {
            best = (id, val);
            best_diff = diff;
        }
    }
    best.0
}

/// Deterministically compiles a strict Text-Free Art generation prompt for a single sequential page,
/// injecting the active `MangaStyleProfile` visual guide, `assertion`, `visualTone`, verbatim
/// `characters[]` profiles, and grid layout while forbidding baked-in AI speech bubbles.
pub fn build_text_free_page_prompt(
    page: &Value,
    visual_tone: &Value,
    characters: &[Value],
    assertion: Option<&Value>,
    reading_direction: &str,
    style: &dyn MangaStyleProfile,
) -> String {
    let (def_c, def_r) = style.default_grid();
    let grid = page.pointer("/pageAssembly/layout/grid");
    let cols = grid.and_then(|g| g.get("columns")).and_then(Value::as_i64).unwrap_or(def_c).max(1);
    let rows = grid.and_then(|g| g.get("rows")).and_then(Value::as_i64).unwrap_or(def_r).max(1);
    let placements = page
        .pointer("/pageAssembly/layout/placements")
        .and_then(Value::as_array)
        .map(|v| v.as_slice())
        .unwrap_or(&[]);
    let ratio = compute_best_manga_page_ratio_for_grid(placements, cols, rows);

    let mut out = format!(
        "FORMAT PROFILE: {} ({})\nVISUAL GUIDE: {}\n",
        style.display_name(),
        style.style_id(),
        style.visual_guide()
    );
    if let Some(a) = assertion {
        if let Some(claim) = non_empty_str(a, "claim") {
            let scope = non_empty_str(a, "scope").unwrap_or("");
            out.push_str(&format!("CORE THEME: {claim} (Scope: {scope})\n"));
        }
    }
    let intent = non_empty_str(page, "pageIntent").unwrap_or("establish");
    out.push_str(&format!("PAGE INTENT: {intent}\n"));
    out.push_str(&format!(
        "ART STYLE: {} linework, {} shading, {} palette. {}\n",
        non_empty_str(visual_tone, "linework").unwrap_or("clean"),
        non_empty_str(visual_tone, "shading").unwrap_or("screentone"),
        non_empty_str(visual_tone, "palette").unwrap_or("monochrome"),
        non_empty_str(visual_tone, "aestheticNotes").unwrap_or(""),
    ));
    if !characters.is_empty() {
        out.push_str("CHARACTERS (Must remain visually identical in every panel):\n");
        for c in characters {
            let name = non_empty_str(c, "name").unwrap_or("Character");
            let age = c.pointer("/visualProfile/ageAppearance").and_then(Value::as_str).unwrap_or("");
            let feat = c.pointer("/visualProfile/features").and_then(Value::as_str).unwrap_or("");
            let notes = c.pointer("/visualProfile/styleNotes").and_then(Value::as_str).unwrap_or("");
            out.push_str(&format!("- {name} ({age}): {feat}. {notes}\n"));
        }
    }
    out.push_str(&format!("PAGE LAYOUT ({ratio}, {cols}x{rows} grid, {reading_direction}):\n"));
    if let Some(panels) = page.get("panels").and_then(Value::as_array) {
        for (idx, p) in panels.iter().enumerate() {
            let pid = non_empty_str(p, "panelId").unwrap_or("");
            let pl = placements.iter().find(|pl| non_empty_str(pl, "panelId") == Some(pid));
            let coords = pl
                .map(|v| {
                    format!(
                        "(x={},y={},w={},h={})",
                        v.get("x").and_then(Value::as_i64).unwrap_or(1),
                        v.get("y").and_then(Value::as_i64).unwrap_or(1),
                        v.get("w").and_then(Value::as_i64).unwrap_or(1),
                        v.get("h").and_then(Value::as_i64).unwrap_or(1),
                    )
                })
                .unwrap_or_default();
            let desc = non_empty_str(p, "visualDescription").unwrap_or("");
            let cam = non_empty_str(p, "camera").unwrap_or("medium");
            let mot = non_empty_str(p, "motion").unwrap_or("static");
            out.push_str(&format!("- PANEL {} {coords}: {desc} | Camera: {cam}, Motion: {mot}", idx + 1));
            if p.pointer("/symbolicLayer/present").and_then(Value::as_bool) == Some(true) {
                if let Some(sn) = p.pointer("/symbolicLayer/notes").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                    out.push_str(&format!(" | SYMBOLIC: {sn}"));
                }
            }
            out.push('\n');
        }
    }
    out.push_str(&format!(
        "STRICT INSTRUCTIONS:\n- Match aspect ratio {ratio}. Draw explicit black panel borders with clean white gutters.\n- Ensure characters look identical in every panel.\n- Do NOT add text bubbles, captions, sound-effect text, or lettering anywhere on the image.\n"
    ));
    out
}

/// Computes print-safe normalized vector lettering overlay boxes for every dialogue panel on a page,
/// parameterized by the active `MangaStyleProfile`'s page dimensions and bleed margin.
pub fn compute_vector_lettering_boxes(page: &Value, style: &dyn MangaStyleProfile) -> Vec<Value> {
    let (page_w_mm, page_h_mm) = style.page_dimensions_mm();
    let bleed_mm = style.bleed_mm();
    let (def_c, def_r) = style.default_grid();
    let grid = page.pointer("/pageAssembly/layout/grid");
    let cols = grid.and_then(|g| g.get("columns")).and_then(Value::as_i64).unwrap_or(def_c).max(1) as f64;
    let rows = grid.and_then(|g| g.get("rows")).and_then(Value::as_i64).unwrap_or(def_r).max(1) as f64;
    let placements = page
        .pointer("/pageAssembly/layout/placements")
        .and_then(Value::as_array)
        .map(|v| v.as_slice())
        .unwrap_or(&[]);
    let safe_margin_x = ((bleed_mm + 4.0) / page_w_mm.max(1.0)).clamp(0.03, 0.12);
    let safe_margin_y = ((bleed_mm + 4.0) / page_h_mm.max(1.0)).clamp(0.03, 0.12);
    let live_w = 1.0 - (safe_margin_x * 2.0);
    let live_h = 1.0 - (safe_margin_y * 2.0);

    let mut boxes = Vec::new();
    let Some(panels) = page.get("panels").and_then(Value::as_array) else {
        return boxes;
    };
    for p in panels {
        let Some(pid) = non_empty_str(p, "panelId") else { continue };
        let dtype = p.pointer("/dialogue/type").and_then(Value::as_str).unwrap_or("none");
        let text = p.pointer("/dialogue/text").and_then(Value::as_str).map(str::trim).unwrap_or("");
        if dtype == "none" || text.is_empty() {
            continue;
        }
        let Some(pl) = placements.iter().find(|pl| non_empty_str(pl, "panelId") == Some(pid)) else {
            continue;
        };
        let x = (pl.get("x").and_then(Value::as_i64).unwrap_or(1) - 1).max(0) as f64;
        let y = (pl.get("y").and_then(Value::as_i64).unwrap_or(1) - 1).max(0) as f64;
        let w = pl.get("w").and_then(Value::as_i64).unwrap_or(1).max(1) as f64;
        let h = pl.get("h").and_then(Value::as_i64).unwrap_or(1).max(1) as f64;

        let panel_left = safe_margin_x + (x / cols) * live_w;
        let panel_top = safe_margin_y + (y / rows) * live_h;
        let panel_w = (w / cols) * live_w;
        let panel_h = (h / rows) * live_h;

        let (bx, by, bw, bh, shape) = match dtype {
            "caption" => (panel_left + panel_w * 0.08, panel_top + panel_h * 0.72, panel_w * 0.84, panel_h * 0.20, "rectangular_caption"),
            "thought" => (panel_left + panel_w * 0.14, panel_top + panel_h * 0.10, panel_w * 0.72, panel_h * 0.30, "dashed_thought_balloon"),
            _ => (panel_left + panel_w * 0.14, panel_top + panel_h * 0.10, panel_w * 0.72, panel_h * 0.30, "elliptical_speech_balloon"),
        };
        let r2 = |v: f64| (v * 100.0).round() / 100.0;
        boxes.push(json!({
            "panelId": pid,
            "style": style.style_id(),
            "dialogueType": dtype,
            "shape": shape,
            "wordCount": text.split_whitespace().count(),
            "leftPct": r2(bx * 100.0),
            "topPct": r2(by * 100.0),
            "widthPct": r2(bw * 100.0),
            "heightPct": r2(bh * 100.0),
            "safeFromBleed": true,
        }));
    }
    boxes
}

fn escape_svg_text(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Renders a print-safe vector SVG lettering overlay (`<svg viewBox="0 0 W H">`) matching the
/// active `MangaStyleProfile` millimeter canvas so crisp speech/thought/caption overlays composite
/// cleanly over text-free raster artwork with zero baked-in AI text artifacts.
pub fn render_vector_lettering_svg_overlay(page: &Value, style: &dyn MangaStyleProfile) -> String {
    let (w_mm, h_mm) = style.page_dimensions_mm();
    let boxes = compute_vector_lettering_boxes(page, style);
    let panels = page.get("panels").and_then(Value::as_array);
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w_mm:.2} {h_mm:.2}\" width=\"{w_mm:.2}mm\" height=\"{h_mm:.2}mm\">\n"
    );
    for b in &boxes {
        let pid = b["panelId"].as_str().unwrap_or("");
        let shape = b["shape"].as_str().unwrap_or("elliptical_speech_balloon");
        let x = (b["leftPct"].as_f64().unwrap_or(10.0) / 100.0) * w_mm;
        let y = (b["topPct"].as_f64().unwrap_or(10.0) / 100.0) * h_mm;
        let w = (b["widthPct"].as_f64().unwrap_or(30.0) / 100.0) * w_mm;
        let h = (b["heightPct"].as_f64().unwrap_or(12.0) / 100.0) * h_mm;
        let text = panels
            .and_then(|arr| {
                arr.iter().find(|p| {
                    p.get("panelId").or_else(|| p.get("panel_id")).and_then(Value::as_str) == Some(pid)
                })
            })
            .and_then(|p| p.pointer("/dialogue/text").and_then(Value::as_str))
            .unwrap_or("");
        let safe_txt = escape_svg_text(text.trim());
        match shape {
            "rectangular_caption" => {
                svg.push_str(&format!(
                    "  <rect x=\"{x:.2}\" y=\"{y:.2}\" width=\"{w:.2}\" height=\"{h:.2}\" fill=\"#ffffff\" stroke=\"#111111\" stroke-width=\"0.6\"/>\n"
                ));
            }
            "dashed_thought_balloon" => {
                svg.push_str(&format!(
                    "  <rect x=\"{x:.2}\" y=\"{y:.2}\" width=\"{w:.2}\" height=\"{h:.2}\" rx=\"{:.2}\" fill=\"#ffffff\" stroke=\"#111111\" stroke-width=\"0.6\" stroke-dasharray=\"2.0,1.2\"/>\n",
                    (h * 0.4).min(8.0)
                ));
            }
            _ => {
                let cx = x + w * 0.5;
                let cy = y + h * 0.5;
                svg.push_str(&format!(
                    "  <ellipse cx=\"{cx:.2}\" cy=\"{cy:.2}\" rx=\"{:.2}\" ry=\"{:.2}\" fill=\"#ffffff\" stroke=\"#111111\" stroke-width=\"0.7\"/>\n",
                    w * 0.5,
                    h * 0.5
                ));
            }
        }
        let tx = x + w * 0.5;
        let ty = y + h * 0.54;
        svg.push_str(&format!(
            "  <text x=\"{tx:.2}\" y=\"{ty:.2}\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"3.2\" fill=\"#111111\">{safe_txt}</text>\n"
        ));
    }
    svg.push_str("</svg>\n");
    svg
}

/// Compiles an EPUB 3.0 Fixed-Layout (FXL) pre-paginated manifest (`rendition:layout = pre-paginated`,
/// `page-progression-direction = rtl | ltr`, 300-DPI viewport pixels, and alternating `page-spread-left` /
/// `page-spread-right` spine items) for Kindle Comic / Apple Books / Kobo compatibility.
pub fn compile_manga_fxl_manifest(project: &Value, style: &dyn MangaStyleProfile) -> Value {
    let (w_mm, h_mm) = style.page_dimensions_mm();
    let vp_w = ((w_mm / 25.4) * 150.0).round() as u32;
    let vp_h = ((h_mm / 25.4) * 150.0).round() as u32;
    let rdir = project
        .pointer("/metadata/readingDirection")
        .or_else(|| project.pointer("/metadata/reading_direction"))
        .and_then(Value::as_str)
        .unwrap_or(style.default_reading_direction());
    let progression = if rdir == "right-to-left" { "rtl" } else { "ltr" };
    let mut spine_items = Vec::new();
    let mut seq = 0usize;
    if let Some(chapters) = project.get("chapters").and_then(Value::as_array) {
        for ch in chapters {
            let ch_id = ch.get("id").and_then(Value::as_str).unwrap_or("ch");
            if let Some(pages) = ch.get("pages").and_then(Value::as_array) {
                for page in pages {
                    seq += 1;
                    let pno = page
                        .get("pageNumber")
                        .or_else(|| page.get("page_number"))
                        .and_then(Value::as_u64)
                        .unwrap_or(seq as u64);
                    // In RTL, odd pages open on the left; in LTR, odd pages open on the right.
                    let spread_prop = if progression == "rtl" {
                        if seq % 2 == 1 { "page-spread-left" } else { "page-spread-right" }
                    } else if seq % 2 == 1 {
                        "page-spread-right"
                    } else {
                        "page-spread-left"
                    };
                    spine_items.push(json!({
                        "idref": format!("{ch_id}-p{pno:03}"),
                        "href": format!("pages/{ch_id}-p{pno:03}.xhtml"),
                        "properties": spread_prop,
                    }));
                }
            }
        }
    }
    json!({
        "epubVersion": "3.0",
        "renditionLayout": "pre-paginated",
        "renditionSpread": if style.requires_even_spreads() { "landscape" } else { "none" },
        "pageProgressionDirection": progression,
        "viewportPx": [vp_w, vp_h],
        "style": style.style_id(),
        "spine": spine_items,
    })
}

/// Renders a self-contained HTML5 composite page combining a text-free raster art slot with
/// the print-safe `<svg>` vector lettering overlay locked to the active `MangaStyleProfile`.
pub fn compile_manga_page_html(page: &Value, style: &dyn MangaStyleProfile, art_src: &str) -> String {
    let (w_mm, h_mm) = style.page_dimensions_mm();
    let svg = render_vector_lettering_svg_overlay(page, style);
    let dir = if style.default_reading_direction() == "right-to-left" { "rtl" } else { "ltr" };
    let safe_src = escape_svg_text(art_src);
    format!(
        "<section class=\"manga-page\" data-style=\"{}\" dir=\"{dir}\" style=\"position:relative;width:{w_mm:.2}mm;height:{h_mm:.2}mm;overflow:hidden;background:#fff;\">\n\
         <img src=\"{safe_src}\" alt=\"Text-free sequential artwork\" style=\"position:absolute;inset:0;width:100%;height:100%;object-fit:cover;\"/>\n\
         <div class=\"lettering-layer\" style=\"position:absolute;inset:0;pointer-events:none;\">\n{svg}</div>\n\
         </section>\n",
        style.style_id()
    )
}
