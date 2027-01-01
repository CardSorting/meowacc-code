// [LAYER: CORE]
//! Application use-case orchestrators coordinating `domain` rules and `infrastructure` via Domain traits.
//! Hard Invariant: Zero direct I/O, zero `infrastructure` imports, zero `ui` imports.

pub mod arch_engine;
pub mod pressure_engine;
pub mod refactor_healer;
pub mod spider_check;
pub mod spider_engine;
pub mod suite_sweeper;
pub mod trust_engine;
pub mod zenith_ledger;
