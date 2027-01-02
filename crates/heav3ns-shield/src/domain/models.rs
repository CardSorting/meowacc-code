// [LAYER: DOMAIN]
//! Acyclic domain model re-export facade (0% I/O, 0 structs).

pub use crate::domain::baseline_models::{ShieldBaseline, ShieldScanReport, ShieldScorecard};
pub use crate::domain::core_enums::{
    Confidence, Pillar, SHIELD_SCHEMA_VERSION, ScanProfile, Severity,
};
pub use crate::domain::drift_models::{BaselineDriftReport, NonRegressionDriftFinding};
pub use crate::domain::scan_models::{Finding, PillarScore, ScanOptions};
