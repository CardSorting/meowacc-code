// [LAYER: PLUMBING]
//! Pure stateless primitives for the GEN-3 Executive Authority Commission:
//! - Deterministic canonical SHA-256 content digests & hash-chained directive ledger math
//! - Proportionality classification (`routine` | `substantial` | `foundational`)
//! - Bounded BFS supersession-cycle detection & directive conflict analysis
//! - Mandatory mandate-preservation verification (zero silent PM drift)
//! - Executive ID impersonation guard (`EO-*` / `COMM-*`).

use crate::plumbing::titan_firewall::sha256_hex;
use std::collections::{BTreeSet, VecDeque};

pub const MAX_DIRECTIVE_CONFLICTS: usize = 32;
pub const MAX_SUPERSESSION_BFS_NODES: usize = 128;

/// Lightweight probe view of an existing active directive for pure conflict detection.
#[derive(Debug, Clone, Copy)]
pub struct DirectiveConflictProbe<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub scope_domains: &'a [String],
    pub required_actions: &'a [String],
    pub prohibitions: &'a [String],
}

/// Pure conflict report emitted when a candidate directive collides with an active directive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectiveConflict {
    pub existing_id: String,
    pub kind: String,
    pub detail: String,
}

/// Computes a deterministic SHA-256 content digest using length-prefixed framing to eliminate
/// concatenation ambiguity (`"ab" || "c"` != `"a" || "bc"`).
pub fn sha256_canonical_digest(parts: &[&str]) -> String {
    let mut buf = String::new();
    for part in parts {
        let trimmed = part.trim();
        buf.push_str(&trimmed.len().to_string());
        buf.push(':');
        buf.push_str(trimmed);
        buf.push('|');
    }
    sha256_hex(buf.as_bytes())
}

/// Extends the tamper-evident hash chain for the Executive Directive Ledger.
pub fn compute_ledger_chain_hash(
    prev_hash: &str,
    seq: u64,
    actor_bot_id: &str,
    action: &str,
    entity_id: &str,
    version: u32,
    content_digest: &str,
) -> String {
    let seq_s = seq.to_string();
    let ver_s = version.to_string();
    sha256_canonical_digest(&[
        prev_hash,
        &seq_s,
        actor_bot_id,
        action,
        entity_id,
        &ver_s,
        content_digest,
    ])
}

/// Sanitizes an executive directive identifier into an uppercase canonical slug.
pub fn normalize_directive_id(raw: &str, fallback_prefix: &str) -> String {
    let clean: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_uppercase()
            } else {
                '-'
            }
        })
        .take(48)
        .collect();
    let trimmed = clean.trim_matches('-').to_string();
    if trimmed.is_empty() {
        fallback_prefix.to_string()
    } else {
        trimmed
    }
}

/// Returns `true` if a PM documentation law ID tries to impersonate an Executive Order or Commission.
pub fn is_impersonating_executive_law_id(law_id: &str) -> bool {
    let up = law_id.trim().to_ascii_uppercase();
    up.starts_with("EO-")
        || up.starts_with("EO_")
        || up == "EO"
        || up.starts_with("COMM-")
        || up.starts_with("COMM_")
        || up.starts_with("COMMISSION-")
        || up.starts_with("MANDATE-")
}

/// Deterministically classifies undertaking proportionality (`"routine"` | `"substantial"` | `"foundational"`)
/// via the negation-aware clause reasoning parser in `src/plumbing/pragmatism_lexicon/governance_lexicon.rs`
/// (zero additive keyword scoring; negated phrases like "do NOT issue an executive order" stay routine).
pub fn classify_directive_weight(
    objective: &str,
    affected_zones: &[String],
    has_standing_coverage: bool,
) -> (&'static str, Vec<String>) {
    use crate::plumbing::pragmatism_lexicon::{parse_governance_signals, GovernanceLexCategory};
    let signals = parse_governance_signals(objective);
    let mut reasons = Vec::new();
    let unique_zones: BTreeSet<String> = affected_zones
        .iter()
        .map(|z| z.trim().to_ascii_uppercase())
        .filter(|z| !z.is_empty())
        .collect();

    if let Some((_, tag, _)) = signals
        .iter()
        .find(|(cat, _, _)| *cat == GovernanceLexCategory::FoundationalScope)
    {
        reasons.push(format!("foundational_scope:{tag}"));
        if unique_zones.len() >= 3 {
            reasons.push(format!("cross_zone_blast_radius:{}", unique_zones.len()));
        }
        return ("foundational", reasons);
    }

    if signals
        .iter()
        .any(|(cat, _, _)| *cat == GovernanceLexCategory::RoutineScope)
    {
        reasons.push("routine_scope".to_string());
        return ("routine", reasons);
    }

    if let Some((_, tag, _)) = signals
        .iter()
        .find(|(cat, _, _)| *cat == GovernanceLexCategory::ExplicitGovernance)
    {
        reasons.push(format!("explicit_governance:{tag}"));
        return if has_standing_coverage {
            reasons.push("covered_by_standing_directive".to_string());
            ("routine", reasons)
        } else {
            ("substantial", reasons)
        };
    }

    if let Some((_, tag, _)) = signals
        .iter()
        .find(|(cat, _, _)| *cat == GovernanceLexCategory::SecurityBoundary)
    {
        if unique_zones.len() >= 2 && !has_standing_coverage {
            reasons.push(format!("multi_zone_security_boundary:{tag}"));
            return ("substantial", reasons);
        }
    }

    reasons.push("default_routine_execution".to_string());
    ("routine", reasons)
}

