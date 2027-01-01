// [LAYER: PLUMBING]
//! Declarative single-source-of-truth catalogs for Browser (`browser_use`) and Spatial
//! (`spatial_interact`) CUA modalities, eliminating scattered hardcoded action lists across
//! `computer_safety`, `posture_eval`, `cua_browser_bridge_hook`, `cua_operation_factory`,
//! `chrome_cdp_bridge`, and `spatial_tool_dispatch`.

/// Capability family for `browser_use` actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BrowserActionFamily {
    Observe,
    Navigate,
    Pointer,
    FormInput,
    FormIntelligence,
    Batch,
    Passthrough,
}

/// Declarative specification for one canonical `browser_use` action and all its aliases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrowserActionSpec {
    pub canonical: &'static str,
    pub aliases: &'static [&'static str],
    pub family: BrowserActionFamily,
    pub is_mutating: bool,
    pub is_read_only_in_plan: bool,
    pub requires_human_override_guard: bool,
    pub requires_focus_trap_guard: bool,
}

/// Exhaustive single-source-of-truth catalog for `browser_use` actions.
pub const CUA_BROWSER_ACTION_CATALOG: &[BrowserActionSpec] = &[
    BrowserActionSpec {
        canonical: "snapshot",
        aliases: &[
            "dom", "observe", "get_text", "a11y_tree", "a11y_snapshot", "accessibility_tree",
            "a11y_diff", "a11y_audit", "a11y_query", "find_by_role", "landmarks",
        ],
        family: BrowserActionFamily::Observe,
        is_mutating: false,
        is_read_only_in_plan: true,
        requires_human_override_guard: false,
        requires_focus_trap_guard: false,
    },
    BrowserActionSpec {
        canonical: "status",
        aliases: &[
            "probe", "tabs", "list_tabs", "console", "network", "cookies_get", "storage_get",
            "validate_url", "query", "list_downloads", "screenshot",
        ],
        family: BrowserActionFamily::Passthrough,
        is_mutating: false,
        is_read_only_in_plan: true,
        requires_human_override_guard: false,
        requires_focus_trap_guard: false,
    },
    BrowserActionSpec {
        canonical: "select_tab",
        aliases: &[
            "attach", "next_tab", "prev_tab", "previous_tab", "last_tab",
            "switch_tab_index", "switch_tab_by_query",
        ],
        family: BrowserActionFamily::Observe,
        is_mutating: false,
        is_read_only_in_plan: false,
        requires_human_override_guard: false,
        requires_focus_trap_guard: false,
    },
    BrowserActionSpec {
        canonical: "jump_landmark",
        aliases: &[],
        family: BrowserActionFamily::Observe,
        is_mutating: true,
        is_read_only_in_plan: false,
        requires_human_override_guard: true,
        requires_focus_trap_guard: false,
    },
    BrowserActionSpec {
        canonical: "navigate",
        aliases: &["goto", "open"],
        family: BrowserActionFamily::Navigate,
        is_mutating: true,
        is_read_only_in_plan: false,
        requires_human_override_guard: true,
        requires_focus_trap_guard: false,
    },
    BrowserActionSpec {
        canonical: "back",
        aliases: &["forward", "reload"],
        family: BrowserActionFamily::Passthrough,
        is_mutating: true,
        is_read_only_in_plan: false,
        requires_human_override_guard: true,
        requires_focus_trap_guard: false,
    },
    BrowserActionSpec {
        canonical: "click",
        aliases: &["double_click", "triple_click", "right_click", "middle_click"],
        family: BrowserActionFamily::Pointer,
        is_mutating: true,
        is_read_only_in_plan: false,
        requires_human_override_guard: true,
        requires_focus_trap_guard: true,
    },
    BrowserActionSpec {
        canonical: "hover",
        aliases: &["move"],
        family: BrowserActionFamily::Pointer,
        is_mutating: false,
        is_read_only_in_plan: false,
        requires_human_override_guard: true,
        requires_focus_trap_guard: true,
    },
    BrowserActionSpec {
        canonical: "drag",
        aliases: &[],
        family: BrowserActionFamily::Passthrough,
        is_mutating: true,
        is_read_only_in_plan: false,
        requires_human_override_guard: true,
        requires_focus_trap_guard: false,
    },
    BrowserActionSpec {
        canonical: "scroll",
        aliases: &[],
        family: BrowserActionFamily::Pointer,
        is_mutating: true,
        is_read_only_in_plan: false,
        requires_human_override_guard: true,
        requires_focus_trap_guard: false,
    },
    BrowserActionSpec {
        canonical: "fill",
        aliases: &["type", "fill_from_keychain"],
        family: BrowserActionFamily::FormInput,
        is_mutating: true,
        is_read_only_in_plan: false,
        requires_human_override_guard: true,
        requires_focus_trap_guard: false,
    },
    BrowserActionSpec {
        canonical: "select_option",
        aliases: &["upload_file", "press", "key"],
        family: BrowserActionFamily::FormInput,
        is_mutating: true,
        is_read_only_in_plan: false,
        requires_human_override_guard: true,
        requires_focus_trap_guard: false,
    },
    BrowserActionSpec {
        canonical: "form_audit",
        aliases: &["audit_form"],
        family: BrowserActionFamily::FormIntelligence,
        is_mutating: false,
        is_read_only_in_plan: true,
        requires_human_override_guard: false,
        requires_focus_trap_guard: false,
    },
    BrowserActionSpec {
        canonical: "request_field",
        aliases: &["ask_missing_field", "remember_fact", "store_form_fact"],
        family: BrowserActionFamily::FormIntelligence,
        is_mutating: false,
        is_read_only_in_plan: false,
        requires_human_override_guard: false,
        requires_focus_trap_guard: false,
    },
    BrowserActionSpec {
        canonical: "batch",
        aliases: &["multi_step"],
        family: BrowserActionFamily::Batch,
        is_mutating: true,
        is_read_only_in_plan: false,
        requires_human_override_guard: true,
        requires_focus_trap_guard: false,
    },
    BrowserActionSpec {
        canonical: "wait_for",
        aliases: &[],
        family: BrowserActionFamily::Passthrough,
        is_mutating: false,
        is_read_only_in_plan: false,
        requires_human_override_guard: false,
        requires_focus_trap_guard: false,
    },
];

