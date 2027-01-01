// [LAYER: PLUMBING]
//! Pure stateless Markdown-Script-to-`MangaProject` ingestor (`ingest_markdown_to_manga_project`).
//! Converts a human/LLM-authored Markdown storyboard script (`# Title`, `> Assertion:`, `## Chapter`,
//! `### Page N (intent)`, `- Panel: ... | Spoken: ...`) into a schema-valid `MangaProject` JSON
//! with automatic non-overlapping 2D grid placements and style-exact RTL/LTR `readingOrder`. Zero I/O.

use crate::plumbing::manga_compiler::style_factory::MangaStyleFactory;
use serde_json::{json, Value};

/// Converts a structured Markdown comic/manga script into a validated `MangaProject` JSON
/// with auto-computed non-overlapping 2D grid placements and canonical RTL/LTR reading order.
pub fn ingest_markdown_to_manga_project(script: &str, explicit_style: Option<&str>) -> Value {
    let style = MangaStyleFactory::resolve(explicit_style, &json!({}));
    let (cols, rows) = style.default_grid();
    let rdir = style.default_reading_direction();
    let is_rtl = rdir == "right-to-left";
    let bleed = if style.requires_print_bleed() {
        if (style.bleed_mm() - 3.175).abs() < 0.05 { "3.175mm" } else { "3mm" }
    } else {
        "none"
    };

    let mut title = "Untitled Project".to_string();
    let mut assertion_claim = "Visual sequencing drives meaning beyond exposition.".to_string();
    let mut characters: Vec<Value> = Vec::new();
    let mut chapters: Vec<Value> = Vec::new();

    struct PageBuf {
        number: u64,
        intent: String,
        panels: Vec<Value>,
    }
    struct ChapBuf {
        id: String,
        title: String,
        pages: Vec<PageBuf>,
    }

    let mut ch_bufs: Vec<ChapBuf> = Vec::new();

    for raw in script.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(h1) = line.strip_prefix("# ") {
            title = h1.trim().to_string();
        } else if let Some(claim) = line.strip_prefix("> Assertion:").or_else(|| line.strip_prefix("> assertion:")) {
            assertion_claim = claim.trim().to_string();
        } else if let Some(ch_def) = line.strip_prefix("> Character:").or_else(|| line.strip_prefix("> character:")) {
            let (name, feat) = ch_def.split_once(':').unwrap_or((ch_def, "Distinctive silhouette"));
            let idx = characters.len() + 1;
            characters.push(json!({
                "id": format!("char-{idx:02}"),
                "name": name.trim(),
                "role": if idx == 1 { "protagonist" } else { "observer" },
                "visualProfile": {
                    "ageAppearance": "20s",
                    "features": feat.trim(),
                    "styleNotes": "Consistent silhouette across panels",
                }
            }));
        } else if let Some(h2) = line.strip_prefix("## ") {
            let idx = ch_bufs.len() + 1;
            ch_bufs.push(ChapBuf {
                id: format!("chap-{idx:02}"),
                title: h2.trim().to_string(),
                pages: Vec::new(),
            });
        } else if let Some(h3) = line.strip_prefix("### ") {
            if ch_bufs.is_empty() {
                ch_bufs.push(ChapBuf { id: "chap-01".to_string(), title: "Chapter 1".to_string(), pages: Vec::new() });
            }
            let cur_ch = ch_bufs.last_mut().unwrap();
            let pno = (cur_ch.pages.len() + 1) as u64;
            let intent = h3
                .split_once('(')
                .and_then(|(_, rhs)| rhs.strip_suffix(')'))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("establish")
                .to_string();
            cur_ch.pages.push(PageBuf { number: pno, intent, panels: Vec::new() });
        } else if let Some(item) = line.strip_prefix("- ") {
            if ch_bufs.is_empty() {
                ch_bufs.push(ChapBuf { id: "chap-01".to_string(), title: "Chapter 1".to_string(), pages: Vec::new() });
            }
            let cur_ch = ch_bufs.last_mut().unwrap();
            if cur_ch.pages.is_empty() {
                cur_ch.pages.push(PageBuf { number: 1, intent: "establish".to_string(), panels: Vec::new() });
            }
            let cur_pg = cur_ch.pages.last_mut().unwrap();
            let p_idx = cur_pg.panels.len() + 1;
            let pid = format!("p{}-{p_idx}", cur_pg.number);

            // Split optional dialogue tail `| Spoken: ...` / `| Thought: ...` / `| Caption: ...`
            let (desc_part, dlg_type, dlg_text) = if let Some((lhs, rhs)) = item.split_once('|') {
                let r = rhs.trim();
                if let Some(t) = r.strip_prefix("Spoken:").or_else(|| r.strip_prefix("spoken:")) {
                    (lhs.trim(), "spoken", t.trim())
                } else if let Some(t) = r.strip_prefix("Thought:").or_else(|| r.strip_prefix("thought:")) {
                    (lhs.trim(), "thought", t.trim())
                } else if let Some(t) = r.strip_prefix("Caption:").or_else(|| r.strip_prefix("caption:")) {
                    (lhs.trim(), "caption", t.trim())
                } else {
                    (item, "none", "")
                }
            } else {
                (item, "none", "")
            };
            let clean_desc = desc_part
                .split_once(':')
                .map(|(_, rhs)| rhs.trim())
                .unwrap_or(desc_part);
            let cam = match p_idx % 3 {
                1 => "wide",
                2 => "medium",
                _ => "close-up",
            };
            let mot = if p_idx % 2 == 0 { "implied" } else { "static" };
            cur_pg.panels.push(json!({
                "panelId": pid,
                "panelType": if dlg_type == "none" { "environmental" } else { "action" },
                "visualDescription": clean_desc,
                "camera": cam,
                "focus": if dlg_type == "none" { "environment" } else { "character" },
                "motion": mot,
                "dialogue": { "type": dlg_type, "text": dlg_text, "tone": "neutral" },
                "symbolicLayer": { "present": false, "notes": "" },
            }));
        }
    }

    for ch in ch_bufs {
        let mut pages_json = Vec::new();
        for pg in ch.pages {
            let n = pg.panels.len().max(1) as i64;
            let eff_rows = rows.max((n + cols - 1) / cols);
            let mut placements = Vec::new();
            let mut reading_order = Vec::new();
            for (idx, p) in pg.panels.iter().enumerate() {
                let pid = p["panelId"].as_str().unwrap_or("p1").to_string();
                let i = idx as i64;
                let row_y = (i / cols) + 1;
                let col_slot = i % cols;
                // In RTL, fill right-to-left so readingOrder matches 2D visual eye-scan!
                let col_x = if is_rtl { cols - col_slot } else { col_slot + 1 };
                let is_last_lone = (idx + 1 == pg.panels.len()) && (col_slot == 0) && cols > 1;
                let (px, pw) = if is_last_lone { (1, cols) } else { (col_x, 1) };
                placements.push(json!({ "panelId": pid, "x": px, "y": row_y, "w": pw, "h": 1 }));
                reading_order.push(json!(pid));
            }
            let page_type = if pg.panels.len() == 1 { "single-panel" } else { "composite" };
            pages_json.push(json!({
                "pageNumber": pg.number,
                "pageType": page_type,
                "pageIntent": pg.intent,
                "panels": pg.panels,
                "pageAssembly": {
                    "mode": "merge",
                    "canvas": { "aspectRatio": style.style_id(), "bleed": bleed },
                    "readingOrder": reading_order,
                    "layout": {
                        "grid": { "columns": cols, "rows": eff_rows, "flow": format!("{rdir}, top-to-bottom") },
                        "placements": placements,
                    }
                }
            }));
        }
        chapters.push(json!({
            "id": ch.id,
            "title": ch.title,
            "chapterAssertion": {
                "claim": format!("{} advances the central thesis.", ch.title),
                "relationshipToMainAssertion": "Advances core claim"
            },
            "pages": pages_json,
        }));
    }

    json!({
        "metadata": {
            "title": title,
            "series": null,
            "volume": "Vol. 1",
            "author": "Author",
            "format": style.style_id(),
            "genre": [style.style_id()],
            "readingDirection": rdir,
            "visualTone": {
                "linework": "clean",
                "shading": "screentone",
                "palette": "monochrome",
                "aestheticNotes": style.visual_guide(),
            },
            "notes": "Compiled from structured Markdown script."
        },
        "assertion": { "claim": assertion_claim, "scope": "Sequential narrative scope" },
        "characters": characters,
        "chapters": chapters,
        "activeChapterId": chapters.first().and_then(|c| c.get("id")).cloned().unwrap_or_else(|| json!("chap-01")),
        "activePageNumber": 1
    })
}
