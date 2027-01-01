// [LAYER: UI]
//! Live-Service Resilience Control Plane JSON-RPC dispatcher (`CapabilityLane::Control`),
//! exposing 20 `HEAV3NS-OVER` ADR-0022/0023 adapters (`resilience.overview`, `equilibrium.*`,
//! `lifecycle.*`, `obs.*`, `liveness.*`, `budget.*`, `guard.*`, `journal.*`, `bus.stats`,
//! `egress.status`) over stdio JSON-RPC.

use crate::core::capability_adapter::CapabilityIsolationAdapter;
use crate::core::engine::AgentEngine;
use crate::domain::interfaces::{
    IActionBudgetGuard, IEquilibriumController, ILifecycleGate, IObservabilityHub, ISessionEventBus,
};
use crate::domain::types::capability_lane::CapabilityLane;
use crate::domain::types::lifecycle_types::RuntimeLifecycleMode;
use crate::domain::types::observability_types::ObsSeverity;
use crate::domain::types::storage_dr_types::DrSnapshotTier;
use crate::plumbing::egress_guard::is_local_only_egress_locked;
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use crate::plumbing::sequence_guard::ActionFrameEnvelope;
use crate::ui::rpc_lanes::emit_lane_rejection;
use crate::ui::worker_handlers::emit_jsonl_line;
use serde_json::{json, Value};
use std::io;
use std::sync::{Arc, Mutex};

