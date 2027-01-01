// [LAYER: DOMAIN]
//! Local quantized & compact model fine-tuning target contracts (`0%` I/O, `<= 3` structs).
//! Caps curation & training recipes strictly to local-inference-feasible models:
//! `EdgeCompact3BTo9B`, `WorkstationDense14BTo32B`, `LocalCompactMoe`, up to the sub-3bpw
//! `LocalFlashTrellis265Bpw` (`DeepSeek-V4.1-Flash-1214-TrellisMX-2.65bpw-FLARE` ceiling)
//! via QAD / QLoRA / LoRA / DoRA adapters — rejecting unquantized cloud-scale targets.

use serde::{Deserialize, Serialize};

/// Canonical local model deployment classes ordered from ultra-compact nano edge to sub-3bpw Flash ceiling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LocalModelClass {
    /// 0.5B–3B ultra-compact nano edge student (<= 4 GiB unified RAM/VRAM, 1.58–2.0 bpw / Q4 QAD+LoRA).
    NanoEdge05BTo3B,
    /// 3B–9B dense local student (single consumer GPU / 16 GiB unified RAM).
    EdgeCompact3BTo9B,
    /// 14B–32B dense local workstation model (default safe local target, <= 32 GiB VRAM).
    #[default]
    WorkstationDense14BTo32B,
    /// Compact local sparse-MoE (`16B–80B` total / `2B–8B` active, 3–4 bpw QLoRA/QAD).
    LocalCompactMoe,
    /// Local sub-3bpw Flash MoE ceiling (`DeepSeek-V4.1-Flash-1214-TrellisMX-2.65bpw-FLARE`
    /// class: `2.65 bpw` Hybrid TrellisMX + 2-Wave QAD / PEFT adapter tuning only).
    LocalFlashTrellis265Bpw,
}

impl LocalModelClass {
    pub fn as_slug(self) -> &'static str {
        match self {
            Self::NanoEdge05BTo3B => "nano_edge_05b_3b",
            Self::EdgeCompact3BTo9B => "edge_compact_3b_9b",
            Self::WorkstationDense14BTo32B => "workstation_dense_14b_32b",
            Self::LocalCompactMoe => "local_compact_moe",
            Self::LocalFlashTrellis265Bpw => "local_flash_trellis_265bpw",
        }
    }

    pub fn parse_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "nano" | "nano_edge" | "nano_edge_05b_3b" | "tiny" | "bitnet" => {
                Some(Self::NanoEdge05BTo3B)
            }
            "edge_compact" | "edge_compact_3b_9b" | "edge" | "small" => {
                Some(Self::EdgeCompact3BTo9B)
            }
            "workstation_dense" | "workstation_dense_14b_32b" | "workstation" | "dense_32b" => {
                Some(Self::WorkstationDense14BTo32B)
            }
            "local_compact_moe" | "compact_moe" | "moe_local" => Some(Self::LocalCompactMoe),
            "local_flash_trellis_265bpw" | "flash_trellis" | "trellis_265bpw" | "flare" => {
                Some(Self::LocalFlashTrellis265Bpw)
            }
            _ => None,
        }
    }
}

/// Supported local quantization schemes for training/distillation targeting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum QuantizationScheme {
    /// Ternary `1.58 bpw` BitNet-style extreme edge quantization + QAD distillation.
    TernaryBitNet158Bpw,
    /// Ultra-low-bit `2.0 bpw` Hybrid Trellis quantization + QAD distillation.
    Sub3BpwTrellis20,
    /// True 4-Rate Hybrid TrellisMX `2.65 bpw` (FLARE / QAD distillation format).
    TrellisMx265Bpw,
    /// 4-bit NormalFloat (`NF4`) double-quantized QLoRA base weights.
    #[default]
    Int4Nf4Qlora,
    /// 4-bit GGUF (`Q4_K_M`) / llama.cpp local quantization target.
    GgufQ4Km,
    /// 4-bit Apple Silicon MLX quantization target.
    Mlx4Bit,
    /// 16-bit BF16 permitted ONLY for compact local dense models (`<= 14B`).
    Bf16SmallDenseOnly,
}

