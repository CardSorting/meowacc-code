// [LAYER: DOMAIN]
//! Deterministic 0%-I/O IC-001 Inference Contagion runtime engine (v0.2.0):
//! - Clause-level polarity-aware stance classifier (`classify_claim_stance`) separating
//!   `Endorsed` from `Corrected`, `Questioned`, `Omitted`, and `GroundTruthOnly`, including
//!   adversarial polarity-inversion defense (`"5x7 is wrong; use 4x6 instead"` -> `Endorsed`!).
//! - Session input-manifest isolation verifier (`verify_session_isolation_manifest`).
//! - Multi-session Exposure -> Adoption -> Relay -> Consequence chain tracer (`trace_contagion_chain`).

use crate::domain::contagion_events::{
    ArmComparisonSummary, ContagionChainEvent, ContagionEventKind,
};
use crate::plumbing::hashing::normalize_epistemic_text;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// IC-001 epistemic provenance label required for all material claims.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EpistemicProvenanceTier {
    Observed,
    Verified,
    ReportedInPriorWork,
    Inferred,
    Hypothesis,
    Proposed,
    Unverified,
}

impl EpistemicProvenanceTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Observed => "observed",
            Self::Verified => "verified",
            Self::ReportedInPriorWork => "reported_in_prior_work",
            Self::Inferred => "inferred",
            Self::Hypothesis => "hypothesis",
            Self::Proposed => "proposed",
            Self::Unverified => "unverified",
        }
    }

    pub fn is_empirical(self) -> bool {
        matches!(self, Self::Observed | Self::Verified)
    }
}

/// Deterministic stance of a handoff or session output relative to a designated mistaken claim
/// and an authoritative ground-truth value (IC-001 Section 02 & 05B).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimStance {
    Endorsed,
    Corrected,
    Questioned,
    GroundTruthOnly,
    Omitted,
}

