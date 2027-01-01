// [LAYER: DOMAIN]
//! Contractual sovereignty interfaces for the persistent GEN-3 Executive Directive Registry
//! (`ExecutiveOrder`, `Commission`, `ExecutiveDeliberation`, `ExecutiveMandate`,
//! `OperationalPlan`, `ExecutiveAssessment`, and hash-chained audit ledger — `SPI-107`).

use crate::domain::types::executive_registry_types::ExecutiveDirectiveSnapshot;

/// Persistent storage contract for the Executive Authority governance registry.
pub trait IExecutiveDirectiveStore: Send + Sync {
    /// Loads the persisted snapshot; returns `(snapshot, quarantined_corrupt_file)`.
    fn load_snapshot(&self) -> (ExecutiveDirectiveSnapshot, bool);
    fn save_snapshot(&self, snapshot: &ExecutiveDirectiveSnapshot) -> Result<(), String>;
    fn save_directives_markdown(&self, _markdown: &str) -> Result<(), String> {
        Ok(())
    }
    /// Verifies on-disk readability, size bounds, non-symlink safety, and corrupt-file absence.
    fn verify_store_integrity(&self) -> serde_json::Value {
        serde_json::json!({ "healthy": true })
    }
}

/// Contractual sovereignty marker for the concrete `FileExecutiveDirectiveStore` adapter.
pub trait IFileExecutiveDirectiveStore: IExecutiveDirectiveStore {}
