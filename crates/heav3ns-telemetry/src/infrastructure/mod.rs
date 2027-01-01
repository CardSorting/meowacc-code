// [LAYER: INFRASTRUCTURE]
//! Durable local telemetry & RLM vault storage, tamper-evident audit chain, Right-to-Erasure,
//! GRPO split exporter, PRM step exporter, and cryptographic human export gate.

pub(crate) mod audit_chain;
pub mod durable_budget_store;
pub mod export_gate;
pub(crate) mod export_verifier;
pub mod grpo_export;
pub mod horizon_export;
pub mod local_vault_store;
pub mod prm_export;
pub mod storage_async_runtime;
pub(crate) mod storage_batch_codec;
pub mod storage_batch_writer;
pub mod storage_sweeper;
pub(crate) mod storage_sweeper_ops;
pub(crate) mod vault_io;
pub(crate) mod vault_segments;
pub(crate) mod vault_streaming;
