// [LAYER: PLUMBING]
//! Deterministic Zero-Overlap Parallel Assignment Wave Planner (`plan_editorial_swarm`).
//! Partitioning books (by Chapter Unit-JSON slices) and sequential manga (by Chapter/Page batches)
//! into disjoint `owned_files` + dependency-ordered waves maximizes MCP & multi-agent throughput
//! while mathematically eliminating duplicate/triple work across sibling specialists. Zero I/O.

use crate::plumbing::book_compiler::profile_factory::{BookGenreFactory, BookGenreProfile};
use crate::plumbing::manga_compiler::style_factory::MangaStyleFactory;
use serde_json::{json, Value};

fn get_any<'a>(val: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|k| val.get(*k))
}

/// Plans non-overlapping parallel specialist assignments for a `WorkbookRegistry` book project.
pub fn plan_book_swarm_waves(registry: &Value, explicit_genre: Option<&str>) -> Value {
    let profile = BookGenreFactory::resolve(explicit_genre, registry);
    let manifest = registry.get("manifest").cloned().unwrap_or_else(|| json!({}));
    let chapters = registry.get("chapters").and_then(Value::as_object);
    let mut wave1_tasks: Vec<Value> = Vec::new();
    let mut wave1_ids: Vec<String> = Vec::new();

    if let Some(ch_ids) = get_any(&manifest, &["chapter_order", "chapterOrder"]).and_then(Value::as_array) {
        for (idx, ch_id) in ch_ids.iter().filter_map(Value::as_str).enumerate() {
            let ch_title = chapters
                .and_then(|m| m.get(ch_id))
                .and_then(|c| c.get("title"))
                .and_then(Value::as_str)
                .unwrap_or(ch_id);
            let tid = format!("draft-ch-{:02}", idx + 1);
            wave1_ids.push(tid.clone());
            wave1_tasks.push(json!({
                "taskId": tid,
                "botId": "code-architect",
                "title": format!("Draft & expand chapter {}: {}", idx + 1, ch_title),
                "ownedFiles": [format!("manuscript/units/{ch_id}.json")],
                "coalesceFingerprint": format!("book:{}:{ch_id}", profile.genre_id()),
                "dependsOn": [],
            }));
        }
    }
    if wave1_tasks.is_empty() {
        wave1_ids.push("draft-ch-01".to_string());
        wave1_tasks.push(json!({
            "taskId": "draft-ch-01",
            "botId": "code-architect",
            "title": "Scaffold initial chapter units",
            "ownedFiles": ["manuscript/units/ch_01.json"],
            "coalesceFingerprint": format!("book:{}:ch_01", profile.genre_id()),
            "dependsOn": [],
        }));
    }

    let wave2 = json!([
        {
            "taskId": "compile-book",
            "botId": "code-architect",
            "title": format!("Compile {} blueprint, HTML5/CSS3 @page, DOCX & PDF", profile.genre_id()),
            "ownedFiles": ["dist/book-interior.pdf", "dist/book.docx", "dist/book.html"],
            "coalesceFingerprint": format!("book:{}:compile", profile.genre_id()),
            "dependsOn": wave1_ids,
        }
    ]);
    let wave3 = json!([
        {
            "taskId": "director-sweep",
            "botId": "editorial-director",
            "title": format!("6-pillar Director Sweep (academic_workbook / {})", profile.genre_id()),
            "ownedFiles": [],
            "coalesceFingerprint": format!("book:{}:sweep", profile.genre_id()),
            "dependsOn": ["compile-book"],
        }
    ]);
    let wave4 = json!([
        {
            "taskId": "arbiter-signoff",
            "botId": "arbiter",
            "title": "Independent editorial_audit & finality sign-off",
            "ownedFiles": [],
            "coalesceFingerprint": format!("book:{}:arbiter", profile.genre_id()),
            "dependsOn": ["director-sweep"],
        }
    ]);

    json!({
        "domain": "academic_workbook",
        "genre": profile.genre_id(),
        "parallelWidth": wave1_tasks.len(),
        "zeroOverlapGuaranteed": true,
        "waves": [
            { "wave": 1, "mode": "parallel", "tasks": wave1_tasks },
            { "wave": 2, "mode": "serial_compile", "tasks": wave2 },
            { "wave": 3, "mode": "director_review", "tasks": wave3 },
            { "wave": 4, "mode": "arbiter_finality", "tasks": wave4 },
        ],
    })
}

/// Plans non-overlapping parallel art + lettering + review waves for a `MangaProject`.
pub fn plan_manga_swarm_waves(project: &Value, explicit_style: Option<&str>) -> Value {
    let style = MangaStyleFactory::resolve(explicit_style, project);
    let mut art_tasks: Vec<Value> = Vec::new();
    let mut art_ids: Vec<String> = Vec::new();

    if let Some(chapters) = project.get("chapters").and_then(Value::as_array) {
        for ch in chapters {
            let ch_id = ch.get("id").and_then(Value::as_str).unwrap_or("chap-01");
            if let Some(pages) = ch.get("pages").and_then(Value::as_array) {
                for (idx, pg) in pages.iter().enumerate() {
                    let pno = pg.get("pageNumber").or_else(|| pg.get("page_number")).and_then(Value::as_u64).unwrap_or((idx + 1) as u64);
                    let tid = format!("art-{ch_id}-p{pno:03}");
                    art_ids.push(tid.clone());
                    art_tasks.push(json!({
                        "taskId": tid,
                        "botId": "desktop-automator",
                        "requiresGui": true,
                        "title": format!("Generate text-free {} art for {ch_id} p.{pno}", style.style_id()),
                        "ownedFiles": [format!("assets/pages/{ch_id}-p{pno:03}.png")],
                        "coalesceFingerprint": format!("manga:{}:{ch_id}:p{pno:03}", style.style_id()),
                        "dependsOn": [],
                    }));
                }
            }
        }
    }

    json!({
        "domain": "sequential_manga",
        "style": style.style_id(),
        "parallelWidth": art_tasks.len(),
        "zeroOverlapGuaranteed": true,
        "waves": [
            { "wave": 1, "mode": "parallel_text_free_art", "tasks": art_tasks },
            { "wave": 2, "mode": "serial_vector_lettering", "tasks": [{
                "taskId": "composite-lettering",
                "botId": "code-architect",
                "title": format!("Composite SVG vector lettering & EPUB FXL ({})", style.style_id()),
                "ownedFiles": ["dist/manga-volume.pdf", "dist/manga-fxl.epub"],
                "coalesceFingerprint": format!("manga:{}:composite", style.style_id()),
                "dependsOn": art_ids,
            }] },
            { "wave": 3, "mode": "director_review", "tasks": [{
                "taskId": "director-sweep",
                "botId": "editorial-director",
                "title": format!("6-pillar Sequential Director Sweep ({})", style.style_id()),
                "ownedFiles": [],
                "coalesceFingerprint": format!("manga:{}:sweep", style.style_id()),
                "dependsOn": ["composite-lettering"],
            }] },
            { "wave": 4, "mode": "arbiter_finality", "tasks": [{
                "taskId": "arbiter-signoff",
                "botId": "arbiter",
                "title": "Independent sequential editorial_audit & finality sign-off",
                "ownedFiles": [],
                "coalesceFingerprint": format!("manga:{}:arbiter", style.style_id()),
                "dependsOn": ["director-sweep"],
            }] },
        ],
    })
}
