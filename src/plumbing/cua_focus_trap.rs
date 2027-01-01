// [LAYER: PLUMBING]
//! Pure, stateless Focus-Trap, Active-Focus-Ring, and Simulated-Cursor Telemetry primitives.
//!
//! Mirrors WAI-ARIA (`aria-modal`, `dialog[open]`, `[inert]`), Playwright actionability,
//! and macOS Accessibility (`AXSheet`, `AXDialog`, `AXPopover`, `AXFocused`) semantics so
//! headless MCP/CLI CUA workers and native macOS Overlay reticles share one deterministic model.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Canonical classification of why UI/keyboard/pointer focus is currently constrained or trapped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FocusTrapKind {
    #[default]
    None,
    ModalDialog,
    AriaModal,
    NativeSheet,
    DropdownPopover,
    InertBackdrop,
    PrivacyShield,
    Hs27OverlayGuard,
    HumanOverride,
    AmbiguousQuarantine,
    PlanReadOnlyFence,
}

impl FocusTrapKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::ModalDialog => "modal_dialog",
            Self::AriaModal => "aria_modal",
            Self::NativeSheet => "native_sheet",
            Self::DropdownPopover => "dropdown_popover",
            Self::InertBackdrop => "inert_backdrop",
            Self::PrivacyShield => "privacy_shield",
            Self::Hs27OverlayGuard => "hs27_overlay_guard",
            Self::HumanOverride => "human_override",
            Self::AmbiguousQuarantine => "ambiguous_quarantine",
            Self::PlanReadOnlyFence => "plan_readonly_fence",
        }
    }

    pub const fn default_escape_hint(self) -> &'static str {
        match self {
            Self::None => "",
            Self::ModalDialog | Self::AriaModal | Self::NativeSheet | Self::DropdownPopover => {
                "Press Esc or interact inside the highlighted trap container"
            }
            Self::InertBackdrop => "Dismiss active overlay backdrop to restore background focus",
            Self::PrivacyShield => "Switch away from Privacy-Shielded app or unshield in Safety",
            Self::Hs27OverlayGuard => "Target intersects HEAV3NS-OVER pill; click outside overlay",
            Self::HumanOverride => "Human holds physical control; click Resume to hand back",
            Self::AmbiguousQuarantine => "Observe fresh state and call resolve_ambiguous before retry",
            Self::PlanReadOnlyFence => "Switch posture from Plan/Observer to Act to mutate desktop",
        }
    }
}

/// Visual state of the simulated AI agent cursor rendered on the Overlay reticle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SimulatedCursorMode {
    #[default]
    Idle,
    Flying,
    Hovering,
    Clicking,
    DoubleClicking,
    RightClicking,
    Typing,
    Scrolling,
    Dragging,
    Observing,
    Trapped,
    Blocked,
    WaitingHuman,
}

