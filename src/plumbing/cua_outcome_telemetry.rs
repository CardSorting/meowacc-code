// [LAYER: PLUMBING]
//! Pure, zero-I/O Zenith Closed-Loop CUA Outcome Evaluators, Oscillation Detection &
//! Bounded `CuaEfficiencyLedger` (`Useful` vs `Neutral` vs `Wasteful`).

pub use crate::plumbing::cua_outcome_fingerprint::{compute_ax_state_hash, compute_state_fingerprint, extract_fingerprint_from_snapshot, format_signals, percentile_ms, ActionOutcomeClass, StateFingerprint, TransitionSignal, VerificationStatus};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::VecDeque;

const MAX_LATENCY_SAMPLES: usize = 256;
const MAX_RECENT_HISTORY: usize = 32;

/// Deterministic post-action state transition verdict attached to every browser/CUA response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionTransitionVerdict {
    pub state_changed: bool,
    pub outcome_class: ActionOutcomeClass,
    pub verification_status: VerificationStatus,
    pub signals: Vec<TransitionSignal>,
    pub reason: String,
    pub purpose: String,
    pub no_op_streak: u32,
    pub oscillation_detected: bool,
    pub settle_attempts: u32,
    pub settle_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovery_hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ActionHistoryEntry {
    kind: String,
    target_sig: String,
    hash_before: String,
    hash_after: String,
    class: ActionOutcomeClass,
}

/// Rolling session-level execution integrity & efficiency ledger (strictly bounded `O(1)` memory).
#[derive(Debug, Clone, Default)]
pub struct CuaEfficiencyLedger {
    pub total_actions: u64,
    pub useful_actions: u64,
    pub neutral_actions: u64,
    pub wasteful_actions: u64,
    pub inconclusive_actions: u64,
    pub redundant_snapshots: u64,
    pub no_op_clicks: u64,
    pub failed_fills: u64,
    pub boundary_scrolls: u64,
    pub checked_transitions: u64,
    pub recovered_failures: u64,
    pub oscillations_detected: u64,
    pub consecutive_no_ops: u32,
    pub last_state_hash: String,
    pub last_action_kind: String,
    pub last_target_sig: String,
    pub latencies_ms: VecDeque<u64>,
    recent_history: VecDeque<ActionHistoryEntry>,
}

impl CuaEfficiencyLedger {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    fn detect_oscillation(&self, kind: &str, target_sig: &str, hash_before: &str, hash_after: &str) -> bool {
        if kind == "snapshot" || hash_after.is_empty() {
            return false;
        }
        if !hash_before.is_empty() {
            let repeated_same = self
                .recent_history
                .iter()
                .rev()
                .take(8)
                .filter(|e| e.kind == kind && e.target_sig == target_sig && e.hash_before == hash_before)
                .count();
            if repeated_same >= 1 && hash_before == hash_after {
                return true;
            }
        }
        if !hash_before.is_empty() && hash_before != hash_after {
            let returns = self
                .recent_history
                .iter()
                .rev()
                .take(12)
                .filter(|e| e.kind != "snapshot" && e.hash_before == hash_after && e.hash_after != hash_after)
                .count();
            if returns >= 2 {
                return true;
            }
        }
        false
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record(&mut self, kind: &str, target_sig: &str, class: ActionOutcomeClass, status: VerificationStatus, elapsed_ms: u64, hash_before: &str, hash_after: Option<&str>) {
        self.total_actions = self.total_actions.saturating_add(1);
        if status == VerificationStatus::Inconclusive {
            self.inconclusive_actions = self.inconclusive_actions.saturating_add(1);
        }
        match class {
            ActionOutcomeClass::Useful => {
                if self.consecutive_no_ops > 0 {
                    self.recovered_failures = self.recovered_failures.saturating_add(1);
                }
                self.useful_actions = self.useful_actions.saturating_add(1);
                self.consecutive_no_ops = 0;
            }
            ActionOutcomeClass::Neutral => {
                self.neutral_actions = self.neutral_actions.saturating_add(1);
            }
            ActionOutcomeClass::Wasteful => {
                self.wasteful_actions = self.wasteful_actions.saturating_add(1);
                self.consecutive_no_ops = self.consecutive_no_ops.saturating_add(1);
            }
        }
        let after_str = hash_after.unwrap_or("");
        if !after_str.is_empty() {
            self.last_state_hash = after_str.to_string();
        }
        self.last_action_kind = kind.to_string();
        self.last_target_sig = target_sig.to_string();
        if self.latencies_ms.len() >= MAX_LATENCY_SAMPLES {
            self.latencies_ms.pop_front();
        }
        self.latencies_ms.push_back(elapsed_ms);
        if self.recent_history.len() >= MAX_RECENT_HISTORY {
            self.recent_history.pop_front();
        }
        self.recent_history.push_back(ActionHistoryEntry {
            kind: kind.to_string(),
            target_sig: target_sig.to_string(),
            hash_before: hash_before.to_string(),
            hash_after: after_str.to_string(),
            class,
        });
    }

