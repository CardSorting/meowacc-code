// [LAYER: PLUMBING]
//! Pure-Rust Zenith Pass-5 Design Health Scoring Engine migrated natively from `heav3ns-pass/src/scoring.mjs`:
//! - Five weighted pillars (`a11y 30%`, `quality 25%`, `slop 20%`, `motion 15%`, `tokens 10%`)
//!   with zero free 100s for unconfigured pillars (`tokens` when `DESIGN.md` is absent)
//! - Per-rule blast-radius calibration + logarithmic saturation `(1 + ln(n))` + `KLOC^0.35` normalization
//! - Harmonic-blended pillar aggregation (`65%` arithmetic + `35%` harmonic)
//! - Worst-file + `CVaR_20` tail coupling (`0.5 * worst + 0.5 * cvar20`)
//! - Waiver-gaming defense (`blanketWaivers`, `suppressedErrors`, Zenith A+ exclusion)
//! - Hard compliance ceiling caps with explicit `cappedBy` diagnostics + `confidence` rating
//! - File-coupled counterfactual ROI (`topRemediationImpact`), `compare_design_scores` regression ratchet,
//!   and SARIF 2.1.0 diagnostic serialization.

use crate::plumbing::heav3ns_pass_rules::{rule_blast_radius, DesignFinding, RULE_CATALOG};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};

const PILLARS: &[(&str, f64, f64)] = &[
    ("a11y", 0.30, 0.14),
    ("quality", 0.25, 0.11),
    ("slop", 0.20, 0.10),
    ("motion", 0.15, 0.11),
    ("tokens", 0.10, 0.09),
];

#[derive(Debug, Clone, Default)]
pub struct ScoreContextMeta {
    pub has_design_tokens: bool,
    pub suppressed_count: usize,
    pub suppressed_errors: usize,
    pub blanket_waivers: usize,
    pub unused_ignores: usize,
}

fn severity_risk(sev: &str) -> f64 {
    match sev {
        "error" => 10.0,
        "warning" => 3.5,
        _ => 1.0,
    }
}

fn compute_pillar_risk(findings: &[&DesignFinding]) -> f64 {
    let mut by_rule: HashMap<&str, (usize, f64)> = HashMap::new();
    for f in findings {
        let e = by_rule.entry(f.rule_id.as_str()).or_insert((0, 0.0));
        e.0 += 1;
        let w = severity_risk(&f.severity) * rule_blast_radius(&f.rule_id);
        if w > e.1 {
            e.1 = w;
        }
    }
    by_rule
        .values()
        .map(|&(count, max_w)| max_w * (1.0 + (count as f64).ln()))
        .sum()
}

fn decay_score(risk: f64, kloc: f64, k: f64) -> i32 {
    if risk <= 0.0 {
        return 100;
    }
    let vol_norm = kloc.max(0.25).powf(0.35).max(1.0);
    let raw = 100.0 * (-k * (risk / vol_norm)).exp();
    raw.round().clamp(0.0, 100.0) as i32
}

fn combine_pillars(scores: &HashMap<&str, i32>, weights: &HashMap<&str, f64>) -> f64 {
    let w_sum: f64 = weights.values().sum();
    if w_sum <= 0.0 {
        return 100.0;
    }
    let mut arith = 0.0;
    let mut inv_sum = 0.0;
    for (&pillar, &w) in weights {
        let nw = w / w_sum;
        let s = *scores.get(pillar).unwrap_or(&100) as f64;
        arith += s * nw;
        inv_sum += nw / s.max(5.0);
    }
    let harmonic = if inv_sum > 0.0 { 1.0 / inv_sum } else { 100.0 };
    0.65 * arith + 0.35 * harmonic
}

pub fn score_to_grade_and_band(score: i32) -> (&'static str, &'static str) {
    if score >= 97 { ("A+", "Zenith") }
    else if score >= 92 { ("A", "Excellent") }
    else if score >= 86 { ("B+", "Strong") }
    else if score >= 78 { ("B", "Good") }
    else if score >= 68 { ("C", "Acceptable") }
    else if score >= 55 { ("D", "Needs Work") }
    else { ("F", "Critical") }
}

