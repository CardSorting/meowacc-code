// [LAYER: CORE]
//! Curated Desktop CUA Factory & Strategy Pattern (`DesktopCuaFactory` / `IDesktopCuaStrategy`).
//!
//! Decomposes `computer_use` capabilities into 7 focused Strategy families driven directly by
//! [`crate::plumbing::cua_factory::CUA_DESKTOP_ACTION_CATALOG`]:
//! - `ObservationStrategy`
//! - `WindowControlStrategy`
//! - `PointerStrategy`
//! - `CanvasStrokeStrategy`
//! - `KeyboardClipboardStrategy`
//! - `CompositeBatchStrategy`
//! - `LocalGovernanceStrategy`

use crate::plumbing::computer_safety::{inspect_sensitive_desktop_target, SensitiveSurfaceVerdict};
use crate::plumbing::cua_factory::{cua_action_routes_to_native_bridge, is_cua_action_mutating, lookup_cua_action, validate_cua_action_coordinates, CuaActionFamily, CuaActionSpec, MAX_CUA_BATCH_STEPS};
use crate::plumbing::cua_input_primitives::{compile_key_chord_strict, parse_action_modifiers};
use crate::plumbing::desktop_window_geometry::{MAX_CANVAS_INPUT_POINTS_PER_CALL, MAX_CANVAS_STROKES_PER_CALL};
use serde_json::{Map, Value};

/// Strategy contract implemented by each curated Desktop CUA capability family.
pub trait IDesktopCuaStrategy: Send + Sync {
    fn family(&self) -> CuaActionFamily;

    fn action_spec(&self, action: &str) -> Option<&'static CuaActionSpec> {
        lookup_cua_action(action)
    }

    /// Validates arguments, modifiers, bounds, and safety policies fail-closed before bridge dispatch.
    fn validate(&self, action: &str, args: &Map<String, Value>) -> Result<(), String>;

    /// Returns true when this specific invocation mutates desktop state and requires CUA claim gating.
    fn is_effective_mutation(&self, action: &str, _args: &Map<String, Value>) -> bool {
        is_cua_action_mutating(action)
    }

    /// Returns true when this action routes through `IDesktopBridge::execute_native` when connected.
    fn routes_to_native_bridge(&self, action: &str) -> bool {
        cua_action_routes_to_native_bridge(action)
    }
}

/// Curated Factory mapping any `computer_use` action to its typed [`IDesktopCuaStrategy`].
pub struct DesktopCuaFactory;

impl DesktopCuaFactory {
    /// Instantiates the exact Strategy family owning `action`.
    pub fn create(action: &str) -> Box<dyn IDesktopCuaStrategy> {
        let family = lookup_cua_action(action)
            .map(|s| s.family)
            .unwrap_or(CuaActionFamily::LocalGovernance);
        match family {
            CuaActionFamily::Observation => Box::new(ObservationStrategy),
            CuaActionFamily::WindowControl => Box::new(WindowControlStrategy),
            CuaActionFamily::Pointer => Box::new(PointerStrategy),
            CuaActionFamily::CanvasStroke => Box::new(CanvasStrokeStrategy),
            CuaActionFamily::KeyboardClipboard => Box::new(KeyboardClipboardStrategy),
            CuaActionFamily::CompositeBatch => Box::new(CompositeBatchStrategy),
            CuaActionFamily::LocalGovernance => Box::new(LocalGovernanceStrategy),
        }
    }

    /// Unified pre-execution gate: validates coordinates, sensitive-surface safety, and strategy rules
    /// in one canonical step before claim admission or OS bridge execution.
    pub fn validate_action(
        action: &str,
        args: &Map<String, Value>,
    ) -> Result<Box<dyn IDesktopCuaStrategy>, String> {
        validate_cua_action_coordinates("computer_use", args)?;
        enforce_sensitive_target_check(action, args, None)?;
        let strategy = Self::create(action);
        strategy.validate(action, args)?;
        Ok(strategy)
    }
}

pub(crate) fn enforce_sensitive_target_check(
    action: &str,
    args: &Map<String, Value>,
    batch_idx: Option<usize>,
) -> Result<(), String> {
    if !is_cua_action_mutating(action) {
        return Ok(());
    }
    let app = args.get("app").and_then(Value::as_str).unwrap_or("");
    let win = args.get("windowTitle").or_else(|| args.get("window_title")).and_then(Value::as_str).unwrap_or("");
    let role = args.get("role").and_then(Value::as_str).unwrap_or("");
    let lbl = args.get("label").and_then(Value::as_str).unwrap_or("");
    let txt = args.get("text").or_else(|| args.get("value")).and_then(Value::as_str);
    match inspect_sensitive_desktop_target(app, win, role, lbl, action, txt) {
        SensitiveSurfaceVerdict::Allow => Ok(()),
        SensitiveSurfaceVerdict::RequireApproval { reason, .. } => Err(match batch_idx {
            Some(i) => format!("sensitive_surface_approval_required (batch step #{i}): {reason}"),
            None => format!("sensitive_surface_approval_required: {reason}"),
        }),
        SensitiveSurfaceVerdict::Block { reason, .. } => Err(match batch_idx {
            Some(i) => format!("sensitive_surface_blocked (batch step #{i}): {reason}"),
            None => format!("sensitive_surface_blocked: {reason}"),
        }),
    }
}

