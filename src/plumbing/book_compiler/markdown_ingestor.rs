// [LAYER: PLUMBING]
//! Pure stateless Markdown-to-`WorkbookRegistry` ingestor (`ingest_markdown_to_workbook_registry`).
//! Converts any structured Markdown manuscript (`# Title`, `## Chapter`, `### Section`,
//! `#### Subsection`, `> Exercise: ...`) into a normalized, ID-linked `WorkbookRegistry` JSON
//! ready for `audit_workbook_registry_for_genre` and `compile_book_blueprint`. Zero I/O.

use crate::plumbing::book_compiler::profile_factory::{BookGenreFactory, BookGenreProfile};
use serde_json::{json, Map, Value};

/// Converts a structured Markdown manuscript into a normalized `WorkbookRegistry` JSON.
pub fn ingest_markdown_to_workbook_registry(markdown: &str, explicit_genre: Option<&str>) -> Value {
    let mut title = "Untitled Workbook".to_string();
    let mut subtitle = String::new();
    let mut preface_lines: Vec<String> = Vec::new();
    let mut chapter_order: Vec<Value> = Vec::new();
    let mut chapters = Map::new();
    let mut sections = Map::new();
    let mut subsections = Map::new();
    let mut exercises = Map::new();

    let mut cur_ch_id: Option<String> = None;
    let mut cur_sec_id: Option<String> = None;
    let mut cur_sub_id: Option<String> = None;
    let mut ch_idx = 0usize;
    let mut sec_idx = 0usize;
    let mut sub_idx = 0usize;
    let mut ex_idx = 0usize;

    let ensure_chapter = |ch_idx: &mut usize,
                          cur_ch_id: &mut Option<String>,
                          chapter_order: &mut Vec<Value>,
                          chapters: &mut Map<String, Value>,
                          ch_title: &str| {
        *ch_idx += 1;
        let id = format!("ch_{:02}", *ch_idx);
        chapter_order.push(json!(id));
        chapters.insert(
            id.clone(),
            json!({
                "chapter_id": id,
                "chapter_number": *ch_idx,
                "title": ch_title,
                "chapter_objectives": [format!("Master the core principles of {ch_title}")],
                "section_order": [],
                "chapter_exercise_ids": [],
                "review_question_ids": [],
                "status": "draft",
            }),
        );
        *cur_ch_id = Some(id);
    };

    let ensure_section = |sec_idx: &mut usize,
                          ch_idx: usize,
                          cur_ch_id: &str,
                          cur_sec_id: &mut Option<String>,
                          chapters: &mut Map<String, Value>,
                          sections: &mut Map<String, Value>,
                          sec_title: &str| {
        *sec_idx += 1;
        let id = format!("sec_{ch_idx:02}_{:02}", *sec_idx);
        if let Some(arr) = chapters
            .get_mut(cur_ch_id)
            .and_then(|c| c.get_mut("section_order"))
            .and_then(Value::as_array_mut)
        {
            arr.push(json!(id));
        }
        sections.insert(
            id.clone(),
            json!({
                "section_id": id,
                "chapter_id": cur_ch_id,
                "section_number": format!("{ch_idx}.{}", *sec_idx),
                "title": sec_title,
                "subsection_order": [],
                "summary": format!("Synthesis of {sec_title}."),
            }),
        );
        *cur_sec_id = Some(id);
    };

    let ensure_subsection = |sub_idx: &mut usize,
                             ch_idx: usize,
                             sec_idx: usize,
                             cur_sec_id: &str,
                             cur_sub_id: &mut Option<String>,
                             sections: &mut Map<String, Value>,
                             subsections: &mut Map<String, Value>,
                             sub_title: &str| {
        *sub_idx += 1;
        let id = format!("sub_{ch_idx:02}_{sec_idx:02}_{:02}", *sub_idx);
        if let Some(arr) = sections
            .get_mut(cur_sec_id)
            .and_then(|s| s.get_mut("subsection_order"))
            .and_then(Value::as_array_mut)
        {
            arr.push(json!(id));
        }
        subsections.insert(
            id.clone(),
            json!({
                "subsection_id": id,
                "section_id": cur_sec_id,
                "subsection_number": format!("{ch_idx}.{sec_idx}.{}", *sub_idx),
                "title": sub_title,
                "summary": format!("Core explanation for {sub_title}."),
                "pages": [{ "page_id": format!("{id}_p1"), "content": "" }],
                "exercise_ids": [],
            }),
        );
        *cur_sub_id = Some(id);
    };

    for raw_line in markdown.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(h1) = line.strip_prefix("# ") {
            if title == "Untitled Workbook" {
                title = h1.trim().to_string();
            } else {
                sec_idx = 0;
                sub_idx = 0;
                cur_sec_id = None;
                cur_sub_id = None;
                ensure_chapter(&mut ch_idx, &mut cur_ch_id, &mut chapter_order, &mut chapters, h1.trim());
            }
        } else if let Some(h2) = line.strip_prefix("## ") {
            sec_idx = 0;
            sub_idx = 0;
            cur_sec_id = None;
            cur_sub_id = None;
            ensure_chapter(&mut ch_idx, &mut cur_ch_id, &mut chapter_order, &mut chapters, h2.trim());
        } else if let Some(h3) = line.strip_prefix("### ") {
            if cur_ch_id.is_none() {
                ensure_chapter(&mut ch_idx, &mut cur_ch_id, &mut chapter_order, &mut chapters, "Introduction");
            }
            sub_idx = 0;
            cur_sub_id = None;
            let cid = cur_ch_id.clone().unwrap();
            ensure_section(&mut sec_idx, ch_idx, &cid, &mut cur_sec_id, &mut chapters, &mut sections, h3.trim());
        } else if let Some(h4) = line.strip_prefix("#### ") {
            if cur_ch_id.is_none() {
                ensure_chapter(&mut ch_idx, &mut cur_ch_id, &mut chapter_order, &mut chapters, "Introduction");
            }
            if cur_sec_id.is_none() {
                let cid = cur_ch_id.clone().unwrap();
                ensure_section(&mut sec_idx, ch_idx, &cid, &mut cur_sec_id, &mut chapters, &mut sections, "Overview");
            }
            let sid = cur_sec_id.clone().unwrap();
            ensure_subsection(&mut sub_idx, ch_idx, sec_idx, &sid, &mut cur_sub_id, &mut sections, &mut subsections, h4.trim());
        } else if let Some(ex_prompt) = line.strip_prefix("> Exercise:").or_else(|| line.strip_prefix("> exercise:")) {
            if let Some(ref sub_id) = cur_sub_id {
                ex_idx += 1;
                let eid = format!("ex_{ex_idx:03}");
                exercises.insert(
                    eid.clone(),
                    json!({
                        "exercise_id": eid,
                        "type": "short_answer",
                        "prompt": ex_prompt.trim(),
                        "epistemic_intent": "application",
                    }),
                );
                if let Some(arr) = subsections
                    .get_mut(sub_id)
                    .and_then(|s| s.get_mut("exercise_ids"))
                    .and_then(Value::as_array_mut)
                {
                    arr.push(json!(eid));
                }
            }
        } else if cur_ch_id.is_none() {
            if subtitle.is_empty() && line.starts_with('*') && line.ends_with('*') && line.len() > 2 {
                subtitle = line.trim_matches('*').trim().to_string();
            } else {
                preface_lines.push(line.to_string());
            }
        } else {
            if cur_sec_id.is_none() {
                let cid = cur_ch_id.clone().unwrap();
                ensure_section(&mut sec_idx, ch_idx, &cid, &mut cur_sec_id, &mut chapters, &mut sections, "Overview");
            }
            if cur_sub_id.is_none() {
                let sid = cur_sec_id.clone().unwrap();
                ensure_subsection(&mut sub_idx, ch_idx, sec_idx, &sid, &mut cur_sub_id, &mut sections, &mut subsections, "Core Concepts");
            }
            if let Some(ref sub_id) = cur_sub_id {
                if let Some(content) = subsections
                    .get_mut(sub_id)
                    .and_then(|s| s.pointer_mut("/pages/0/content"))
                {
                    let prev = content.as_str().unwrap_or("");
                    let next = if prev.is_empty() {
                        line.to_string()
                    } else {
                        format!("{prev}\n\n{line}")
                    };
                    *content = Value::String(next);
                }
            }
        }
    }

    let draft = json!({
        "manifest": {
            "workbook_id": title.to_ascii_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect::<String>(),
            "title": title,
            "subtitle": if subtitle.is_empty() { "Compiled Edition".to_string() } else { subtitle },
            "edition": "1st Edition",
            "year": 2026,
            "author": { "name": "Author", "status": "real" },
            "institution": { "name": "Press", "status": "independent" },
            "epistemic_status": {
                "field_type": explicit_genre.unwrap_or("General"),
                "authority_basis": "Authored Manuscript",
                "disclaimer": "Compiled from structured Markdown source."
            },
            "front_matter": {
                "preface": if preface_lines.is_empty() { "Preface pending.".to_string() } else { preface_lines.join("\n\n") },
                "learning_objectives": ["Complete all chapters sequentially."],
                "usage_instructions": "Follow chapters and exercises in order."
            },
            "chapter_order": chapter_order,
            "glossary_ids": [],
            "reference_ids": []
        },
        "chapters": chapters,
        "sections": sections,
        "subsections": subsections,
        "exercises": exercises,
        "review_questions": {},
        "glossary": {},
        "references": {}
    });

    let resolved = BookGenreFactory::resolve(explicit_genre, &draft);
    let mut out = draft;
    if let Some(m) = out.get_mut("manifest").and_then(Value::as_object_mut) {
        m.insert("genre".to_string(), json!(resolved.genre_id()));
    }
    out
}