    pub fn action_efficiency_pct(&self) -> f64 {
        if self.total_actions == 0 { return 100.0; }
        ((self.useful_actions as f64 / self.total_actions as f64) * 1000.0).round() / 10.0
    }

    pub fn redundant_rate_pct(&self) -> f64 {
        if self.total_actions == 0 { return 0.0; }
        ((self.wasteful_actions as f64 / self.total_actions as f64) * 1000.0).round() / 10.0
    }

    pub fn summary_json(&self) -> Value {
        let samples: Vec<u64> = self.latencies_ms.iter().copied().collect();
        json!({
            "totalActions": self.total_actions,
            "usefulActions": self.useful_actions,
            "neutralActions": self.neutral_actions,
            "wastefulActions": self.wasteful_actions,
            "inconclusiveActions": self.inconclusive_actions,
            "redundantSnapshots": self.redundant_snapshots,
            "noOpClicks": self.no_op_clicks,
            "failedFills": self.failed_fills,
            "boundaryScrolls": self.boundary_scrolls,
            "checkedTransitions": self.checked_transitions,
            "recoveredFailures": self.recovered_failures,
            "oscillationsDetected": self.oscillations_detected,
            "noOpStreak": self.consecutive_no_ops,
            "actionEfficiencyPct": self.action_efficiency_pct(),
            "redundantRatePct": self.redundant_rate_pct(),
            "medianLatencyMs": percentile_ms(&samples, 50.0),
            "p95LatencyMs": percentile_ms(&samples, 95.0),
        })
    }
}

/// Evaluates whether a `click` / `double_click` produced a verified UI transition.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_click_transition_fp(
    ledger: &mut CuaEfficiencyLedger,
    role: &str,
    label: &str,
    checked_before: Option<bool>,
    checked_after: Option<bool>,
    before: &StateFingerprint,
    after: &StateFingerprint,
    settle_attempts: u32,
    settle_ms: u64,
    elapsed_ms: u64,
) -> ActionTransitionVerdict {
    let mut signals = if before.is_valid() && after.is_valid() { before.diff_signals(after) } else { Vec::new() };
    let checked_changed = checked_before.is_some() && checked_after.is_some() && checked_before != checked_after;
    if checked_changed {
        signals.insert(0, TransitionSignal::CheckedToggled);
    }
    if !before.url.is_empty() && !after.url.is_empty() && before.url != after.url && !signals.contains(&TransitionSignal::UrlChanged) {
        signals.push(TransitionSignal::UrlChanged);
    }
    let target_sig = format!("{role}:{label}");
    let baselines_valid = before.is_valid() && after.is_valid();
    let oscillation = ledger.detect_oscillation("click", &target_sig, &before.combined_hash, &after.combined_hash);
    if oscillation {
        ledger.oscillations_detected = ledger.oscillations_detected.saturating_add(1);
    }

    let (state_changed, class, status, reason, purpose, hint) = if !signals.is_empty() {
        if checked_changed { ledger.checked_transitions = ledger.checked_transitions.saturating_add(1); }
        let sig_desc = format_signals(&signals);
        let hint = if oscillation {
            Some(format!("OSCILLATION_GUARD: clicking '{label}' cycled back to a previously seen UI state; verify you are not toggling back and forth."))
        } else {
            None
        };
        let purpose = if checked_changed {
            format!("Confirmed '{label}' toggled to {checked_after:?}; advance directly without redundant snapshot.")
        } else if signals.contains(&TransitionSignal::UrlChanged) {
            "Page navigated; inspect postSnapshot controls before next click.".to_string()
        } else {
            format!("Confirmed UI transition ({sig_desc}); proceed to next goal step.")
        };
        (true, ActionOutcomeClass::Useful, VerificationStatus::VerifiedTransition, format!("verified click transition ({sig_desc})"), purpose, hint)
    } else if checked_before == Some(true) && checked_after == Some(true) {
        ledger.no_op_clicks = ledger.no_op_clicks.saturating_add(1);
        (false, ActionOutcomeClass::Wasteful, VerificationStatus::PreconditionBlocked, format!("'{label}' was already checked before click"), format!("Skip '{label}' (already checked) and move to next incomplete control."), Some(format!("'{label}' was already selected/checked — advance to the next control or Save/Next instead of clicking it again.")))
    } else if !baselines_valid {
        (false, ActionOutcomeClass::Neutral, VerificationStatus::Inconclusive, "click dispatched without complete before/after baseline".to_string(), "Capture one snapshot if you need to confirm downstream UI changes.".to_string(), None)
    } else {
        ledger.no_op_clicks = ledger.no_op_clicks.saturating_add(1);
        let streak = ledger.consecutive_no_ops.saturating_add(1);
        let hint = if oscillation {
            format!("OSCILLATION_GUARD: repeated no-op click on '{label}' at identical state; choose a different control, fill missing required fields, or scroll.")
        } else if streak >= 2 {
            format!("STUCK_GUARD ({streak} consecutive no-op actions): clicking '{label}' produced zero UI change. Scroll, check if a required field is missing, or choose a different control — do NOT repeat this click.")
        } else {
            format!("Click on '{label}' produced no observable UI state change across {settle_attempts} probe(s); verify target visibility, modal obstruction, or disabled state before retrying.")
        };
        (false, ActionOutcomeClass::Wasteful, VerificationStatus::VerifiedNoOp, "verified zero UI state transition after click".to_string(), "Change strategy immediately; do not repeat the same click.".to_string(), Some(hint))
    };

    let after_hash = if after.is_valid() { Some(after.combined_hash.as_str()) } else { None };
    ledger.record("click", &target_sig, class, status, elapsed_ms, &before.combined_hash, after_hash);
    ActionTransitionVerdict { state_changed, outcome_class: class, verification_status: status, signals, reason, purpose, no_op_streak: ledger.consecutive_no_ops, oscillation_detected: oscillation, settle_attempts, settle_ms, recovery_hint: hint }
}

