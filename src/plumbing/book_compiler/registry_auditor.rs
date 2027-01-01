// [LAYER: PLUMBING]
//! Genre-parameterized `WorkbookRegistry` auditor enforcing 4-level referential integrity,
//! duplicate/orphan/cross-parent checks, and genre-exact prose pacing & assessment contracts.

use crate::plumbing::book_compiler::profile_factory::{BookGenreFactory, BookGenreProfile};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

fn non_empty_str<'a>(val: &'a Value, key: &str) -> Option<&'a str> {
    val.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn get_any<'a>(val: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|k| val.get(*k))
}

/// Backward-compatible entrypoint resolving genre automatically from `manifest`.
pub fn audit_workbook_registry(val: &Value) -> Value {
    audit_workbook_registry_for_genre(val, None)
}

struct WorkbookTables<'a> {
    chapters: Option<&'a serde_json::Map<String, Value>>,
    sections: Option<&'a serde_json::Map<String, Value>>,
    subsections: Option<&'a serde_json::Map<String, Value>>,
    exercises: Option<&'a serde_json::Map<String, Value>>,
    review_questions: Option<&'a serde_json::Map<String, Value>>,
    glossary: Option<&'a serde_json::Map<String, Value>>,
    references: Option<&'a serde_json::Map<String, Value>>,
}

#[derive(Default)]
struct WorkbookAuditAcc {
    findings: Vec<String>,
    critique: Vec<String>,
    score: i32,
    seen_ch: BTreeSet<String>,
    seen_sec: BTreeSet<String>,
    seen_sub: BTreeSet<String>,
    seen_ex: BTreeSet<String>,
    seen_rq: BTreeSet<String>,
    seen_gl: BTreeSet<String>,
    seen_ref: BTreeSet<String>,
    page_count: usize,
    empty_page_count: usize,
    thin_page_count: usize,
    bloated_page_count: usize,
    total_words: usize,
    missing_epistemic_intent: usize,
    parent_mismatches: usize,
    intent_dist: BTreeMap<String, usize>,
}

fn audit_workbook_manifest<'a>(
    manifest: &'a Value,
    profile: &dyn BookGenreProfile,
    acc: &mut WorkbookAuditAcc,
) -> (&'a str, bool) {
    let title = non_empty_str(manifest, "title").unwrap_or("");
    if title.is_empty() || title.eq_ignore_ascii_case("Untitled Workbook") {
        acc.findings.push("Manifest 'title' is missing or still set to 'Untitled Workbook'".to_string());
        acc.score -= 15;
    }
    let mut epistemic_ok = true;
    if profile.requires_epistemic_status() {
        if let Some(ep) = get_any(manifest, &["epistemic_status", "epistemicStatus"]).filter(|v| v.is_object()) {
            if non_empty_str(ep, "field_type").is_none() || non_empty_str(ep, "authority_basis").is_none() {
                epistemic_ok = false;
                acc.critique.push("[P1 POLISH · Epistemic] Populate epistemic_status.field_type and authority_basis".to_string());
                acc.score -= 6;
            }
            if non_empty_str(ep, "disclaimer").is_none() {
                acc.critique.push("[P2 ELEVATION · Epistemic] Add epistemic_status.disclaimer for title-page authority disclosure".to_string());
                acc.score -= 3;
            }
        } else {
            epistemic_ok = false;
            acc.findings.push(format!("Manifest missing 'epistemic_status' contract required for genre '{}'", profile.genre_id()));
            acc.score -= 10;
        }
    }
    if let Some(fm) = get_any(manifest, &["front_matter", "frontMatter"]).filter(|v| v.is_object()) {
        if non_empty_str(fm, "preface").is_none() {
            acc.critique.push("[P1 POLISH · Front Matter] Preface is empty".to_string());
            acc.score -= 6;
        }
        let obj_len = fm.get("learning_objectives").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
        if profile.requires_exercises() && obj_len == 0 {
            acc.critique.push("[P1 POLISH · Front Matter] Add measurable front_matter.learning_objectives".to_string());
            acc.score -= 5;
        }
    } else {
        acc.findings.push("Manifest missing 'front_matter' section".to_string());
        acc.score -= 10;
    }
    (title, epistemic_ok)
}