impl SimulatedCursorMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Flying => "flying",
            Self::Hovering => "hovering",
            Self::Clicking => "clicking",
            Self::DoubleClicking => "double_clicking",
            Self::RightClicking => "right_clicking",
            Self::Typing => "typing",
            Self::Scrolling => "scrolling",
            Self::Dragging => "dragging",
            Self::Observing => "observing",
            Self::Trapped => "trapped",
            Self::Blocked => "blocked",
            Self::WaitingHuman => "waiting_human",
        }
    }

    pub fn from_action_kind(action_kind: &str, phase: &str) -> Self {
        let p = phase.trim();
        if p.eq_ignore_ascii_case("awaiting_user_input") || p.eq_ignore_ascii_case("waiting_human") {
            return Self::WaitingHuman;
        }
        if p.eq_ignore_ascii_case("trapped") || p.eq_ignore_ascii_case("focus_trapped") {
            return Self::Trapped;
        }
        if p.eq_ignore_ascii_case("blocked") || p.eq_ignore_ascii_case("refused") {
            return Self::Blocked;
        }
        let a = action_kind.trim();
        if a.eq_ignore_ascii_case("click") || a.eq_ignore_ascii_case("select_option") {
            Self::Clicking
        } else if a.eq_ignore_ascii_case("double_click") {
            Self::DoubleClicking
        } else if a.eq_ignore_ascii_case("right_click") {
            Self::RightClicking
        } else if a.eq_ignore_ascii_case("hover") || a.eq_ignore_ascii_case("move") {
            Self::Hovering
        } else if a.eq_ignore_ascii_case("fill")
            || a.eq_ignore_ascii_case("type")
            || a.eq_ignore_ascii_case("set_value")
            || a.eq_ignore_ascii_case("press")
            || a.eq_ignore_ascii_case("key")
            || a.eq_ignore_ascii_case("hotkey")
            || a.eq_ignore_ascii_case("paste")
        {
            Self::Typing
        } else if a.eq_ignore_ascii_case("scroll")
            || a.eq_ignore_ascii_case("scroll_up")
            || a.eq_ignore_ascii_case("scroll_down")
        {
            Self::Scrolling
        } else if a.eq_ignore_ascii_case("drag") {
            Self::Dragging
        } else if a.eq_ignore_ascii_case("snapshot")
            || a.eq_ignore_ascii_case("observe")
            || a.eq_ignore_ascii_case("capture")
            || a.eq_ignore_ascii_case("screenshot")
            || a.eq_ignore_ascii_case("verify_state")
        {
            Self::Observing
        } else if a.eq_ignore_ascii_case("request_field") {
            Self::WaitingHuman
        } else if p.eq_ignore_ascii_case("observing") {
            Self::Observing
        } else if p.eq_ignore_ascii_case("typing") {
            Self::Typing
        } else if p.eq_ignore_ascii_case("scrolling") {
            Self::Scrolling
        } else if p.eq_ignore_ascii_case("navigating") || p.eq_ignore_ascii_case("starting") {
            Self::Flying
        } else {
            Self::Idle
        }
    }
}

/// Active keyboard focus ring descriptor (distinct from pointer coordinates).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ActiveFocusRing {
    #[serde(default)]
    pub element_id: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds: Option<[f64; 4]>,
    #[serde(default)]
    pub in_trap: bool,
}

/// Active Focus-Trap containment descriptor surfaced across Rust CUA runtime & macOS Reticle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FocusTrapState {
    pub active: bool,
    pub kind: FocusTrapKind,
    #[serde(default)]
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container_bounds: Option<[f64; 4]>,
    #[serde(default)]
    pub trapped_element_count: usize,
    #[serde(default)]
    pub escape_hint: String,
    #[serde(default)]
    pub blocked_attempts: u32,
    #[serde(default)]
    pub focus_escaped: bool,
}

impl FocusTrapState {
    pub fn active_guard(
        kind: FocusTrapKind,
        label: impl Into<String>,
        container_bounds: Option<[f64; 4]>,
        trapped_element_count: usize,
        blocked_attempts: u32,
    ) -> Self {
        Self {
            active: kind != FocusTrapKind::None,
            kind,
            label: label.into().trim().chars().take(96).collect(),
            container_bounds,
            trapped_element_count,
            escape_hint: kind.default_escape_hint().to_string(),
            blocked_attempts,
            focus_escaped: false,
        }
    }
}

/// Projects a browser viewport-relative CSS `(x, y)` or `[x, y, w, h]` into macOS Quartz
/// global screen coordinates using `(screenX, screenY, viewportOffsetY)` reported by the page.
pub fn project_cdp_point_to_screen(
    vx: f64,
    vy: f64,
    window_screen_bounds: Option<[f64; 4]>,
    viewport_offset_y: f64,
) -> Option<[f64; 2]> {
    let wb = window_screen_bounds?;
    if !vx.is_finite() || !vy.is_finite() || wb[2] < 32.0 || wb[3] < 32.0 {
        return None;
    }
    let chrome_top = if viewport_offset_y.is_finite() && viewport_offset_y >= 0.0 {
        viewport_offset_y.min(260.0)
    } else {
        88.0
    };
    Some([wb[0] + vx, wb[1] + chrome_top + vy])
}

