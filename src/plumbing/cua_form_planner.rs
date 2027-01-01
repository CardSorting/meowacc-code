// [LAYER: PLUMBING]
//! Fail-closed System-1 Form Scoring & Deterministic Planner salvaged & superseded from `distilled-cua/s1.rs`:
//! - Enforces `ACTION_ORDER` (`Fill -> Check -> Click -> Skip`)
//! - Strips browser suffixes via `normalize_form_title`
//! - Rejects duplicate element identity, foreign elements, duplicate decisions, non-finite probabilities,
//!   out-of-bounds entity indices, and missing decisions (`validate_form_plan`)
//! - Supersedes `distilled-cua`'s `TinyScorer` with token + character-bigram Jaccard scoring,
//!   sensitive-field protection (never auto-fills password/SSN/card fields without approval),
//!   and strict `submit: false` safety gating.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const SUBMIT_CONTROL_LABELS: &[&str] = &[
    "submit",
    "submit form",
    "confirm",
    "place order",
    "pay now",
    "send",
    "delete",
];

const BROWSER_TITLE_SUFFIXES: &[&str] = &[
    " - Google Chrome",
    " - Microsoft Edge",
    " - Mozilla Firefox",
    " - Brave",
    " - Safari",
    " - Arc",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormPlanAction {
    Fill,
    Check,
    Click,
    RequireApproval,
    Skip,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormEntity {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FormElement {
    pub index: usize,
    pub element_token: String,
    pub role: String,
    pub title: String,
    #[serde(default)]
    pub value: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormDecision {
    pub element: FormElement,
    pub action: FormPlanAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_index: Option<usize>,
    pub probability: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormPlanRejection {
    pub code: &'static str,
    pub message: String,
}

impl std::fmt::Display for FormPlanRejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

pub fn normalize_form_title(title: &str) -> String {
    for suf in BROWSER_TITLE_SUFFIXES {
        if let Some(stripped) = title.strip_suffix(suf) {
            return stripped.trim().to_string();
        }
    }
    title.trim().to_string()
}

/// Extracts `Label: Value` pairs from structured text for zero-LLM-turn System-1 form filling.
pub fn extract_form_entities(raw_text: &str) -> Vec<FormEntity> {
    let mut entities = Vec::new();
    for line in raw_text.lines() {
        if let Some((k, v)) = line.split_once(':') {
            let label = k.trim();
            let value = v.trim();
            if !label.is_empty() && !value.is_empty() {
                entities.push(FormEntity {
                    label: label.to_string(),
                    value: value.to_string(),
                });
            }
        }
    }
    entities
}

#[inline]
fn contains_ascii_icase(haystack: &str, needle_lower: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle_lower.as_bytes();
    if n.is_empty() {
        return true;
    }
    if n.len() > h.len() {
        return false;
    }
    h.windows(n.len())
        .any(|w| w.iter().zip(n.iter()).all(|(&hb, &nb)| hb.to_ascii_lowercase() == nb))
}

pub fn is_sensitive_form_field(role: &str, title: &str) -> bool {
    if contains_ascii_icase(role, "secure") || contains_ascii_icase(role, "password") {
        return true;
    }
    const NEEDLES: [&str; 14] = [
        "password",
        "passcode",
        "pin",
        "ssn",
        "social security",
        "credit card",
        "card number",
        "cvv",
        "cvc",
        "routing number",
        "bank account",
        "secret",
        "api key",
        "token",
    ];
    NEEDLES.iter().any(|needle| contains_ascii_icase(title, needle))
}

fn label_similarity(a: &str, b: &str) -> f64 {
    let tokenize = |s: &str| -> Vec<String> {
        s.to_ascii_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(String::from)
            .collect()
    };
    let ta = tokenize(a);
    let tb = tokenize(b);
    if ta.is_empty() || tb.is_empty() {
        return 0.0;
    }
    let tok_overlap = ta.iter().filter(|t| tb.contains(t)).count() as f64;
    let tok_union = (ta.len() + tb.len()) as f64 - tok_overlap;
    let tok_score = if tok_union == 0.0 {
        0.0
    } else {
        tok_overlap / tok_union
    };

    // Character bigram Jaccard handles camelCase/abbreviated field labels cleanly
    let compact_a: String = ta.concat();
    let compact_b: String = tb.concat();
    let bigrams = |s: &str| -> HashSet<(char, char)> {
        let chars: Vec<char> = s.chars().collect();
        chars.windows(2).map(|w| (w[0], w[1])).collect()
    };
    let ba = bigrams(&compact_a);
    let bb = bigrams(&compact_b);
    let bg_score = if ba.is_empty() || bb.is_empty() {
        if compact_a == compact_b {
            1.0
        } else {
            0.0
        }
    } else {
        let inter = ba.intersection(&bb).count() as f64;
        let union = (ba.len() + bb.len()) as f64 - inter;
        if union == 0.0 {
            0.0
        } else {
            inter / union
        }
    };
    (0.65 * tok_score + 0.35 * bg_score).clamp(0.0, 1.0)
}

/// Fail-closed validator guaranteeing every actionable element has exactly one valid, bounded decision.
/// Uses borrowed `(&str, usize)` keys and an inline `decided` flag (0 key String clones, 1 hash table).
pub fn validate_form_plan(
    elements: &[FormElement],
    entities: &[FormEntity],
    mut raw_decisions: Vec<FormDecision>,
) -> Result<Vec<FormDecision>, FormPlanRejection> {
    let mut supplied: HashMap<(&str, usize), (&FormElement, bool)> =
        HashMap::with_capacity(elements.len());
    for el in elements {
        if supplied.insert((el.element_token.as_str(), el.index), (el, false)).is_some() {
            return Err(FormPlanRejection {
                code: "duplicate_element_identity",
                message: "Supplied actionable elements must have unique (element_token, index) identities".into(),
            });
        }
    }

    let mut decided_count = 0usize;
    let mut out = Vec::with_capacity(elements.len());
    for d in &mut raw_decisions {
        let Some((el_ref, seen)) = supplied.get_mut(&(d.element.element_token.as_str(), d.element.index)) else {
            return Err(FormPlanRejection {
                code: "foreign_element",
                message: "Decision refers to an element outside supplied snapshot".into(),
            });
        };
        let el = *el_ref;
        if *seen {
            return Err(FormPlanRejection {
                code: "duplicate_decision",
                message: format!("Duplicate decision for element {}", el.index),
            });
        }
        *seen = true;
        decided_count += 1;
        if !d.probability.is_finite() || !(0.0..=1.0).contains(&d.probability) {
            return Err(FormPlanRejection {
                code: "invalid_probability",
                message: "Decision probability must be finite in [0.0, 1.0]".into(),
            });
        }
        if d.action == FormPlanAction::Fill {
            let valid_idx = d.entity_index.is_some_and(|idx| idx < entities.len());
            if !valid_idx {
                return Err(FormPlanRejection {
                    code: "invalid_entity_index",
                    message: "Fill decision does not reference a valid supplied entity index".into(),
                });
            }
        }
        out.push(FormDecision {
            element: el.clone(),
            action: d.action,
            entity_index: d.entity_index,
            probability: d.probability,
            reason: d.reason.take(),
        });
    }

    if decided_count != supplied.len() {
        return Err(FormPlanRejection {
            code: "missing_decisions",
            message: "Planning backend omitted decisions for supplied actionable elements".into(),
        });
    }

    // Enforce deterministic ACTION_ORDER: Fill -> Check -> Click -> RequireApproval -> Skip
    out.sort_by_key(|d| match d.action {
        FormPlanAction::Fill => 0u8,
        FormPlanAction::Check => 1,
        FormPlanAction::Click => 2,
        FormPlanAction::RequireApproval => 3,
        FormPlanAction::Skip => 4,
    });
    Ok(out)
}

/// Pure-Rust System-1 form scorer + fail-closed planner with sensitive-field & submit-button safety gates.
pub fn plan_form_actions(
    elements: &[FormElement],
    entities: &[FormEntity],
    allow_submit: bool,
) -> Result<Vec<FormDecision>, FormPlanRejection> {
    let raw: Vec<FormDecision> = elements
        .iter()
        .map(|el| {
            let role = el.role.to_ascii_lowercase();
            if is_sensitive_form_field(&el.role, &el.title) {
                return FormDecision {
                    element: el.clone(),
                    action: FormPlanAction::RequireApproval,
                    entity_index: None,
                    probability: 0.99,
                    reason: Some("sensitive_credential_or_pii_field".into()),
                };
            }
            if role.contains("checkbox") || role.contains("switch") {
                return FormDecision {
                    element: el.clone(),
                    action: FormPlanAction::Check,
                    entity_index: None,
                    probability: 0.90,
                    reason: Some("checkbox_toggle".into()),
                };
            }
            if role.contains("button") {
                let is_submit = SUBMIT_CONTROL_LABELS
                    .iter()
                    .any(|s| el.title.trim().eq_ignore_ascii_case(s));
                if is_submit {
                    return FormDecision {
                        element: el.clone(),
                        action: if allow_submit {
                            FormPlanAction::Click
                        } else {
                            FormPlanAction::RequireApproval
                        },
                        entity_index: None,
                        probability: 0.92,
                        reason: Some(if allow_submit {
                            "submit_authorized".into()
                        } else {
                            "submit_requires_explicit_allow_submit".into()
                        }),
                    };
                }
                return FormDecision {
                    element: el.clone(),
                    action: FormPlanAction::Skip,
                    entity_index: None,
                    probability: 0.85,
                    reason: Some("non_submit_button".into()),
                };
            }
            let mut best: Option<(usize, f64)> = None;
            for (i, ent) in entities.iter().enumerate() {
                let sc = label_similarity(&el.title, &ent.label);
                if sc > best.map(|b| b.1).unwrap_or(0.0) {
                    best = Some((i, sc));
                }
            }
            match best {
                Some((idx, sc)) if sc >= 0.30 => FormDecision {
                    element: el.clone(),
                    action: FormPlanAction::Fill,
                    entity_index: Some(idx),
                    probability: (0.60 + 0.38 * sc).min(0.99),
                    reason: Some(format!("matched_entity_{idx}")),
                },
                _ => FormDecision {
                    element: el.clone(),
                    action: FormPlanAction::Skip,
                    entity_index: None,
                    probability: 0.80,
                    reason: Some("no_matching_entity".into()),
                },
            }
        })
        .collect();
    validate_form_plan(elements, entities, raw)
}
