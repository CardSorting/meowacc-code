// [LAYER: CORE]
//! Exhaustive Zero-Regression Contract Test Suite for the Curated CUA Factory (`src/core/cua_factory/`).
//!
//! Eliminates the 1-50 cascading CUA regression class by mathematically asserting cross-layer
//! alignment across ALL 3 CUA modalities (`computer_use`, `browser_use`, `spatial_interact`):
//! 1. `plumbing::cua_factory::CUA_DESKTOP_ACTION_CATALOG` (zero duplicates, canonical lookup)
//! 2. `plumbing::computer_safety::{is_computer_use_action_mutating, is_spatial_action_mutating}`
//! 3. `domain::cua_capability_gate::CuaCapabilityGate::classify_risk`
//! 4. `core::cua_factory::{DesktopCuaFactory, BrowserCuaFactory, SpatialCuaFactory}`
//! 5. `core::cua_unified_orchestrator` / `CuaSessionBridge` canonical payload deduplication
//! 6. Fail-closed validation of `draw_strokes`, `execute_batch`, modifiers, and spatial coordinates.

use crate::core::cua_factory::{BrowserCuaFactory, DesktopCuaFactory, SpatialCuaFactory};
use crate::core::engine::AgentEngine;
use crate::domain::cua_capability_gate::{CuaCapabilityGate, CuaRiskClass};
use crate::domain::types::cua_form_types::CuaOperationKind;
use crate::plumbing::computer_safety::{is_computer_use_action_mutating, is_spatial_action_mutating};
use crate::plumbing::cua_factory::{extract_canonical_cua_payload, is_browser_action_mutating, lookup_browser_action, lookup_cua_action, lookup_spatial_action, validate_cua_action_coordinates, CuaActionFamily, CuaActionRiskTier, SpatialActionFamily, CUA_BROWSER_ACTION_CATALOG, CUA_DESKTOP_ACTION_CATALOG, CUA_SPATIAL_ACTION_CATALOG, MAX_CUA_BATCH_STEPS};
use serde_json::{json, Map, Value};
use std::collections::HashSet;