pub fn project_cdp_rect_to_screen(
    rect: [f64; 4],
    window_screen_bounds: Option<[f64; 4]>,
    viewport_offset_y: f64,
) -> Option<[f64; 4]> {
    let [sx, sy] = project_cdp_point_to_screen(rect[0], rect[1], window_screen_bounds, viewport_offset_y)?;
    if !rect[2].is_finite() || !rect[3].is_finite() || rect[2] < 2.0 || rect[3] < 2.0 {
        return None;
    }
    Some([sx, sy, rect[2], rect[3]])
}

fn parse_rect4(v: Option<&Value>) -> Option<[f64; 4]> {
    let arr = v?.as_array()?;
    if arr.len() < 4 {
        return None;
    }
    let r = [
        arr[0].as_f64()?,
        arr[1].as_f64()?,
        arr[2].as_f64()?,
        arr[3].as_f64()?,
    ];
    if r.iter().all(|n| n.is_finite()) && r[2] >= 2.0 && r[3] >= 2.0 {
        Some(r)
    } else {
        None
    }
}

fn rect_contains_center(container: [f64; 4], inner: [f64; 4]) -> bool {
    let cx = inner[0] + inner[2] * 0.5;
    let cy = inner[1] + inner[3] * 0.5;
    cx >= container[0] - 4.0
        && cx <= container[0] + container[2] + 4.0
        && cy >= container[1] - 4.0
        && cy <= container[1] + container[3] + 4.0
}