/// Legacy signature preserved for callers/tests passing raw URL + hash strings.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_click_transition(
    ledger: &mut CuaEfficiencyLedger, role: &str, label: &str, checked_before: Option<bool>, checked_after: Option<bool>,
    url_before: &str, url_after: &str, hash_before: &str, hash_after: &str, elapsed_ms: u64,
) -> ActionTransitionVerdict {
    let before = StateFingerprint { url: url_before.into(), combined_hash: hash_before.into(), controls_hash: hash_before.into(), ..Default::default() };
    let after = StateFingerprint { url: url_after.into(), combined_hash: hash_after.into(), controls_hash: hash_after.into(), ..Default::default() };
    evaluate_click_transition_fp(ledger, role, label, checked_before, checked_after, &before, &after, 1, elapsed_ms, elapsed_ms)
}

/// Evaluates whether a `fill` / `type` committed the intended text into the target field.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_fill_transition(
    ledger: &mut CuaEfficiencyLedger, label: &str, value_verified: Option<bool>, observed_chars: Option<usize>,
    expected_chars: usize, settle_attempts: u32, settle_ms: u64, elapsed_ms: u64,
) -> ActionTransitionVerdict {
    let target_sig = format!("fill:{label}");
    let prev_hash = ledger.last_state_hash.clone();
    let (state_changed, class, status, signals, reason, purpose, hint) = match value_verified {
        Some(true) => (true, ActionOutcomeClass::Useful, VerificationStatus::VerifiedTransition, vec![TransitionSignal::ValueVerified], format!("field '{label}' verified with {expected_chars} char(s) committed"), "Field value confirmed; proceed directly to next input or submit.".into(), None),
        Some(false) => {
            ledger.failed_fills = ledger.failed_fills.saturating_add(1);
            let obs = observed_chars.unwrap_or(0);
            (false, ActionOutcomeClass::Wasteful, VerificationStatus::VerifiedNoOp, Vec::new(), format!("field '{label}' did not reflect expected input (observed {obs} vs expected {expected_chars})"), "Re-focus target input or verify it is editable before retrying.".into(), Some(format!("Text did not commit into '{label}' (observed {obs} chars). Ensure field is focused, editable, and unobstructed.")))
        }
        None => (false, ActionOutcomeClass::Neutral, VerificationStatus::Inconclusive, Vec::new(), format!("dispatched {expected_chars} char(s) into '{label}' (live value probe unavailable)"), "Field input dispatched; verify on next snapshot if required.".into(), None),
    };
    ledger.record("fill", &target_sig, class, status, elapsed_ms, &prev_hash, None);
    ActionTransitionVerdict { state_changed, outcome_class: class, verification_status: status, signals, reason, purpose, no_op_streak: ledger.consecutive_no_ops, oscillation_detected: false, settle_attempts, settle_ms, recovery_hint: hint }
}

