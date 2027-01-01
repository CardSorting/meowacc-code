// [LAYER: PLUMBING]
//! Declarative single-source-of-truth registry of every canonical `computer_use` CUA action.
//! Adding a new CUA capability here automatically propagates its mutating status, risk tier,
//! Human Override requirement, modifier support, bridge routing, and observation post-processing
//! across Plumbing, Domain, Core, and Infrastructure with zero scattered `match` duplication.

/// Maximum sub-actions permitted in one `execute_batch` / `batch` composite call.
pub const MAX_CUA_BATCH_STEPS: usize = 32;

/// Capability family mapping directly 1-to-1 to a Strategy handler in `DesktopCuaFactory`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CuaActionFamily {
    Observation,
    WindowControl,
    Pointer,
    CanvasStroke,
    KeyboardClipboard,
    CompositeBatch,
    LocalGovernance,
}

/// Primary execution modality of a curated CUA capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CuaActionModality {
    Desktop,
    Browser,
    Hybrid,
}

/// Pure risk tier mirrored identically by `domain::cua_capability_gate::CuaRiskClass`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CuaActionRiskTier {
    /// Read-only observation / inspection / window listing.
    R0,
    /// Non-destructive focus, pointer, scroll, drag, canvas stroke, or bounded wait.
    R1,
    /// Text entry, keyboard chords, clipboard, batch composite, or menu/form mutation.
    R2,
    /// Destructive / privileged lifecycle or secret delivery (`kill_app`, `window_close`, `run_script`, `type_blind_secret`).
    R3,
    /// Unregistered / unknown / high-risk fallback.
    R4,
}

/// Declarative specification for one canonical CUA action and all its aliases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CuaActionSpec {
    pub canonical: &'static str,
    pub aliases: &'static [&'static str],
    pub family: CuaActionFamily,
    pub modality: CuaActionModality,
    pub risk_tier: CuaActionRiskTier,
    pub is_mutating: bool,
    pub is_observation: bool,
    pub requires_human_override_guard: bool,
    pub requires_window_focus: bool,
    pub supports_modifiers: bool,
    pub routes_to_native_bridge: bool,
}

