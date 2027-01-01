// [LAYER: PLUMBING]
//! Pure, zero-I/O dual-plane [`StateFingerprint`] hashing, volatile clock-noise scrubbing,
//! [`ActionOutcomeClass`], [`VerificationStatus`], [`TransitionSignal`], and deterministic percentile math.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Classification of every CUA action against actual verified task progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionOutcomeClass {
    /// Verified UI state transition (toggle flipped, value matched, URL/focus/scroll/controls changed).
    Useful,
    /// Necessary observation, intentional read, or inconclusive probe (missing baseline).
    Neutral,
    /// Proven zero observable progress against valid before/after baselines (or precondition boundary).
    Wasteful,
}

impl ActionOutcomeClass {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Useful => "useful",
            Self::Neutral => "neutral",
            Self::Wasteful => "wasteful",
        }
    }
}

/// Epistemic confidence / provenance of an outcome verdict (prevents false-negative penalties).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationStatus {
    /// Concrete delta proved by one or more `TransitionSignal`s.
    VerifiedTransition,
    /// Both pre- and post-baselines were cleanly captured and provably identical.
    VerifiedNoOp,
    /// Action hit a known precondition boundary (already checked, disabled, scroll boundary).
    PreconditionBlocked,
    /// Pre- or post-observation was unavailable or skipped; neutral (does not increment no-op streak).
    Inconclusive,
    /// Read-only observation (`snapshot`) over fresh state.
    Observed,
}

/// Machine-readable proof signals explaining *why* a transition was verified.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransitionSignal {
    CheckedToggled,
    UrlChanged,
    ValueVerified,
    FocusMoved,
    EnabledStateChanged,
    ControlsMutated,
    ViewportScrolled,
    DialogChanged,
    TextContentChanged,
    OptionSelected,
    FileUploaded,
    NavigationCommitted,
    AriaStateChanged,
    LiveRegionAnnounced,
    CanvasVisualDelta,
}

/// Dual-plane deterministic snapshot fingerprint eliminating focus, enabled, scroll, dialog,
/// and live-clock blind spots.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StateFingerprint {
    pub url: String,
    pub combined_hash: String,
    pub controls_hash: String,
    pub content_hash: String,
    pub scroll_signature: String,
    pub focused_sig: String,
    pub enabled_mask_hash: String,
    #[serde(default)]
    pub aria_state_hash: String,
    #[serde(default)]
    pub live_region_hash: String,
    pub element_count: usize,
    pub offscreen_above: usize,
    pub offscreen_below: usize,
    pub dialog_count: usize,
}

impl StateFingerprint {
    pub fn is_valid(&self) -> bool {
        !self.combined_hash.is_empty()
    }

    /// Computes exact machine-readable transition signals between `self` (before) and `after`.
    pub fn diff_signals(&self, after: &Self) -> Vec<TransitionSignal> {
        let mut signals = Vec::new();
        if !self.url.is_empty() && !after.url.is_empty() && self.url != after.url {
            signals.push(TransitionSignal::UrlChanged);
        }
        if self.dialog_count != after.dialog_count {
            signals.push(TransitionSignal::DialogChanged);
        }
        if !self.enabled_mask_hash.is_empty()
            && !after.enabled_mask_hash.is_empty()
            && self.enabled_mask_hash != after.enabled_mask_hash
        {
            signals.push(TransitionSignal::EnabledStateChanged);
        }
        if !self.aria_state_hash.is_empty()
            && !after.aria_state_hash.is_empty()
            && self.aria_state_hash != after.aria_state_hash
        {
            signals.push(TransitionSignal::AriaStateChanged);
        }
        if !self.live_region_hash.is_empty()
            && !after.live_region_hash.is_empty()
            && self.live_region_hash != after.live_region_hash
        {
            signals.push(TransitionSignal::LiveRegionAnnounced);
        }
        if (!self.focused_sig.is_empty() || !after.focused_sig.is_empty())
            && self.focused_sig != after.focused_sig
        {
            signals.push(TransitionSignal::FocusMoved);
        }
        if !self.scroll_signature.is_empty()
            && !after.scroll_signature.is_empty()
            && self.scroll_signature != after.scroll_signature
        {
            signals.push(TransitionSignal::ViewportScrolled);
        }
        if !self.controls_hash.is_empty()
            && !after.controls_hash.is_empty()
            && self.controls_hash != after.controls_hash
        {
            signals.push(TransitionSignal::ControlsMutated);
        }
        if !self.content_hash.is_empty()
            && !after.content_hash.is_empty()
            && self.content_hash != after.content_hash
        {
            signals.push(TransitionSignal::TextContentChanged);
        }
        signals
    }
}