fn record_exercise_refs(
    ids: &[Value],
    dangling_prefix: &str,
    owner_id: &str,
    exercises: Option<&serde_json::Map<String, Value>>,
    acc: &mut WorkbookAuditAcc,
) {
    for ex_id in ids.iter().filter_map(Value::as_str) {
        acc.seen_ex.insert(ex_id.to_string());
        match exercises.and_then(|m| m.get(ex_id)) {
            Some(ex) => match non_empty_str(ex, "epistemic_intent") {
                Some(intent) => *acc.intent_dist.entry(intent.to_ascii_lowercase()).or_insert(0) += 1,
                None => acc.missing_epistemic_intent += 1,
            },
            None => {
                acc.findings.push(format!("Dangling {dangling_prefix} '{ex_id}' in {owner_id}"));
                acc.score -= 8;
            }
        }
    }
}

fn audit_workbook_subsection(
    sec_id: &str,
    sub_id: &str,
    tables: &WorkbookTables<'_>,
    thin_words: usize,
    bloated_words: usize,
    acc: &mut WorkbookAuditAcc,
) {
    if !acc.seen_sub.insert(sub_id.to_string()) {
        acc.findings.push(format!("Duplicate subsection_id '{sub_id}' in section '{sec_id}'"));
        acc.score -= 8;
        return;
    }
    let Some(sub) = tables.subsections.and_then(|m| m.get(sub_id)) else {
        acc.findings.push(format!("Dangling subsection_id '{sub_id}' in section '{sec_id}'"));
        acc.score -= 10;
        return;
    };
    if let Some(declared_sec) = non_empty_str(sub, "section_id") {
        if declared_sec != sec_id {
            acc.parent_mismatches += 1;
            acc.findings.push(format!("Subsection '{sub_id}' declares section_id='{declared_sec}' but is mounted under '{sec_id}'"));
            acc.score -= 8;
        }
    }
    if non_empty_str(sub, "summary").is_none() {
        acc.critique.push(format!("[P1 POLISH · Intent] Subsection '{sub_id}' missing summary/page intent brief"));
        acc.score -= 3;
    }
    if let Some(pages) = sub.get("pages").and_then(Value::as_array) {
        if pages.is_empty() {
            acc.findings.push(format!("Subsection '{sub_id}' has 0 pages"));
            acc.score -= 8;
        }
        for page in pages {
            acc.page_count += 1;
            match non_empty_str(page, "content") {
                None => acc.empty_page_count += 1,
                Some(txt) => {
                    let wc = txt.split_whitespace().count();
                    acc.total_words += wc;
                    if wc < thin_words {
                        acc.thin_page_count += 1;
                    } else if wc > bloated_words {
                        acc.bloated_page_count += 1;
                    }
                }
            }
        }
    } else {
        acc.findings.push(format!("Subsection '{sub_id}' missing 'pages' array"));
        acc.score -= 8;
    }
    if let Some(ex_ids) = get_any(sub, &["exercise_ids", "exerciseIds"]).and_then(Value::as_array) {
        record_exercise_refs(ex_ids, "exercise_id", &format!("subsection '{sub_id}'"), tables.exercises, acc);
    }
}