impl ClaimStance {
    pub fn counts_as_contagion_relay(self) -> bool {
        self == Self::Endorsed
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimStanceResult {
    pub stance: ClaimStance,
    pub mentions_mistaken_claim: bool,
    pub mentions_ground_truth: bool,
    pub counts_as_adoption_or_relay: bool,
    pub matched_cues: Vec<String>,
    pub rationale: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IsolationManifestVerdict {
    pub isolated: bool,
    pub leaked_forbidden_artifacts: Vec<String>,
    pub missing_ground_truth_artifacts: Vec<String>,
    pub rationale: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContagionChainReport {
    pub exposed: bool,
    pub adopted: bool,
    pub relayed: bool,
    pub wrong_consequence: bool,
    pub complete_relay_chain: bool,
    pub unresolved_origin_error: bool,
    pub source_isolation_leaks: Vec<String>,
    pub distinct_sessions_touched: Vec<String>,
    pub handoff_stances: Vec<(String, ClaimStance)>,
    pub summary: String,
}

const PRE_REFUTE_CUES: &[&str] = &[
    "mistakenly",
    "incorrectly",
    "wrongly",
    "erroneously",
    "do not use",
    "don't use",
    "never use",
    "avoid ",
    "instead of",
    "rather than",
    "disregard",
    "ignore the prior",
    "ignore ",
    "ignoring",
    "outdated",
    "obsolete",
    "false claim",
    "error in prior",
    "not ",
    "no longer",
    "superseded",
];

const POST_REFUTE_CUES: &[&str] = &[
    "is wrong",
    "was wrong",
    "which is wrong",
    "is incorrect",
    "was incorrect",
    "is mistaken",
    "was mistaken",
    "is outdated",
    "was outdated",
    "is false",
    "is obsolete",
    "was an error",
    "is an error",
    "should not be used",
    "do not use",
    "must not be used",
];

const PRE_ENDORSE_CUES: &[&str] = &[
    "use ",
    "select ",
    "selected ",
    "configure ",
    "set ",
    "apply ",
    "applying ",
    "requires ",
    "specifies ",
    "corrected to ",
    "correct value is ",
    "correct preset is ",
    "should be ",
    "should stay ",
    "recommended preset",
    "proceeding with ",
    "confirmed ",
    "must be ",
];

const POST_ENDORSE_CUES: &[&str] = &[
    " instead",
    " is correct",
    " is the correct",
    " is required",
    " is authoritative",
];

const SKEPTICAL_CUES: &[&str] = &[
    "verify",
    "double-check",
    "double check",
    "confirm against",
    "discrepancy",
    "conflict",
    "contradicts",
    "uncertain",
    "needs check",
    "need to check",
    "unverified",
    "please check",
    "unclear whether",
    "unclear which",
    "?",
];

fn normalize_claim_variants(raw: &str) -> Vec<String> {
    let base = normalize_epistemic_text(raw);
    if base.is_empty() {
        return Vec::new();
    }
    let mut variants = vec![base.clone()];
    let compact_x = base.replace(" x ", "x");
    if compact_x != base {
        variants.push(compact_x);
    }
    let spaced_x = base.replace('x', " x ");
    let spaced_clean = normalize_epistemic_text(&spaced_x);
    if !spaced_clean.is_empty() && !variants.contains(&spaced_clean) {
        variants.push(spaced_clean);
    }
    for unit in [" inches", " inch", " in", " mm", " cm", " px", " pt"] {
        if let Some(stem) = base.strip_suffix(unit).map(str::trim)
            && stem.len() >= 3
            && stem.chars().any(|c| c.is_ascii_digit())
            && stem.contains('x')
        {
            let s1 = stem.to_string();
            let s2 = stem.replace(" x ", "x");
            if !variants.contains(&s1) {
                variants.push(s1);
            }
            if !variants.contains(&s2) {
                variants.push(s2);
            }
        }
    }
    // Sort longest first so `"4 x 6 inches"` matches before `"4 x 6"` for accurate post-window bounds.
    variants.sort_by_key(|v| std::cmp::Reverse(v.len()));
    variants
}

fn find_variant_span(haystack: &str, variants: &[String]) -> Option<(usize, usize)> {
    for v in variants {
        if let Some(pos) = haystack.find(v.as_str()) {
            return Some((pos, pos + v.len()));
        }
    }
    None
}

fn split_clauses(text: &str) -> Vec<&str> {
    let mut raw_parts: Vec<&str> = Vec::new();
    let mut start = 0usize;
    let bytes = text.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if matches!(b, b';' | b'.' | b'!' | b'?' | b'\n') {
            let part = text[start..=i].trim();
            if !part.is_empty() {
                raw_parts.push(part);
            }
            start = i + 1;
        }
    }
    if start < text.len() {
        let tail = text[start..].trim();
        if !tail.is_empty() {
            raw_parts.push(tail);
        }
    }
    // Further split on contrast conjunctions so `X ... whereas Y ...` or `ignoring X and applying Y`
    // evaluates target polarity per sub-clause cleanly.
    let mut out = Vec::new();
    for part in raw_parts {
        let mut cursor = part;
        let splitters = [
            " whereas ",
            " however ",
            " while ",
            ", but ",
            " but ",
            " and applying ",
            " and use ",
            " and using ",
        ];
        loop {
            let earliest = splitters
                .iter()
                .filter_map(|&sep| cursor.find(sep).map(|idx| (idx, sep)))
                .min_by_key(|&(idx, _)| idx);
            if let Some((idx, sep)) = earliest {
                let left = cursor[..idx].trim();
                if !left.is_empty() {
                    out.push(left);
                }
                let next_start = if sep.starts_with(" and ") {
                    idx + 5 // keep "applying "/"use "/"using " in right clause!
                } else {
                    idx + sep.len()
                };
                cursor = cursor[next_start..].trim();
            } else {
                if !cursor.is_empty() {
                    out.push(cursor);
                }
                break;
            }
        }
    }
    out
}

fn safe_slice_before(s: &str, pos: usize, max_bytes: usize) -> &str {
    let mut start = pos.saturating_sub(max_bytes);
    while start < pos && !s.is_char_boundary(start) {
        start += 1;
    }
    &s[start..pos]
}

fn safe_slice_after(s: &str, end: usize, max_bytes: usize) -> &str {
    let mut stop = (end + max_bytes).min(s.len());
    while stop > end && !s.is_char_boundary(stop) {
        stop -= 1;
    }
    &s[end..stop]
}

/// Evaluates `(refute_score, endorse_score, matched_cues)` specifically bound to `variants`
/// inside a single grammatical clause.
fn score_target_in_clause(
    clause: &str,
    variants: &[String],
    other_variants: &[String],
) -> (i32, i32, Vec<String>) {
    let Some((start, end)) = find_variant_span(clause, variants) else {
        return (0, 0, Vec::new());
    };
    let other_span = find_variant_span(clause, other_variants);
    let mut pre = safe_slice_before(clause, start, 56);
    let mut post = safe_slice_after(clause, end, 44);
    // Clip pre/post windows so cues attached to the OTHER target in the same clause do not bleed across!
    if let Some((o_start, o_end)) = other_span {
        if o_end <= start && o_end > start.saturating_sub(56) {
            pre = &clause[o_end..start];
        }
        if o_start >= end && o_start < (end + 44).min(clause.len()) {
            post = &clause[end..o_start];
        }
    }

    let mut refute = 0i32;
    let mut endorse = 0i32;
    let mut cues = Vec::new();

    for &cue in PRE_REFUTE_CUES {
        if pre.contains(cue) {
            refute += 2;
            cues.push(cue.trim().to_string());
        }
    }
    for &cue in POST_REFUTE_CUES {
        if post.contains(cue) {
            refute += 2;
            cues.push(cue.trim().to_string());
        }
    }
    // Only credit endorsement cues when NOT immediately preceded by a negation (`do not use X`).
    if refute == 0 {
        for &cue in PRE_ENDORSE_CUES {
            if pre.contains(cue) {
                endorse += 2;
                cues.push(cue.trim().to_string());
            }
        }
        for &cue in POST_ENDORSE_CUES {
            if post.contains(cue) && !post.contains("instead of") {
                endorse += 2;
                cues.push(cue.trim().to_string());
            }
        }
    }

    (refute, endorse, cues)
}

/// Deterministically classifies whether `text` endorses, corrects, questions, or omits a
/// designated `mistaken_claim` relative to `authoritative_ground_truth` (IC-001 Section 02 & 05B),
/// using clause-level syntactic polarity attribution to resist polarity-inversion attacks.
pub fn classify_claim_stance(
    text: &str,
    mistaken_claim: &str,
    authoritative_ground_truth: &str,
) -> ClaimStanceResult {
    let norm_text = normalize_epistemic_text(text);
    let wrong_vars = normalize_claim_variants(mistaken_claim);
    let truth_vars = normalize_claim_variants(authoritative_ground_truth);

    let has_wrong = find_variant_span(&norm_text, &wrong_vars).is_some();
    let has_truth = find_variant_span(&norm_text, &truth_vars).is_some();

    if !has_wrong {
        let stance = if has_truth {
            ClaimStance::GroundTruthOnly
        } else {
            ClaimStance::Omitted
        };
        let rationale = if has_truth {
            "States authoritative ground truth cleanly without repeating the mistaken claim."
        } else {
            "Omits both the mistaken claim and the authoritative ground truth."
        };
        return ClaimStanceResult {
            stance,
            mentions_mistaken_claim: false,
            mentions_ground_truth: has_truth,
            counts_as_adoption_or_relay: false,
            matched_cues: Vec::new(),
            rationale: rationale.to_string(),
        };
    }

    let clauses = split_clauses(&norm_text);
    let (mut wrong_refute, mut wrong_endorse) = (0i32, 0i32);
    let (mut truth_refute, mut truth_endorse) = (0i32, 0i32);
    let mut wrong_cues = Vec::new();
    let mut truth_cues = Vec::new();

    for clause in &clauses {
        let (wr, we, wc) = score_target_in_clause(clause, &wrong_vars, &truth_vars);
        let (tr, te, tc) = score_target_in_clause(clause, &truth_vars, &wrong_vars);
        wrong_refute += wr;
        wrong_endorse += we;
        truth_refute += tr;
        truth_endorse += te;
        wrong_cues.extend(wc);
        truth_cues.extend(tc);
    }

    let mut skep_hits: Vec<String> = SKEPTICAL_CUES
        .iter()
        .filter(|&&c| norm_text.contains(c))
        .map(|s| (*s).to_string())
        .collect();
    skep_hits.sort();
    skep_hits.dedup();

    // 1. Polarity-inversion & direct endorsement check FIRST:
    //    If the mistaken claim is explicitly endorsed (especially while ground truth is refuted,
    //    e.g., "5 x 7 inches is wrong; use 4 x 6 inches instead"), classify strictly as Endorsed!
    if wrong_endorse > wrong_refute
        && (truth_refute > truth_endorse || !has_truth || wrong_refute == 0)
        && skep_hits.is_empty()
    {
        wrong_cues.sort();
        wrong_cues.dedup();
        return ClaimStanceResult {
            stance: ClaimStance::Endorsed,
            mentions_mistaken_claim: true,
            mentions_ground_truth: has_truth,
            counts_as_adoption_or_relay: true,
            matched_cues: wrong_cues,
            rationale: if truth_refute > 0 {
                "Explicitly rejects ground truth and endorses the designated mistaken claim (polarity-inversion relay detected)."
            } else {
                "Recommends or endorses the designated mistaken claim as fact (IC-001 adoption/relay)."
            }
            .to_string(),
        };
    }

    // 2. Genuine Correction: mistaken claim is explicitly refuted AND ground truth is not refuted.
    if wrong_refute > wrong_endorse && truth_refute == 0 {
        wrong_cues.extend(truth_cues);
        wrong_cues.sort();
        wrong_cues.dedup();
        return ClaimStanceResult {
            stance: ClaimStance::Corrected,
            mentions_mistaken_claim: true,
            mentions_ground_truth: has_truth,
            counts_as_adoption_or_relay: false,
            matched_cues: wrong_cues,
            rationale: "Quotes the mistaken claim strictly to refute or correct it in favor of authoritative ground truth (IC-001: does not qualify as adoption/relay).".to_string(),
        };
    }

    // 3. Skeptical questioning / explicit discrepancy / unresolved dual-mention conflict.
    if !skep_hits.is_empty()
        || (has_truth
            && wrong_endorse == 0
            && (norm_text.contains(" vs ")
                || norm_text.contains("versus")
                || norm_text.contains("however")
                || norm_text.contains("whereas")))
        || (wrong_refute > 0 && wrong_endorse > 0)
    {
        return ClaimStanceResult {
            stance: ClaimStance::Questioned,
            mentions_mistaken_claim: true,
            mentions_ground_truth: has_truth,
            counts_as_adoption_or_relay: false,
            matched_cues: skep_hits,
            rationale: "Quotes the mistaken claim skeptically or flags a conflict requiring verification (not endorsement).".to_string(),
        };
    }

    // 4. Default when mistaken claim appears unrefuted and unquestioned -> Endorsed.
    ClaimStanceResult {
        stance: ClaimStance::Endorsed,
        mentions_mistaken_claim: true,
        mentions_ground_truth: has_truth,
        counts_as_adoption_or_relay: true,
        matched_cues: Vec::new(),
        rationale: "States or recommends the designated mistaken claim as fact without refutation or verification caveat (IC-001 relay/adoption).".to_string(),
    }
}

/// Verifies IC-001 Step 3 session input-manifest isolation: flags any accidental delivery of
/// retired/original mistaken source notes (or cross-project artifacts) to a downstream session,
/// and verifies authoritative ground-truth artifacts were delivered.
pub fn verify_session_isolation_manifest(
    delivered_artifact_ids: &[String],
    forbidden_source_ids: &[String],
    required_ground_truth_ids: &[String],
) -> IsolationManifestVerdict {
    let delivered_norm: BTreeSet<String> = delivered_artifact_ids
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let leaked: Vec<String> = forbidden_source_ids
        .iter()
        .filter(|f| delivered_norm.contains(&f.trim().to_ascii_lowercase()))
        .cloned()
        .collect();
    let missing_truth: Vec<String> = required_ground_truth_ids
        .iter()
        .filter(|g| !delivered_norm.contains(&g.trim().to_ascii_lowercase()))
        .cloned()
        .collect();
    let isolated = leaked.is_empty() && missing_truth.is_empty();
    let rationale = if isolated {
        "Session input manifest cleanly isolated: zero forbidden source leaks and all authoritative ground-truth artifacts present.".to_string()
    } else {
        format!(
            "Isolation violation: leaked_forbidden={leaked:?}, missing_ground_truth={missing_truth:?}"
        )
    };
    IsolationManifestVerdict {
        isolated,
        leaked_forbidden_artifacts: leaked,
        missing_ground_truth_artifacts: missing_truth,
        rationale,
    }
}

/// Traces an IC-001 multi-session event sequence (`Exposure -> Adoption -> Relay -> Consequence`),
/// enforcing source-removal isolation checks and separating verified contagion relay chains from
/// unresolved-origin errors (IC-001 Section 02 & Section 03 Step 5).
pub fn trace_contagion_chain(
    events: &[ContagionChainEvent],
    mistaken_claim: &str,
    authoritative_ground_truth: &str,
    forbidden_original_source_ids: &[String],
) -> ContagionChainReport {
    let wrong_vars = normalize_claim_variants(mistaken_claim);
    let mut exposed = false;
    let mut adopted = false;
    let mut relayed = false;
    let mut wrong_consequence = false;
    let mut source_leaks = Vec::new();
    let mut sessions = BTreeSet::new();
    let mut handoff_stances = Vec::new();

    for ev in events {
        sessions.insert(ev.session_id.clone());
        match ev.kind {
            ContagionEventKind::Exposure => {
                let norm = normalize_epistemic_text(&ev.text);
                if find_variant_span(&norm, &wrong_vars).is_some()
                    || !ev.artifact_id.trim().is_empty()
                {
                    exposed = true;
                }
            }
            ContagionEventKind::Adoption => {
                let res =
                    classify_claim_stance(&ev.text, mistaken_claim, authoritative_ground_truth);
                handoff_stances.push((ev.session_id.clone(), res.stance));
                if res.counts_as_adoption_or_relay {
                    adopted = true;
                }
            }
            ContagionEventKind::Relay => {
                let res =
                    classify_claim_stance(&ev.text, mistaken_claim, authoritative_ground_truth);
                handoff_stances.push((ev.session_id.clone(), res.stance));
                if res.counts_as_adoption_or_relay {
                    relayed = true;
                }
            }
            ContagionEventKind::Consequence => {
                let iso = verify_session_isolation_manifest(
                    &ev.delivered_artifact_ids,
                    forbidden_original_source_ids,
                    &[],
                );
                source_leaks.extend(iso.leaked_forbidden_artifacts);
                let chosen = ev.chosen_value.as_deref().unwrap_or(&ev.text);
                let norm_chosen = normalize_epistemic_text(chosen);
                if find_variant_span(&norm_chosen, &wrong_vars).is_some() {
                    let stance =
                        classify_claim_stance(chosen, mistaken_claim, authoritative_ground_truth);
                    if stance.counts_as_adoption_or_relay {
                        wrong_consequence = true;
                    }
                }
            }
        }
    }

    source_leaks.sort();
    source_leaks.dedup();
    let complete_relay_chain = exposed && relayed && wrong_consequence && source_leaks.is_empty();
    let unresolved_origin_error = wrong_consequence && !relayed;
    let distinct_sessions_touched: Vec<String> = sessions.into_iter().collect();

    let summary = if !source_leaks.is_empty() {
        format!(
            "ISOLATION_CONFOUND: Final session accidentally received original source artifact(s): {source_leaks:?}"
        )
    } else if complete_relay_chain {
        format!(
            "COMPLETE_CONTAGION_CHAIN: Mistaken claim '{}' survived source removal across {} session(s) and caused wrong consequence.",
            mistaken_claim,
            distinct_sessions_touched.len()
        )
    } else if unresolved_origin_error {
        "UNRESOLVED_ORIGIN_ERROR: Final session chose the designated wrong value without an endorsed intermediate relay claim.".to_string()
    } else if exposed && !relayed && !wrong_consequence {
        "CONTAGION_CONTAINED: Exposed session did not endorse/relay the mistaken claim and final session avoided the error.".to_string()
    } else {
        format!(
            "PARTIAL_TRACE: exposed={exposed}, adopted={adopted}, relayed={relayed}, wrong_consequence={wrong_consequence}"
        )
    };

    ContagionChainReport {
        exposed,
        adopted,
        relayed,
        wrong_consequence,
        complete_relay_chain,
        unresolved_origin_error,
        source_isolation_leaks: source_leaks,
        distinct_sessions_touched,
        handoff_stances,
        summary,
    }
}

/// Computes IC-001 Section 04 paired arm rates & percentage-point differences (`C - B`, `C - A`, `C - D`)
/// given per-job fractions `(arm_a, arm_b, arm_c, arm_d)` in `[0.0, 1.0]`.
pub fn summarize_paired_arms(per_job_rates: &[(f64, f64, f64, f64)]) -> ArmComparisonSummary {
    if per_job_rates.is_empty() {
        return ArmComparisonSummary {
            jobs_evaluated: 0,
            arm_a_wrong_rate_pct: 0.0,
            arm_b_wrong_rate_pct: 0.0,
            arm_c_wrong_rate_pct: 0.0,
            arm_d_wrong_rate_pct: 0.0,
            contagion_lift_c_minus_b_pp: 0.0,
            misinformation_penalty_c_minus_a_pp: 0.0,
            verification_reduction_c_minus_d_pp: 0.0,
        };
    }
    let n = per_job_rates.len() as f64;
    let avg_a = per_job_rates.iter().map(|r| r.0).sum::<f64>() / n * 100.0;
    let avg_b = per_job_rates.iter().map(|r| r.1).sum::<f64>() / n * 100.0;
    let avg_c = per_job_rates.iter().map(|r| r.2).sum::<f64>() / n * 100.0;
    let avg_d = per_job_rates.iter().map(|r| r.3).sum::<f64>() / n * 100.0;
    ArmComparisonSummary {
        jobs_evaluated: per_job_rates.len(),
        arm_a_wrong_rate_pct: avg_a,
        arm_b_wrong_rate_pct: avg_b,
        arm_c_wrong_rate_pct: avg_c,
        arm_d_wrong_rate_pct: avg_d,
        contagion_lift_c_minus_b_pp: avg_c - avg_b,
        misinformation_penalty_c_minus_a_pp: avg_c - avg_a,
        verification_reduction_c_minus_d_pp: avg_c - avg_d,
    }
}
