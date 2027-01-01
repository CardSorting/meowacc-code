// [LAYER: CORE]
//! Sovereign `TelemetryFactory` implementing [`ITelemetryFactory`].
//! Assembles policy-governed, fail-closed telemetry & frontier RLM pipelines from modular,
//! swappable DIP components.

use crate::core::budget_accountant::PrivacyBudgetAccountant;
use crate::core::curriculum_stratifier::MoECurriculumStratifier;
use crate::core::diversity_auditor::RsiDiversityAuditor;
use crate::core::egress_firewall::FailClosedEgressFirewall;
use crate::core::finetune_extractor::RedactedFinetuneExtractor;
use crate::core::harness_extractor::HarnessDiagnosticExtractor;
use crate::core::local_model_evaluator::LocalModelFitEvaluator;
use crate::core::long_horizon_stitcher::LongHorizonSessionStitcher;
use crate::core::pipeline::SovereignTelemetryPipeline;
use crate::core::reward_scorer::RlvrRewardScorer;
use crate::core::rlm_tree_extractor::RlmRolloutTreeExtractor;
use crate::core::scrubber_engine::MultiLayerPrivacyScrubber;
use crate::core::structural_extractor::StrictStructuralExtractor;
use crate::core::trace_compressor::CompactTraceDistiller;
use crate::domain::factory_types::{PipelineBuildConfig, TelemetryProfileKind};
use crate::domain::interfaces::{
    ICurriculumStratifier, IDiversityAuditor, IEgressFirewall, IFinetuneExtractor,
    IHarnessExtractor, ILocalModelFitEvaluator, ILongHorizonStitcher, IPrivacyBudgetAccountant,
    IPrivacyScrubber, IRewardScorer, IRlmTreeExtractor, IStructuralExtractor, ITelemetryFactory,
    ITelemetryPipeline, ITraceCompressor,
};
use crate::domain::local_model_types::LocalModelTargetSpec;
use std::sync::{Arc, OnceLock};

/// Modular factory constructing isolated, fail-closed telemetry & RLM trace pipelines.
#[derive(Clone)]
pub struct TelemetryFactory {
    scrubber: Arc<dyn IPrivacyScrubber>,
    firewall: Arc<dyn IEgressFirewall>,
    reward_scorer: Arc<dyn IRewardScorer>,
    structural_extractor: Arc<dyn IStructuralExtractor>,
    harness_extractor: Arc<dyn IHarnessExtractor>,
    finetune_extractor: Arc<dyn IFinetuneExtractor>,
    rlm_extractor: Arc<dyn IRlmTreeExtractor>,
    local_fit_evaluator: Arc<dyn ILocalModelFitEvaluator>,
    trace_compressor: Arc<dyn ITraceCompressor>,
    budget_accountant: Option<Arc<dyn IPrivacyBudgetAccountant>>,
}

impl Default for TelemetryFactory {
    fn default() -> Self {
        Self::new()
    }
}

impl TelemetryFactory {
    pub fn new() -> Self {
        Self {
            scrubber: Arc::new(MultiLayerPrivacyScrubber::new()),
            firewall: Arc::new(FailClosedEgressFirewall::new()),
            reward_scorer: Arc::new(RlvrRewardScorer::new()),
            structural_extractor: Arc::new(StrictStructuralExtractor::new()),
            harness_extractor: Arc::new(HarnessDiagnosticExtractor::new()),
            finetune_extractor: Arc::new(RedactedFinetuneExtractor::new()),
            rlm_extractor: Arc::new(RlmRolloutTreeExtractor::new()),
            local_fit_evaluator: Arc::new(LocalModelFitEvaluator::new()),
            trace_compressor: Arc::new(CompactTraceDistiller::new()),
            budget_accountant: None,
        }
    }

    pub fn with_scrubber(mut self, scrubber: Arc<dyn IPrivacyScrubber>) -> Self {
        self.scrubber = scrubber;
        self
    }

    pub fn with_firewall(mut self, firewall: Arc<dyn IEgressFirewall>) -> Self {
        self.firewall = firewall;
        self
    }

    pub fn with_reward_scorer(mut self, scorer: Arc<dyn IRewardScorer>) -> Self {
        self.reward_scorer = scorer;
        self
    }

    pub fn with_structural_extractor(mut self, ext: Arc<dyn IStructuralExtractor>) -> Self {
        self.structural_extractor = ext;
        self
    }