/// Extracts live `ActiveFocusRing` and `FocusTrapState` from either a CDP DOM snapshot or a
/// native macOS AXWebArea / desktop observation JSON payload (100% stateless & deterministic).
pub fn extract_focus_and_trap_from_snapshot(
    snap: &Value,
    screen_projected: bool,
) -> (Option<ActiveFocusRing>, Option<FocusTrapState>) {
    let win_bounds = parse_rect4(snap.get("windowScreenBounds").or_else(|| snap.get("windowBounds")));
    let offset_y = snap
        .get("viewportOffsetY")
        .or_else(|| snap.get("viewport").and_then(|v| v.get("offsetY")))
        .and_then(Value::as_f64)
        .unwrap_or(88.0);
    let project_rect = |r: [f64; 4]| -> [f64; 4] {
        if screen_projected {
            r
        } else {
            project_cdp_rect_to_screen(r, win_bounds, offset_y).unwrap_or(r)
        }
    };

    // 1. Prefer explicit `focusTrap` object emitted by enriched CDP / AX observers.
    let mut trap: Option<FocusTrapState> = snap.get("focusTrap").and_then(|ft| {
        if ft.get("active").and_then(Value::as_bool) != Some(true) {
            return None;
        }
        let kind_str = ft.get("kind").and_then(Value::as_str).unwrap_or("modal_dialog");
        let kind = match kind_str {
            "aria_modal" => FocusTrapKind::AriaModal,
            "native_sheet" => FocusTrapKind::NativeSheet,
            "dropdown_popover" => FocusTrapKind::DropdownPopover,
            "inert_backdrop" => FocusTrapKind::InertBackdrop,
            _ => FocusTrapKind::ModalDialog,
        };
        let label = ft.get("label").and_then(Value::as_str).unwrap_or("Modal Dialog");
        let bounds = parse_rect4(ft.get("screenBounds")).or_else(|| parse_rect4(ft.get("bounds")).map(project_rect));
        let count = ft.get("trappedElementCount").and_then(Value::as_u64).unwrap_or(0) as usize;
        let mut st = FocusTrapState::active_guard(kind, label, bounds, count, 0);
        if let Some(hint) = ft.get("escapeHint").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            st.escape_hint = hint.chars().take(120).collect();
        }
        Some(st)
    });

    // 2. Fallback heuristic detection from AX/DOM `interactiveElements` / `elements` + `dialogs`.
    let elements = snap
        .get("interactiveElements")
        .or_else(|| snap.get("elements"))
        .and_then(Value::as_array);
    if trap.is_none() {
        if let Some(els) = elements {
            if let Some(modal_el) = els.iter().find(|e| {
                let role = e.get("role").and_then(Value::as_str).unwrap_or("");
                role.eq_ignore_ascii_case("dialog")
                    || role.eq_ignore_ascii_case("alertdialog")
                    || role.eq_ignore_ascii_case("modal")
                    || role.eq_ignore_ascii_case("sheet")
                    || role.eq_ignore_ascii_case("axsheet")
                    || role.eq_ignore_ascii_case("popover")
                    || role.eq_ignore_ascii_case("axpopover")
                    || role.eq_ignore_ascii_case("menu")
            }) {
                let role = modal_el.get("role").and_then(Value::as_str).unwrap_or("");
                let kind = if role.eq_ignore_ascii_case("sheet") || role.eq_ignore_ascii_case("axsheet") {
                    FocusTrapKind::NativeSheet
                } else if role.eq_ignore_ascii_case("popover")
                    || role.eq_ignore_ascii_case("axpopover")
                    || role.eq_ignore_ascii_case("menu")
                {
                    FocusTrapKind::DropdownPopover
                } else {
                    FocusTrapKind::ModalDialog
                };
                let bounds = parse_rect4(modal_el.get("bounds")).map(project_rect);
                let label = modal_el
                    .get("label")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Active Modal");
                let count = bounds.map_or(0, |b| {
                    els.iter()
                        .filter(|e| parse_rect4(e.get("bounds")).map(project_rect).is_some_and(|r| rect_contains_center(b, r)))
                        .count()
                });
                trap = Some(FocusTrapState::active_guard(kind, label, bounds, count, 0));
            }
        }
        if trap.is_none() {
            if let Some(first_dialog) = snap
                .get("dialogs")
                .and_then(Value::as_array)
                .and_then(|arr| arr.first())
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                trap = Some(FocusTrapState::active_guard(
                    FocusTrapKind::ModalDialog,
                    first_dialog,
                    win_bounds,
                    0,
                    0,
                ));
            }
        }
    }

    // 3. Extract active keyboard focus ring (`activeFocus` or focused element in elements[]).
    let mut focus_ring: Option<ActiveFocusRing> = snap.get("activeFocus").and_then(|af| {
        let bounds = parse_rect4(af.get("screenBounds")).or_else(|| parse_rect4(af.get("bounds")).map(project_rect));
        let label = af.get("label").and_then(Value::as_str).unwrap_or("").trim().to_string();
        let role = af.get("role").and_then(Value::as_str).unwrap_or("").trim().to_string();
        let eid = af.get("id").and_then(Value::as_str).unwrap_or("").trim().to_string();
        if bounds.is_none() && label.is_empty() && eid.is_empty() {
            return None;
        }
        let in_trap = trap.as_ref().is_some_and(|t| {
            t.active
                && match (t.container_bounds, bounds) {
                    (Some(tb), Some(fb)) => rect_contains_center(tb, fb),
                    _ => af.get("inTrap").and_then(Value::as_bool).unwrap_or(false),
                }
        });
        Some(ActiveFocusRing {
            element_id: eid.chars().take(64).collect(),
            role: role.chars().take(32).collect(),
            label: label.chars().take(80).collect(),
            bounds,
            in_trap,
        })
    });

    if focus_ring.is_none() {
        if let Some(focused_el) = elements.and_then(|els| {
            els.iter()
                .find(|e| e.get("focused").and_then(Value::as_bool) == Some(true))
        }) {
            let bounds = parse_rect4(focused_el.get("bounds")).map(project_rect);
            let in_trap = trap.as_ref().is_some_and(|t| {
                t.active
                    && match (t.container_bounds, bounds) {
                        (Some(tb), Some(fb)) => rect_contains_center(tb, fb),
                        _ => false,
                    }
            });
            focus_ring = Some(ActiveFocusRing {
                element_id: focused_el.get("id").and_then(Value::as_str).unwrap_or("").chars().take(64).collect(),
                role: focused_el.get("role").and_then(Value::as_str).unwrap_or("").chars().take(32).collect(),
                label: focused_el.get("label").and_then(Value::as_str).unwrap_or("").chars().take(80).collect(),
                bounds,
                in_trap,
            });
        }
    }

    // 4. Detect focus escape (keyboard focus sits outside an active modal trap container).
    if let (Some(ref mut t), Some(ref f)) = (&mut trap, &focus_ring) {
        if t.active && t.container_bounds.is_some() && f.bounds.is_some() && !f.in_trap {
            t.focus_escaped = true;
        }
    }

    (focus_ring, trap)
}