/// Parameter-efficient fine-tuning method enforced for local hardware feasibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AdapterMethod {
    /// Quantization-Aware Distillation + LoRA (preserves zero-floor agentic KLD at <= 3 bpw).
    QadLora,
    /// 4-bit QLoRA adapter fine-tuning.
    #[default]
    Qlora,
    /// Weight-Decomposed Low-Rank Adaptation (`DoRA`).
    Dora,
    /// Standard low-rank adapter (`LoRA`).
    Lora,
    /// Full-parameter tuning strictly capped to `<= 14B` compact local models.
    FullWeightsSmallOnly,
}

/// Explicit local model fine-tuning target specification & hardware/sequence ceilings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModelTargetSpec {
    pub class: LocalModelClass,
    pub model_label: String,
    pub max_total_params_b: f64,
    pub max_active_params_b: f64,
    pub effective_bpw: f64,
    pub quantization: QuantizationScheme,
    pub adapter_method: AdapterMethod,
    pub lora_rank: u16,
    pub max_train_tokens: usize,
    pub max_tool_steps: usize,
    pub max_recursion_depth: usize,
    pub max_episode_bytes: usize,
    pub max_vram_gib: f64,
    pub stream_inactive_experts: bool,
    pub enforce_fit_gate: bool,
    pub enable_trace_compression: bool,
}

impl Default for LocalModelTargetSpec {
    fn default() -> Self {
        Self::for_class(LocalModelClass::WorkstationDense14BTo32B)
    }
}

impl LocalModelTargetSpec {
    /// Returns a vetted, local-inference-feasible preset configuration for `class`.
    pub fn for_class(class: LocalModelClass) -> Self {
        match class {
            LocalModelClass::NanoEdge05BTo3B => Self {
                class,
                model_label: "local-nano-edge-3b-bitnet-1.58bpw".to_string(),
                max_total_params_b: 3.0,
                max_active_params_b: 3.0,
                effective_bpw: 1.58,
                quantization: QuantizationScheme::TernaryBitNet158Bpw,
                adapter_method: AdapterMethod::QadLora,
                lora_rank: 8,
                max_train_tokens: 8_192,
                max_tool_steps: 12,
                max_recursion_depth: 3,
                max_episode_bytes: 2_048,
                max_vram_gib: 4.0,
                stream_inactive_experts: false,
                enforce_fit_gate: true,
                enable_trace_compression: true,
            },
            LocalModelClass::EdgeCompact3BTo9B => Self {
                class,
                model_label: "local-edge-dense-7b-q4".to_string(),
                max_total_params_b: 9.0,
                max_active_params_b: 9.0,
                effective_bpw: 4.0,
                quantization: QuantizationScheme::Int4Nf4Qlora,
                adapter_method: AdapterMethod::Qlora,
                lora_rank: 16,
                max_train_tokens: 16_384,
                max_tool_steps: 24,
                max_recursion_depth: 4,
                max_episode_bytes: 4_096,
                max_vram_gib: 16.0,
                stream_inactive_experts: false,
                enforce_fit_gate: true,
                enable_trace_compression: true,
            },
            LocalModelClass::WorkstationDense14BTo32B => Self {
                class,
                model_label: "local-workstation-dense-32b-q4".to_string(),
                max_total_params_b: 32.0,
                max_active_params_b: 32.0,
                effective_bpw: 4.0,
                quantization: QuantizationScheme::Int4Nf4Qlora,
                adapter_method: AdapterMethod::Qlora,
                lora_rank: 32,
                max_train_tokens: 32_768,
                max_tool_steps: 36,
                max_recursion_depth: 6,
                max_episode_bytes: 8_192,
                max_vram_gib: 32.0,
                stream_inactive_experts: false,
                enforce_fit_gate: true,
                enable_trace_compression: true,
            },
            LocalModelClass::LocalCompactMoe => Self {
                class,
                model_label: "local-compact-moe-30b-a3b-q3".to_string(),
                max_total_params_b: 80.0,
                max_active_params_b: 8.0,
                effective_bpw: 3.0,
                quantization: QuantizationScheme::GgufQ4Km,
                adapter_method: AdapterMethod::QadLora,
                lora_rank: 32,
                max_train_tokens: 49_152,
                max_tool_steps: 48,
                max_recursion_depth: 8,
                max_episode_bytes: 12_288,
                max_vram_gib: 48.0,
                stream_inactive_experts: false,
                enforce_fit_gate: true,
                enable_trace_compression: true,
            },
            LocalModelClass::LocalFlashTrellis265Bpw => Self {
                class,
                model_label: "DeepSeek-V4.1-Flash-1214-TrellisMX-2.65bpw-FLARE".to_string(),
                max_total_params_b: 763.0,
                max_active_params_b: 16.0,
                effective_bpw: 2.65,
                quantization: QuantizationScheme::TrellisMx265Bpw,
                adapter_method: AdapterMethod::QadLora,
                lora_rank: 32,
                max_train_tokens: 65_536,
                max_tool_steps: 64,
                max_recursion_depth: 10,
                max_episode_bytes: 16_384,
                max_vram_gib: 96.0,
                stream_inactive_experts: true,
                enforce_fit_gate: true,
                enable_trace_compression: true,
            },
        }
    }

