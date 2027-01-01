// [LAYER: CORE]
//! Curated Browser CUA Factory (`BrowserCuaFactory`) unifying `browser_use` strategies,
//! mutation classification, and focus-trap guard metadata inside `src/core/cua_factory/`
//! driven by [`crate::plumbing::cua_factory::CUA_BROWSER_ACTION_CATALOG`].

pub use crate::core::cua_operation_factory::{CuaOperationContext, CuaOperationFactory, ICuaOperation};
use crate::plumbing::cua_factory::{browser_action_requires_focus_trap_guard, is_browser_action_mutating};
use serde_json::{Map, Value};

/// Curated Factory for live Chrome CDP + Tier-2 macOS browser automation (`browser_use`).
pub struct BrowserCuaFactory;

impl BrowserCuaFactory {
    /// Creates the exact single-responsibility Strategy object for any `browser_use` action.
    pub fn create(args: &Map<String, Value>) -> Box<dyn ICuaOperation> {
        CuaOperationFactory::create(args)
    }

    /// Returns `true` when this browser invocation mutates page state and requires `CuaClaimGuard` admission.
    pub fn requires_mutation_guard(act: &str, args: &Map<String, Value>) -> bool {
        if matches!(act, "batch" | "multi_step") {
            let Some(steps) = args.get("steps").and_then(Value::as_array) else {
                return true;
            };
            return steps.is_empty()
                || steps.iter().any(|s| {
                    let sub = s
                        .get("action")
                        .and_then(Value::as_str)
                        .unwrap_or("click")
                        .trim()
                        .to_ascii_lowercase();
                    is_browser_action_mutating(&sub)
                });
        }
        is_browser_action_mutating(act)
    }

    /// Returns `true` when a coordinate pointer action must enforce active focus-trap containment.
    pub fn requires_focus_trap_guard(act: &str) -> bool {
        browser_action_requires_focus_trap_guard(act)
    }
}