fn score_single_file(findings: &[&DesignFinding], line_count: usize, has_design_tokens: bool) -> i32 {
    let kloc = (line_count as f64 / 1000.0).max(0.05);
    let mut p_scores = HashMap::new();
    let mut weights = HashMap::new();
    for &(pillar, w, k) in PILLARS {
        if pillar == "tokens" && !has_design_tokens {
            continue;
        }
        let pf: Vec<&DesignFinding> = findings.iter().copied().filter(|f| f.category == pillar).collect();
        p_scores.insert(pillar, decay_score(compute_pillar_risk(&pf), kloc, k));
        weights.insert(pillar, w);
    }
    let mut score = combine_pillars(&p_scores, &weights).round() as i32;
    let errors = findings.iter().filter(|f| f.severity == "error").count();
    if errors >= 3 { score = score.min(58); } else if errors >= 1 { score = score.min(74); }
    score.clamp(0, 100)
}

struct CoreEval {
    score: i32,
    pillars: HashMap<&'static str, Option<i32>>,
    unconfigured: Vec<&'static str>,
    hotspots: Vec<(String, i32, usize, usize)>,
    tail_cvar_20: i32,
    capped_by: Vec<String>,
}

fn evaluate_full(findings: &[&DesignFinding], file_line_counts: &[(String, usize)], meta: &ScoreContextMeta) -> CoreEval {
    let total_lines: usize = file_line_counts.iter().map(|(_, n)| *n).sum::<usize>().max(1);
    let kloc = (total_lines as f64 / 1000.0).max(0.05);
    let mut active_scores = HashMap::new();
    let mut weights = HashMap::new();
    let mut pillars_out: HashMap<&'static str, Option<i32>> = HashMap::new();
    let mut unconfigured = Vec::new();

    for &(pillar, w, k) in PILLARS {
        if pillar == "tokens" && !meta.has_design_tokens {
            pillars_out.insert(pillar, None);
            unconfigured.push(pillar);
            continue;
        }
        let pf: Vec<&DesignFinding> = findings.iter().copied().filter(|f| f.category == pillar).collect();
        let s = decay_score(compute_pillar_risk(&pf), kloc, k);
        active_scores.insert(pillar, s);
        weights.insert(pillar, w);
        pillars_out.insert(pillar, Some(s));
    }

    let composite = combine_pillars(&active_scores, &weights);

    // Per-file hotspots + CVaR_20 + worst-file tail coupling
    let mut hotspots: Vec<(String, i32, usize, usize)> = file_line_counts
        .iter()
        .map(|(f, lines)| {
            let ff: Vec<&DesignFinding> = findings.iter().copied().filter(|x| &x.file == f).collect();
            let s = score_single_file(&ff, *lines, meta.has_design_tokens);
            let errs = ff.iter().filter(|x| x.severity == "error").count();
            let warns = ff.iter().filter(|x| x.severity == "warning").count();
            (f.clone(), s, errs, warns)
        })
        .collect();
    hotspots.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| b.2.cmp(&a.2)));

    let mut score = composite.round() as i32;
    let mut tail_cvar_20 = score;
    if !hotspots.is_empty() {
        let worst = hotspots[0].1;
        let tail_n = ((hotspots.len() as f64 * 0.20).ceil() as usize).max(1).min(hotspots.len());
        let sum: i32 = hotspots.iter().take(tail_n).map(|h| h.1).sum();
        tail_cvar_20 = (sum as f64 / tail_n as f64).round() as i32;
        let effective_tail = 0.5 * (worst as f64) + 0.5 * (tail_cvar_20 as f64);
        if effective_tail < composite {
            score = (0.68 * composite + 0.32 * effective_tail).round() as i32;
        }
    }

    // Waiver-gaming defense
    if meta.blanket_waivers > 0 {
        score = (score - (meta.blanket_waivers as i32 * 5).min(18)).max(0);
    }
    if meta.suppressed_errors > 2 {
        score = (score - ((meta.suppressed_errors as i32 - 2) * 3).min(12)).max(0);
    }

    // Hard compliance ceilings
    let mut capped_by = Vec::new();
    let blocking: Vec<&DesignFinding> = findings.iter().copied().filter(|f| f.severity == "error").collect();
    let distinct_err_rules: BTreeSet<&str> = blocking.iter().map(|f| f.rule_id.as_str()).collect();
    let a11y_errors = blocking.iter().filter(|f| f.category == "a11y" || f.rule_id == "low-contrast").count();

    if distinct_err_rules.len() >= 3 || blocking.len() >= 5 {
        score = score.min(62);
        capped_by.push(format!("{} blocking errors across {} rules (cap 62)", blocking.len(), distinct_err_rules.len()));
    } else if a11y_errors >= 1 {
        score = score.min(74);
        capped_by.push(format!("{a11y_errors} WCAG/accessibility error(s) (cap 74)"));
    } else if !blocking.is_empty() {
        score = score.min(77);
        capped_by.push(format!("{} blocking error(s) (cap 77)", blocking.len()));
    }

    if meta.suppressed_errors > 0 && score >= 97 {
        score = 96;
        capped_by.push(format!("{} suppressed blocking error(s) (Zenith A+ excluded)", meta.suppressed_errors));
    }

    CoreEval {
        score: score.clamp(0, 100),
        pillars: pillars_out,
        unconfigured,
        hotspots,
        tail_cvar_20,
        capped_by,
    }
}