#[inline]
fn fnv1a_mix(h: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *h ^= b as u64;
        *h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    *h ^= 0xff;
    *h = h.wrapping_mul(0x0000_0100_0000_01b3);
}

/// Streams volatile-clock-scrubbed text directly into an FNV-1a 64-bit hash with **0 heap
/// allocations** (bit-for-bit identical to hashing the old `normalize_volatile_text` `String`).
fn fnv1a_mix_volatile_text(h: &mut u64, text: &str) {
    let mut written = 0usize;
    for tok in text.split_whitespace() {
        let is_clock = tok.contains(':')
            && tok.len() <= 11
            && tok.bytes().all(|b| b.is_ascii_digit() || b == b':' || b == b'.');
        let piece: &[u8] = if is_clock { b"<t>" } else { tok.as_bytes() };
        for &b in piece {
            *h ^= b as u64;
            *h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        *h ^= b' ' as u64;
        *h = h.wrapping_mul(0x0000_0100_0000_01b3);
        written += piece.len() + 1;
        if written >= 900 {
            break;
        }
    }
    *h ^= 0xff;
    *h = h.wrapping_mul(0x0000_0100_0000_01b3);
}

#[inline]
fn prefix_chars_slice(s: &str, max_chars: usize) -> &str {
    match s.char_indices().nth(max_chars) {
        Some((byte_idx, _)) => &s[..byte_idx],
        None => s,
    }
}

#[inline]
fn suffix_chars_slice(s: &str, tail_chars: usize) -> &str {
    match s.char_indices().rev().nth(tail_chars.saturating_sub(1)) {
        Some((byte_idx, _)) => &s[byte_idx..],
        None => s,
    }
}

/// Computes a full dual-plane [`StateFingerprint`] from a browser/AX observation snapshot.
pub fn compute_state_fingerprint(
    url: &str,
    elements: &[Value],
    text_digest: &str,
    scroll_xy: Option<(i64, i64)>,
    offscreen_above: usize,
    offscreen_below: usize,
    dialogs: &[Value],
) -> StateFingerprint {
    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    let mut h_ctrl = FNV_OFFSET;
    let mut h_enabled = FNV_OFFSET;
    let mut h_aria = FNV_OFFSET;
    let h_live = FNV_OFFSET;
    let mut h_scroll = FNV_OFFSET;
    let mut focused_sig = String::new();

    fnv1a_mix(&mut h_ctrl, &(elements.len() as u64).to_le_bytes());
    if let Some((sx, sy)) = scroll_xy {
        fnv1a_mix(&mut h_scroll, &(sx / 16).to_le_bytes());
        fnv1a_mix(&mut h_scroll, &(sy / 16).to_le_bytes());
    }
    fnv1a_mix(&mut h_scroll, &(offscreen_above as u64).to_le_bytes());
    fnv1a_mix(&mut h_scroll, &(offscreen_below as u64).to_le_bytes());

    for (idx, el) in elements.iter().take(160).enumerate() {
        let role = el.get("role").and_then(Value::as_str).unwrap_or("");
        let label = el.get("label").and_then(Value::as_str).unwrap_or("");
        fnv1a_mix(&mut h_ctrl, role.as_bytes());
        fnv1a_mix(&mut h_ctrl, label.as_bytes());
        if let Some(c) = el.get("checked").and_then(Value::as_bool) {
            fnv1a_mix(&mut h_ctrl, &[u8::from(c) + 1]);
        }
        if let Some(v) = el.get("value").and_then(Value::as_str) {
            if !v.is_empty() {
                fnv1a_mix(&mut h_ctrl, v.as_bytes());
            }
        }
        let enabled = el
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or_else(|| !el.get("disabled").and_then(Value::as_bool).unwrap_or(false));
        fnv1a_mix(&mut h_enabled, &[u8::from(enabled) + 1]);
        if let Some(exp) = el.get("expanded").and_then(Value::as_bool) {
            fnv1a_mix(&mut h_aria, b"exp:");
            fnv1a_mix(&mut h_aria, &[u8::from(exp) + 1]);
        }
        if let Some(sel) = el.get("selected").and_then(Value::as_bool) {
            fnv1a_mix(&mut h_aria, b"sel:");
            fnv1a_mix(&mut h_aria, &[u8::from(sel) + 1]);
        }
        if let Some(prs) = el.get("pressed").and_then(Value::as_str) {
            if !prs.is_empty() {
                fnv1a_mix(&mut h_aria, b"prs:");
                fnv1a_mix(&mut h_aria, prs.as_bytes());
            }
        }
        if let Some(inv) = el.get("invalid").and_then(Value::as_bool) {
            fnv1a_mix(&mut h_aria, b"inv:");
            fnv1a_mix(&mut h_aria, &[u8::from(inv) + 1]);
        }
        if let Some(busy) = el.get("busy").and_then(Value::as_bool) {
            if busy {
                fnv1a_mix(&mut h_aria, b"busy:1");
            }
        }
        if let Some(err_msg) = el.get("errorMessage").and_then(Value::as_str) {
            if !err_msg.is_empty() {
                fnv1a_mix(&mut h_aria, b"err:");
                fnv1a_mix(&mut h_aria, err_msg.as_bytes());
            }
        }
        if let Some(cur) = el.get("current").and_then(Value::as_str) {
            if !cur.is_empty() {
                fnv1a_mix(&mut h_aria, b"cur:");
                fnv1a_mix(&mut h_aria, cur.as_bytes());
            }
        }
        if el.get("focused").and_then(Value::as_bool) == Some(true) && focused_sig.is_empty() {
            focused_sig = format!("{role}:{label}");
        }
        if idx < 12 {
            if let Some(b) = el.get("bounds").and_then(Value::as_array) {
                if b.len() >= 2 {
                    let qy = b[1].as_i64().unwrap_or(0) / 24;
                    fnv1a_mix(&mut h_scroll, &qy.to_le_bytes());
                }
            }
        }
    }

    let mut h_content = FNV_OFFSET;
    fnv1a_mix(&mut h_content, &(dialogs.len() as u64).to_le_bytes());
    for d in dialogs.iter().take(6) {
        if let Some(s) = d.as_str() {
            fnv1a_mix_volatile_text(&mut h_content, s);
        }
    }
    let head_slice = prefix_chars_slice(text_digest, 480);
    fnv1a_mix_volatile_text(&mut h_content, head_slice);
    if head_slice.len() < text_digest.len() {
        fnv1a_mix_volatile_text(&mut h_content, suffix_chars_slice(text_digest, 240));
    }

    let mut h_combined = FNV_OFFSET;
    fnv1a_mix(&mut h_combined, url.as_bytes());
    fnv1a_mix(&mut h_combined, &h_ctrl.to_le_bytes());
    fnv1a_mix(&mut h_combined, &h_enabled.to_le_bytes());
    fnv1a_mix(&mut h_combined, &h_aria.to_le_bytes());
    fnv1a_mix(&mut h_combined, &h_live.to_le_bytes());
    fnv1a_mix(&mut h_combined, &h_scroll.to_le_bytes());
    fnv1a_mix(&mut h_combined, focused_sig.as_bytes());
    fnv1a_mix(&mut h_combined, &h_content.to_le_bytes());

    StateFingerprint {
        url: url.to_string(),
        combined_hash: format!("{h_combined:016x}"),
        controls_hash: format!("{h_ctrl:016x}"),
        content_hash: format!("{h_content:016x}"),
        scroll_signature: format!("{h_scroll:016x}"),
        focused_sig,
        enabled_mask_hash: format!("{h_enabled:016x}"),
        aria_state_hash: format!("{h_aria:016x}"),
        live_region_hash: format!("{h_live:016x}"),
        element_count: elements.len(),
        offscreen_above,
        offscreen_below,
        dialog_count: dialogs.len(),
    }
}

/// Extracts a [`StateFingerprint`] directly from a standard AX or CDP snapshot JSON payload.
pub fn extract_fingerprint_from_snapshot(snap: &Value) -> StateFingerprint {
    let url = snap.get("url").and_then(Value::as_str).unwrap_or("");
    let elements = snap
        .get("interactiveElements")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let text_digest = snap.get("textDigest").and_then(Value::as_str).unwrap_or("");
    let scroll_xy = snap.get("viewport").and_then(Value::as_object).and_then(|vp| {
        let sx = vp.get("scrollX").and_then(Value::as_i64)?;
        let sy = vp.get("scrollY").and_then(Value::as_i64)?;
        Some((sx, sy))
    });
    let off_above = snap.get("offscreenAbove").and_then(Value::as_u64).unwrap_or(0) as usize;
    let off_below = snap.get("offscreenBelow").and_then(Value::as_u64).unwrap_or(0) as usize;
    let dialogs = snap
        .get("dialogs")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut fp = compute_state_fingerprint(url, elements, text_digest, scroll_xy, off_above, off_below, dialogs);
    if let Some(lrs) = snap.get("liveRegions").and_then(Value::as_array) {
        if !lrs.is_empty() {
            const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
            let mut h_lr = FNV_OFFSET;
            for lr in lrs.iter().take(10) {
                let role = lr.get("role").and_then(Value::as_str).unwrap_or("");
                let text = lr.get("text").and_then(Value::as_str).unwrap_or("");
                fnv1a_mix(&mut h_lr, role.as_bytes());
                fnv1a_mix_volatile_text(&mut h_lr, text);
            }
            fp.live_region_hash = format!("{h_lr:016x}");
            let mut h_comb = u64::from_str_radix(&fp.combined_hash, 16).unwrap_or(FNV_OFFSET);
            fnv1a_mix(&mut h_comb, &h_lr.to_le_bytes());
            fp.combined_hash = format!("{h_comb:016x}");
        }
    }
    fp
}

/// Backwards-compatible 64-bit hex state hash computed via [`compute_state_fingerprint`].
pub fn compute_ax_state_hash(url: &str, elements: &[Value], text_digest: &str) -> String {
    compute_state_fingerprint(url, elements, text_digest, None, 0, 0, &[]).combined_hash
}

/// Formats a list of transition signals into a concise `+`-joined audit string.
pub fn format_signals(signals: &[TransitionSignal]) -> String {
    signals
        .iter()
        .map(|s| match s {
            TransitionSignal::CheckedToggled => "checked_toggled",
            TransitionSignal::UrlChanged => "url_changed",
            TransitionSignal::ValueVerified => "value_verified",
            TransitionSignal::FocusMoved => "focus_moved",
            TransitionSignal::EnabledStateChanged => "enabled_changed",
            TransitionSignal::ControlsMutated => "controls_mutated",
            TransitionSignal::ViewportScrolled => "viewport_scrolled",
            TransitionSignal::DialogChanged => "dialog_changed",
            TransitionSignal::TextContentChanged => "text_changed",
            TransitionSignal::OptionSelected => "option_selected",
            TransitionSignal::FileUploaded => "file_uploaded",
            TransitionSignal::NavigationCommitted => "navigation_committed",
            TransitionSignal::AriaStateChanged => "aria_state_changed",
            TransitionSignal::LiveRegionAnnounced => "live_region_announced",
            TransitionSignal::CanvasVisualDelta => "canvas_visual_delta",
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// Deterministic nearest-rank percentile (`p` in `0.0..=100.0`) for reproducible benchmark reporting.
pub fn percentile_ms(samples: &[u64], p: f64) -> u64 {
    if samples.is_empty() {
        return 0;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    let rank = ((p.clamp(0.0, 100.0) / 100.0) * sorted.len() as f64).ceil() as usize;
    let idx = rank.saturating_sub(1).min(sorted.len() - 1);
    sorted[idx]
}
