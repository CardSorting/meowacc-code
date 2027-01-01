// [LAYER: CORE]
//! Curated Spatial CUA Factory (`SpatialCuaFactory` / `ISpatialCuaStrategy`) organizing
//! `spatial_interact` meta-actions into 4 Strategy families driven by
//! [`crate::plumbing::cua_factory::CUA_SPATIAL_ACTION_CATALOG`].

use crate::core::cua_factory::desktop_factory::enforce_sensitive_target_check;
use crate::plumbing::cua_factory::{is_spatial_cua_action_mutating, lookup_spatial_action, validate_cua_action_coordinates, SpatialActionFamily};
use serde_json::{Map, Value};

/// Strategy contract implemented by each curated Spatial CUA capability family.
pub trait ISpatialCuaStrategy: Send + Sync {
    fn family(&self) -> SpatialActionFamily;
    fn is_mutating(&self, action: &str) -> bool {
        is_spatial_cua_action_mutating(action)
    }
    fn validate(&self, action: &str, target_act: &str, args: &Map<String, Value>) -> Result<(), String>;
}

/// Curated Factory mapping any `spatial_interact` meta-action to its typed [`ISpatialCuaStrategy`].
pub struct SpatialCuaFactory;

impl SpatialCuaFactory {
    /// Instantiates the Strategy family owning `action`.
    pub fn create(action: &str) -> Box<dyn ISpatialCuaStrategy> {
        let family = lookup_spatial_action(action)
            .map(|s| s.family)
            .unwrap_or(SpatialActionFamily::Execute);
        match family {
            SpatialActionFamily::GroundPlan => Box::new(GroundPlanStrategy),
            SpatialActionFamily::QueryAudit => Box::new(QueryAuditStrategy),
            SpatialActionFamily::Execute => Box::new(ExecuteStrategy),
            SpatialActionFamily::Orchestrate => Box::new(OrchestrateStrategy),
        }
    }

    /// Unified fail-closed spatial pre-execution validator (coordinates + sensitive-surface guard).
    pub fn validate_action(
        action: &str,
        target_act: &str,
        args: &Map<String, Value>,
    ) -> Result<Box<dyn ISpatialCuaStrategy>, String> {
        validate_cua_action_coordinates("spatial_interact", args)?;
        let strategy = Self::create(action);
        strategy.validate(action, target_act, args)?;
        Ok(strategy)
    }
}

struct GroundPlanStrategy;
impl ISpatialCuaStrategy for GroundPlanStrategy {
    fn family(&self) -> SpatialActionFamily { SpatialActionFamily::GroundPlan }
    fn validate(&self, action: &str, target_act: &str, args: &Map<String, Value>) -> Result<(), String> {
        if self.is_mutating(action) {
            enforce_sensitive_target_check(target_act, args, None)?;
        }
        Ok(())
    }
}

struct QueryAuditStrategy;
impl ISpatialCuaStrategy for QueryAuditStrategy {
    fn family(&self) -> SpatialActionFamily { SpatialActionFamily::QueryAudit }
    fn validate(&self, _action: &str, _target_act: &str, _args: &Map<String, Value>) -> Result<(), String> { Ok(()) }
}

struct ExecuteStrategy;
impl ISpatialCuaStrategy for ExecuteStrategy {
    fn family(&self) -> SpatialActionFamily { SpatialActionFamily::Execute }
    fn validate(&self, _action: &str, target_act: &str, args: &Map<String, Value>) -> Result<(), String> {
        enforce_sensitive_target_check(target_act, args, None)
    }
}

struct OrchestrateStrategy;
impl ISpatialCuaStrategy for OrchestrateStrategy {
    fn family(&self) -> SpatialActionFamily { SpatialActionFamily::Orchestrate }
    fn validate(&self, _action: &str, target_act: &str, args: &Map<String, Value>) -> Result<(), String> {
        enforce_sensitive_target_check(target_act, args, None)
    }
}