struct ObservationStrategy;
impl IDesktopCuaStrategy for ObservationStrategy {
    fn family(&self) -> CuaActionFamily { CuaActionFamily::Observation }
    fn validate(&self, _action: &str, _args: &Map<String, Value>) -> Result<(), String> { Ok(()) }
    fn is_effective_mutation(&self, _action: &str, _args: &Map<String, Value>) -> bool { false }
}

struct WindowControlStrategy;
impl IDesktopCuaStrategy for WindowControlStrategy {
    fn family(&self) -> CuaActionFamily { CuaActionFamily::WindowControl }
    fn validate(&self, action: &str, args: &Map<String, Value>) -> Result<(), String> {
        let act = action.trim().to_ascii_lowercase();
        if matches!(act.as_str(), "focus_app" | "activate") {
            let has_app = args.get("app").and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty());
            let has_wid = args.get("window_id").or_else(|| args.get("windowId")).is_some();
            let has_pid = args.get("pid").and_then(Value::as_u64).is_some();
            let has_title = args.get("window_title").or_else(|| args.get("windowTitle")).and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty());
            if !has_app && !has_wid && !has_pid && !has_title {
                return Err("focus_app requires non-empty 'app', 'window_id', 'window_title', or 'pid'".into());
            }
        }
        Ok(())
    }
}

struct PointerStrategy;
impl IDesktopCuaStrategy for PointerStrategy {
    fn family(&self) -> CuaActionFamily { CuaActionFamily::Pointer }
    fn validate(&self, action: &str, args: &Map<String, Value>) -> Result<(), String> {
        let act = action.trim().to_ascii_lowercase();
        if !matches!(act.as_str(), "hover" | "move") {
            let _ = parse_action_modifiers(&Value::Object(args.clone()))?;
        }
        Ok(())
    }
    fn is_effective_mutation(&self, action: &str, _args: &Map<String, Value>) -> bool {
        !matches!(action.trim().to_ascii_lowercase().as_str(), "hover" | "move")
    }
}

struct CanvasStrokeStrategy;
impl IDesktopCuaStrategy for CanvasStrokeStrategy {
    fn family(&self) -> CuaActionFamily { CuaActionFamily::CanvasStroke }
    fn validate(&self, action: &str, args: &Map<String, Value>) -> Result<(), String> {
        let _ = parse_action_modifiers(&Value::Object(args.clone()))?;
        let act = action.trim().to_ascii_lowercase();
        if matches!(act.as_str(), "draw_strokes" | "stroke_path") {
            if let Some(strokes) = args.get("strokes").and_then(Value::as_array) {
                if strokes.is_empty() {
                    return Err("STROKES_EMPTY: 'strokes' must contain at least 1 polyline".into());
                }
                if strokes.len() > MAX_CANVAS_STROKES_PER_CALL {
                    return Err(format!(
                        "STROKES_LIMIT_EXCEEDED: max {MAX_CANVAS_STROKES_PER_CALL} polylines per call (got {})",
                        strokes.len()
                    ));
                }
                let mut total_pts = 0usize;
                for (i, stroke) in strokes.iter().enumerate() {
                    let pts = stroke
                        .as_array()
                        .or_else(|| stroke.get("points").and_then(Value::as_array))
                        .ok_or_else(|| format!("strokes[{i}] must be an array of [x, y] points"))?;
                    if pts.len() < 2 {
                        return Err(format!("STROKE_TOO_SHORT: strokes[{i}] requires at least 2 points"));
                    }
                    total_pts = total_pts.saturating_add(pts.len());
                }
                if total_pts > MAX_CANVAS_INPUT_POINTS_PER_CALL {
                    return Err(format!(
                        "STROKES_POINTS_LIMIT_EXCEEDED: max {MAX_CANVAS_INPUT_POINTS_PER_CALL} input points per call (got {total_pts})"
                    ));
                }
                return Ok(());
            }
            if let Some(pts) = args.get("points").or_else(|| args.get("path")).and_then(Value::as_array) {
                if pts.len() < 2 {
                    return Err("STROKE_TOO_SHORT: 'points' requires at least 2 [x, y] points".into());
                }
                if pts.len() > MAX_CANVAS_INPUT_POINTS_PER_CALL {
                    return Err(format!(
                        "STROKES_POINTS_LIMIT_EXCEEDED: max {MAX_CANVAS_INPUT_POINTS_PER_CALL} input points per call (got {})",
                        pts.len()
                    ));
                }
                return Ok(());
            }
            return Err("draw_strokes requires 'strokes: [[[x,y], ...], ...]' or 'points: [[x,y], ...]'".into());
        }
        Ok(())
    }
}

