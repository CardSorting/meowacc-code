// [LAYER: PLUMBING]
//! Zero-allocation CUA hysteresis in-place scanners and unified epistemic settlement
//! outcome classification shared identically across `computer_use`, `browser_use`,
//! and `spatial_interact` (`0%` I/O, zero intermediate `Vec<String>` clones).

use crate::plumbing::cua_context_budget::fold_cua_payload_in_place;
use crate::plumbing::cua_hardening::prune_older_base64_screenshots;
use serde_json::Value;

const MIN_FOLDABLE_SNAPSHOT_CHARS: usize = 600;

/// Zero-allocation check for inline base64 screenshot payloads inside a serialized message.
#[inline]
pub fn has_screenshot_marker(s: &str) -> bool {
    s.contains("data:image/")
        || s.contains("\"screenshot_base64\"")
        || s.contains("\"screenshotPngBase64\"")
        || s.contains("\"screenshotDataUrl\"")
}

/// Zero-allocation check for foldable CUA DOM/AX/eval/text payloads inside a serialized message.
#[inline]
pub fn is_foldable_cua_snapshot_str(s: &str) -> bool {
    s.len() >= MIN_FOLDABLE_SNAPSHOT_CHARS
        && (s.contains("\"interactiveElements\"")
            || s.contains("\"postSnapshot\"")
            || s.contains("\"latestSnapshot\"")
            || s.contains("\"ariaYaml\"")
            || (s.contains("\"nodes\"") && s.contains("\"a11y"))
            || (s.contains("\"backend\":\"chrome_cdp\"")
                && (s.contains("\"text\":") || s.contains("\"action\":\"eval\"")))
            || (s.contains("\"textDigest\"") && s.contains("\"stateHash\"")))
        && !s.contains("\"cuaSnapshotFolded\":true")
}

/// Zero-allocation fast-path hysteresis screenshot pruner operating directly over `&mut [T]`
/// (e.g., `&mut [SessionMessage]`). Performs **0 heap allocations** whenever matching count is
/// `<= keep_recent` or `< min_trigger_screenshots` (eliminating per-round full-history `Vec<String>` clones!).
pub fn prune_older_screenshots_in_place<T>(
    items: &mut [T],
    get: fn(&T) -> &str,
    get_mut: fn(&mut T) -> &mut String,
    keep_recent: usize,
    min_trigger_screenshots: usize,
) -> usize {
    let mut match_count = 0usize;
    for item in items.iter() {
        if has_screenshot_marker(get(item)) {
            match_count += 1;
        }
    }
    if match_count <= keep_recent {
        return 0;
    }
    if min_trigger_screenshots > 0 && match_count < min_trigger_screenshots {
        return 0;
    }
    let to_prune = match_count.saturating_sub(keep_recent);
    let mut seen = 0usize;
    let mut pruned = 0usize;
    for item in items.iter_mut() {
        if has_screenshot_marker(get(item)) {
            seen += 1;
            if seen <= to_prune {
                let slot = get_mut(item);
                let mut single = [std::mem::take(slot)];
                let p = prune_older_base64_screenshots(&mut single, 0);
                *slot = std::mem::take(&mut single[0]);
                if p > 0 {
                    pruned += 1;
                }
            }
        }
    }
    pruned
}

/// Zero-allocation fast-path hysteresis CUA DOM/AX snapshot folder operating directly over `&mut [T]`.
/// Performs **0 heap allocations** whenever foldable snapshot count is `<= keep_recent` or
/// `< min_trigger_snapshots` (eliminating per-round full-history `Vec<String>` and `Vec<usize>` clones!).
pub fn fold_older_cua_snapshots_in_place<T>(
    items: &mut [T],
    get: fn(&T) -> &str,
    get_mut: fn(&mut T) -> &mut String,
    keep_recent: usize,
    min_trigger_snapshots: usize,
) -> usize {
    let mut match_count = 0usize;
    for item in items.iter() {
        if is_foldable_cua_snapshot_str(get(item)) {
            match_count += 1;
        }
    }
    if match_count <= keep_recent {
        return 0;
    }
    if min_trigger_snapshots > 0 && match_count < min_trigger_snapshots {
        return 0;
    }
    let to_fold = match_count.saturating_sub(keep_recent);
    let mut seen = 0usize;
    let mut folded = 0usize;
    for item in items.iter_mut() {
        if is_foldable_cua_snapshot_str(get(item)) {
            seen += 1;
            if seen <= to_fold {
                let slot = get_mut(item);
                if let Ok(mut parsed) = serde_json::from_str::<Value>(slot.as_str()) {
                    if fold_cua_payload_in_place(&mut parsed) {
                        if let Ok(compact) = serde_json::to_string(&parsed) {
                            *slot = compact;
                            folded += 1;
                        }
                    }
                }
            }
        }
    }
    folded
}