/// Exhaustive single-source-of-truth catalog for all `computer_use` actions.
pub const CUA_DESKTOP_ACTION_CATALOG: &[CuaActionSpec] = &[
    // --- Observation (R0, read-only) ---
    CuaActionSpec {
        canonical: "screenshot",
        aliases: &["capture", "capture_frame"],
        family: CuaActionFamily::Observation,
        modality: CuaActionModality::Hybrid,
        risk_tier: CuaActionRiskTier::R0,
        is_mutating: false,
        is_observation: true,
        requires_human_override_guard: false,
        requires_window_focus: false,
        supports_modifiers: false,
        routes_to_native_bridge: true,
    },
    CuaActionSpec {
        canonical: "observe",
        aliases: &["snapshot", "env_observe", "interpret", "env_interpret"],
        family: CuaActionFamily::Observation,
        modality: CuaActionModality::Hybrid,
        risk_tier: CuaActionRiskTier::R0,
        is_mutating: false,
        is_observation: true,
        requires_human_override_guard: false,
        requires_window_focus: false,
        supports_modifiers: false,
        routes_to_native_bridge: true,
    },
    CuaActionSpec {
        canonical: "list_elements",
        aliases: &["elements", "som", "find_elements", "ax_query", "query_elements"],
        family: CuaActionFamily::Observation,
        modality: CuaActionModality::Desktop,
        risk_tier: CuaActionRiskTier::R0,
        is_mutating: false,
        is_observation: true,
        requires_human_override_guard: false,
        requires_window_focus: false,
        supports_modifiers: false,
        routes_to_native_bridge: true,
    },
    CuaActionSpec {
        canonical: "list_windows",
        aliases: &["windows", "list_apps", "apps", "read_window_below"],
        family: CuaActionFamily::Observation,
        modality: CuaActionModality::Desktop,
        risk_tier: CuaActionRiskTier::R0,
        is_mutating: false,
        is_observation: false,
        requires_human_override_guard: false,
        requires_window_focus: false,
        supports_modifiers: false,
        routes_to_native_bridge: true,
    },
    CuaActionSpec {
        canonical: "verify_state",
        aliases: &["parse_visual_regions", "plan_cursor_motion", "plan_form", "pixel_guard", "cua_policy", "capabilities"],
        family: CuaActionFamily::Observation,
        modality: CuaActionModality::Hybrid,
        risk_tier: CuaActionRiskTier::R0,
        is_mutating: false,
        is_observation: false,
        requires_human_override_guard: false,
        requires_window_focus: false,
        supports_modifiers: false,
        routes_to_native_bridge: true,
    },
    // --- Window Control (R1 / R3) ---
    CuaActionSpec {
        canonical: "focus_app",
        aliases: &["focus_window", "activate"],
        family: CuaActionFamily::WindowControl,
        modality: CuaActionModality::Desktop,
        risk_tier: CuaActionRiskTier::R1,
        is_mutating: true,
        is_observation: false,
        requires_human_override_guard: true,
        requires_window_focus: false,
        supports_modifiers: false,
        routes_to_native_bridge: true,
    },
    CuaActionSpec {
        canonical: "window_resize",
        aliases: &["window_minimize", "window_maximize", "window_restore", "window_move", "register_window"],
        family: CuaActionFamily::WindowControl,
        modality: CuaActionModality::Desktop,
        risk_tier: CuaActionRiskTier::R1,
        is_mutating: true,
        is_observation: false,
        requires_human_override_guard: true,
        requires_window_focus: false,
        supports_modifiers: false,
        routes_to_native_bridge: true,
    },
    CuaActionSpec {
        canonical: "window_close",
        aliases: &["kill_app"],
        family: CuaActionFamily::WindowControl,
        modality: CuaActionModality::Desktop,
        risk_tier: CuaActionRiskTier::R3,
        is_mutating: true,
        is_observation: false,
        requires_human_override_guard: true,
        requires_window_focus: false,
        supports_modifiers: false,
        routes_to_native_bridge: true,
    },
    // --- Pointer Gestures (R1) ---
    CuaActionSpec {
        canonical: "click",
        aliases: &["double_click", "triple_click", "right_click", "middle_click", "mouse_down", "mouse_up"],
        family: CuaActionFamily::Pointer,
        modality: CuaActionModality::Hybrid,
        risk_tier: CuaActionRiskTier::R1,
        is_mutating: true,
        is_observation: false,
        requires_human_override_guard: true,
        requires_window_focus: true,
        supports_modifiers: true,
        routes_to_native_bridge: true,
    },
    CuaActionSpec {
        canonical: "hover",
        aliases: &["move"],
        family: CuaActionFamily::Pointer,
        modality: CuaActionModality::Hybrid,
        risk_tier: CuaActionRiskTier::R1,
        is_mutating: true,
        is_observation: false,
        requires_human_override_guard: true,
        requires_window_focus: true,
        supports_modifiers: false,
        routes_to_native_bridge: true,
    },
    CuaActionSpec {
        canonical: "scroll",
        aliases: &[],
        family: CuaActionFamily::Pointer,
        modality: CuaActionModality::Hybrid,
        risk_tier: CuaActionRiskTier::R1,
        is_mutating: true,
        is_observation: false,
        requires_human_override_guard: true,
        requires_window_focus: true,
        supports_modifiers: true,
        routes_to_native_bridge: true,
    },
    // --- Canvas & Drag Strokes (R1) ---
    CuaActionSpec {
        canonical: "drag",
        aliases: &[],
        family: CuaActionFamily::CanvasStroke,
        modality: CuaActionModality::Hybrid,
        risk_tier: CuaActionRiskTier::R1,
        is_mutating: true,
        is_observation: false,
        requires_human_override_guard: true,
        requires_window_focus: true,
        supports_modifiers: true,
        routes_to_native_bridge: true,
    },
    CuaActionSpec {
        canonical: "draw_strokes",
        aliases: &["stroke_path"],
        family: CuaActionFamily::CanvasStroke,
        modality: CuaActionModality::Desktop,
        risk_tier: CuaActionRiskTier::R1,
        is_mutating: true,
        is_observation: false,
        requires_human_override_guard: true,
        requires_window_focus: true,
        supports_modifiers: true,
        routes_to_native_bridge: true,
    },
    // --- Keyboard & Clipboard (R0 / R2 / R3) ---
    CuaActionSpec {
        canonical: "type",
        aliases: &["set_value", "fill", "paste", "paste_text", "clipboard_paste", "fill_form", "invoke_menu"],
        family: CuaActionFamily::KeyboardClipboard,
        modality: CuaActionModality::Hybrid,
        risk_tier: CuaActionRiskTier::R2,
        is_mutating: true,
        is_observation: false,
        requires_human_override_guard: true,
        requires_window_focus: true,
        supports_modifiers: false,
        routes_to_native_bridge: true,
    },
    CuaActionSpec {
        canonical: "key",
        aliases: &["press", "keypress", "hotkey"],
        family: CuaActionFamily::KeyboardClipboard,
        modality: CuaActionModality::Hybrid,
        risk_tier: CuaActionRiskTier::R2,
        is_mutating: true,
        is_observation: false,
        requires_human_override_guard: true,
        requires_window_focus: true,
        supports_modifiers: false,
        routes_to_native_bridge: true,
    },
    CuaActionSpec {
        canonical: "clipboard_read",
        aliases: &["get_clipboard"],
        family: CuaActionFamily::KeyboardClipboard,
        modality: CuaActionModality::Desktop,
        risk_tier: CuaActionRiskTier::R2,
        is_mutating: false,
        is_observation: false,
        requires_human_override_guard: false,
        requires_window_focus: false,
        supports_modifiers: false,
        routes_to_native_bridge: true,
    },
    CuaActionSpec {
        canonical: "clipboard_write",
        aliases: &[],
        family: CuaActionFamily::KeyboardClipboard,
        modality: CuaActionModality::Desktop,
        risk_tier: CuaActionRiskTier::R2,
        is_mutating: true,
        is_observation: false,
        requires_human_override_guard: false,
        requires_window_focus: false,
        supports_modifiers: false,
        routes_to_native_bridge: true,
    },
    CuaActionSpec {
        canonical: "type_blind_secret",
        aliases: &["attach_staged_document", "run_script"],
        family: CuaActionFamily::KeyboardClipboard,
        modality: CuaActionModality::Desktop,
        risk_tier: CuaActionRiskTier::R3,
        is_mutating: true,
        is_observation: false,
        requires_human_override_guard: true,
        requires_window_focus: true,
        supports_modifiers: false,
        routes_to_native_bridge: true,
    },
    // --- Composite Batch & Timing (R1 / R2) ---
    CuaActionSpec {
        canonical: "execute_batch",
        aliases: &["batch"],
        family: CuaActionFamily::CompositeBatch,
        modality: CuaActionModality::Hybrid,
        risk_tier: CuaActionRiskTier::R2,
        is_mutating: true,
        is_observation: false,
        requires_human_override_guard: true,
        requires_window_focus: true,
        supports_modifiers: false,
        routes_to_native_bridge: true,
    },
    CuaActionSpec {
        canonical: "wait",
        aliases: &["sleep"],
        family: CuaActionFamily::CompositeBatch,
        modality: CuaActionModality::Hybrid,
        risk_tier: CuaActionRiskTier::R1,
        is_mutating: true,
        is_observation: false,
        requires_human_override_guard: false,
        requires_window_focus: false,
        supports_modifiers: false,
        routes_to_native_bridge: true,
    },
    // --- Local Governance, Lease, Preview & Orchestration ---
    CuaActionSpec {
        canonical: "lease_status",
        aliases: &[
            "search_dsl", "query", "audit_health", "health", "metrics",
            "consult_swarm", "swarm_consult", "context_packet", "session_context",
            "orchestrator_context", "reconcile_knowledge", "reconcile_session",
            "finalize_session", "settle_finality", "dedup_status", "settlement_status",
            "verify_finality",
        ],
        family: CuaActionFamily::LocalGovernance,
        modality: CuaActionModality::Hybrid,
        risk_tier: CuaActionRiskTier::R0,
        is_mutating: false,
        is_observation: false,
        requires_human_override_guard: false,
        requires_window_focus: false,
        supports_modifiers: false,
        routes_to_native_bridge: false,
    },
    CuaActionSpec {
        canonical: "lease_acquire",
        aliases: &[
            "acquire_lease", "lease_renew", "renew_lease", "lease_handoff", "handoff_lease",
            "lease_revoke", "revoke_lease", "lease_release", "terminate_session",
            "resolve_ambiguous", "orchestrate", "closed_loop",
        ],
        family: CuaActionFamily::LocalGovernance,
        modality: CuaActionModality::Hybrid,
        risk_tier: CuaActionRiskTier::R1,
        is_mutating: true,
        is_observation: false,
        requires_human_override_guard: false,
        requires_window_focus: false,
        supports_modifiers: false,
        routes_to_native_bridge: false,
    },
    CuaActionSpec {
        canonical: "drive_preview",
        aliases: &["annotate_preview", "annotate", "undo", "redo", "request_permissions"],
        family: CuaActionFamily::LocalGovernance,
        modality: CuaActionModality::Desktop,
        risk_tier: CuaActionRiskTier::R1,
        is_mutating: true,
        is_observation: false,
        requires_human_override_guard: false,
        requires_window_focus: false,
        supports_modifiers: false,
        routes_to_native_bridge: true,
    },
];