    /// Fail-closed validation rejecting cloud-cluster full-weight or unquantized mega-model targets.
    pub fn validate_local_ceiling(&self) -> Result<(), String> {
        if !self.max_total_params_b.is_finite()
            || !self.max_active_params_b.is_finite()
            || !self.effective_bpw.is_finite()
            || !self.max_vram_gib.is_finite()
            || self.max_total_params_b <= 0.0
            || self.max_active_params_b <= 0.0
            || self.effective_bpw <= 0.0
            || self.max_vram_gib <= 0.0
        {
            return Err("local_target_invalid_non_positive_or_non_finite_spec".to_string());
        }
        if self.max_active_params_b > self.max_total_params_b + 1e-6 {
            return Err("local_target_active_exceeds_total_params".to_string());
        }
        if self.adapter_method == AdapterMethod::FullWeightsSmallOnly
            && self.max_total_params_b > 14.0
        {
            return Err(format!(
                "full_weights_forbidden_above_14b:{:.1}B",
                self.max_total_params_b
            ));
        }
        if self.max_total_params_b > 32.0 && self.effective_bpw > 4.5 {
            return Err(format!(
                "unquantized_large_model_forbidden:{:.1}B@{:.2}bpw",
                self.max_total_params_b, self.effective_bpw
            ));
        }
        if self.max_total_params_b > 80.0
            && (self.effective_bpw > 3.0 || !self.stream_inactive_experts)
        {
            return Err(format!(
                "model_exceeds_local_compact_ceiling_requires_sub3bpw_streaming_qad:{:.1}B@{:.2}bpw",
                self.max_total_params_b, self.effective_bpw
            ));
        }
        if self.max_total_params_b > 80.0 && self.max_active_params_b > 16.0 {
            return Err(format!(
                "active_params_exceed_local_flash_ceiling:{:.1}B>16.0B",
                self.max_active_params_b
            ));
        }
        if self.max_train_tokens == 0 || self.max_tool_steps == 0 || self.max_recursion_depth == 0 {
            return Err("local_target_zero_sequence_or_step_budget".to_string());
        }
        Ok(())
    }
}

/// Per-turn local fine-tuning suitability & QAD priority verdict attached to processed telemetry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LocalFinetuneFitVerdict {
    pub target_class: LocalModelClass,
    pub model_label: String,
    pub fits_target: bool,
    pub estimated_sequence_tokens: usize,
    pub estimated_train_vram_gib: f64,
    pub qad_priority_weight: f64,
    pub recommended_packing: String,
    pub rejection_reasons: Vec<String>,
}

/// Deterministic audit receipt for active signal-preserving trace compression targeting compact/low-bit models.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TraceCompressionReceipt {
    pub applied: bool,
    pub original_bytes: usize,
    pub compressed_bytes: usize,
    pub compression_ratio: f64,
    pub steps_before: usize,
    pub steps_after: usize,
    pub duplicate_steps_folded: usize,
    pub recovery_pivots_preserved: usize,
    pub estimated_tokens_after: usize,
    pub salvaged_for_target: bool,
}
