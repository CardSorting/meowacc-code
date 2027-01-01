// [LAYER: PLUMBING]
use serde::{Deserialize, Serialize};

/// Verdict returned by deterministic desktop safety inspection before dispatching GUI input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum SensitiveSurfaceVerdict {
    Allow,
    RequireApproval { category: String, reason: String },
    Block { category: String, reason: String },
}

/// Instant 0ms local voice-control intents handled before hitting the LLM.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoiceControlIntent {
    EmergencyStop,
    HumanTakeOver,
    ResumeAgent,
    ApprovePending,
    DenyPending,
    UndoLast,
    ExpandOverlay,
    CollapseOverlay,
    VerifyPhase,
}

/// Returns `true` when a `computer_use` action mutates GUI state, focus, input, clipboard, or lease.
/// Delegates directly to the single-source-of-truth [`crate::plumbing::cua_factory::is_cua_action_mutating`]
/// catalog so mutating classification can never drift across layers.
pub fn is_computer_use_action_mutating(action: &str) -> bool {
    crate::plumbing::cua_factory::is_cua_action_mutating(action)
}

/// Returns `true` when a `spatial_interact` meta-action mutates desktop state.
/// Delegates directly to [`crate::plumbing::cua_factory::is_spatial_cua_action_mutating`].
pub fn is_spatial_action_mutating(action: &str) -> bool {
    crate::plumbing::cua_factory::is_spatial_cua_action_mutating(action)
}

/// Deterministically classifies whether a desktop action targets a protected, sensitive, or self-overlay surface.
pub fn inspect_sensitive_desktop_target(
    app_name: &str,
    window_title: &str,
    element_role: &str,
    element_label: &str,
    action: &str,
    payload_text: Option<&str>,
) -> SensitiveSurfaceVerdict {
    if !is_computer_use_action_mutating(action) {
        return SensitiveSurfaceVerdict::Allow;
    }

    let payload_l = crate::plumbing::pragmatism_lexicon::normalize_evasion_collapsed(
        payload_text.unwrap_or(""),
    );

    if let Some(surface) = crate::plumbing::pragmatism_lexicon::parse_desktop_surface_risk(
        app_name,
        window_title,
        element_role,
        element_label,
    ) {
        use crate::plumbing::pragmatism_lexicon::DesktopSurfaceCategory;
        return match surface {
            DesktopSurfaceCategory::SelfOverlay => SensitiveSurfaceVerdict::Block {
                category: "self_overlay_guard".to_string(),
                reason: "Blocked desktop input targeting the HEAV3NS-OVER overlay itself to prevent recursive self-control loops.".to_string(),
            },
            DesktopSurfaceCategory::CredentialVault => SensitiveSurfaceVerdict::RequireApproval {
                category: "credential_vault".to_string(),
                reason: format!(
                    "Target application '{}' is a protected credential vault; explicit human approval is required.",
                    app_name.trim()
                ),
            },
            DesktopSurfaceCategory::SecureInput => SensitiveSurfaceVerdict::RequireApproval {
                category: "secure_input".to_string(),
                reason: format!(
                    "Target control '{}' ({}) appears to be a sensitive credential or authentication field.",
                    element_label.trim(),
                    element_role.trim()
                ),
            },
            DesktopSurfaceCategory::SystemSecuritySurface => SensitiveSurfaceVerdict::RequireApproval {
                category: "system_security_surface".to_string(),
                reason: format!(
                    "Target surface '{}' / '{}' controls system security or disk state.",
                    app_name.trim(),
                    window_title.trim()
                ),
            },
            DesktopSurfaceCategory::IrreversibleAction => SensitiveSurfaceVerdict::RequireApproval {
                category: "irreversible_action".to_string(),
                reason: format!(
                    "Target control '{}' appears to trigger an irreversible, deletion, or financial action.",
                    element_label.trim()
                ),
            },
            DesktopSurfaceCategory::OutboundCommit => SensitiveSurfaceVerdict::RequireApproval {
                category: "outbound_commit".to_string(),
                reason: format!(
                    "Target control '{}' in '{}' commits an outbound message, form submission, or deletion; confirm before proceeding.",
                    element_label.trim(),
                    if app_name.trim().is_empty() { "active app" } else { app_name.trim() }
                ),
            },
        };
    }

    // 6. Privilege-escalation commands typed into a terminal (macOS, Linux, Windows).
    if (action == "type" || action == "set_value" || action == "fill")
        && (payload_l.starts_with("sudo ")
            || payload_l.contains(" && sudo ")
            || payload_l.contains("; sudo ")
            || payload_l.starts_with("pkexec ")
            || payload_l.starts_with("doas ")
            || payload_l.starts_with("runas ")
            || payload_l.contains("reg delete ")
            || payload_l.contains("format c:")
            || payload_l.contains("visudo")
            || payload_l.contains("dscl ")
            || payload_l.contains("security delete-"))
    {
        return SensitiveSurfaceVerdict::RequireApproval {
            category: "privilege_escalation".to_string(),
            reason: "Typed GUI payload invokes elevated privilege, registry, disk, or keychain mutation.".to_string(),
        };
    }

    SensitiveSurfaceVerdict::Allow
}