/// Evaluates whether a `scroll` revealed new viewport content or reached a scroll boundary.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_scroll_transition_fp(
    ledger: &mut CuaEfficiencyLedger, delta_y: i64, before: &StateFingerprint, after: &StateFingerprint,
    settle_attempts: u32, settle_ms: u64, elapsed_ms: u64,
) -> ActionTransitionVerdict {
    let scrolling_down = delta_y >= 0;
    let dir_sig = if scrolling_down { "down" } else { "up" };
    let baselines_valid = before.is_valid() && after.is_valid();
    let signals = if baselines_valid { before.diff_signals(after) } else { Vec::new() };
    let changed = !signals.is_empty();
    let at_boundary = baselines_valid && !changed && ((scrolling_down && after.offscreen_below == 0) || (!scrolling_down && after.offscreen_above == 0));
    let oscillation = ledger.detect_oscillation("scroll", dir_sig, &before.combined_hash, &after.combined_hash);
    if oscillation { ledger.oscillations_detected = ledger.oscillations_detected.saturating_add(1); }

    let (class, status, reason, purpose, hint) = if changed {
        let sig_desc = format_signals(&signals);
        let hint = if oscillation { Some("OSCILLATION_GUARD: scrolling cycled back to a previously visited viewport position; act on visible controls.".into()) } else { None };
        (ActionOutcomeClass::Useful, VerificationStatus::VerifiedTransition, format!("scroll updated viewport ({sig_desc})"), format!("Viewport updated (offscreenAbove={}, offscreenBelow={}); act on visible controls.", after.offscreen_above, after.offscreen_below), hint)
    } else if !baselines_valid {
        (ActionOutcomeClass::Neutral, VerificationStatus::Inconclusive, "scroll dispatched without complete viewport baseline".into(), "Observe viewport before scrolling further.".into(), None)
    } else if at_boundary {
        ledger.boundary_scrolls = ledger.boundary_scrolls.saturating_add(1);
        let edge = if scrolling_down { "bottom" } else { "top" };
        (ActionOutcomeClass::Wasteful, VerificationStatus::PreconditionBlocked, format!("scroll reached page {edge} boundary"), format!("Stop scrolling {dir_sig}; act on visible controls."), Some(format!("Already at the {edge} of the scrollable view — stop scrolling and act on visible controls.")))
    } else {
        ledger.boundary_scrolls = ledger.boundary_scrolls.saturating_add(1);
        (ActionOutcomeClass::Wasteful, VerificationStatus::VerifiedNoOp, "scroll produced no visible viewport or control shift".into(), "Reposition cursor over inner scroll pane or stop scrolling.".into(), Some("Inner scroll container may need cursor positioned over the form pane, or page is already fully visible.".into()))
    };
    let after_hash = if after.is_valid() { Some(after.combined_hash.as_str()) } else { None };
    ledger.record("scroll", dir_sig, class, status, elapsed_ms, &before.combined_hash, after_hash);
    ActionTransitionVerdict { state_changed: changed, outcome_class: class, verification_status: status, signals, reason, purpose, no_op_streak: ledger.consecutive_no_ops, oscillation_detected: oscillation, settle_attempts, settle_ms, recovery_hint: hint }
}