/// Looks up the canonical [`CuaActionSpec`] for any action name or alias (case-insensitive).
pub fn lookup_cua_action(action: &str) -> Option<&'static CuaActionSpec> {
    let norm = action.trim().to_ascii_lowercase();
    CUA_DESKTOP_ACTION_CATALOG.iter().find(|spec| {
        spec.canonical == norm || spec.aliases.iter().any(|&a| a == norm)
    })
}

/// Single-source-of-truth mutating check for `computer_use` actions (unknown actions fail closed as mutating).
pub fn is_cua_action_mutating(action: &str) -> bool {
    lookup_cua_action(action).is_none_or(|s| s.is_mutating)
}

/// Returns `true` when the action returns a visual/DOM/AX observation requiring post-processing.
pub fn is_cua_observation_action(action: &str) -> bool {
    lookup_cua_action(action).is_some_and(|s| s.is_observation)
}

/// Returns `true` when the action must enforce `is_external_human_override_active()` before execution.
pub fn cua_action_requires_human_override(action: &str) -> bool {
    lookup_cua_action(action).is_none_or(|s| s.requires_human_override_guard)
}

/// Returns `true` when the action accepts keyboard modifiers (`Alt`, `Ctrl`, `Cmd`, `Shift`) on mouse gestures.
pub fn cua_action_supports_modifiers(action: &str) -> bool {
    lookup_cua_action(action).is_some_and(|s| s.supports_modifiers)
}

/// Returns `true` when the action routes through `IDesktopBridge::execute_native` when connected.
pub fn cua_action_routes_to_native_bridge(action: &str) -> bool {
    lookup_cua_action(action).is_none_or(|s| s.routes_to_native_bridge)
}