/// Parses short, unambiguous spoken control commands for 0ms local execution without an LLM roundtrip.
/// Returns `None` for normal dictation or multi-clause instructions so false positives never fire.
pub fn parse_local_voice_control_intent(transcript: &str) -> Option<VoiceControlIntent> {
    let cleaned: String = transcript
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c.is_whitespace() || c == '\'' {
                c.to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() || collapsed.len() > 48 {
        return None;
    }

    // Strip optional wake prefixes ("hey heavens", "heavens", "lumi", "overlay", "agent")
    let stripped = [
        "hey heavens ",
        "ok heavens ",
        "heavens ",
        "hey lumi ",
        "lumi ",
        "overlay ",
        "agent ",
    ]
    .iter()
    .find_map(|prefix| collapsed.strip_prefix(prefix))
    .unwrap_or(&collapsed)
    .trim();

    match stripped {
        "stop"
        | "stop now"
        | "stop everything"
        | "abort"
        | "cancel"
        | "cancel everything"
        | "halt"
        | "freeze"
        | "emergency stop" => Some(VoiceControlIntent::EmergencyStop),

        "pause"
        | "pause agent"
        | "take over"
        | "i'll take over"
        | "my turn"
        | "hands off"
        | "hold on" => Some(VoiceControlIntent::HumanTakeOver),

        "resume" | "continue" | "carry on" | "go ahead" | "resume agent" => {
            Some(VoiceControlIntent::ResumeAgent)
        }

        "approve" | "allow" | "allow once" | "confirm" | "yes allow" | "yes approve" => {
            Some(VoiceControlIntent::ApprovePending)
        }

        "deny" | "reject" | "block" | "no deny" | "don't allow" | "do not allow" => {
            Some(VoiceControlIntent::DenyPending)
        }

        "undo" | "undo that" | "undo last" | "revert" | "take that back" => {
            Some(VoiceControlIntent::UndoLast)
        }

        "show overlay" | "expand overlay" | "open overlay" | "open hud" | "show hud" => {
            Some(VoiceControlIntent::ExpandOverlay)
        }

        "hide overlay" | "collapse overlay" | "minimize overlay" | "close hud" | "hide hud" => {
            Some(VoiceControlIntent::CollapseOverlay)
        }

        "verify phase" | "verify pass" | "next phase" | "advance phase" => {
            Some(VoiceControlIntent::VerifyPhase)
        }

        _ => None,
    }
}

fn check_point_against_overlay(
    x: f64,
    y: f64,
    label: &str,
    [ox, oy, ow, oh]: [f64; 4],
) -> Result<(), String> {
    if x.is_finite() && y.is_finite() && x >= ox && x <= ox + ow && y >= oy && y <= oy + oh {
        return Err(format!(
            "OVERLAY_SELF_CLICK_BLOCKED: {label} ({x:.1}, {y:.1}) falls inside HEAV3NS-OVER overlay bounds [{ox:.1}, {oy:.1}, {ow:.1}x{oh:.1}]"
        ));
    }
    Ok(())
}

fn check_single_action_overlay_guard(
    action: &str,
    params: &serde_json::Value,
    overlay_bounds: Option<[f64; 4]>,
    approval_modal_open: bool,
) -> Result<(), String> {
    let act = action.trim().to_ascii_lowercase();
    if let Some(bounds) = overlay_bounds {
        let [ox, oy, ow, oh] = bounds;
        if ox.is_finite() && oy.is_finite() && ow > 0.0 && oh > 0.0 {
            let is_pointer = crate::plumbing::cua_factory::lookup_cua_action(&act).is_some_and(|s| {
                matches!(
                    s.family,
                    crate::plumbing::cua_factory::CuaActionFamily::Pointer
                        | crate::plumbing::cua_factory::CuaActionFamily::CanvasStroke
                )
            }) || matches!(act.as_str(), "left_click" | "mouse_drag" | "mouse_move");
            if is_pointer {
                if let (Some(x), Some(y)) = (
                    params.get("x").and_then(|v| v.as_f64()),
                    params.get("y").and_then(|v| v.as_f64()),
                ) {
                    check_point_against_overlay(x, y, "target", bounds)?;
                }
                if let (Some(x2), Some(y2)) = (
                    params
                        .get("endX")
                        .or_else(|| params.get("end_x"))
                        .or_else(|| params.get("to_x"))
                        .and_then(|v| v.as_f64()),
                    params
                        .get("endY")
                        .or_else(|| params.get("end_y"))
                        .or_else(|| params.get("to_y"))
                        .and_then(|v| v.as_f64()),
                ) {
                    check_point_against_overlay(x2, y2, "drag_end", bounds)?;
                }
                for pair_key in ["from", "to"] {
                    if let Some(arr) = params.get(pair_key).and_then(|v| v.as_array()) {
                        if arr.len() >= 2 {
                            if let (Some(px), Some(py)) = (arr[0].as_f64(), arr[1].as_f64()) {
                                check_point_against_overlay(px, py, pair_key, bounds)?;
                            }
                        }
                    } else if let Some(obj) = params.get(pair_key).and_then(|v| v.as_object()) {
                        if let (Some(px), Some(py)) = (obj.get("x").and_then(|v| v.as_f64()), obj.get("y").and_then(|v| v.as_f64())) {
                            check_point_against_overlay(px, py, pair_key, bounds)?;
                        }
                    }
                }
                if let Some(path) = params.get("path").or_else(|| params.get("points")).and_then(|v| v.as_array()) {
                    for (idx, wp) in path.iter().enumerate() {
                        if let (Some(px), Some(py)) = (
                            wp.get("x").and_then(|v| v.as_f64()),
                            wp.get("y").and_then(|v| v.as_f64()),
                        ) {
                            check_point_against_overlay(px, py, &format!("path[{idx}]"), bounds)?;
                        } else if let Some(pair) = wp.as_array().filter(|a| a.len() >= 2) {
                            if let (Some(px), Some(py)) = (pair[0].as_f64(), pair[1].as_f64()) {
                                check_point_against_overlay(px, py, &format!("points[{idx}]"), bounds)?;
                            }
                        }
                    }
                }
                if let Some(strokes) = params.get("strokes").and_then(|v| v.as_array()) {
                    for (sidx, stroke) in strokes.iter().enumerate() {
                        let pts = stroke.as_array().or_else(|| stroke.get("points").and_then(|v| v.as_array()));
                        if let Some(pts_arr) = pts {
                            for (pidx, pt) in pts_arr.iter().enumerate() {
                                if let Some(pair) = pt.as_array().filter(|a| a.len() >= 2) {
                                    if let (Some(px), Some(py)) = (pair[0].as_f64(), pair[1].as_f64()) {
                                        check_point_against_overlay(px, py, &format!("strokes[{sidx}][{pidx}]"), bounds)?;
                                    }
                                } else if let (Some(px), Some(py)) = (pt.get("x").and_then(|v| v.as_f64()), pt.get("y").and_then(|v| v.as_f64())) {
                                    check_point_against_overlay(px, py, &format!("strokes[{sidx}][{pidx}]"), bounds)?;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    if approval_modal_open {
        let is_key_act = matches!(
            act.as_str(),
            "key" | "hotkey" | "key_press" | "keypress" | "type" | "type_text" | "set_value" | "fill"
        );
        if is_key_act {
            let mut candidate_keys: Vec<String> = Vec::new();
            for k in ["key", "text", "keys", "value"] {
                if let Some(val) = params.get(k) {
                    if let Some(s) = val.as_str() {
                        candidate_keys.push(s.to_string());
                    } else if let Some(arr) = val.as_array() {
                        for item in arr {
                            if let Some(s) = item.as_str() {
                                candidate_keys.push(s.to_string());
                            }
                        }
                    }
                }
            }
            for raw in candidate_keys {
                let kl = raw.trim().to_ascii_lowercase();
                let confirms_dialog = matches!(kl.as_str(), "return" | "enter" | "space" | "kp_enter")
                    || kl.ends_with("+return")
                    || kl.ends_with("+enter")
                    || kl.ends_with("+space")
                    || raw.contains('\n')
                    || raw.contains('\r')
                    || raw == " ";
                if confirms_dialog {
                    return Err(
                        "APPROVAL_MODAL_SYNTHETIC_CONFIRM_BLOCKED: synthetic Return/Enter/Space keystrokes are forbidden while an approval modal is open."
                            .to_string(),
                    );
                }
            }
        }
    }
    Ok(())
}

/// Structural self-click & approval-HUD hijack prevention (`HS-27`):
/// 1. Rejects any pointer action (top-level OR nested inside `execute_batch.actions[]`, `from`/`to`,
///    or `path[]`) whose coordinate falls inside the overlay's own `[x, y, w, h]` bounds.
/// 2. Rejects synthetic confirmation keys (`Return`, `Enter`, `Space`, `\n`, `\r`, `" "`, including
///    array-encoded `keys: ["Return"]` and chorded `Cmd+Return`, top-level OR inside `execute_batch`)
///    while the overlay's approval modal is open (`approval_modal_open == true`).
pub fn check_overlay_self_click_guard(
    action: &str,
    params: &serde_json::Value,
    overlay_bounds: Option<[f64; 4]>,
    approval_modal_open: bool,
) -> Result<(), String> {
    check_single_action_overlay_guard(action, params, overlay_bounds, approval_modal_open)?;
    if let Some(actions) = params.get("actions").and_then(|v| v.as_array()) {
        for step in actions {
            let sub_act = step
                .get("type")
                .or_else(|| step.get("action"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if !sub_act.is_empty() {
                check_single_action_overlay_guard(
                    sub_act,
                    step,
                    overlay_bounds,
                    approval_modal_open,
                )?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_read_vs_mutating_cua_actions() {
        assert!(!is_computer_use_action_mutating("capture"));
        assert!(!is_computer_use_action_mutating("list_windows"));
        assert!(!is_computer_use_action_mutating("ax_query"));
        assert!(!is_computer_use_action_mutating("clipboard_read"));
        assert!(is_computer_use_action_mutating("click"));
        assert!(is_computer_use_action_mutating("type"));
        assert!(is_computer_use_action_mutating("key"));
        assert!(is_computer_use_action_mutating("orchestrate"));
    }

    #[test]
    fn blocks_self_overlay_and_gates_sensitive_surfaces() {
        assert!(matches!(
            inspect_sensitive_desktop_target("HEAV3NS-OVER", "HUD", "button", "Stop", "click", None),
            SensitiveSurfaceVerdict::Block { .. }
        ));
        assert!(matches!(
            inspect_sensitive_desktop_target("1Password", "Vault", "button", "Copy", "click", None),
            SensitiveSurfaceVerdict::RequireApproval { .. }
        ));
        assert!(matches!(
            inspect_sensitive_desktop_target(
                "Safari",
                "Sign In",
                "AXSecureTextField",
                "Password",
                "type",
                Some("hunter2")
            ),
            SensitiveSurfaceVerdict::RequireApproval { .. }
        ));
        assert_eq!(
            inspect_sensitive_desktop_target("Safari", "Docs", "button", "Next", "click", None),
            SensitiveSurfaceVerdict::Allow
        );
    }

    #[test]
    fn parses_local_voice_commands_without_false_positives() {
        assert_eq!(
            parse_local_voice_control_intent("Hey Heavens, stop now!"),
            Some(VoiceControlIntent::EmergencyStop)
        );
        assert_eq!(
            parse_local_voice_control_intent("take over"),
            Some(VoiceControlIntent::HumanTakeOver)
        );
        assert_eq!(
            parse_local_voice_control_intent("approve"),
            Some(VoiceControlIntent::ApprovePending)
        );
        assert_eq!(
            parse_local_voice_control_intent("write an email saying please stop by tomorrow"),
            None
        );
    }
}
