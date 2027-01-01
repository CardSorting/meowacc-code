// [LAYER: UI]
//! Operator-facing privacy attestation, RLVR reward, MoE balance, and RSI health dossier formatter.

use crate::domain::factory_types::ProcessedTurnTelemetry;
use crate::domain::grpo_types::MoEBalanceReport;
use crate::domain::lineage_types::DiversityReport;

/// Formats a concise operator summary covering privacy, RLVR, RSI diversity, and MoE routing health.
pub fn format_telemetry_health_summary(
    bundle: &ProcessedTurnTelemetry,
    diversity: &DiversityReport,
    moe: &MoEBalanceReport,
) -> String {
    let att_pass = bundle.attestations.iter().filter(|a| a.passed).count();
    let att_total = bundle.attestations.len();
    let status = if bundle.dropped_by_policy {
        "DROPPED_BY_POLICY"
    } else if bundle.quarantined {
        "QUARANTINED_FAIL_CLOSED"
    } else {
        "ATTESTED_OK"
    };
    format!(
        "profile={} tier={} status={} attestations={}/{} dp_eps={:.2}/{:.2} rlvr={}({:.3}) domain={} target={} fit={} qad_w={:.3} comp_x={:.2} clean={} dup={:.3} synth={:.3} collapse={} moe_max={:.3} moe_h={:.3} moe_risk={}",
        bundle.profile.as_slug(),
        bundle.effective_tier.as_slug(),
        status,
        att_pass,
        att_total,
        bundle.budget_status.consumed_epsilon,
        bundle.budget_status.max_epoch_epsilon,
        bundle.reward.verification_tier.as_slug(),
        bundle.reward.composite_reward,
        bundle.curriculum.domain.as_slug(),
        bundle.local_fit.target_class.as_slug(),
        bundle.local_fit.fits_target,
        bundle.local_fit.qad_priority_weight,
        bundle.compression.compression_ratio.max(1.0),
        bundle.contamination.clean,
        diversity.duplicate_rate,
        diversity.synthetic_ratio,
        diversity.collapse_risk_detected,
        moe.max_domain_share,
        moe.normalized_domain_entropy,
        moe.routing_collapse_risk,
    )
}