struct KeyboardClipboardStrategy;
impl IDesktopCuaStrategy for KeyboardClipboardStrategy {
    fn family(&self) -> CuaActionFamily { CuaActionFamily::KeyboardClipboard }
    fn validate(&self, action: &str, args: &Map<String, Value>) -> Result<(), String> {
        let act = action.trim().to_ascii_lowercase();
        if matches!(act.as_str(), "key" | "press" | "keypress" | "hotkey") {
            if let Some(spec) = args
                .get("keys")
                .or_else(|| args.get("key"))
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                let _ = compile_key_chord_strict(spec)?;
            }
        }
        Ok(())
    }
}

struct CompositeBatchStrategy;
impl IDesktopCuaStrategy for CompositeBatchStrategy {
    fn family(&self) -> CuaActionFamily { CuaActionFamily::CompositeBatch }
    fn validate(&self, action: &str, args: &Map<String, Value>) -> Result<(), String> {
        let act = action.trim().to_ascii_lowercase();
        if matches!(act.as_str(), "wait" | "sleep") {
            return Ok(());
        }
        let steps = args
            .get("actions")
            .or_else(|| args.get("steps"))
            .and_then(Value::as_array)
            .ok_or("execute_batch requires non-empty 'actions' array")?;
        if steps.is_empty() {
            return Err("execute_batch requires at least 1 sub-action in 'actions'".into());
        }
        if steps.len() > MAX_CUA_BATCH_STEPS {
            return Err(format!(
                "computer_use_batch_too_large: execute_batch exceeds maximum {MAX_CUA_BATCH_STEPS} sub-actions (got {})",
                steps.len()
            ));
        }
        let parent_app = args.get("app").and_then(Value::as_str).unwrap_or("");
        let parent_win = args.get("windowTitle").or_else(|| args.get("window_title")).and_then(Value::as_str).unwrap_or("");
        for (idx, step) in steps.iter().enumerate() {
            let Some(step_obj) = step.as_object() else {
                return Err(format!("execute_batch step #{idx} must be a JSON object"));
            };
            let sub_act = step_obj
                .get("type")
                .or_else(|| step_obj.get("action"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            if sub_act.is_empty() || matches!(sub_act.as_str(), "execute_batch" | "batch") {
                return Err(format!("execute_batch step #{idx}: invalid or nested batch action '{sub_act}'"));
            }
            let mut merged = step_obj.clone();
            if !merged.contains_key("app") && !parent_app.is_empty() {
                merged.insert("app".into(), Value::String(parent_app.to_string()));
            }
            if !merged.contains_key("windowTitle") && !parent_win.is_empty() {
                merged.insert("windowTitle".into(), Value::String(parent_win.to_string()));
            }
            enforce_sensitive_target_check(&sub_act, &merged, Some(idx))?;
            DesktopCuaFactory::create(&sub_act).validate(&sub_act, &merged)?;
        }
        Ok(())
    }
}

struct LocalGovernanceStrategy;
impl IDesktopCuaStrategy for LocalGovernanceStrategy {
    fn family(&self) -> CuaActionFamily { CuaActionFamily::LocalGovernance }
    fn validate(&self, _action: &str, _args: &Map<String, Value>) -> Result<(), String> { Ok(()) }
    fn is_effective_mutation(&self, action: &str, args: &Map<String, Value>) -> bool {
        let act = action.trim().to_ascii_lowercase();
        if act == "drive_preview" {
            return matches!(
                args.get("command")
                    .or_else(|| args.get("sub_action"))
                    .and_then(Value::as_str)
                    .unwrap_or("elements")
                    .to_ascii_lowercase()
                    .as_str(),
                "click" | "fill"
            );
        }
        if matches!(act.as_str(), "annotate_preview" | "annotate") {
            return !matches!(
                args.get("sub_action")
                    .or_else(|| args.get("op"))
                    .and_then(Value::as_str)
                    .unwrap_or("add")
                    .to_ascii_lowercase()
                    .as_str(),
                "list"
            );
        }
        if matches!(
            act.as_str(),
            "lease_acquire" | "acquire_lease" | "lease_release" | "lease_renew" | "renew_lease"
                | "lease_handoff" | "handoff_lease" | "lease_revoke" | "revoke_lease"
                | "terminate_session" | "resolve_ambiguous"
        ) {
            return false;
        }
        is_cua_action_mutating(&act)
    }
}