/// Bounded BFS acyclicity check over `(newer_id, supersedes_older_id)` edges.
/// Returns `true` if adding `candidate_from -> candidate_to` would introduce a supersession cycle.
pub fn detect_supersession_cycle(
    edges: &[(String, String)],
    candidate_from: &str,
    candidate_to: &str,
) -> bool {
    let from_norm = candidate_from.trim().to_ascii_uppercase();
    let to_norm = candidate_to.trim().to_ascii_uppercase();
    if from_norm.is_empty() || to_norm.is_empty() {
        return false;
    }
    if from_norm == to_norm {
        return true;
    }
    let mut visited = BTreeSet::new();
    let mut queue = VecDeque::new();
    visited.insert(to_norm.clone());
    queue.push_back(to_norm);
    while let Some(curr) = queue.pop_front() {
        if visited.len() > MAX_SUPERSESSION_BFS_NODES {
            return true;
        }
        for (u, v) in edges {
            if u.trim().eq_ignore_ascii_case(&curr) {
                let next = v.trim().to_ascii_uppercase();
                if next == from_norm {
                    return true;
                }
                if visited.insert(next.clone()) {
                    queue.push_back(next);
                }
            }
        }
    }
    false
}

/// Detects duplicate active titles and required-vs-prohibited polarity conflicts across overlapping
/// scope domains before a new Executive Order or Commission is allowed to activate.
#[allow(clippy::too_many_arguments)]
pub fn detect_directive_conflicts(
    candidate_id: &str,
    candidate_title: &str,
    scope_domains: &[String],
    required_actions: &[String],
    prohibitions: &[String],
    supersedes_id: Option<&str>,
    amends_id: Option<&str>,
    existing: &[DirectiveConflictProbe<'_>],
) -> Vec<DirectiveConflict> {
    let cand_id_up = candidate_id.trim().to_ascii_uppercase();
    let cand_title_norm = normalize_phrase(candidate_title);
    let cand_domains: BTreeSet<String> = scope_domains
        .iter()
        .map(|d| d.trim().to_ascii_lowercase())
        .filter(|d| !d.is_empty())
        .collect();
    let cand_req_sets: Vec<(String, BTreeSet<String>)> = required_actions
        .iter()
        .map(|s| (s.clone(), significant_tokens(s)))
        .filter(|(_, t)| t.len() >= 2)
        .collect();
    let cand_proh_sets: Vec<(String, BTreeSet<String>)> = prohibitions
        .iter()
        .map(|s| (s.clone(), significant_tokens(s)))
        .filter(|(_, t)| t.len() >= 2)
        .collect();

    let mut conflicts = Vec::new();
    for probe in existing {
        let ex_up = probe.id.trim().to_ascii_uppercase();
        if ex_up == cand_id_up {
            continue;
        }
        if supersedes_id.is_some_and(|s| s.trim().eq_ignore_ascii_case(probe.id))
            || amends_id.is_some_and(|a| a.trim().eq_ignore_ascii_case(probe.id))
        {
            continue;
        }
        if !cand_title_norm.is_empty() && normalize_phrase(probe.title) == cand_title_norm {
            conflicts.push(DirectiveConflict {
                existing_id: probe.id.to_string(),
                kind: "duplicate_active_title".to_string(),
                detail: format!(
                    "Matches active directive '{}' with identical title '{}'; amend or supersede instead of duplicating.",
                    probe.id, probe.title
                ),
            });
            if conflicts.len() >= MAX_DIRECTIVE_CONFLICTS {
                return conflicts;
            }
        }
        let ex_domains: BTreeSet<String> = probe
            .scope_domains
            .iter()
            .map(|d| d.trim().to_ascii_lowercase())
            .filter(|d| !d.is_empty())
            .collect();
        let domains_overlap = cand_domains.is_empty()
            || ex_domains.is_empty()
            || !cand_domains.is_disjoint(&ex_domains);
        if !domains_overlap {
            continue;
        }
        for (req_raw, req_toks) in &cand_req_sets {
            for ex_proh in probe.prohibitions {
                let proh_toks = significant_tokens(ex_proh);
                if jaccard_overlap(req_toks, &proh_toks) >= 0.6 {
                    conflicts.push(DirectiveConflict {
                        existing_id: probe.id.to_string(),
                        kind: "requirement_vs_prohibition".to_string(),
                        detail: format!(
                            "Candidate requirement '{req_raw}' conflicts with active prohibition '{ex_proh}' in '{}'.",
                            probe.id
                        ),
                    });
                    if conflicts.len() >= MAX_DIRECTIVE_CONFLICTS {
                        return conflicts;
                    }
                }
            }
        }
        for (proh_raw, proh_toks) in &cand_proh_sets {
            for ex_req in probe.required_actions {
                let req_toks = significant_tokens(ex_req);
                if jaccard_overlap(proh_toks, &req_toks) >= 0.6 {
                    conflicts.push(DirectiveConflict {
                        existing_id: probe.id.to_string(),
                        kind: "prohibition_vs_requirement".to_string(),
                        detail: format!(
                            "Candidate prohibition '{proh_raw}' conflicts with active requirement '{ex_req}' in '{}'.",
                            probe.id
                        ),
                    });
                    if conflicts.len() >= MAX_DIRECTIVE_CONFLICTS {
                        return conflicts;
                    }
                }
            }
        }
    }
    conflicts
}

/// Deterministically verifies that a PM's Operational Plan explicitly maps every mandatory
/// acceptance criterion and constraint from the governing Executive Mandate.
pub fn verify_plan_preserves_mandate(
    mandate_criteria_ids: &[String],
    mandate_constraint_ids: &[String],
    plan_criteria_ids: &[String],
    plan_constraint_ids: &[String],
) -> (Vec<String>, Vec<String>) {
    let plan_c: BTreeSet<String> = plan_criteria_ids
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let plan_k: BTreeSet<String> = plan_constraint_ids
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let missing_criteria: Vec<String> = mandate_criteria_ids
        .iter()
        .filter(|id| {
            let clean = id.trim().to_ascii_lowercase();
            !clean.is_empty() && !plan_c.contains(&clean)
        })
        .cloned()
        .collect();
    let missing_constraints: Vec<String> = mandate_constraint_ids
        .iter()
        .filter(|id| {
            let clean = id.trim().to_ascii_lowercase();
            !clean.is_empty() && !plan_k.contains(&clean)
        })
        .cloned()
        .collect();
    (missing_criteria, missing_constraints)
}

/// Builds deterministic constraint IDs (`C1`, `C2`, ..., `P1`, `P2`, ...) for a mandate.
pub fn build_mandate_constraint_ids(constraints: &[String], prohibitions: &[String]) -> Vec<String> {
    let mut ids = Vec::with_capacity(constraints.len() + prohibitions.len());
    for i in 0..constraints.len() {
        ids.push(format!("C{}", i + 1));
    }
    for i in 0..prohibitions.len() {
        ids.push(format!("P{}", i + 1));
    }
    ids
}

/// Returns case-insensitive duplicate IDs from a slice of identifier strings.
pub fn find_duplicate_ids(ids: &[&str]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut dups = Vec::new();
    for raw in ids {
        let norm = raw.trim().to_ascii_uppercase();
        if norm.is_empty() {
            continue;
        }
        if !seen.insert(norm.clone()) && !dups.contains(&norm) {
            dups.push(norm);
        }
    }
    dups
}

/// Rejects empty, punctuation-only, or trivial placeholder evidence refs (`"ok"`, `"."`, `"n/a"`).
pub fn is_substantive_evidence_ref(raw: &str) -> bool {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    if trimmed.len() < 4 {
        return false;
    }
    if matches!(
        lower.as_str(),
        "none" | "null" | "todo" | "tbd" | "pass" | "passed" | "done" | "true" | "trust me" | "n/a"
    ) {
        return false;
    }
    trimmed.chars().filter(|c| c.is_ascii_alphanumeric()).count() >= 4
}

/// Single-source-of-truth canonical digest for an `ExecutiveOrder`.
#[allow(clippy::too_many_arguments)]
pub fn compute_order_content_digest(
    id: &str,
    version: u32,
    title: &str,
    outcome: &str,
    priority: &str,
    constraints: &[String],
    prohibitions: &[String],
    criteria_triples: &[(String, bool, String)],
) -> String {
    let ver_s = version.to_string();
    let crit_s = criteria_triples
        .iter()
        .map(|(cid, mand, stmt)| format!("{cid}:{mand}:{stmt}"))
        .collect::<Vec<_>>()
        .join("||");
    sha256_canonical_digest(&[
        id,
        &ver_s,
        title,
        outcome,
        priority,
        &constraints.join(";"),
        &prohibitions.join(";"),
        &crit_s,
    ])
}

/// Single-source-of-truth canonical digest for a `Commission`.
pub fn compute_commission_content_digest(
    id: &str,
    version: u32,
    title: &str,
    operational_responsibilities: &[String],
    quality_standards: &[String],
    prohibitions: &[String],
) -> String {
    let ver_s = version.to_string();
    sha256_canonical_digest(&[
        id,
        &ver_s,
        title,
        &operational_responsibilities.join(";"),
        &quality_standards.join(";"),
        &prohibitions.join(";"),
    ])
}

/// Single-source-of-truth canonical digest for an `ExecutiveMandate`.
#[allow(clippy::too_many_arguments)]
pub fn compute_mandate_content_digest(
    id: &str,
    version: u32,
    mission_id: &str,
    order_id: Option<&str>,
    order_version: Option<u32>,
    commission_versions: &[(String, u32)],
    weight_slug: &str,
    intended_outcome: &str,
    constraints: &[String],
    prohibitions: &[String],
    criteria_triples: &[(String, bool, String)],
) -> String {
    let ver_s = version.to_string();
    let ord_s = format!("{}:{}", order_id.unwrap_or("none"), order_version.unwrap_or(0));
    let comm_s = commission_versions
        .iter()
        .map(|(c, v)| format!("{c}:v{v}"))
        .collect::<Vec<_>>()
        .join(",");
    let crit_s = criteria_triples
        .iter()
        .map(|(cid, mand, stmt)| format!("{cid}:{mand}:{stmt}"))
        .collect::<Vec<_>>()
        .join("||");
    sha256_canonical_digest(&[
        id,
        &ver_s,
        mission_id,
        &ord_s,
        &comm_s,
        weight_slug,
        intended_outcome,
        &constraints.join(";"),
        &prohibitions.join(";"),
        &crit_s,
    ])
}

/// Single-source-of-truth canonical digest for an `OperationalPlan`.
pub fn compute_plan_content_digest(
    id: &str,
    mandate_id: &str,
    mandate_digest: &str,
    restated_objective: &str,
    workstreams: &[String],
    preserved_criteria_ids: &[String],
    preserved_constraint_ids: &[String],
) -> String {
    sha256_canonical_digest(&[
        id,
        mandate_id,
        mandate_digest,
        restated_objective,
        &workstreams.join(";"),
        &preserved_criteria_ids.join(","),
        &preserved_constraint_ids.join(","),
    ])
}

/// Single-source-of-truth canonical digest for an `ExecutiveAssessment`.
pub fn compute_assessment_content_digest(
    id: &str,
    mandate_id: &str,
    mandate_digest: &str,
    disposition_debug: &str,
    summary: &str,
) -> String {
    sha256_canonical_digest(&[id, mandate_id, mandate_digest, disposition_debug, summary])
}

fn normalize_phrase(text: &str) -> String {
    text.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn significant_tokens(text: &str) -> BTreeSet<String> {
    // Strip both grammatical stopwords AND polarity-framing verbs so opposite directives over the
    // same predicate (e.g. "Permit direct chat" vs "Forbid direct chat") achieve high overlap!
    let stopwords: BTreeSet<&'static str> = [
        "the", "and", "for", "with", "that", "this", "from", "into", "must", "not", "never",
        "always", "shall", "should", "will", "without", "may", "can", "all", "any", "are", "is",
        "be", "to", "of", "in", "on", "at", "by", "as", "or", "a", "an", "do", "no", "it",
        "allow", "permit", "enable", "require", "enforce", "mandate", "grant", "forbid", "ban",
        "prohibit", "disallow", "prevent", "block", "avoid", "deny", "restrict", "stop", "halt",
        "skip", "bypass", "disable",
    ]
    .into_iter()
    .collect();
    text.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| t.len() >= 3 && !stopwords.contains(t))
        .map(str::to_string)
        .collect()
}

fn jaccard_overlap(a: &BTreeSet<String>, b: &BTreeSet<String>) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let inter = a.intersection(b).count() as f64;
    let union = a.union(b).count() as f64;
    if union == 0.0 {
        0.0
    } else {
        inter / union
    }
}
