// [LAYER: CORE]
//! Core orchestration engines, RLM rollout tree builder, MoE/GRPO stratifier, DP accountant, and `TelemetryFactory`.

pub mod budget_accountant;
pub mod curriculum_stratifier;
pub mod diversity_auditor;
pub mod egress_firewall;
pub mod factory;
pub mod finetune_extractor;
pub mod harness_extractor;
pub mod local_model_evaluator;
pub mod long_horizon_stitcher;
pub mod pipeline;
pub mod reward_scorer;
pub mod rlm_tree_extractor;
pub mod scrubber_engine;
pub mod structural_extractor;
pub mod trace_compressor;