/// Pure helper evaluating a resilience control-plane method against `AgentEngine`.
pub fn evaluate_resilience_rpc(
    method: &str,
    params: &Value,
    engine: &AgentEngine,
) -> Result<Value, String> {
    match method {
        "resilience.overview" => Ok(engine.resilience_overview_json()),
        "equilibrium.status" => Ok(json!(engine.equilibrium().snapshot())),
        "equilibrium.reset" => {
            engine.equilibrium().reset();
            Ok(json!({ "reset": true, "equilibrium": engine.equilibrium().snapshot() }))
        }
        "lifecycle.status" => Ok(json!(engine.lifecycle_gate().snapshot())),
        "lifecycle.transition" => {
            let target_raw = params["mode"]
                .as_str()
                .or_else(|| params["target"].as_str())
                .ok_or_else(|| {
                    "Missing 'mode' (active|announcing|draining|maintenance|canary)".to_string()
                })?;
            let target = RuntimeLifecycleMode::parse_label(target_raw)
                .ok_or_else(|| format!("Invalid lifecycle mode '{target_raw}'"))?;
            let actor = params["actor"].as_str().unwrap_or("operator");
            let reason = params["reason"].as_str().unwrap_or("rpc_transition");
            let allowlist = params["canaryAllowlist"].as_array().map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            });
            let drain_ms = params["drainTimeoutMs"].as_u64();
            let rec = engine
                .lifecycle_gate()
                .transition(target, actor, reason, allowlist, drain_ms)?;
            Ok(json!({ "transition": rec, "lifecycle": engine.lifecycle_gate().snapshot() }))
        }
        "obs.summary" => Ok(json!(engine.observability().summary())),
        "obs.recent" => {
            let sev = params["severity"].as_str().and_then(ObsSeverity::parse_label);
            let sub = params["subsystem"].as_str();
            let limit = params["limit"].as_u64().unwrap_or(50) as usize;
            let events = engine.observability().recent(sev, sub, limit);
            Ok(json!({ "events": events, "summary": engine.observability().summary() }))
        }
        "obs.clear" => {
            engine.observability().clear();
            Ok(json!({ "cleared": true, "summary": engine.observability().summary() }))
        }
        "liveness.status" => Ok(json!(engine.liveness_stats())),
        "liveness.reset" => {
            lock_unpoison(engine.liveness_guard()).reset();
            Ok(json!({ "reset": true, "liveness": engine.liveness_stats() }))
        }
        "budget.status" => Ok(json!(engine.action_budget().snapshot())),
        "budget.check" => {
            let scope = params["scope"].as_str().unwrap_or("global");
            let destructive = params["destructive"].as_bool().unwrap_or(false);
            let now_secs = params["nowSecs"].as_u64().unwrap_or_else(|| now_ms() / 1_000);
            let verdict = engine
                .action_budget()
                .check_and_consume(scope, destructive, now_secs);
            Ok(json!({ "verdict": verdict, "budget": engine.action_budget().snapshot() }))
        }
        "budget.tx" => {
            let tx_id = params["txId"]
                .as_str()
                .ok_or_else(|| "Missing 'txId'".to_string())?;
            let payload_hash = params["payloadHash"].as_str().unwrap_or("");
            let outcome = engine
                .action_budget()
                .record_idempotent_tx(tx_id, payload_hash);
            Ok(json!({ "outcome": outcome, "budget": engine.action_budget().snapshot() }))
        }
        "budget.trip" => {
            let tripped = params["tripped"].as_bool().unwrap_or(true);
            let reason = params["reason"].as_str().unwrap_or("operator_trip");
            engine.action_budget().set_circuit_tripped(tripped, reason);
            Ok(json!({ "tripped": tripped, "budget": engine.action_budget().snapshot() }))
        }
        "budget.reset" => {
            engine.action_budget().reset();
            Ok(json!({ "reset": true, "budget": engine.action_budget().snapshot() }))
        }
        "guard.stats" => Ok(json!(engine.action_guard_stats())),
        "guard.validate" => {
            let frame: ActionFrameEnvelope = serde_json::from_value(params.clone())
                .map_err(|e| format!("Invalid ActionFrameEnvelope: {e}"))?;
            let verdict = engine.validate_action_frame(&frame);
            Ok(json!({ "verdict": verdict, "stats": engine.action_guard_stats() }))
        }
        "guard.reset" => {
            lock_unpoison(engine.action_sequence_guard()).reset();
            Ok(json!({ "reset": true, "stats": engine.action_guard_stats() }))
        }
        "journal.audit" => {
            let report = engine.action_journal().audit()?;
            Ok(json!(report))
        }
        "journal.flush" => {
            let flushed = engine.action_journal().flush_sync()?;
            Ok(json!({ "flushedFrames": flushed, "highestSeq": engine.action_journal().highest_seq() }))
        }
        "journal.recovery" => Ok(json!(engine.action_journal().recovery_report())),
        "journal.replay" => {
            let stream = params["streamId"].as_str().unwrap_or("lifecycle");
            let events = engine.action_journal().replay_stream(stream);
            Ok(json!({ "streamId": stream, "events": events }))
        }
        "dr.snapshot" => {
            let source = params["sourcePath"]
                .as_str()
                .or_else(|| params["source"].as_str())
                .ok_or_else(|| "Missing 'sourcePath'".to_string())?;
            let tier = params["tier"]
                .as_str()
                .and_then(DrSnapshotTier::parse_label)
                .unwrap_or(DrSnapshotTier::Manual);
            let reason = params["reason"].as_str().unwrap_or("rpc_snapshot");
            let rec = engine.storage_dr().create_snapshot(source, tier, reason)?;
            Ok(json!({ "snapshot": rec, "posture": engine.storage_dr().containment_posture() }))
        }
        "dr.list" => Ok(json!({ "snapshots": engine.storage_dr().list_snapshots()? })),
        "dr.scrub" => Ok(json!(engine.storage_dr().scrub_storage()?)),
        "dr.recover" => {
            let key = params["snapshotKey"]
                .as_str()
                .ok_or_else(|| "Missing 'snapshotKey'".to_string())?;
            let rec = engine.storage_dr().recover_from_snapshot(key)?;
            Ok(json!({ "recovered": rec }))
        }
        "dr.posture" => Ok(json!(engine.storage_dr().containment_posture())),
        "dr.containment" => {
            let safe = params["safeMode"].as_bool().unwrap_or(false);
            let no_comp = params["disableCompression"].as_bool().unwrap_or(false);
            let no_shard = params["disableSharding"].as_bool().unwrap_or(false);
            let posture = engine
                .storage_dr()
                .set_containment_overrides(safe, no_comp, no_shard);
            Ok(json!(posture))
        }
        "bus.stats" => Ok(json!(engine.session_bus().snapshot())),
        "egress.status" => Ok(json!({ "airGapLocalOnly": is_local_only_egress_locked() })),
        "vault.status" => {
            let vault = crate::domain::interfaces::runtime_port::core_runtime().secret_vault();
            Ok(json!({
                "backend": vault.backend_name(),
                "serviceName": "com.heav3ns.micro.secrets",
                "sentinelPrefix": "keychain:",
            }))
        }
        "vault.set" => {
            let account = params["account"]
                .as_str()
                .map(str::trim)
                .ok_or_else(|| "Missing 'account'".to_string())?;
            validate_vault_account(account)?;
            let secret = params["secret"]
                .as_str()
                .ok_or_else(|| "Missing 'secret'".to_string())?;
            if secret.trim().is_empty() {
                return Err("VAULT_SECRET_EMPTY: secret must be non-empty".to_string());
            }
            let vault = crate::domain::interfaces::runtime_port::core_runtime().secret_vault();
            vault.store_secret(account, secret)?;
            Ok(json!({
                "stored": true,
                "account": account,
                "sentinel": format!("keychain:{account}"),
                "backend": vault.backend_name(),
            }))
        }
        "vault.delete" => {
            let account = params["account"]
                .as_str()
                .map(str::trim)
                .ok_or_else(|| "Missing 'account'".to_string())?;
            validate_vault_account(account)?;
            let vault = crate::domain::interfaces::runtime_port::core_runtime().secret_vault();
            let deleted = vault.delete_secret(account)?;
            Ok(json!({
                "deleted": deleted,
                "account": account,
                "backend": vault.backend_name(),
            }))
        }
        "vault.migrate_config" => {
            let vault = crate::domain::interfaces::runtime_port::core_runtime().secret_vault();
            let cfg_path = params["configPath"]
                .as_str()
                .map(std::path::PathBuf::from)
                .unwrap_or_else(crate::ui::cli_presenter::Heav3nsUserConfig::config_path);
            let mut cfg = crate::ui::cli_presenter::Heav3nsUserConfig::load_from_path(&cfg_path)
                .unwrap_or_default();
            let migrated = migrate_config_keys_to_vault(&mut cfg, vault.as_ref())?;
            if !migrated.is_empty() {
                cfg.save_to_path(&cfg_path)
                    .map_err(|e| format!("Failed to persist migrated config: {e}"))?;
            }
            Ok(json!({
                "migrated": migrated,
                "count": migrated.len(),
                "backend": vault.backend_name(),
            }))
        }
        other => Err(format!("Unsupported resilience RPC method '{other}'")),
    }
}

