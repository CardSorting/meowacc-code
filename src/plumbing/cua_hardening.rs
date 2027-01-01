// [LAYER: PLUMBING]
//! Pure stateless Computer-Use hardening primitives salvaged and superseded from `distilled-cua`:
//! 1. Recursive `_`-prefixed reserved-key sanitization (`sanitize_reserved_args`)
//! 2. Background-first `DeliveryMode` escalation guard (`enforce_delivery_target`)
//! 3. 120Hz minimum-jerk quintic cursor trajectory planner (`plan_cursor_trajectory`).
//!
//! Visual PNG decoding, RGBA Pixel Guard, and SoM perception live in `cua_perception.rs`.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const CURSOR_DT_MS: f64 = 1000.0 / 120.0;
pub const CURSOR_DEFAULT_FIXED_MS: f64 = 1430.0;

/// Recursively strips caller-forged `_`-prefixed keys before internal stamping or dispatch.
pub fn sanitize_reserved_args(val: &mut Value) {
    match val {
        Value::Object(map) => {
            map.retain(|k, _| !k.starts_with('_'));
            for v in map.values_mut() {
                sanitize_reserved_args(v);
            }
        }
        Value::Array(arr) => {
            for v in arr.iter_mut() {
                sanitize_reserved_args(v);
            }
        }
        _ => {}
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CuaDeliveryMode {
    #[default]
    BackgroundPreferred,
    BackgroundStrict,
    Foreground,
}

impl CuaDeliveryMode {
    pub fn parse(raw: Option<&str>) -> Self {
        let Some(s) = raw.map(str::trim) else {
            return Self::BackgroundPreferred;
        };
        if s.eq_ignore_ascii_case("background_strict")
            || s.eq_ignore_ascii_case("background-strict")
            || s.eq_ignore_ascii_case("strict_background")
        {
            Self::BackgroundStrict
        } else if s.eq_ignore_ascii_case("foreground") || s.eq_ignore_ascii_case("fg") {
            Self::Foreground
        } else {
            Self::BackgroundPreferred
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::BackgroundPreferred => "background_preferred",
            Self::BackgroundStrict => "background_strict",
            Self::Foreground => "foreground",
        }
    }

    pub fn allows_escalation(self) -> bool {
        matches!(self, Self::BackgroundPreferred)
    }
}

/// Refuses desktop-targeted actions under `background_strict` with a structured escalation payload.
pub fn enforce_delivery_target(
    mode: CuaDeliveryMode,
    is_desktop_target: bool,
    bring_to_front: bool,
) -> Result<(), Value> {
    if bring_to_front && mode != CuaDeliveryMode::Foreground {
        return Err(json!({
            "ok": false,
            "effect": "refused",
            "delivery": "background",
            "route": "accessibility",
            "error": {
                "code": "bring_to_front_requires_foreground",
                "message": "bring_to_front=true requires delivery_mode='foreground'",
                "retryable": true,
                "suggestion": "Retry with delivery_mode:'foreground'."
            },
            "escalation": {
                "recommended": "foreground",
                "reason": "bringing a window to front mutates desktop focus"
            }
        }));
    }
    if is_desktop_target && mode == CuaDeliveryMode::BackgroundStrict {
        return Err(json!({
            "ok": false,
            "effect": "refused",
            "delivery": "background",
            "route": "global_input",
            "error": {
                "code": "background_unavailable",
                "message": "Desktop-targeted input cannot be delivered in strict background mode",
                "retryable": true,
                "suggestion": "Retry this action with delivery_mode:'foreground' or supply a window/element target."
            },
            "escalation": {
                "recommended": "foreground",
                "reason": "desktop target cannot be addressed in background"
            }
        }));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum CursorMotionStyle {
    #[default]
    SignatureArc,
    SpringSettle,
    Magnetic,
    CometSwoop,
    Adaptive,
    Classic,
}

impl CursorMotionStyle {
    pub fn parse(raw: Option<&str>) -> Self {
        let Some(s) = raw.map(str::trim) else {
            return Self::SignatureArc;
        };
        if s.eq_ignore_ascii_case("spring-settle")
            || s.eq_ignore_ascii_case("spring_settle")
            || s.eq_ignore_ascii_case("spring")
        {
            Self::SpringSettle
        } else if s.eq_ignore_ascii_case("magnetic") {
            Self::Magnetic
        } else if s.eq_ignore_ascii_case("comet-swoop")
            || s.eq_ignore_ascii_case("comet_swoop")
            || s.eq_ignore_ascii_case("comet")
        {
            Self::CometSwoop
        } else if s.eq_ignore_ascii_case("adaptive") {
            Self::Adaptive
        } else if s.eq_ignore_ascii_case("classic") || s.eq_ignore_ascii_case("linear") {
            Self::Classic
        } else {
            Self::SignatureArc
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CursorMotionTiming {
    Native,
    Fitts,
    Fixed,
    Relaxed,
    #[default]
    Steady,
    Calm,
    Deliberate,
}

impl CursorMotionTiming {
    pub fn parse(raw: Option<&str>) -> Self {
        let Some(s) = raw.map(str::trim) else {
            return Self::Steady;
        };
        if s.eq_ignore_ascii_case("native") {
            Self::Native
        } else if s.eq_ignore_ascii_case("fitts") {
            Self::Fitts
        } else if s.eq_ignore_ascii_case("fixed") {
            Self::Fixed
        } else if s.eq_ignore_ascii_case("relaxed") {
            Self::Relaxed
        } else if s.eq_ignore_ascii_case("calm") {
            Self::Calm
        } else if s.eq_ignore_ascii_case("deliberate") {
            Self::Deliberate
        } else {
            Self::Steady
        }
    }

    pub fn duration_ms(self, distance_px: f64, custom_ms: Option<f64>) -> f64 {
        if let Some(ms) = custom_ms.filter(|v| v.is_finite()) {
            return ms.clamp(16.0, 10_000.0);
        }
        let d = if distance_px.is_finite() {
            distance_px.max(1.0)
        } else {
            1.0
        };
        let fitts = (140.0 + 110.0 * (d / 20.0).log2().max(0.0)).min(1300.0);
        match self {
            Self::Native => 16.0,
            Self::Fitts => fitts,
            Self::Fixed => CURSOR_DEFAULT_FIXED_MS,
            Self::Relaxed => fitts.max(450.0),
            Self::Steady => fitts.max(600.0),
            Self::Calm => fitts.max(750.0),
            Self::Deliberate => fitts.clamp(450.0, 1300.0),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct CursorTrajectorySample {
    pub t_ms: f64,
    pub x: f64,
    pub y: f64,
    pub glow_alpha: f64,
    pub squish: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CursorTrajectory {
    pub style: CursorMotionStyle,
    pub timing: CursorMotionTiming,
    pub duration_ms: f64,
    pub samples: Vec<CursorTrajectorySample>,
}

/// Plans a 120Hz minimum-jerk quintic (`10u^3 - 15u^4 + 6u^5`) cursor trajectory clamped to finite coordinates.
pub fn plan_cursor_trajectory(
    from: (f64, f64),
    to: (f64, f64),
    style: CursorMotionStyle,
    timing: CursorMotionTiming,
    custom_ms: Option<f64>,
    display_bounds: Option<(f64, f64)>,
) -> CursorTrajectory {
    let sx = if from.0.is_finite() { from.0 } else { 0.0 };
    let sy = if from.1.is_finite() { from.1 } else { 0.0 };
    let tx = if to.0.is_finite() { to.0 } else { sx };
    let ty = if to.1.is_finite() { to.1 } else { sy };
    let dx = tx - sx;
    let dy = ty - sy;
    let dist = (dx * dx + dy * dy).sqrt();
    let duration_ms = timing.duration_ms(dist, custom_ms);
    let steps = ((duration_ms / CURSOR_DT_MS).ceil() as usize).clamp(2, 1200);
    let arc_amp = match style {
        CursorMotionStyle::SignatureArc | CursorMotionStyle::Adaptive => (dist * 0.14).min(64.0),
        CursorMotionStyle::CometSwoop => (dist * 0.22).min(96.0),
        CursorMotionStyle::Magnetic => (dist * 0.08).min(36.0),
        CursorMotionStyle::SpringSettle | CursorMotionStyle::Classic => 0.0,
    };
    let perp = if dist > 1e-6 {
        (-dy / dist, dx / dist)
    } else {
        (0.0, 0.0)
    };
    let mut samples = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let u = i as f64 / steps as f64;
        let ease = match style {
            CursorMotionStyle::Classic => u,
            CursorMotionStyle::SpringSettle => {
                if i == steps {
                    1.0
                } else {
                    let u3 = u * u * u;
                    u3 * (10.0 + u * (-15.0 + 6.0 * u))
                        + 0.03 * (u * 2.0 * std::f64::consts::PI).sin() * (1.0 - u)
                }
            }
            _ => {
                let u3 = u * u * u;
                u3 * (10.0 + u * (-15.0 + 6.0 * u))
            }
        };
        let arc = (u * std::f64::consts::PI).sin() * arc_amp;
        let mut x = sx + dx * ease + perp.0 * arc;
        let mut y = sy + dy * ease + perp.1 * arc;
        if let Some((max_w, max_h)) = display_bounds {
            if max_w > 0.0 && max_h > 0.0 {
                x = x.clamp(0.0, max_w);
                y = y.clamp(0.0, max_h);
            }
        }
        let glow_alpha = (u * std::f64::consts::PI).sin().clamp(0.0, 1.0);
        let squish = if u > 0.9 {
            (1.0 - 0.12 * ((u - 0.9) * 10.0)).clamp(0.85, 1.0)
        } else {
            1.0
        };
        samples.push(CursorTrajectorySample {
            t_ms: u * duration_ms,
            x,
            y,
            glow_alpha,
            squish,
        });
    }
    CursorTrajectory {
        style,
        timing,
        duration_ms,
        samples,
    }
}

/// Replaces embedded base64 screenshot payloads (`screenshotDataUrl`, `screenshot_base64`,
/// `screenshotPngBase64`, or inline `data:image/...;base64,...`) in older text blobs while
/// retaining the `keep_recent` newest screenshot-bearing blobs intact (`only_n_most_recent_images`
/// invariant salvaged from `distilled-cua/agent/agent.rs`). Returns the count of pruned items.
pub fn prune_older_base64_screenshots(contents: &mut [String], keep_recent: usize) -> usize {
    let has_screenshot = |s: &str| -> bool {
        s.contains("data:image/")
            || s.contains("\"screenshot_base64\"")
            || s.contains("\"screenshotPngBase64\"")
            || s.contains("\"screenshotDataUrl\"")
    };
    let indices: Vec<usize> = contents
        .iter()
        .enumerate()
        .filter_map(|(i, s)| has_screenshot(s).then_some(i))
        .collect();
    let drop_count = indices.len().saturating_sub(keep_recent);
    if drop_count == 0 {
        return 0;
    }
    let mut pruned = 0usize;
    for &idx in indices.iter().take(drop_count) {
        let raw = &contents[idx];
        if let Ok(mut val) = serde_json::from_str::<Value>(raw) {
            if strip_screenshot_fields_recursive(&mut val) {
                if let Ok(compact) = serde_json::to_string(&val) {
                    contents[idx] = compact;
                    pruned += 1;
                    continue;
                }
            }
        }
        if let Some(pos) = raw.find("data:image/") {
            let end = raw[pos..]
                .find(|c: char| c == '"' || c == '\'' || c.is_whitespace())
                .map(|off| pos + off)
                .unwrap_or(raw.len());
            if end.saturating_sub(pos) > 64 {
                let mut rebuilt = String::with_capacity(raw.len() - (end - pos) + 32);
                rebuilt.push_str(&raw[..pos]);
                rebuilt.push_str("[screenshot_omitted_older_turn]");
                rebuilt.push_str(&raw[end..]);
                contents[idx] = rebuilt;
                pruned += 1;
            }
        }
    }
    pruned
}

fn strip_screenshot_fields_recursive(val: &mut Value) -> bool {
    let mut changed = false;
    match val {
        Value::Object(map) => {
            for key in ["screenshotDataUrl", "screenshot_base64", "screenshotPngBase64"] {
                if let Some(v) = map.get_mut(key) {
                    if v.as_str().is_some_and(|s| s.len() > 64) {
                        *v = Value::String("[screenshot_omitted_older_turn]".to_string());
                        changed = true;
                    }
                }
            }
            for v in map.values_mut() {
                if strip_screenshot_fields_recursive(v) {
                    changed = true;
                }
            }
        }
        Value::Array(arr) => {
            for v in arr.iter_mut() {
                if strip_screenshot_fields_recursive(v) {
                    changed = true;
                }
            }
        }
        _ => {}
    }
    changed
}