/// Unified epistemic CUA action settlement classification used identically across
/// `computer_use` (native + virtual + orchestrate), `browser_use` (single + batch step),
/// and `spatial_interact` so no-ops and blocked preconditions NEVER falsely settle as
/// `DeltaObserved` (blocking legitimate recovery retries) and verified transitions ALWAYS
/// promote cleanly to `PredicateVerified`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CuaOutcomeTier {
    PredicateVerified,
    DeltaObserved,
    Aborted,
    UnknownAmbiguous,
}

/// Pure zero-allocation classifier inspecting a CUA execution payload's epistemic verdict,
/// `environmentalDeltas`, `assuranceReceipt`, `status`, `effect`, and `ok`/`success` fields.
/// Returns `(tier, delta_count, reason_slice)`.
pub fn classify_cua_execution_outcome<'a>(
    payload: &'a Value,
    default_ok: bool,
    default_reason: &'a str,
) -> (CuaOutcomeTier, usize, &'a str) {
    let status_str = payload.get("status").and_then(Value::as_str).unwrap_or("");
    if status_str == "MISSING_FIELD_DATA_REQUIRED"
        || status_str == "MISSING_FIELD_USER_INPUT_REQUIRED"
        || status_str == "USER_SKIPPED_FIELD"
    {
        return (CuaOutcomeTier::Aborted, 0, status_str);
    }

    let effect_str = payload.get("effect").and_then(Value::as_str).unwrap_or("");
    if matches!(
        effect_str,
        "refused" | "ownership_rejected" | "focus_trap_blocked" | "no_op"
    ) {
        return (CuaOutcomeTier::Aborted, 0, effect_str);
    }

    let verdict = payload.get("transitionVerdict");
    let v_status = verdict
        .and_then(|v| v.get("verificationStatus"))
        .and_then(Value::as_str);
    let signals_len = verdict
        .and_then(|v| v.get("signals"))
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let v_reason = verdict
        .and_then(|v| v.get("reason"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_reason);

    match v_status {
        Some("verified_transition") => {
            return (CuaOutcomeTier::PredicateVerified, signals_len.max(1), v_reason);
        }
        Some("verified_no_op") | Some("precondition_blocked") => {
            // Neither a verified no-op nor a blocked precondition mutated the target;
            // settling as `Aborted` ensures the agent can fix state and retry cleanly!
            return (CuaOutcomeTier::Aborted, 0, v_reason);
        }
        Some("inconclusive") => {
            return (CuaOutcomeTier::UnknownAmbiguous, 0, v_reason);
        }
        _ => {}
    }

    let assurance_verdict = payload
        .get("executionReceipt")
        .or_else(|| payload.get("assuranceReceipt"))
        .and_then(|r| r.get("verdict"))
        .and_then(Value::as_str);
    if assurance_verdict == Some("SuspectedNoop") {
        return (CuaOutcomeTier::Aborted, 0, "suspected_noop");
    }

    let state_changed = verdict
        .and_then(|v| v.get("stateChanged"))
        .and_then(Value::as_bool)
        .or_else(|| payload.get("stateChanged").and_then(Value::as_bool));
    let env_deltas = payload
        .get("environmentalDeltas")
        .and_then(Value::as_array)
        .map(Vec::len);

    if state_changed == Some(false) && env_deltas.unwrap_or(0) == 0 {
        return (CuaOutcomeTier::Aborted, 0, v_reason);
    }

    let explicit_ok = payload
        .get("ok")
        .and_then(Value::as_bool)
        .or_else(|| payload.get("success").and_then(Value::as_bool))
        .unwrap_or(default_ok);
    if !explicit_ok {
        return (CuaOutcomeTier::Aborted, 0, v_reason);
    }

    if let Some(0) = env_deltas {
        if effect_str != "confirmed" && assurance_verdict != Some("Verified") {
            return (CuaOutcomeTier::Aborted, 0, "zero_environmental_deltas");
        }
    }

    let deltas = env_deltas.unwrap_or(signals_len).max(1);
    if assurance_verdict == Some("Verified") && deltas > 0 {
        (CuaOutcomeTier::PredicateVerified, deltas, v_reason)
    } else {
        (CuaOutcomeTier::DeltaObserved, deltas, v_reason)
    }
}
