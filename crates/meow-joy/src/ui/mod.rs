// [LAYER: UI]
//! Presentation layer: CLI argument schema and multi-format report renderers.
//! Hard Invariant: Zero imports from `infrastructure`.

pub mod arch_formatters;
#[cfg(feature = "cli")]
pub mod cli_args;
pub mod doctor_cli;
pub mod formatters;
#[cfg(feature = "cli")]
pub mod pressure_cli;
pub mod pressure_formatters;
pub mod pressure_protocol;
#[cfg(feature = "cli")]
pub mod trust_cli;
pub mod trust_formatters;
#[cfg(feature = "cli")]
pub mod visual_cli;