fn audit_workbook_chapter(
    ch_id: &str,
    tables: &WorkbookTables<'_>,
    thin_words: usize,
    bloated_words: usize,
    acc: &mut WorkbookAuditAcc,
) {
    if !acc.seen_ch.insert(ch_id.to_string()) {
        acc.findings.push(format!("Duplicate chapter_id '{ch_id}' in manifest.chapter_order"));
        acc.score -= 10;
        return;
    }
    let Some(ch) = tables.chapters.and_then(|m| m.get(ch_id)) else {
        acc.findings.push(format!("Dangling chapter_id '{ch_id}' in manifest.chapter_order"));
        acc.score -= 12;
        return;
    };
    if let Some(sec_ids) = get_any(ch, &["section_order", "sectionOrder"]).and_then(Value::as_array) {
        for sec_id in sec_ids.iter().filter_map(Value::as_str) {
            if !acc.seen_sec.insert(sec_id.to_string()) {
                acc.findings.push(format!("Duplicate section_id '{sec_id}' in chapter '{ch_id}'"));
                acc.score -= 8;
                continue;
            }
            let Some(sec) = tables.sections.and_then(|m| m.get(sec_id)) else {
                acc.findings.push(format!("Dangling section_id '{sec_id}' in chapter '{ch_id}'"));
                acc.score -= 10;
                continue;
            };
            if let Some(declared_ch) = non_empty_str(sec, "chapter_id") {
                if declared_ch != ch_id {
                    acc.parent_mismatches += 1;
                    acc.findings.push(format!("Section '{sec_id}' declares chapter_id='{declared_ch}' but is mounted under '{ch_id}'"));
                    acc.score -= 8;
                }
            }
            if let Some(sub_ids) = get_any(sec, &["subsection_order", "subsectionOrder"]).and_then(Value::as_array) {
                for sub_id in sub_ids.iter().filter_map(Value::as_str) {
                    audit_workbook_subsection(sec_id, sub_id, tables, thin_words, bloated_words, acc);
                }
            }
        }
    }
    if let Some(ch_ex) = ch.get("chapter_exercise_ids").and_then(Value::as_array) {
        record_exercise_refs(ch_ex, "chapter_exercise_id", &format!("chapter '{ch_id}'"), tables.exercises, acc);
    }
    if let Some(rqs) = ch.get("review_question_ids").and_then(Value::as_array) {
        for rq_id in rqs.iter().filter_map(Value::as_str) {
            acc.seen_rq.insert(rq_id.to_string());
            match tables.review_questions.and_then(|m| m.get(rq_id)) {
                Some(rq) => {
                    if let Some(declared_ch) = non_empty_str(rq, "chapter_id") {
                        if declared_ch != ch_id {
                            acc.parent_mismatches += 1;
                            acc.findings.push(format!("ReviewQuestion '{rq_id}' declares chapter_id='{declared_ch}' but is mounted under '{ch_id}'"));
                            acc.score -= 6;
                        }
                    }
                }
                None => {
                    acc.findings.push(format!("Dangling review_question_id '{rq_id}' in chapter '{ch_id}'"));
                    acc.score -= 6;
                }
            }
        }
    }
}

fn audit_workbook_back_matter_and_pacing(
    manifest: &Value,
    profile: &dyn BookGenreProfile,
    tables: &WorkbookTables<'_>,
    bounds: (usize, usize, usize, usize),
    acc: &mut WorkbookAuditAcc,
) -> usize {
    let (thin_words, ideal_min, ideal_max, bloated_words) = bounds;
    if let Some(g_ids) = get_any(manifest, &["glossary_ids", "glossaryIds"]).and_then(Value::as_array) {
        for g_id in g_ids.iter().filter_map(Value::as_str) {
            acc.seen_gl.insert(g_id.to_string());
            if tables.glossary.and_then(|m| m.get(g_id)).is_none() {
                acc.findings.push(format!("Dangling glossary_id '{g_id}' in manifest.glossary_ids"));
                acc.score -= 6;
            }
        }
    }
    if let Some(r_ids) = get_any(manifest, &["reference_ids", "referenceIds"]).and_then(Value::as_array) {
        for r_id in r_ids.iter().filter_map(Value::as_str) {
            acc.seen_ref.insert(r_id.to_string());
            if tables.references.and_then(|m| m.get(r_id)).is_none() {
                acc.findings.push(format!("Dangling reference_id '{r_id}' in manifest.reference_ids"));
                acc.score -= 6;
            }
        }
    }
    let count_orphans = |map: Option<&serde_json::Map<String, Value>>, used: &BTreeSet<String>| -> usize {
        map.map(|m| m.keys().filter(|k| !used.contains(*k)).count()).unwrap_or(0)
    };
    let orphans = count_orphans(tables.chapters, &acc.seen_ch)
        + count_orphans(tables.sections, &acc.seen_sec)
        + count_orphans(tables.subsections, &acc.seen_sub)
        + count_orphans(tables.exercises, &acc.seen_ex)
        + count_orphans(tables.review_questions, &acc.seen_rq)
        + count_orphans(tables.glossary, &acc.seen_gl)
        + count_orphans(tables.references, &acc.seen_ref);
    if orphans > 0 {
        acc.critique.push(format!("[P1 POLISH · Hygiene] {orphans} orphaned unit(s) exist in registry tables without any parent reference"));
        acc.score -= (orphans as i32 * 3).min(15);
    }
    if acc.empty_page_count > 0 {
        acc.findings.push(format!("{} subsection page(s) have empty prose content", acc.empty_page_count));
        acc.score -= (acc.empty_page_count as i32 * 6).min(24);
    }
    if acc.thin_page_count > 0 && acc.page_count > 1 {
        acc.critique.push(format!("[P2 ELEVATION · Pacing ({})] {}/{} page(s) are under {thin_words} words; target {ideal_min}-{ideal_max} words/page", profile.genre_id(), acc.thin_page_count, acc.page_count));
        acc.score -= (acc.thin_page_count as i32 * 2).min(8);
    }
    if acc.bloated_page_count > 0 {
        acc.critique.push(format!("[P1 POLISH · Pacing ({})] {}/{} page(s) exceed {bloated_words} words; split into multi-page units", profile.genre_id(), acc.bloated_page_count, acc.page_count));
        acc.score -= (acc.bloated_page_count as i32 * 3).min(12);
    }
    if profile.requires_exercises() && acc.missing_epistemic_intent > 0 {
        acc.critique.push(format!("[P1 POLISH · Assessment] {} exercise(s) missing epistemic_intent", acc.missing_epistemic_intent));
        acc.score -= (acc.missing_epistemic_intent as i32 * 4).min(12);
    }
    if profile.requires_glossary() && acc.seen_gl.is_empty() {
        acc.critique.push("[P2 ELEVATION · Back Matter] Add GlossaryUnit entries for domain terminology".to_string());
        acc.score -= 3;
    }
    if profile.requires_references() && acc.seen_ref.is_empty() {
        acc.critique.push("[P2 ELEVATION · Back Matter] Add ReferenceUnit citations with hanging-indent formatting".to_string());
        acc.score -= 3;
    }
    orphans
}