fn map_of(v: Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

fn risk_tier_to_class(t: CuaActionRiskTier) -> CuaRiskClass {
    match t {
        CuaActionRiskTier::R0 => CuaRiskClass::R0,
        CuaActionRiskTier::R1 => CuaRiskClass::R1,
        CuaActionRiskTier::R2 => CuaRiskClass::R2,
        CuaActionRiskTier::R3 => CuaRiskClass::R3,
        CuaActionRiskTier::R4 => CuaRiskClass::R4,
    }
}

#[test]
fn desktop_cua_catalog_has_zero_duplicates_and_100pct_cross_layer_alignment() {
    let mut seen = HashSet::new();
    for spec in CUA_DESKTOP_ACTION_CATALOG {
        let mut names = vec![spec.canonical];
        names.extend_from_slice(spec.aliases);
        for name in names {
            assert!(
                seen.insert(name),
                "Duplicate action/alias '{name}' in CUA_DESKTOP_ACTION_CATALOG!"
            );
            let resolved = lookup_cua_action(name).expect("catalog must resolve every name");
            assert_eq!(resolved.canonical, spec.canonical);

            assert_eq!(
                is_computer_use_action_mutating(name),
                spec.is_mutating,
                "mutating drift on '{name}'"
            );
            assert_eq!(
                CuaCapabilityGate::classify_risk(name),
                risk_tier_to_class(spec.risk_tier),
                "risk tier drift on '{name}'"
            );
            let strat = DesktopCuaFactory::create(name);
            assert_eq!(strat.family(), spec.family, "factory family drift on '{name}'");
            assert_eq!(
                strat.routes_to_native_bridge(name),
                spec.routes_to_native_bridge,
                "bridge routing drift on '{name}'"
            );
        }
    }
    assert!(seen.len() >= 70, "expected full curated Desktop CUA catalog coverage, got {}", seen.len());
    // Unknown actions fail closed to R4 & mutating
    assert_eq!(CuaCapabilityGate::classify_risk("unknown_future_action"), CuaRiskClass::R4);
    assert!(is_computer_use_action_mutating("unknown_future_action"));
}

#[test]
fn browser_and_spatial_catalogs_have_zero_duplicates_and_100pct_factory_alignment() {
    let mut seen_browser = HashSet::new();
    for spec in CUA_BROWSER_ACTION_CATALOG {
        let mut names = vec![spec.canonical];
        names.extend_from_slice(spec.aliases);
        for name in names {
            assert!(seen_browser.insert(name), "Duplicate browser action '{name}'");
            let resolved = lookup_browser_action(name).expect("browser catalog lookup");
            assert_eq!(resolved.canonical, spec.canonical);
            assert_eq!(is_browser_action_mutating(name), spec.is_mutating);
            assert_eq!(
                BrowserCuaFactory::requires_focus_trap_guard(name),
                spec.requires_focus_trap_guard
            );
            let _ = BrowserCuaFactory::create(&map_of(json!({ "action": name })));
        }
    }
    assert_eq!(BrowserCuaFactory::create(&map_of(json!({ "action": "a11y_tree" }))).kind(), CuaOperationKind::Observe);
    assert_eq!(BrowserCuaFactory::create(&map_of(json!({ "action": "batch" }))).kind(), CuaOperationKind::Batch);
    assert_eq!(BrowserCuaFactory::create(&map_of(json!({ "action": "upload_file" }))).kind(), CuaOperationKind::UploadFile);
    assert_eq!(BrowserCuaFactory::create(&map_of(json!({ "action": "screenshot" }))).kind(), CuaOperationKind::Screenshot);
    // Read-only browser batch skips mutation guard; mutating batch enables it
    let ro_batch = map_of(json!({ "steps": [{ "action": "snapshot" }, { "action": "screenshot" }] }));
    assert!(!BrowserCuaFactory::requires_mutation_guard("batch", &ro_batch));
    let rw_batch = map_of(json!({ "steps": [{ "action": "snapshot" }, { "action": "click", "x": 10, "y": 20 }] }));
    assert!(BrowserCuaFactory::requires_mutation_guard("batch", &rw_batch));

    let mut seen_spatial = HashSet::new();
    for spec in CUA_SPATIAL_ACTION_CATALOG {
        let mut names = vec![spec.canonical];
        names.extend_from_slice(spec.aliases);
        for name in names {
            assert!(seen_spatial.insert(name), "Duplicate spatial action '{name}'");
            assert_eq!(lookup_spatial_action(name).expect("spatial lookup").canonical, spec.canonical);
            assert_eq!(is_spatial_action_mutating(name), spec.is_mutating);
            assert_eq!(SpatialCuaFactory::create(name).family(), spec.family);
        }
    }
    assert_eq!(SpatialCuaFactory::create("ground").family(), SpatialActionFamily::GroundPlan);
    assert!(SpatialCuaFactory::validate_action("execute", "type", &map_of(json!({ "app": "Terminal", "text": "sudo rm -rf /tmp/x" }))).is_err());
}

#[test]
fn desktop_cua_factory_validates_canvas_strokes_batches_and_coordinates_fail_closed() {
    let ok_strokes = map_of(json!({
        "action": "draw_strokes",
        "app": "CanvasApp",
        "relative_to_window": true,
        "strokes": [[[10, 10], [80, 10], [80, 60]], [[20, 20], [50, 50]]]
    }));
    let strat = DesktopCuaFactory::validate_action("draw_strokes", &ok_strokes).expect("valid strokes");
    assert_eq!(strat.family(), CuaActionFamily::CanvasStroke);

    assert!(DesktopCuaFactory::validate_action("draw_strokes", &map_of(json!({ "strokes": [] }))).is_err());
    assert!(DesktopCuaFactory::validate_action("draw_strokes", &map_of(json!({ "strokes": [[[10, 10]]] }))).is_err());
    assert!(validate_cua_action_coordinates("computer_use", &map_of(json!({ "strokes": [[[99999, 10], [20, 20]]] }))).is_err());

    let too_many: Vec<Value> = (0..=MAX_CUA_BATCH_STEPS)
        .map(|i| json!({ "action": "click", "x": 10 + i, "y": 20 }))
        .collect();
    assert!(DesktopCuaFactory::validate_action("execute_batch", &map_of(json!({ "actions": too_many }))).is_err());
    assert!(DesktopCuaFactory::validate_action(
        "execute_batch",
        &map_of(json!({ "actions": [{ "action": "execute_batch", "actions": [] }] }))
    )
    .is_err());

    let sudo_batch = map_of(json!({
        "action": "execute_batch",
        "app": "Terminal",
        "actions": [{ "action": "type", "text": "sudo rm -rf /tmp/test" }]
    }));
    assert!(DesktopCuaFactory::validate_action("execute_batch", &sudo_batch).is_err());

    // Overlay self-click protection MUST block draw_strokes & stroke_path entering overlay rect!
    let overlay_bounds = Some([100.0, 100.0, 300.0, 120.0]);
    let stroke_hit_overlay = json!({ "strokes": [[[20, 20], [150, 140], [450, 300]]] });
    assert!(
        crate::plumbing::computer_safety::check_overlay_self_click_guard(
            "draw_strokes",
            &stroke_hit_overlay,
            overlay_bounds,
            false
        )
        .is_err(),
        "draw_strokes entering overlay bounds must be blocked by OVERLAY_SELF_CLICK_BLOCKED"
    );
    let stroke_safe = json!({ "strokes": [[[20, 20], [80, 80]]] });
    assert!(
        crate::plumbing::computer_safety::check_overlay_self_click_guard(
            "draw_strokes",
            &stroke_safe,
            overlay_bounds,
            false
        )
        .is_ok()
    );
    // Browser Human Override guard MUST cover navigation history & landmark jumps too!
    assert!(crate::plumbing::cua_factory::browser_action_requires_human_override("back"));
    assert!(crate::plumbing::cua_factory::browser_action_requires_human_override("reload"));
    assert!(crate::plumbing::cua_factory::browser_action_requires_human_override("jump_landmark"));
    assert!(!crate::plumbing::cua_factory::browser_action_requires_human_override("snapshot"));
    // Plan posture read-only classification MUST agree with catalogs
    assert!(crate::plumbing::cua_factory::is_browser_action_read_only_in_plan("a11y_tree"));
    assert!(!crate::plumbing::cua_factory::is_browser_action_read_only_in_plan("select_tab"));
    assert!(crate::plumbing::cua_factory::is_spatial_action_read_only_in_plan("audit"));
    assert!(!crate::plumbing::cua_factory::is_spatial_action_read_only_in_plan("execute"));
}

#[test]
fn distinct_draw_strokes_and_scrolls_never_falsely_collide_in_cua_session_bridge_dedup() {
    let dir = std::env::temp_dir().join(format!(
        "heav3ns-cua-factory-dedup-{}",
        crate::plumbing::hash_and_math::now_ms()
    ));
    let _ = std::fs::create_dir_all(&dir);
    let engine = AgentEngine::with_defaults(&dir);

    let s1 = map_of(json!({ "action": "draw_strokes", "app": "Painter", "strokes": [[[10, 10], [90, 10]]] }));
    let s2 = map_of(json!({ "action": "draw_strokes", "app": "Painter", "strokes": [[[10, 50], [90, 50]]] }));
    assert_ne!(
        extract_canonical_cua_payload(&s1),
        extract_canonical_cua_payload(&s2),
        "distinct strokes must have distinct canonical dedup digests"
    );

    let sc_down = map_of(json!({ "action": "scroll", "x": 200, "y": 200, "delta_y": 300 }));
    let sc_up = map_of(json!({ "action": "scroll", "x": 200, "y": 200, "delta_y": -300 }));
    assert_ne!(extract_canonical_cua_payload(&sc_down), extract_canonical_cua_payload(&sc_up));

    let g1 = engine.tools.claim_cua_mutating_action("draw_strokes", &s1).expect("stroke 1 claimed");
    g1.settle(true, 1, false, "stroke1");
    let g2 = engine
        .tools
        .claim_cua_mutating_action("draw_strokes", &s2)
        .expect("stroke 2 MUST NOT falsely collide with stroke 1!");
    g2.settle(true, 1, false, "stroke2");

    let dup = engine.tools.claim_cua_mutating_action("draw_strokes", &s1);
    assert!(dup.is_err(), "identical draw_strokes replay must deduplicate");
    let _ = std::fs::remove_dir_all(&dir);
}