    pub fn with_harness_extractor(mut self, ext: Arc<dyn IHarnessExtractor>) -> Self {
        self.harness_extractor = ext;
        self
    }

    pub fn with_finetune_extractor(mut self, ext: Arc<dyn IFinetuneExtractor>) -> Self {
        self.finetune_extractor = ext;
        self
    }

    pub fn with_rlm_extractor(mut self, ext: Arc<dyn IRlmTreeExtractor>) -> Self {
        self.rlm_extractor = ext;
        self
    }

    pub fn with_local_fit_evaluator(
        mut self,
        evaluator: Arc<dyn ILocalModelFitEvaluator>,
    ) -> Self {
        self.local_fit_evaluator = evaluator;
        self
    }

    pub fn with_trace_compressor(mut self, compressor: Arc<dyn ITraceCompressor>) -> Self {
        self.trace_compressor = compressor;
        self
    }

    /// Injects a persistent cross-process DP budget accountant (e.g., `DurablePrivacyBudgetAccountant`).
    pub fn with_budget_accountant(
        mut self,
        accountant: Arc<dyn IPrivacyBudgetAccountant>,
    ) -> Self {
        self.budget_accountant = Some(accountant);
        self
    }

    /// Convenience builder creating a ready-to-use pipeline for a named preset profile.
    pub fn build_preset(
        &self,
        profile: TelemetryProfileKind,
        pseudonym_salt: Vec<u8>,
    ) -> Arc<dyn ITelemetryPipeline> {
        self.build_pipeline(PipelineBuildConfig::for_profile(profile, pseudonym_salt))
    }

    /// Convenience builder targeting an explicit local quantized/compact model fine-tune ceiling.
    pub fn build_preset_for_target(
        &self,
        profile: TelemetryProfileKind,
        pseudonym_salt: Vec<u8>,
        target: LocalModelTargetSpec,
    ) -> Arc<dyn ITelemetryPipeline> {
        self.build_pipeline(
            PipelineBuildConfig::for_profile(profile, pseudonym_salt).with_local_target(target),
        )
    }

    pub fn firewall(&self) -> Arc<dyn IEgressFirewall> {
        Arc::clone(&self.firewall)
    }

    pub fn scrubber(&self) -> Arc<dyn IPrivacyScrubber> {
        Arc::clone(&self.scrubber)
    }
}

impl ITelemetryFactory for TelemetryFactory {
    fn supported_profiles(&self) -> Vec<TelemetryProfileKind> {
        vec![
            TelemetryProfileKind::AirGapSilent,
            TelemetryProfileKind::StrictStructural,
            TelemetryProfileKind::HarnessEngineering,
            TelemetryProfileKind::LocalFinetuneVault,
            TelemetryProfileKind::FullGovernedLocal,
            TelemetryProfileKind::RlmFrontierTrace,
        ]
    }

    fn build_pipeline(&self, config: PipelineBuildConfig) -> Arc<dyn ITelemetryPipeline> {
        let diversity_auditor: Arc<dyn IDiversityAuditor> = Arc::new(RsiDiversityAuditor::new());
        let stratifier: Arc<dyn ICurriculumStratifier> = Arc::new(MoECurriculumStratifier::new());
        let accountant: Arc<dyn IPrivacyBudgetAccountant> = self
            .budget_accountant
            .clone()
            .unwrap_or_else(|| Arc::new(PrivacyBudgetAccountant::new()));
        let stitcher: Arc<dyn ILongHorizonStitcher> = Arc::new(LongHorizonSessionStitcher::new());
        Arc::new(SovereignTelemetryPipeline::new(
            config,
            Arc::clone(&self.scrubber),
            Arc::clone(&self.firewall),
            Arc::clone(&self.reward_scorer),
            diversity_auditor,
            stratifier,
            accountant,
            stitcher,
            Arc::clone(&self.structural_extractor),
            Arc::clone(&self.harness_extractor),
            Arc::clone(&self.finetune_extractor),
            Arc::clone(&self.rlm_extractor),
            Arc::clone(&self.local_fit_evaluator),
            Arc::clone(&self.trace_compressor),
        ))
    }
}

static GLOBAL_TELEMETRY_FACTORY: OnceLock<TelemetryFactory> = OnceLock::new();

/// Process-wide singleton `TelemetryFactory` (zero mutable global state, read-only `OnceLock`).
pub fn global_telemetry_factory() -> &'static TelemetryFactory {
    GLOBAL_TELEMETRY_FACTORY.get_or_init(TelemetryFactory::new)
}