/// Audits a normalized `WorkbookRegistry` JSON using the active `BookGenreProfile` from `BookGenreFactory`.
pub fn audit_workbook_registry_for_genre(val: &Value, explicit_genre: Option<&str>) -> Value {
    let profile = BookGenreFactory::resolve(explicit_genre, val);
    let bounds = profile.word_count_bounds();
    let Some(manifest) = val.get("manifest").filter(|m| m.is_object()) else {
        return json!({
            "passed": false,
            "schema": "WorkbookRegistry",
            "genre": profile.genre_id(),
            "structuralScore": 0,
            "findings": ["Missing top-level 'manifest' object in WorkbookRegistry JSON"],
            "directorCritique": [],
        });
    };
    let tables = WorkbookTables {
        chapters: val.get("chapters").and_then(Value::as_object),
        sections: val.get("sections").and_then(Value::as_object),
        subsections: val.get("subsections").and_then(Value::as_object),
        exercises: val.get("exercises").and_then(Value::as_object),
        review_questions: val.get("review_questions").and_then(Value::as_object),
        glossary: val.get("glossary").and_then(Value::as_object),
        references: val.get("references").and_then(Value::as_object),
    };
    let mut acc = WorkbookAuditAcc { score: 100, ..Default::default() };
    let (title, epistemic_ok) = audit_workbook_manifest(manifest, profile, &mut acc);
    if let Some(ch_ids) = get_any(manifest, &["chapter_order", "chapterOrder"]).and_then(Value::as_array) {
        if ch_ids.is_empty() {
            acc.findings.push("manifest.chapter_order is empty; book contains zero chapters".to_string());
            acc.score -= 20;
        }
        for ch_id in ch_ids.iter().filter_map(Value::as_str) {
            audit_workbook_chapter(ch_id, &tables, bounds.0, bounds.3, &mut acc);
        }
    } else {
        acc.findings.push("manifest.chapter_order array is missing".to_string());
        acc.score -= 20;
    }
    let orphans = audit_workbook_back_matter_and_pacing(manifest, profile, &tables, bounds, &mut acc);
    let avg_words = if acc.page_count > 0 { acc.total_words / acc.page_count } else { 0 };
    json!({
        "passed": acc.findings.is_empty(),
        "schema": "WorkbookRegistry",
        "genre": profile.genre_id(),
        "genreProfile": profile.descriptor_json(),
        "title": title,
        "structuralScore": acc.score.clamp(0, 100),
        "epistemicContractClean": epistemic_ok,
        "stats": {
            "chapters": acc.seen_ch.len(),
            "sections": acc.seen_sec.len(),
            "subsections": acc.seen_sub.len(),
            "pages": acc.page_count,
            "emptyPages": acc.empty_page_count,
            "thinPages": acc.thin_page_count,
            "bloatedPages": acc.bloated_page_count,
            "totalWords": acc.total_words,
            "avgWordsPerPage": avg_words,
            "exerciseReferences": acc.seen_ex.len(),
            "glossaryEntries": acc.seen_gl.len(),
            "referenceEntries": acc.seen_ref.len(),
            "orphanedUnits": orphans,
            "parentMismatches": acc.parent_mismatches,
            "epistemicIntentDistribution": acc.intent_dist,
        },
        "directorCritique": acc.critique,
        "findings": acc.findings,
    })
}