/// Legacy signature preserved for callers/tests passing raw hash strings & offscreen counts.
pub fn evaluate_scroll_transition(
    ledger: &mut CuaEfficiencyLedger, delta_y: i64, hash_before: &str, hash_after: &str,
    offscreen_above: usize, offscreen_below: usize, elapsed_ms: u64,
) -> ActionTransitionVerdict {
    let before = StateFingerprint { combined_hash: hash_before.into(), controls_hash: hash_before.into(), offscreen_above, offscreen_below, ..Default::default() };
    let after = StateFingerprint { combined_hash: hash_after.into(), controls_hash: hash_after.into(), offscreen_above, offscreen_below, ..Default::default() };
    evaluate_scroll_transition_fp(ledger, delta_y, &before, &after, 1, elapsed_ms, elapsed_ms)
}

/// Evaluates `navigate` / `back` / `forward` / `reload` against pre/post URL & DOM fingerprint.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_navigation_transition(
    ledger: &mut CuaEfficiencyLedger, action: &str, target_url: &str, before: &StateFingerprint,
    after: &StateFingerprint, settle_attempts: u32, settle_ms: u64, elapsed_ms: u64,
) -> ActionTransitionVerdict {
    let mut signals = if before.is_valid() && after.is_valid() { before.diff_signals(after) } else { Vec::new() };
    let needle = target_url.split('?').next().unwrap_or(target_url).trim_end_matches('/').to_ascii_lowercase();
    let target_matched = !needle.is_empty() && !after.url.is_empty() && after.url.to_ascii_lowercase().contains(&needle);
    let committed = target_matched || signals.contains(&TransitionSignal::UrlChanged) || (action == "reload" && after.is_valid()) || (!before.is_valid() && after.is_valid() && !after.url.is_empty());
    if committed && !signals.contains(&TransitionSignal::NavigationCommitted) {
        signals.insert(0, TransitionSignal::NavigationCommitted);
    }
    let (state_changed, class, status, reason, purpose, hint) = if committed {
        (true, ActionOutcomeClass::Useful, VerificationStatus::VerifiedTransition, format!("{action} landed on '{}' ({} controls)", after.url, after.element_count), "Navigation confirmed; act directly on returned interactiveElements.".into(), None)
    } else if !after.is_valid() {
        (false, ActionOutcomeClass::Neutral, VerificationStatus::Inconclusive, format!("{action} dispatched; post-navigation state unreadable"), "Run wait_for or snapshot once page finishes loading.".into(), None)
    } else {
        (false, ActionOutcomeClass::Wasteful, VerificationStatus::VerifiedNoOp, format!("{action} stayed on '{}'", after.url), "Check URL, redirect, or unsaved-changes dialog.".into(), Some(format!("Page stayed on '{}' after {action}; check for an unsaved-changes prompt or invalid URL.", after.url)))
    };
    let after_hash = if after.is_valid() { Some(after.combined_hash.as_str()) } else { None };
    ledger.record(action, target_url, class, status, elapsed_ms, &before.combined_hash, after_hash);
    ActionTransitionVerdict { state_changed, outcome_class: class, verification_status: status, signals, reason, purpose, no_op_streak: ledger.consecutive_no_ops, oscillation_detected: false, settle_attempts, settle_ms, recovery_hint: hint }
}

