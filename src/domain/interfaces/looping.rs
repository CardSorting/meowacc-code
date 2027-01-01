// [LAYER: DOMAIN]
//! Contractual sovereignty interfaces for the GEN-3 Looping Engineer persistent store (`SPI-107`).

use crate::domain::types::looping_kb_types::EngineeringKnowledgeBase;
use crate::domain::types::looping_record_types::WorkstreamRecord;

/// Persistent storage contract for Looping Engineer workstreams, append-only cycle histories,
/// and the Self-Evolution Engineering Knowledge Base.
pub trait ILoopingEngineerStore: Send + Sync {
    fn save_workstream(&self, workstream: &WorkstreamRecord) -> Result<(), String>;
    fn load_workstream(&self, id: &str) -> Result<Option<WorkstreamRecord>, String>;
    fn list_workstreams(&self) -> Result<Vec<WorkstreamRecord>, String>;
    fn save_knowledge_base(&self, kb: &EngineeringKnowledgeBase) -> Result<(), String>;
    fn load_knowledge_base(&self) -> Result<EngineeringKnowledgeBase, String>;
    fn verify_integrity(&self) -> serde_json::Value;
}

/// Contractual sovereignty marker for the concrete `FileLoopingEngineerStore` adapter (`SPI-107`).
pub trait ILoopingEngineerStoreAdapter: ILoopingEngineerStore {}
