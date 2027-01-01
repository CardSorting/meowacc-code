// [LAYER: INFRASTRUCTURE]
//! Thin re-export adapter over `meow-joy`'s zero-`unsafe`, timeout-bounded project discovery &
//! PID-verified port reclamation (`meow_joy::infrastructure::project_discovery`).

pub(crate) use meow_joy::infrastructure::project_discovery::{
    allocate_free_local_port, discover_workspace_targets, inspect_port_occupant,
    is_local_port_available, reclaim_port_listener, save_persisted_custom_target, CustomRunTarget,
};