/// Evaluates `select_option`, `press`/`key`, or `upload_file` against observed pre/post state.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_generic_action_transition(
    ledger: &mut CuaEfficiencyLedger, action: &str, target_sig: &str, explicit_signal: Option<TransitionSignal>,
    before: &StateFingerprint, after: &StateFingerprint, settle_attempts: u32, settle_ms: u64, elapsed_ms: u64,
) -> ActionTransitionVerdict {
    let baselines_valid = before.is_valid() && after.is_valid();
    let mut signals = if baselines_valid { before.diff_signals(after) } else { Vec::new() };
    if let Some(sig) = explicit_signal {
        if !signals.contains(&sig) { signals.insert(0, sig); }
    }
    let (state_changed, class, status, reason, purpose, hint) = if !signals.is_empty() {
        let sig_desc = format_signals(&signals);
        (true, ActionOutcomeClass::Useful, VerificationStatus::VerifiedTransition, format!("{action} verified ({sig_desc})"), format!("{action} confirmed; advance to next step."), None)
    } else if !baselines_valid {
        (false, ActionOutcomeClass::Neutral, VerificationStatus::Inconclusive, format!("{action} dispatched without complete pre/post baseline"), "Verify state on next snapshot if downstream steps depend on it.".into(), None)
    } else {
        (false, ActionOutcomeClass::Wasteful, VerificationStatus::VerifiedNoOp, format!("{action} on '{target_sig}' produced zero observable UI change"), format!("Adjust target or strategy before retrying {action}."), Some(format!("{action} ('{target_sig}') caused no observable UI transition; check focus or active modal.")))
    };
    let after_hash = if after.is_valid() { Some(after.combined_hash.as_str()) } else { None };
    ledger.record(action, target_sig, class, status, elapsed_ms, &before.combined_hash, after_hash);
    ActionTransitionVerdict { state_changed, outcome_class: class, verification_status: status, signals, reason, purpose, no_op_streak: ledger.consecutive_no_ops, oscillation_detected: false, settle_attempts, settle_ms, recovery_hint: hint }
}

