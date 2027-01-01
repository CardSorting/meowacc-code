// [LAYER: UI]
//! Live MCP resources (`heav3ns://*`) and reusable workflow prompt templates for headless operation.

use crate::core::tool_specs::builtin_tool_specs;
use crate::domain::interfaces::bots::IBotJobDispatcher;
use crate::plumbing::hash_and_math::lock_unpoison;
use crate::ui::mcp_progress::build_liveness_snapshot;
use crate::ui::mcp_state::McpServerState;
use crate::ui::mcp_tools::{build_status_snapshot, redact_json_secrets, truncate_utf8_bytes, McpContext, MAX_MCP_TOOL_OUTPUT_BYTES};
use serde_json::{json, Value};

/// Lists all live MCP resources exposed by `heav3ns-micro mcp`.
pub fn list_resources() -> Vec<Value> {
    vec![
        json!({ "uri": "heav3ns://status", "name": "Runtime Status", "description": "Live HEAV3NS-MICRO status, model, posture, bots, Kanban counts, firewall, liveness, and transport health.", "mimeType": "application/json" }),
        json!({ "uri": "heav3ns://activity", "name": "Live Bot Activity & Liveness", "description": "Real-time active bot workers, current phase/tool activity, recent milestones, liveness classification, and delta stateFingerprint.", "mimeType": "application/json" }),
        json!({ "uri": "heav3ns://telemetry", "name": "MCP Transport Telemetry", "description": "Lock-free NDJSON stream counters, notification counts, log level, lifecycle phase, active in-flight count, and circuit status.", "mimeType": "application/json" }),
        json!({ "uri": "heav3ns://bots", "name": "Bot Org Chart", "description": "All bots with hierarchy tiers, reportsTo, allowGuiControl, paused, and routines.", "mimeType": "application/json" }),
        json!({ "uri": "heav3ns://kanban", "name": "Kanban Board", "description": "4-column Kanban cards, resource locks, and human GUI override state.", "mimeType": "application/json" }),
        json!({ "uri": "heav3ns://blackboard", "name": "Project Blackboard", "description": "Shared contracts, blockers, doc-drift epoch, and dirty code paths.", "mimeType": "application/json" }),
        json!({ "uri": "heav3ns://tools", "name": "Built-in Tools Catalog", "description": "All registered HEAV3NS-MICRO tools (core vs on-demand, mutating).", "mimeType": "application/json" }),
    ]
}

/// Returns true if `uri` matches a known `heav3ns://*` resource exposed by this server.
pub fn is_known_resource_uri(uri: &str) -> bool {
    matches!(
        uri,
        "heav3ns://status"
            | "heav3ns://activity"
            | "heav3ns://telemetry"
            | "heav3ns://bots"
            | "heav3ns://kanban"
            | "heav3ns://blackboard"
            | "heav3ns://tools"
    )
}

/// Reads and secret-redacts a live MCP resource URI within the bounded frame output cap.
pub fn read_resource(ctx: &McpContext, state: &McpServerState, uri: &str) -> Option<Value> {
    let payload = match uri {
        "heav3ns://status" => build_status_snapshot(ctx),
        "heav3ns://activity" => {
            let liveness = build_liveness_snapshot(ctx, None, None);
            json!({
                "statusBanner": liveness["statusBanner"],
                "liveness": liveness,
                "recentActivityLog": ctx.engine.bot_dispatcher().governor().activity_log_since(0, 32),
                "governor": ctx.engine.bot_dispatcher().governor().snapshot(),
            })
        }
        "heav3ns://telemetry" => json!({
            "lifecycle": state.lifecycle.snapshot(),
            "logLevel": state.log_level().as_str(),
            "subscribedResources": state.subscriptions.snapshot(),
            "inflightCount": state.inflight.len(),
            "transport": ctx.transport_stats.snapshot()
        }),
        "heav3ns://bots" => json!({ "bots": ctx.engine.bot_roster().list_bots() }),
        "heav3ns://kanban" => {
            let ov = lock_unpoison(&ctx.overlay_state).human_override_active;
            serde_json::to_value(ctx.engine.bot_dispatcher().kanban_snapshot(None, 0, 100, ov)).unwrap_or_else(|_| json!({}))
        }
        "heav3ns://blackboard" => json!({ "blackboard": ctx.engine.blackboard().snapshot(), "locks": ctx.engine.job_queue().list_locks() }),
        "heav3ns://tools" => {
            let specs = builtin_tool_specs();
            let tools: Vec<Value> = specs.iter().map(|t| json!({ "name": t.name, "description": t.description, "isCore": t.is_core, "mutating": t.is_mutating })).collect();
            json!({ "count": tools.len(), "tools": tools })
        }
        _ => return None,
    };
    let safe = redact_json_secrets(&payload);
    let raw = serde_json::to_string_pretty(&safe).unwrap_or_default();
    let (bounded, _) = truncate_utf8_bytes(&raw, MAX_MCP_TOOL_OUTPUT_BYTES);
    Some(json!({ "contents": [{ "uri": uri, "mimeType": "application/json", "text": bounded }] }))
}

/// Lists all reusable MCP prompt templates.
pub fn list_prompts() -> Vec<Value> {
    vec![
        json!({ "name": "heav3ns_qa_smoke", "description": "Verify runtime health, bot hierarchy boundaries, Kanban state, and flight suite.", "arguments": [] }),
        json!({ "name": "heav3ns_arbiter_review", "description": "Audit Joyzoning, Repo Rot, Trust, Docs, and Hygiene via the native MEOW-JOY doctor.", "arguments": [{ "name": "focus", "description": "Optional subsystem focus", "required": false }] }),
        json!({ "name": "heav3ns_coordination_audit", "description": "Verify multi-bot delegation, lock fencing, Blackboard drift, and transport health.", "arguments": [] }),
    ]
}

/// Renders a named MCP prompt template.
pub fn get_prompt(name: &str, args: &Value) -> Option<Value> {
    match name {
        "heav3ns_qa_smoke" => Some(json!({
            "description": "Verify HEAV3NS-MICRO runtime & multi-bot coordination headlessly.",
            "messages": [{ "role": "user", "content": { "type": "text", "text": "Run heav3ns_status, heav3ns_bots_list, heav3ns_kanban_snapshot, heav3ns_firewall_status, and heav3ns_flight_test. Report any anomalies or boundary violations." } }]
        })),
        "heav3ns_arbiter_review" => {
            let focus = args.get("focus").and_then(Value::as_str).unwrap_or("entire workspace");
            Some(json!({
                "description": "Run native Arbiter / MEOW-JOY workspace audit.",
                "messages": [{ "role": "user", "content": { "type": "text", "text": format!("Run heav3ns_doctor and heav3ns_orchestration_reconcile focusing on {focus}. Summarize blocking findings, rot, doc gaps, and remediation steps.") } }]
            }))
        }
        "heav3ns_coordination_audit" => Some(json!({
            "description": "Audit multi-bot coordination, lock fencing, and MCP stream integrity.",
            "messages": [{ "role": "user", "content": { "type": "text", "text": "Read heav3ns://telemetry, heav3ns://kanban, and heav3ns://blackboard, then run heav3ns_orchestration_reconcile. Delegate remediation tasks through heav3ns_delegate and monitor them with heav3ns_wait_for_bots rather than editing files directly." } }]
        })),
        _ => None,
    }
}
