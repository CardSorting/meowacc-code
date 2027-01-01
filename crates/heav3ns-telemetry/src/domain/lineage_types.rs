// [LAYER: DOMAIN]
//! RSI anti-feedback-loop-collapse provenance, trajectory diversity, and contamination guards (0% I/O).

use serde::{Deserialize, Serialize};

/// Provenance class distinguishing human-grounded signal from synthetic/self-play generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LineageOrigin {
    /// Authored or explicitly verified/accepted by a human developer.
    HumanVerified,
    /// Human-prompted interactive session with human review/approvals.
    #[default]
    HumanGuided,
    /// Autonomous multi-round agent execution without intermediate human edits.
    AutonomousAgent,
    /// Synthetic self-play, automated benchmark, or model-generated prompt loop.
    SyntheticSelfPlay,
}

impl LineageOrigin {
    pub fn is_synthetic_or_autonomous(self) -> bool {
        matches!(self, Self::AutonomousAgent | Self::SyntheticSelfPlay)
    }

    pub fn as_slug(self) -> &'static str {
        match self {
            Self::HumanVerified => "human_verified",
            Self::HumanGuided => "human_guided",
            Self::AutonomousAgent => "autonomous_agent",
            Self::SyntheticSelfPlay => "synthetic_self_play",
        }
    }
}

/// Contamination & authenticity screening verdict for finetuning and ranking hygiene.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContaminationVerdict {
    pub clean: bool,
    pub is_benchmark_eval_fixture: bool,
    pub is_placeholder_or_mock: bool,
    pub is_loopback_physics_violation: bool,
    pub reasons: Vec<String>,
}

/// Cohort-level anti-feedback-loop-collapse audit report over a stream or dataset batch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DiversityReport {
    pub total_episodes: usize,
    pub unique_trajectories: usize,
    pub near_duplicate_count: usize,
    pub duplicate_rate: f64,
    pub mean_sequence_entropy: f64,
    pub synthetic_ratio: f64,
    pub max_synthetic_ceiling: f64,
    pub collapse_risk_detected: bool,
    pub warnings: Vec<String>,
}