/// Evaluates whether a standalone `snapshot` call observed fresh state or was a redundant duplicate
/// (catching both `snapshot -> snapshot` AND `click/navigate/scroll/press/select_option -> snapshot`
/// when the preceding action already returned an identical `stateHash`!).
pub fn evaluate_snapshot_novelty(ledger: &mut CuaEfficiencyLedger, state_hash: &str, elapsed_ms: u64) -> ActionTransitionVerdict {
    let prev_returned_snapshot = matches!(
        ledger.last_action_kind.as_str(),
        "snapshot"
            | "click"
            | "double_click"
            | "navigate"
            | "goto"
            | "open"
            | "scroll"
            | "press"
            | "key"
            | "select_option"
            | "back"
            | "forward"
            | "reload"
    );
    let redundant = !state_hash.is_empty() && ledger.last_state_hash == state_hash && prev_returned_snapshot;
    let prev_hash = ledger.last_state_hash.clone();
    let (class, status, reason, purpose, hint) = if redundant {
        ledger.redundant_snapshots = ledger.redundant_snapshots.saturating_add(1);
        (ActionOutcomeClass::Wasteful, VerificationStatus::VerifiedNoOp, "redundant snapshot over unchanged UI state".into(), "Stop re-observing; act directly on visible som_id controls.".into(), Some("UI state is unchanged since the last snapshot — act directly on visible som_id controls instead of re-observing.".into()))
    } else {
        (ActionOutcomeClass::Neutral, VerificationStatus::Observed, "observed current UI state".into(), "Grounded current UI controls; select next mutating action.".into(), None)
    };
    ledger.record("snapshot", "page", class, status, elapsed_ms, &prev_hash, Some(state_hash));
    ActionTransitionVerdict { state_changed: !redundant, outcome_class: class, verification_status: status, signals: Vec::new(), reason, purpose, no_op_streak: ledger.consecutive_no_ops, oscillation_detected: false, settle_attempts: 1, settle_ms: elapsed_ms, recovery_hint: hint }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outcome_telemetry_distinguishes_useful_neutral_wasteful_and_detects_stuck_loops() {
        let mut ledger = CuaEfficiencyLedger::default();
        let h1 = compute_ax_state_hash("https://play.google.com/console/app-content", &[json!({"role":"radiobutton","label":"No","checked":false})], "Advertising ID");
        let h2 = compute_ax_state_hash("https://play.google.com/console/app-content", &[json!({"role":"radiobutton","label":"No","checked":true})], "Advertising ID");
        assert_ne!(h1, h2);
        assert_eq!(evaluate_snapshot_novelty(&mut ledger, &h1, 14).outcome_class, ActionOutcomeClass::Neutral);
        assert_eq!(evaluate_snapshot_novelty(&mut ledger, &h1, 14).outcome_class, ActionOutcomeClass::Wasteful);
        let c_ok = evaluate_click_transition(&mut ledger, "radiobutton", "No", Some(false), Some(true), "https://play.google.com/a", "https://play.google.com/a", &h1, &h2, 42);
        assert!(c_ok.state_changed && c_ok.signals.contains(&TransitionSignal::CheckedToggled));
        assert_eq!(ledger.recovered_failures, 1);
        let c_noop1 = evaluate_click_transition(&mut ledger, "radiobutton", "No", Some(true), Some(true), "https://play.google.com/a", "https://play.google.com/a", &h2, &h2, 40);
        assert_eq!(c_noop1.verification_status, VerificationStatus::PreconditionBlocked);
        let c_noop2 = evaluate_click_transition(&mut ledger, "button", "Save", None, None, "https://play.google.com/a", "https://play.google.com/a", &h2, &h2, 41);
        assert_eq!(c_noop2.no_op_streak, 2);
        assert!(c_noop2.recovery_hint.as_deref().unwrap_or("").contains("STUCK_GUARD"));
        let sc = evaluate_scroll_transition(&mut ledger, 500, &h2, &h2, 3, 0, 120);
        assert_eq!(sc.verification_status, VerificationStatus::PreconditionBlocked);
        assert_eq!(percentile_ms(&[10, 20, 30, 40, 100], 50.0), 30);
        assert_eq!(percentile_ms(&[10, 20, 30, 40, 100], 95.0), 100);
    }

    #[test]
    fn fingerprint_detects_focus_enabled_scroll_dialogs_and_ignores_live_clock_noise() {
        let base_els = vec![
            json!({"role":"textfield","label":"Email","focused":false,"enabled":true,"bounds":[10,100,200,32]}),
            json!({"role":"button","label":"Save","focused":false,"enabled":false,"bounds":[10,160,80,32]}),
        ];
        let fp1 = compute_state_fingerprint("https://app.test/form", &base_els, "Clock 12:34:56 Ready", Some((0, 0)), 0, 5, &[]);
        let fp_clock = compute_state_fingerprint("https://app.test/form", &base_els, "Clock 12:34:57 Ready", Some((0, 0)), 0, 5, &[]);
        assert_eq!(fp1.combined_hash, fp_clock.combined_hash);
        let focused_els = vec![
            json!({"role":"textfield","label":"Email","focused":true,"enabled":true,"bounds":[10,100,200,32]}),
            json!({"role":"button","label":"Save","focused":false,"enabled":false,"bounds":[10,160,80,32]}),
        ];
        let fp_focus = compute_state_fingerprint("https://app.test/form", &focused_els, "Clock 12:34:57 Ready", Some((0, 0)), 0, 5, &[]);
        assert!(fp1.diff_signals(&fp_focus).contains(&TransitionSignal::FocusMoved));
        let enabled_els = vec![
            json!({"role":"textfield","label":"Email","focused":true,"enabled":true,"bounds":[10,100,200,32]}),
            json!({"role":"button","label":"Save","focused":false,"enabled":true,"bounds":[10,160,80,32]}),
        ];
        let fp_en = compute_state_fingerprint("https://app.test/form", &enabled_els, "Clock 12:34:57 Ready", Some((0, 0)), 0, 5, &[]);
        assert!(fp_focus.diff_signals(&fp_en).contains(&TransitionSignal::EnabledStateChanged));
        let fp_scroll = compute_state_fingerprint("https://app.test/form", &enabled_els, "Clock 12:34:57 Ready", Some((0, 320)), 2, 3, &[]);
        assert!(fp_en.diff_signals(&fp_scroll).contains(&TransitionSignal::ViewportScrolled));
        let fp_dlg = compute_state_fingerprint("https://app.test/form", &enabled_els, "Clock 12:34:57 Ready", Some((0, 320)), 2, 3, &[json!("Unsaved changes")]);
        assert!(fp_scroll.diff_signals(&fp_dlg).contains(&TransitionSignal::DialogChanged));
    }

    #[test]
    fn missing_baselines_are_inconclusive_never_wasteful_and_oscillation_is_caught() {
        let mut ledger = CuaEfficiencyLedger::default();
        let empty = StateFingerprint::default();
        let inc = evaluate_click_transition_fp(&mut ledger, "button", "Next", None, None, &empty, &empty, 1, 10, 12);
        assert_eq!(inc.outcome_class, ActionOutcomeClass::Neutral);
        assert_eq!(inc.verification_status, VerificationStatus::Inconclusive);
        assert_eq!(ledger.consecutive_no_ops, 0);
        assert!(evaluate_fill_transition(&mut ledger, "Email", Some(true), Some(14), 14, 1, 8, 15).state_changed);
        assert_eq!(evaluate_fill_transition(&mut ledger, "Email", Some(false), Some(0), 14, 4, 120, 130).outcome_class, ActionOutcomeClass::Wasteful);
        let fp_a = StateFingerprint { combined_hash: "aaaaaaaaaaaaaaaa".into(), controls_hash: "aaaa".into(), ..Default::default() };
        let fp_b = StateFingerprint { combined_hash: "bbbbbbbbbbbbbbbb".into(), controls_hash: "bbbb".into(), ..Default::default() };
        let _ = evaluate_click_transition_fp(&mut ledger, "tab", "Tab B", None, None, &fp_a, &fp_b, 1, 10, 10);
        let _ = evaluate_click_transition_fp(&mut ledger, "tab", "Tab A", None, None, &fp_b, &fp_a, 1, 10, 10);
        let _ = evaluate_click_transition_fp(&mut ledger, "tab", "Tab B", None, None, &fp_a, &fp_b, 1, 10, 10);
        let cyc = evaluate_click_transition_fp(&mut ledger, "tab", "Tab A", None, None, &fp_b, &fp_a, 1, 10, 10);
        assert!(cyc.oscillation_detected);
        ledger.reset();
        assert_eq!(ledger.total_actions, 0);
    }
}