/// Computes the complete Zenith Pass-5 Design Health Scorecard with full metadata.
pub fn compute_design_health_score_full(
    findings: &[DesignFinding],
    file_line_counts: &[(String, usize)],
    meta: &ScoreContextMeta,
) -> Value {
    let total_lines: usize = file_line_counts.iter().map(|(_, n)| *n).sum::<usize>();
    let refs: Vec<&DesignFinding> = findings.iter().collect();
    let core = evaluate_full(&refs, file_line_counts, meta);
    let (grade, raw_band) = score_to_grade_and_band(core.score);
    let band = if core.capped_by.is_empty() {
        raw_band.to_string()
    } else {
        format!("{raw_band} (capped)")
    };

    // Surface coverage telemetry
    let mut markup_files = 0usize;
    let mut style_files = 0usize;
    let mut script_files = 0usize;
    for (f, _) in file_line_counts {
        let ext = f.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        if matches!(ext.as_str(), "html" | "htm" | "xhtml" | "jsx" | "tsx" | "vue" | "svelte" | "astro" | "mdx") {
            markup_files += 1;
        } else if matches!(ext.as_str(), "css" | "scss" | "sass" | "less") {
            style_files += 1;
        } else {
            script_files += 1;
        }
    }

    // File-coupled counterfactual ROI (`topRemediationImpact`)
    let unique_rules: Vec<String> = {
        let mut s: Vec<String> = findings.iter().map(|f| f.rule_id.clone()).collect();
        s.sort();
        s.dedup();
        s
    };
    let mut roi: Vec<Value> = if core.score < 100 {
        unique_rules
            .iter()
            .map(|rid| {
                let remaining: Vec<&DesignFinding> = findings.iter().filter(|f| &f.rule_id != rid).collect();
                let cf = evaluate_full(&remaining, file_line_counts, meta);
                let sample = findings.iter().find(|f| &f.rule_id == rid);
                let count = findings.len() - remaining.len();
                let gain = (cf.score - core.score).max(0);
                json!({
                    "ruleId": rid,
                    "severity": sample.map(|s| s.severity.as_str()).unwrap_or("warning"),
                    "blastRadius": rule_blast_radius(rid),
                    "occurrences": count,
                    "fixable": sample.is_some_and(|s| s.fixable),
                    "scoreGain": gain,
                    "projectedGain": gain,
                    "projectedScore": cf.score,
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    roi.sort_by(|a, b| {
        b["projectedGain"].as_i64().unwrap_or(0).cmp(&a["projectedGain"].as_i64().unwrap_or(0))
            .then_with(|| b["occurrences"].as_u64().unwrap_or(0).cmp(&a["occurrences"].as_u64().unwrap_or(0)))
    });
    roi.truncate(5);

    let confidence = if meta.blanket_waivers >= 2 || meta.suppressed_errors >= 3 || meta.suppressed_count >= 10 {
        "low"
    } else if meta.blanket_waivers >= 1 || meta.suppressed_errors >= 1 || meta.suppressed_count >= 4 || meta.unused_ignores > 0 || !core.unconfigured.is_empty() {
        "medium"
    } else {
        "high"
    };

    let kloc = (total_lines.max(1) as f64 / 1000.0).max(0.05);
    let density = ((findings.len() as f64 / kloc) * 10.0).round() / 10.0;

    let worst_files: Vec<Value> = core
        .hotspots
        .into_iter()
        .filter(|(_, s, _, _)| *s < 100)
        .take(5)
        .map(|(f, s, e, w)| json!({ "file": f, "score": s, "errors": e, "warnings": w }))
        .collect();

    let pillars_json: serde_json::Map<String, Value> = core
        .pillars
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.map(Value::from).unwrap_or(Value::Null)))
        .collect();

    json!({
        "score": core.score,
        "grade": grade,
        "band": band,
        "confidence": confidence,
        "cappedBy": core.capped_by,
        "unconfiguredPillars": core.unconfigured,
        "cvar20TailScore": core.tail_cvar_20,
        "filesScanned": file_line_counts.len(),
        "totalLines": total_lines,
        "findingCount": findings.len(),
        "errorCount": findings.iter().filter(|f| f.severity == "error").count(),
        "warningCount": findings.iter().filter(|f| f.severity == "warning").count(),
        "advisoryCount": findings.iter().filter(|f| f.severity == "advisory").count(),
        "pillars": pillars_json,
        "worstFiles": worst_files,
        "topRemediationImpact": roi,
        "coverage": {
            "markupFiles": markup_files,
            "styleFiles": style_files,
            "scriptFiles": script_files,
        },
        "metrics": {
            "totalLines": total_lines,
            "defectDensityPerKloc": density,
            "uniqueRulesTriggered": unique_rules.len(),
            "tailCvar20": core.tail_cvar_20,
            "suppressedCount": meta.suppressed_count,
            "suppressedErrors": meta.suppressed_errors,
            "blanketWaivers": meta.blanket_waivers,
            "unusedIgnores": meta.unused_ignores,
        },
    })
}

/// Backwards-compatible convenience wrapper.
pub fn compute_design_health_score(
    findings: &[DesignFinding],
    file_line_counts: &[(String, usize)],
    has_design_tokens: bool,
) -> Value {
    let meta = ScoreContextMeta {
        has_design_tokens,
        ..ScoreContextMeta::default()
    };
    compute_design_health_score_full(findings, file_line_counts, &meta)
}

/// Ratchet / Non-Regression Comparator ("Clean as You Code"): compares `before` vs `after` health scorecards.
pub fn compare_design_scores(before: &Value, after: &Value) -> Value {
    let b_score = before.get("score").and_then(Value::as_i64).unwrap_or(100);
    let a_score = after.get("score").and_then(Value::as_i64).unwrap_or(100);
    let score_delta = a_score - b_score;

    let mut pillar_deltas = serde_json::Map::new();
    let mut regressed_pillars = Vec::new();
    for &(pillar, _, _) in PILLARS {
        let bv = before.get("pillars").and_then(|p| p.get(pillar)).and_then(Value::as_i64);
        let av = after.get("pillars").and_then(|p| p.get(pillar)).and_then(Value::as_i64);
        match (bv, av) {
            (Some(b), Some(a)) => {
                let d = a - b;
                pillar_deltas.insert(pillar.to_string(), json!(d));
                if d < 0 {
                    regressed_pillars.push(json!({ "pillar": pillar, "before": b, "after": a, "delta": d }));
                }
            }
            _ => {
                pillar_deltas.insert(pillar.to_string(), Value::Null);
            }
        }
    }

    let regressed = score_delta < 0 || !regressed_pillars.is_empty();
    let verdict = if regressed {
        "regressed"
    } else if score_delta > 0 {
        "improved"
    } else {
        "unchanged"
    };

    json!({
        "verdict": verdict,
        "regressed": regressed,
        "scoreDelta": score_delta,
        "beforeScore": b_score,
        "afterScore": a_score,
        "pillarDeltas": pillar_deltas,
        "regressedPillars": regressed_pillars,
    })
}

/// Formats findings into a compliant SARIF 2.1.0 JSON report for GitHub Code Scanning / CI gates.
pub fn format_sarif_report(findings: &[DesignFinding]) -> Value {
    let rules: Vec<Value> = RULE_CATALOG
        .iter()
        .map(|r| {
            json!({
                "id": r.id,
                "shortDescription": { "text": r.description },
                "help": { "text": r.rationale },
                "properties": { "category": r.category, "blastRadius": r.blast_radius, "fixable": r.fixable },
            })
        })
        .collect();
    let results: Vec<Value> = findings
        .iter()
        .map(|f| {
            let level = match f.severity.as_str() {
                "error" => "error",
                "warning" => "warning",
                _ => "note",
            };
            json!({
                "ruleId": f.rule_id,
                "level": level,
                "message": { "text": f.message },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": f.file },
                        "region": { "startLine": f.line }
                    }
                }]
            })
        })
        .collect();

    json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "heav3ns-pass",
                    "version": env!("CARGO_PKG_VERSION"),
                    "rules": rules,
                }
            },
            "results": results,
        }]
    })
}
