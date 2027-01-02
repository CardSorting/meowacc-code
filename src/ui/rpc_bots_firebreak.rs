// [LAYER: UI]
//! Screened `bots.create` / `bots.update` RPC profile builder (`INV-003`) extracted to keep
//! `rpc_bots.rs` cleanly under the 800-line Fixed-Floor Architectural Sovereignty cap (`GATE-01`).

use crate::domain::types::bot_types::{BotHierarchyTier, BotProfile};
use crate::domain::types::runtime::ExecutionPosture;
use crate::plumbing::hash_and_math::now_ms;
use serde_json::Value;

/// Builds a Trojan-screened, prompt-injection-checked `BotProfile` for `bots.create` / `bots.update`.
pub(crate) fn build_screened_rpc_bot_profile(
    params: &Value,
    existing: Option<BotProfile>,
    id: String,
) -> Result<BotProfile, String> {
    let raw_name = params
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let name = raw_name
        .map(str::to_string)
        .or_else(|| existing.as_ref().map(|b| b.name.clone()))
        .ok_or_else(|| "BOT_NAME_REQUIRED: bot name cannot be empty".to_string())?;
    let role = params
        .get("role")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| existing.as_ref().map(|b| b.role.clone()))
        .unwrap_or_else(|| "Shared-computer autonomous teammate".to_string());
    let system_prompt = params
        .get("systemPrompt")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| existing.as_ref().map(|b| b.system_prompt.clone()))
        .unwrap_or_else(|| format!("You are {name}, a local teammate bot sharing this Mac."));
    if !heav3ns_shield::detect_trojan_unicode_positions(&system_prompt).is_empty() {
        return Err(
            "BOT_PROMPT_TROJAN_UNICODE_REJECTED: systemPrompt contains hidden Trojan/bidi/zero-width Unicode characters"
                .to_string(),
        );
    }
    let prag = crate::domain::interfaces::IPragmatismGuardEngine::evaluate_prompt_injection(
        crate::core::pragmatism_guard_engine::shared_pragmatism_guard().as_ref(),
        "rpc",
        &system_prompt,
    );
    if prag.verdict.is_blocked() {
        return Err(format!("{}: {}", prag.code, prag.reason));
    }
    let posture = params
        .get("posture")
        .and_then(Value::as_str)
        .and_then(ExecutionPosture::parse_label)
        .or_else(|| existing.as_ref().map(|b| b.default_posture))
        .unwrap_or(ExecutionPosture::AutoReview);
    let tier = existing
        .as_ref()
        .map(|b| b.tier)
        .unwrap_or(BotHierarchyTier::Specialist);
    Ok(BotProfile {
        id,
        name,
        role,
        system_prompt,
        tier,
        reports_to: params
            .get("reportsTo")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| existing.as_ref().and_then(|b| b.reports_to.clone())),
        hired_by: params
            .get("hiredBy")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| existing.as_ref().and_then(|b| b.hired_by.clone())),
        mission_id: params
            .get("missionId")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| existing.as_ref().and_then(|b| b.mission_id.clone())),
        avatar_symbol: params
            .get("avatarSymbol")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| existing.as_ref().map(|b| b.avatar_symbol.clone()))
            .unwrap_or_else(|| "cpu".to_string()),
        accent_hex: params
            .get("accentHex")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| existing.as_ref().map(|b| b.accent_hex.clone()))
            .unwrap_or_else(|| "#F0AD92".to_string()),
        profile_id: params
            .get("profileId")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| existing.as_ref().map(|b| b.profile_id.clone()))
            .unwrap_or_else(|| "joyzoning-architect".to_string()),
        default_posture: posture,
        model_override: params
            .get("model")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| existing.as_ref().and_then(|b| b.model_override.clone())),
        provider_override: params
            .get("provider")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| existing.as_ref().and_then(|b| b.provider_override.clone())),
        workspace_path: params
            .get("workspacePath")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| existing.as_ref().and_then(|b| b.workspace_path.clone())),
        skills: params
            .get("skills")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .or_else(|| existing.as_ref().map(|b| b.skills.clone()))
            .unwrap_or_default(),
        allow_gui_control: params
            .get("allowGuiControl")
            .and_then(Value::as_bool)
            .or_else(|| existing.as_ref().map(|b| b.allow_gui_control))
            .unwrap_or(false),
        paused: params
            .get("paused")
            .and_then(Value::as_bool)
            .or_else(|| existing.as_ref().map(|b| b.paused))
            .unwrap_or(false),
        built_in: existing.as_ref().is_some_and(|b| b.built_in),
        created_at_ms: existing.as_ref().map(|b| b.created_at_ms).unwrap_or(0),
        updated_at_ms: now_ms(),
        routines: existing.map(|b| b.routines).unwrap_or_default(),
    })
}