/// Pure geometric containment guard: returns `true` ONLY when `trap` is active with valid
/// modal/popover bounds (`w >= 16, h >= 16`) and pointer target `(x, y)` lies strictly outside
/// the container (with a 6px border-click forgiveness margin).
pub fn is_point_outside_focus_trap(trap: &FocusTrapState, x: f64, y: f64) -> bool {
    if !trap.active {
        return false;
    }
    let Some([bx, by, bw, bh]) = trap.container_bounds else {
        return false;
    };
    if bw < 16.0 || bh < 16.0 || !x.is_finite() || !y.is_finite() {
        return false;
    }
    let margin = 6.0;
    x < (bx - margin) || x > (bx + bw + margin) || y < (by - margin) || y > (by + bh + margin)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn detects_aria_modal_focus_trap_projects_cdp_coords_and_flags_focus_escape() {
        let snap = json!({
            "windowScreenBounds": [100.0, 50.0, 1200.0, 800.0],
            "viewportOffsetY": 88.0,
            "focusTrap": {
                "active": true,
                "kind": "aria_modal",
                "label": "Confirm Release",
                "bounds": [300.0, 200.0, 500.0, 320.0],
                "trappedElementCount": 4
            },
            "activeFocus": {
                "id": "bg-search",
                "role": "textbox",
                "label": "Search apps",
                "bounds": [20.0, 10.0, 180.0, 32.0]
            }
        });
        let (focus, trap) = extract_focus_and_trap_from_snapshot(&snap, false);
        let trap = trap.expect("aria modal trap detected");
        assert!(trap.active);
        assert_eq!(trap.kind, FocusTrapKind::AriaModal);
        assert_eq!(trap.container_bounds, Some([400.0, 338.0, 500.0, 320.0]));
        assert!(trap.focus_escaped, "focus outside modal container must flag focus_escaped");
        let focus = focus.expect("active focus ring");
        assert_eq!(focus.bounds, Some([120.0, 148.0, 180.0, 32.0]));
        assert!(!focus.in_trap);
    }

    #[test]
    fn maps_action_kinds_and_phases_to_simulated_cursor_modes() {
        assert_eq!(SimulatedCursorMode::from_action_kind("click", "acting"), SimulatedCursorMode::Clicking);
        assert_eq!(SimulatedCursorMode::from_action_kind("fill", "typing"), SimulatedCursorMode::Typing);
        assert_eq!(SimulatedCursorMode::from_action_kind("scroll", "scrolling"), SimulatedCursorMode::Scrolling);
        assert_eq!(SimulatedCursorMode::from_action_kind("click", "trapped"), SimulatedCursorMode::Trapped);
        assert_eq!(SimulatedCursorMode::from_action_kind("request_field", "awaiting_user_input"), SimulatedCursorMode::WaitingHuman);
    }

    #[test]
    fn enforces_focus_trap_containment_geometry_with_margin() {
        let trap = FocusTrapState::active_guard(
            FocusTrapKind::AriaModal,
            "Confirm Delete",
            Some([300.0, 200.0, 400.0, 300.0]),
            3,
            0,
        );
        assert!(!is_point_outside_focus_trap(&trap, 450.0, 350.0), "inside modal must pass");
        assert!(!is_point_outside_focus_trap(&trap, 296.0, 200.0), "within 6px border margin must pass");
        assert!(is_point_outside_focus_trap(&trap, 50.0, 50.0), "far outside modal must trigger trap guard");
        assert!(is_point_outside_focus_trap(&trap, 750.0, 350.0), "right of modal must trigger trap guard");
    }
}