fn validate_vault_account(account: &str) -> Result<(), String> {
    if account.is_empty() || account.len() > 128 {
        return Err("VAULT_ACCOUNT_INVALID: account must be 1..=128 characters".to_string());
    }
    if !account
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b':'))
    {
        return Err(
            "VAULT_ACCOUNT_INVALID: account may only contain ASCII [a-zA-Z0-9._:-]".to_string(),
        );
    }
    Ok(())
}

/// Migrates any plaintext API keys in `cfg.provider_keys` into `vault`, replacing each entry
/// with a `"keychain:<provider>"` sentinel and returning the list of migrated provider keys.
pub fn migrate_config_keys_to_vault(
    cfg: &mut crate::ui::cli_presenter::Heav3nsUserConfig,
    vault: &dyn crate::domain::interfaces::ISecretVault,
) -> Result<Vec<String>, String> {
    let mut migrated = Vec::new();
    let keys: Vec<(String, String)> = cfg
        .provider_keys
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    for (provider, raw_val) in keys {
        let trimmed = raw_val.trim();
        if trimmed.is_empty() || trimmed.starts_with("keychain:") {
            continue;
        }
        validate_vault_account(&provider)?;
        vault.store_secret(&provider, trimmed)?;
        cfg.provider_keys
            .insert(provider.clone(), format!("keychain:{provider}"));
        migrated.push(provider);
    }
    Ok(migrated)
}

/// Dispatches a resilience control-plane JSON-RPC call on `CapabilityLane::Control`.
pub fn dispatch_resilience_rpc(
    method: &str,
    params: &Value,
    req_id: &str,
    engine: &Arc<AgentEngine>,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
    capability_adapter: &Arc<CapabilityIsolationAdapter>,
) {
    let _permit = match capability_adapter.try_acquire(CapabilityLane::Control) {
        Ok(p) => p,
        Err(err) => {
            emit_lane_rejection(stdout_lock, req_id, &err);
            return;
        }
    };
    match evaluate_resilience_rpc(method, params, engine.as_ref()) {
        Ok(result) => emit_jsonl_line(
            stdout_lock,
            &json!({ "v": 1, "kind": "response", "id": req_id, "result": result }),
        ),
        Err(err) => emit_jsonl_line(
            stdout_lock,
            &json!({ "v": 1, "kind": "response", "id": req_id, "error": { "code": -32602, "message": err } }),
        ),
    }
}

/// RAII live RPC guard holding any Class C Equilibrium permit and metering Class A RPC
/// latency back into `EquilibriumController` on drop.
pub struct RpcResilienceGuard {
    equilibrium: Arc<crate::core::equilibrium_controller::EquilibriumController>,
    class_a_started: Option<std::time::Instant>,
    _class_c_permit: Option<crate::core::equilibrium_controller::EquilibriumClassCPermit>,
}

impl Drop for RpcResilienceGuard {
    fn drop(&mut self) {
        if let Some(started) = self.class_a_started {
            let us = started.elapsed().as_micros().min(u64::MAX as u128) as u64;
            self.equilibrium.record_class_a_latency_us(us);
        }
    }
}

/// Enforces `RuntimeLifecycleGate` admission and `EquilibriumController` load shedding on
/// incoming JSON-RPC methods. Returns `Err((rpc_error_code, reason))` when deferred or shed.
pub fn check_rpc_admission(
    method: &str,
    engine: &AgentEngine,
) -> Result<RpcResilienceGuard, (i32, String)> {
    let eq = engine.equilibrium();
    let class = eq.classify_method(method);
    let verdict = engine.lifecycle_gate().check_admission("rpc", class);
    if !verdict.allowed {
        return Err((-32054, verdict.reason));
    }
    match class {
        crate::domain::types::equilibrium_types::WorkloadClass::ClassACritical => {
            eq.admit_class_a();
            Ok(RpcResilienceGuard {
                equilibrium: eq,
                class_a_started: Some(std::time::Instant::now()),
                _class_c_permit: None,
            })
        }
        crate::domain::types::equilibrium_types::WorkloadClass::ClassBNonCritical => {
            eq.admit_class_b();
            Ok(RpcResilienceGuard {
                equilibrium: eq,
                class_a_started: None,
                _class_c_permit: None,
            })
        }
        crate::domain::types::equilibrium_types::WorkloadClass::ClassCBackground => {
            let permit = eq.try_acquire_class_c().map_err(|reason| (-32053, reason))?;
            Ok(RpcResilienceGuard {
                equilibrium: eq,
                class_a_started: None,
                _class_c_permit: Some(permit),
            })
        }
    }
}
