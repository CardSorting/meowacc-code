// [LAYER: DOMAIN]
//! Local quantized/compact MoE & dense model curriculum stratification types (`<= DeepSeek-V4.1-Flash-1214-TrellisMX-2.65bpw-FLARE` or smaller; 0% I/O, <= 3 structs).
//! Prevents capability & expert routing collapse during continuous local QAD / QLoRA / GRPO post-training.

use serde::{Deserialize, Serialize};

/// Primary capability domain used for MoE expert-balance stratification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TaskDomain {
    #[default]
    SystemsCoding,
    DebuggingRepair,
    ArchitectureRefactor,
    KnowledgeSynthesis,
    MultiAgentCoordination,
    VerificationTesting,
    SecurityHardening,
    ToolRecovery,
}

impl TaskDomain {
    pub fn as_slug(self) -> &'static str {
        match self {
            Self::SystemsCoding => "systems_coding",
            Self::DebuggingRepair => "debugging_repair",
            Self::ArchitectureRefactor => "architecture_refactor",
            Self::KnowledgeSynthesis => "knowledge_synthesis",
            Self::MultiAgentCoordination => "multi_agent_coordination",
            Self::VerificationTesting => "verification_testing",
            Self::SecurityHardening => "security_hardening",
            Self::ToolRecovery => "tool_recovery",
        }
    }
}

/// Long-horizon depth/turn bucket separating single-shot prompts from deep recursive horizons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HorizonClass {
    #[default]
    Short1To3,
    Medium4To12,
    Long13To40,
    UltraLong40Plus,
}

/// Empirical difficulty bucket derived strictly from runtime retry, depth, and verification signals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DifficultyBucket {
    #[default]
    Trivial,
    Moderate,
    Hard,
    Frontier,
}

/// Complete curriculum stratum tag attached to each rollout for MoE routing balance & sampling.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CurriculumTag {
    pub domain: TaskDomain,
    pub horizon: HorizonClass,
    pub difficulty: DifficultyBucket,
}