/// Looks up a `browser_use` action spec by canonical name or alias (case-insensitive).
pub fn lookup_browser_action(action: &str) -> Option<&'static BrowserActionSpec> {
    let norm = action.trim().to_ascii_lowercase();
    CUA_BROWSER_ACTION_CATALOG
        .iter()
        .find(|spec| spec.canonical == norm || spec.aliases.iter().any(|&a| a == norm))
}

/// Returns `true` when a `browser_use` action mutates browser state and requires CUA claim admission.
pub fn is_browser_action_mutating(action: &str) -> bool {
    lookup_browser_action(action).is_some_and(|s| s.is_mutating)
}

/// Returns `true` when a `browser_use` action is strictly read-only and safe in `Plan` posture.
pub fn is_browser_action_read_only_in_plan(action: &str) -> bool {
    lookup_browser_action(action).is_some_and(|s| s.is_read_only_in_plan)
}

/// Returns `true` when a `browser_use` action must honor Human Override before driving Chrome CDP.
pub fn browser_action_requires_human_override(action: &str) -> bool {
    lookup_browser_action(action).is_some_and(|s| s.requires_human_override_guard)
}

/// Returns `true` when a coordinate `browser_use` pointer action must check active focus-trap containment.
pub fn browser_action_requires_focus_trap_guard(action: &str) -> bool {
    lookup_browser_action(action).is_some_and(|s| s.requires_focus_trap_guard)
}

/// Capability family for `spatial_interact` meta-actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpatialActionFamily {
    GroundPlan,
    QueryAudit,
    Execute,
    Orchestrate,
}

/// Declarative specification for one canonical `spatial_interact` meta-action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpatialActionSpec {
    pub canonical: &'static str,
    pub aliases: &'static [&'static str],
    pub family: SpatialActionFamily,
    pub is_mutating: bool,
    pub is_read_only_in_plan: bool,
}

/// Exhaustive single-source-of-truth catalog for `spatial_interact` meta-actions.
pub const CUA_SPATIAL_ACTION_CATALOG: &[SpatialActionSpec] = &[
    SpatialActionSpec {
        canonical: "ground",
        aliases: &[],
        family: SpatialActionFamily::GroundPlan,
        is_mutating: false,
        is_read_only_in_plan: true,
    },
    SpatialActionSpec {
        canonical: "plan",
        aliases: &[],
        family: SpatialActionFamily::GroundPlan,
        is_mutating: true,
        is_read_only_in_plan: true,
    },
    SpatialActionSpec {
        canonical: "query",
        aliases: &["audit", "health", "reconcile", "observe", "inspect"],
        family: SpatialActionFamily::QueryAudit,
        is_mutating: false,
        is_read_only_in_plan: true,
    },
    SpatialActionSpec {
        canonical: "execute",
        aliases: &["execute_plan", "run_plan"],
        family: SpatialActionFamily::Execute,
        is_mutating: true,
        is_read_only_in_plan: false,
    },
    SpatialActionSpec {
        canonical: "orchestrate",
        aliases: &["closed_loop"],
        family: SpatialActionFamily::Orchestrate,
        is_mutating: true,
        is_read_only_in_plan: false,
    },
];

/// Looks up a `spatial_interact` meta-action spec by canonical name or alias (case-insensitive).
pub fn lookup_spatial_action(action: &str) -> Option<&'static SpatialActionSpec> {
    let norm = action.trim().to_ascii_lowercase();
    CUA_SPATIAL_ACTION_CATALOG
        .iter()
        .find(|spec| spec.canonical == norm || spec.aliases.iter().any(|&a| a == norm))
}

/// Single-source-of-truth mutating check for `spatial_interact` (unknown actions fail closed as mutating).
pub fn is_spatial_cua_action_mutating(action: &str) -> bool {
    lookup_spatial_action(action).is_none_or(|s| s.is_mutating)
}

/// Returns `true` when a `spatial_interact` meta-action is strictly read-only in `Plan` posture.
pub fn is_spatial_action_read_only_in_plan(action: &str) -> bool {
    lookup_spatial_action(action).is_some_and(|s| s.is_read_only_in_plan)
}
