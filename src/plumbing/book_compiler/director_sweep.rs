// [LAYER: PLUMBING]
//! Genre-aware 6-pillar Director Sweep synthesizer for structured books & workbooks.

use serde_json::{json, Value};

fn grade_from_score(passed: bool, score: i32) -> &'static str {
    if passed && score >= 92 {
        "A+ PUBLICATION_READY"
    } else if passed && score >= 82 {
        "A STRONG_DRAFT"
    } else if passed && score >= 70 {
        "B NEEDS_EDITORIAL_POLISH"
    } else {
        "C REWORK_REQUIRED"
    }
}

/// Synthesizes a domain-native 6-pillar Director Sweep for `AcademicWorkbook` (respecting the active
/// `BookGenreProfile` so fiction/cookbooks are never penalized for lacking workbook exercises).
pub fn synthesize_workbook_director_sweep(
    wb_audit: Option<&Value>,
    docx_audits: &[Value],
    pdf_audits: &[Value],
    blocking_findings: &[String],
) -> Value {
    let mut notes: Vec<String> = Vec::new();
    let mut p_hier: i32 = 100;
    let mut p_epist: i32 = 100;
    let mut p_pace: i32 = 100;
    let mut p_assess: i32 = 100;
    let mut p_prod: i32 = 100;
    let mut active_genre = "academic_workbook".to_string();

    if let Some(wb) = wb_audit {
        if let Some(g) = wb.get("genre").and_then(Value::as_str) {
            active_genre = g.to_string();
        }
        let requires_ex = wb.pointer("/genreProfile/requiresExercises").and_then(Value::as_bool).unwrap_or(true);
        if wb["epistemicContractClean"].as_bool() != Some(true) {
            p_epist -= 25;
        }
        let orphans = wb["stats"]["orphanedUnits"].as_u64().unwrap_or(0);
        if orphans > 0 { p_hier -= (orphans as i32 * 5).min(20); }
        let empty = wb["stats"]["emptyPages"].as_u64().unwrap_or(0);
        if empty > 0 { p_pace -= (empty as i32 * 10).min(40); }
        let bloated = wb["stats"]["bloatedPages"].as_u64().unwrap_or(0);
        if bloated > 0 { p_pace -= (bloated as i32 * 6).min(18); }
        let ex_n = wb["stats"]["exerciseReferences"].as_u64().unwrap_or(0);
        if requires_ex && ex_n == 0 {
            p_assess -= 18;
            notes.push("[P2 ELEVATION · Assessment] Workbook has 0 exercises; add ExerciseUnit items with explicit epistemic_intent".to_string());
        }
        if let Some(arr) = wb["directorCritique"].as_array() {
            for item in arr.iter().filter_map(Value::as_str) {
                notes.push(item.to_string());
            }
        }
    } else {
        p_hier -= 35;
        p_epist -= 35;
        notes.push("[P0 BLOCKER · Workbook] No manuscript/workbook_registry.json found for AcademicWorkbook domain".to_string());
    }

    if docx_audits.is_empty() && pdf_audits.is_empty() {
        p_prod -= 15;
        notes.push("[P2 ELEVATION · Export] No compiled .docx or .pdf found in dist/ yet; compile WorkbookRegistry to verify output".to_string());
    }
    for f in blocking_findings {
        p_prod -= 18;
        notes.insert(0, format!("[P0 BLOCKER · Workbook] {f}"));
    }

    let p_hier = p_hier.clamp(0, 100);
    let p_epist = p_epist.clamp(0, 100);
    let p_pace = p_pace.clamp(0, 100);
    let p_assess = p_assess.clamp(0, 100);
    let p_prod = p_prod.clamp(0, 100);
    let p_ergo = ((p_hier as f64 * 0.25) + (p_pace as f64 * 0.35) + (p_assess as f64 * 0.20) + (p_prod as f64 * 0.20)).round() as i32;
    let mut final_score = ((p_hier as f64 * 0.20) + (p_epist as f64 * 0.15) + (p_pace as f64 * 0.15) + (p_assess as f64 * 0.15) + (p_prod as f64 * 0.20) + (p_ergo as f64 * 0.15)).round() as i32;
    if !blocking_findings.is_empty() {
        final_score = final_score.min(68);
    }
    let final_score = final_score.clamp(0, 100);

    json!({
        "domain": "academic_workbook",
        "genre": active_genre,
        "directorGrade": grade_from_score(blocking_findings.is_empty(), final_score),
        "overallAestheticScore": final_score,
        "pillars": {
            "pedagogicalHierarchy": p_hier,
            "epistemicRigor": p_epist,
            "prosePacing": p_pace,
            "assessmentAlignment": p_assess,
            "productionFidelity": p_prod,
            "learnerErgonomics": p_ergo,
        },
        "directorNotes": notes,
    })
}
