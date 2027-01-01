// [LAYER: CORE]
//! Pass 8 Adversarial Red-Team Tests:
//! - Rewind/undo (`notify_cua_rewind_drift` & `rewind_to_snapshot`) marks settled GUI claims as
//!   `ExternalDrift` + facts as `Stale` and unblocks corrected retries (zero false dedup!).
//! - `RuntimeLifecycleGate` drain flush durably persists `CuaSessionBridge` to disk before marking Drained.
//! - `switch_conversation_cache_key` resets `last_cua_bridge_epoch` & `last_bridge_epoch` to 0 so
//!   fresh conversations never miss active scope context deltas.

use crate::core::engine::AgentEngine;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::interfaces::ILifecycleGate;
use crate::domain::types::computer_use_types::UiElement;
use crate::domain::types::cua_settlement_types::{CuaActionFinality, CuaKnowledgeStatus};
use crate::domain::types::lifecycle_types::RuntimeLifecycleMode;
use crate::domain::types::runtime::AgentConfig;
use crate::plumbing::hash_and_math::{lock_unpoison, now_ms};
use serde_json::{json, Map, Value};
use std::sync::atomic::Ordering;

#[tokio::test]
async fn pass8_rewind_drift_unblocks_retry_lifecycle_drain_flushes_and_conv_switch_resets_epoch() {
    let tmp = std::env::temp_dir().join(format!("cua_pass8_rewind_{}", now_ms()));
    std::fs::create_dir_all(&tmp).unwrap();
    crate::ensure_core_runtime();
    let provider = core_runtime()
        .create_scripted_provider(Vec::new())
        .as_llm_provider();
    let engine = AgentEngine::new(tmp.clone(), AgentConfig::default(), provider);

    {
        let mut disp = lock_unpoison(&engine.tools.display_state);
        if let Some(w) = disp.windows.first_mut() {
            w.elements.clear();
            w.elements.push(UiElement {
                id: "btn-publish".into(),
                som_id: 1,
                role: "button".into(),
                label: "Publish".into(),
                value: "".into(),
                bounds: [80, 80, 120, 36],
                focused: false,
                enabled: true,
            });
        }
    }

    // 1. Click btn-publish -> settles as DeltaObserved; immediate duplicate is blocked
    let mut click = Map::new();
    click.insert("action".into(), json!("click"));
    click.insert("som_id".into(), json!(1));
    let (r1, _) = engine
        .tools
        .dispatch_computer_use_tool(&click, None)
        .await
        .expect("click 1");
    assert!(r1.get("settlementClaimId").and_then(Value::as_str).is_some());
    let (dup, _) = engine
        .tools
        .dispatch_computer_use_tool(&click, None)
        .await
        .expect("dup blocked");
    assert_eq!(dup["deduplicated"], json!(true));

    // 2. Rewind drift invalidates settled claim -> ExternalDrift, facts -> Stale, retry UNBLOCKED!
    let invalidated = engine.tools.notify_cua_rewind_drift("undo_turn:t-1");
    assert_eq!(invalidated, 1);
    {
        let snap = lock_unpoison(&engine.tools.cua_session_bridge)
            .snapshot_scope(&engine.tools.cua_scope_key());
        assert_eq!(snap.claims[0].finality, CuaActionFinality::ExternalDrift);
        assert!(snap.facts.iter().all(|f| f.status == CuaKnowledgeStatus::Stale));
        assert!(snap.finality_seal_hash.is_none());
    }
    let (retry, _) = engine
        .tools
        .dispatch_computer_use_tool(&click, None)
        .await
        .expect("retry after rewind");
    assert!(
        retry.get("deduplicated").is_none(),
        "corrected retry after Rewind MUST NOT be falsely deduplicated!"
    );

    // 3. Conversation switch resets last_cua_bridge_epoch & last_bridge_epoch to 0
    engine.last_cua_bridge_epoch.store(42, Ordering::Relaxed);
    engine.last_bridge_epoch.store(19, Ordering::Relaxed);
    let _ = engine.switch_conversation_cache_key(None);
    assert_eq!(engine.last_cua_bridge_epoch.load(Ordering::Relaxed), 0);
    assert_eq!(engine.last_bridge_epoch.load(Ordering::Relaxed), 0);

    // 4. LifecycleGate transition to Draining flushes CuaSessionBridge cleanly to JSONB on disk!
    let rec = engine
        .lifecycle_gate()
        .transition(RuntimeLifecycleMode::Draining, "test", "graceful_drain", None, None)
        .expect("drain flush must succeed including CuaSessionBridge persistence");
    assert!(rec.flush_ok);
    let store = core_runtime().open_cua_session_persistence(&tmp, None);
    assert!(
        store.load_scopes().contains_key("workspace:global"),
        "Draining lifecycle flush must have persisted workspace:global CUA scope to disk"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}
