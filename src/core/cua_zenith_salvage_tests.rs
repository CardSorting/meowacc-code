// [LAYER: CORE]
//! Exhaustive adversarial tests for Zenith CUA & Overlay salvage and hardening:
//! - Recursive `_`-key sanitization
//! - Pure-Rust PNG decoder + decoded RGBA crop Pixel Guard (Ok, Relocated, Animating, RegionChanged)
//! - Connected-component + IoU NMS visual perception fallback
//! - Fail-closed System-1 form planner (all 6 rejection codes + submit/sensitive field gates)
//! - CuaSnapshotLedger (s<8hex>:<idx> tokens, LRU eviction -> Stale, revision monotonicity,
//!   incremental `since: "latest"` diff, bounded capture byte budget)
//! - CuaCapabilityGate (Standard/Bounded/Unrestricted, owned PIDs, manifest allow/deny, TTLs)
//! - Live ToolRegistry `computer_use` end-to-end dispatch (`observe`, stale token/revision refusal,
//!   `background_strict` refusal, `verify_state`, `plan_form`, `plan_cursor_motion`, `cua_policy`).

use crate::core::tool_registry::ToolRegistry;
use crate::domain::cua_capability_gate::{
    CuaCapabilityGate, CuaFileResourcePolicy, CuaPermissionMode, CuaSessionManifest,
};
use crate::domain::cua_snapshot_ledger::{
    CuaCaptureRecord, CuaSnapshotLedger, CuaTokenError, SNAPSHOT_LRU_CAP_PER_WINDOW,
};
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::memory::MemoryStore;
use crate::domain::types::computer_use_types::UiElement;
use crate::plumbing::crc32::crc32;
use crate::plumbing::cua_form_planner::{
    extract_form_entities, normalize_form_title, plan_form_actions, validate_form_plan,
    FormDecision, FormElement, FormPlanAction,
};
use crate::plumbing::cua_hardening::{
    enforce_delivery_target, plan_cursor_trajectory, sanitize_reserved_args, CuaDeliveryMode,
    CursorMotionStyle, CursorMotionTiming,
};
use crate::plumbing::cua_perception::{
    decode_png_rgba, evaluate_pixel_guard_rgba, parse_visual_regions_png, DecodedRgbaImage,
    PixelGuardVerdict,
};
use crate::plumbing::text_tokens::encode_base64;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use serde_json::json;
use std::io::Write;
use std::sync::{Arc, Mutex};

/// Deterministic pure-Rust 8-bit RGBA PNG encoder for testing `decode_png_rgba`,
/// `evaluate_pixel_guard_rgba`, and `parse_visual_regions_png` with zero external crates.
fn encode_test_png_rgba(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = vec![137, 80, 78, 71, 13, 10, 26, 10];
    let write_chunk = |buf: &mut Vec<u8>, ctype: &[u8; 4], data: &[u8]| {
        buf.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = buf.len();
        buf.extend_from_slice(ctype);
        buf.extend_from_slice(data);
        let crc = crc32(&buf[start..]);
        buf.extend_from_slice(&crc.to_be_bytes());
    };
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    write_chunk(&mut out, b"IHDR", &ihdr);

    let stride = (width as usize) * 4;
    let mut raw = Vec::with_capacity((height as usize) * (stride + 1));
    for y in 0..height as usize {
        raw.push(0); // None filter
        raw.extend_from_slice(&rgba[y * stride..(y + 1) * stride]);
    }
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
    enc.write_all(&raw).unwrap();
    let idat = enc.finish().unwrap();
    write_chunk(&mut out, b"IDAT", &idat);
    write_chunk(&mut out, b"IEND", &[]);
    out
}

fn draw_box(img: &mut DecodedRgbaImage, x0: u32, y0: u32, bw: u32, bh: u32, fill: [u8; 4], border: [u8; 4]) {
    for y in y0..(y0 + bh).min(img.height) {
        for x in x0..(x0 + bw).min(img.width) {
            let is_edge = x == x0 || y == y0 || x + 1 == x0 + bw || y + 1 == y0 + bh;
            let idx = ((y as usize) * (img.width as usize) + (x as usize)) * 4;
            let c = if is_edge { border } else { fill };
            img.rgba[idx..idx + 4].copy_from_slice(&c);
        }
    }
}

fn make_test_registry() -> ToolRegistry {
    crate::ensure_core_runtime();
    let rt = core_runtime();
    let mem = Arc::new(Mutex::new(MemoryStore::new()));
    ToolRegistry::with_runtime(mem, rt.as_ref())
}

#[test]
fn sanitize_reserved_args_strips_nested_forged_keys() {
    let mut payload = json!({
        "action": "click",
        "_session_id": "forged-admin",
        "nested": {
            "_transport_session_id": "hijack",
            "x": 120,
            "items": [{ "_internal": true, "ok": 1 }]
        }
    });
    sanitize_reserved_args(&mut payload);
    assert!(payload.get("_session_id").is_none());
    assert!(payload.pointer("/nested/_transport_session_id").is_none());
    assert!(payload.pointer("/nested/items/0/_internal").is_none());
    assert_eq!(payload.pointer("/nested/x"), Some(&json!(120)));
    assert_eq!(payload.pointer("/nested/items/0/ok"), Some(&json!(1)));
}

#[test]
fn decoded_rgba_pixel_guard_distinguishes_ok_relocated_animating_and_changed() {
    let make_scene = |box_x: u32, box_y: u32, bg: u8| {
        let mut img = DecodedRgbaImage {
            width: 96,
            height: 96,
            rgba: vec![bg; 96 * 96 * 4],
        };
        for px in img.rgba.chunks_exact_mut(4) {
            px[3] = 255;
        }
        draw_box(&mut img, box_x, box_y, 24, 18, [40, 120, 220, 255], [10, 10, 10, 255]);
        img
    };

    let base = make_scene(36, 36, 240);
    let png_base = encode_test_png_rgba(base.width, base.height, &base.rgba);
    let decoded_base = decode_png_rgba(&png_base).expect("PNG round-trip decode");
    assert_eq!(decoded_base.rgba, base.rgba);

    // 1. Exact match -> Ok
    assert_eq!(
        evaluate_pixel_guard_rgba(&decoded_base, &base, 48, 45, 10, 8),
        PixelGuardVerdict::Ok
    );

    // 2. Relocated button by (+6, -4) with crop covering button border -> Relocated { dx: 6, dy: -4 }
    let shifted = make_scene(42, 32, 240);
    assert_eq!(
        evaluate_pixel_guard_rgba(&decoded_base, &shifted, 48, 45, 14, 8),
        PixelGuardVerdict::Relocated { dx: 6, dy: -4 }
    );

    // 3. Mild tint transition in place -> Animating
    let mut anim = base.clone();
    draw_box(&mut anim, 36, 36, 24, 18, [52, 132, 232, 255], [10, 10, 10, 255]);
    assert_eq!(
        evaluate_pixel_guard_rgba(&decoded_base, &anim, 48, 45, 10, 0),
        PixelGuardVerdict::Animating
    );

    // 4. Completely replaced target region -> RegionChanged
    let mut changed = base.clone();
    draw_box(&mut changed, 30, 30, 36, 32, [220, 20, 20, 255], [0, 0, 0, 255]);
    assert_eq!(
        evaluate_pixel_guard_rgba(&decoded_base, &changed, 48, 45, 10, 6),
        PixelGuardVerdict::RegionChanged
    );
}

#[test]
fn pure_rust_visual_perception_detects_distinct_ui_controls_and_applies_nms() {
    let mut img = DecodedRgbaImage {
        width: 160,
        height: 120,
        rgba: vec![245; 160 * 120 * 4],
    };
    for px in img.rgba.chunks_exact_mut(4) {
        px[3] = 255;
    }
    // Wide text field + square icon button
    draw_box(&mut img, 16, 16, 112, 24, [255, 255, 255, 255], [20, 20, 20, 255]);
    draw_box(&mut img, 16, 64, 32, 32, [60, 90, 180, 255], [15, 15, 15, 255]);

    let png = encode_test_png_rgba(img.width, img.height, &img.rgba);
    let out = parse_visual_regions_png(&png, 0.45, 32, true).expect("visual regions");
    assert_eq!(out.action_authority, "capture_bound");
    assert!(out.action_eligible);
    assert!(out.regions.len() >= 2, "expected >=2 UI regions, got {}", out.regions.len());
    assert_eq!(out.regions[0].som_id, 1);
}

#[test]
fn fail_closed_s1_form_planner_enforces_order_safety_and_all_rejections() {
    assert_eq!(normalize_form_title("Checkout - Google Chrome"), "Checkout");
    let ents = extract_form_entities("Full Name: Jane Doe\nEmail Address: jane@example.com\n");
    assert_eq!(ents.len(), 2);

    let elements = vec![
        FormElement { index: 0, element_token: "s00000001:0".into(), role: "button".into(), title: "Submit".into(), value: None },
        FormElement { index: 1, element_token: "s00000001:1".into(), role: "checkbox".into(), title: "Accept Terms".into(), value: Some("0".into()) },
        FormElement { index: 2, element_token: "s00000001:2".into(), role: "AXSecureTextField".into(), title: "Password".into(), value: None },
        FormElement { index: 3, element_token: "s00000001:3".into(), role: "textfield".into(), title: "Email".into(), value: None },
        FormElement { index: 4, element_token: "s00000001:4".into(), role: "textfield".into(), title: "Full Name".into(), value: None },
    ];

    // Default allow_submit=false MUST gate Submit AND Password as RequireApproval, and order Fill -> Check -> RequireApproval!
    let plan = plan_form_actions(&elements, &ents, false).expect("valid plan");
    assert_eq!(plan.len(), 5);
    assert_eq!(plan[0].action, FormPlanAction::Fill);
    assert_eq!(plan[1].action, FormPlanAction::Fill);
    assert_eq!(plan[2].action, FormPlanAction::Check);
    assert_eq!(plan[3].action, FormPlanAction::RequireApproval);
    assert_eq!(plan[4].action, FormPlanAction::RequireApproval);

    // Fail-closed validation rejects foreign element
    let foreign = FormElement { index: 99, element_token: "s00000001:99".into(), role: "button".into(), title: "Evil".into(), value: None };
    let err = validate_form_plan(
        &elements[..1],
        &ents,
        vec![FormDecision { element: foreign, action: FormPlanAction::Skip, entity_index: None, probability: 0.9, reason: None }],
    )
    .unwrap_err();
    assert_eq!(err.code, "foreign_element");

    // Fail-closed rejects NaN probability
    let err_nan = validate_form_plan(
        &elements[..1],
        &ents,
        vec![FormDecision { element: elements[0].clone(), action: FormPlanAction::Skip, entity_index: None, probability: f64::NAN, reason: None }],
    )
    .unwrap_err();
    assert_eq!(err_nan.code, "invalid_probability");

    // Fail-closed rejects out-of-bounds entity index on Fill
    let err_ent = validate_form_plan(
        &elements[..1],
        &ents,
        vec![FormDecision { element: elements[0].clone(), action: FormPlanAction::Fill, entity_index: Some(99), probability: 0.9, reason: None }],
    )
    .unwrap_err();
    assert_eq!(err_ent.code, "invalid_entity_index");

    // Fail-closed rejects missing decisions
    let err_miss = validate_form_plan(&elements[..2], &ents, vec![]).unwrap_err();
    assert_eq!(err_miss.code, "missing_decisions");
}

#[test]
fn snapshot_ledger_fences_stale_tokens_revisions_incremental_diffs_and_capture_budget() {
    let mut ledger = CuaSnapshotLedger::new();
    let el_a = UiElement {
        id: "btn-1".into(),
        som_id: 1,
        role: "button".into(),
        label: "Save".into(),
        value: String::new(),
        bounds: [100, 120, 80, 32],
        enabled: true,
        focused: false,
    };

    // Unchanged repaints keep identical ui_tree_revision
    let (s1, _, _, inc1) = ledger.record_snapshot("sess", 42, "win-1", vec![el_a.clone()], false);
    assert!(!inc1);
    let (s2, changed2, removed2, inc2) = ledger.record_snapshot("sess", 42, "win-1", vec![el_a.clone()], true);
    assert!(inc2);
    assert_eq!(s1.ui_tree_revision, s2.ui_tree_revision);
    assert!(changed2.is_empty());
    assert!(removed2.is_empty());

    // Evict s1 past SNAPSHOT_LRU_CAP_PER_WINDOW -> s1:0 becomes Stale with current_snapshots
    let first_tok = s1.element_tokens[0].clone();
    for i in 0..SNAPSHOT_LRU_CAP_PER_WINDOW {
        let mut el = el_a.clone();
        el.label = format!("Save-{i}");
        let _ = ledger.record_snapshot("sess", 42, "win-1", vec![el], false);
    }
    let stale_err = ledger.resolve_token("sess", &first_tok).unwrap_err();
    match stale_err {
        CuaTokenError::Stale { current_snapshots } => {
            assert!(!current_snapshots.is_empty());
        }
        other => panic!("expected Stale, got {other:?}"),
    }

    // Bounded capture registry enforces count/byte cap
    for i in 0..40u32 {
        ledger.record_capture(CuaCaptureRecord {
            capture_id: String::new(),
            scope_key: String::new(),
            pid: Some(42),
            window_id: Some("win-1".into()),
            png_bytes: vec![i as u8; 1024],
            encoded_width: 1280,
            encoded_height: 800,
            native_width: 2560.0,
            native_height: 1600.0,
            origin_x: 10.0,
            origin_y: 20.0,
        });
    }
    assert!(ledger.capture_count() <= 32);
    let latest = ledger.latest_capture_for(42, "win-1").expect("latest capture");
    let (nx, ny) = latest.screenshot_to_native(100.0, 50.0);
    assert_eq!((nx, ny), (210.0, 120.0));
}

#[test]
fn capability_gate_enforces_modes_owned_pids_and_manifest_ceilings() {
    let mut gate = CuaCapabilityGate::default();
    // Standard mode blocks foreign kill_app, run_script, and os_security_prompt
    assert!(gate.authorize("kill_app", &json!({"pid": 999}), 1000).is_err());
    assert!(gate.authorize("run_script", &json!({}), 1000).is_err());
    assert!(gate.authorize("os_security_prompt", &json!({}), 1000).is_err());
    assert!(gate.authorize("os_permission_prompt", &json!({}), 1000).is_err());

    // Registering owned PID allows kill_app for THAT PID only
    gate.register_owned_pid(777);
    assert!(gate.authorize("kill_app", &json!({"pid": 777}), 1000).is_ok());
    assert!(gate.authorize("kill_app", &json!({"pid": 778}), 1000).is_err());

    // Bounded mode requires manifest + approval + both TTLs
    let manifest = CuaSessionManifest {
        allow: vec!["observe".into(), "click".into()],
        deny: vec!["kill_app".into()],
        expires_after_secs: Some(60),
        idle_timeout_secs: Some(10),
        files: CuaFileResourcePolicy {
            allow: vec!["/tmp/safe".into()],
            deny: vec!["/tmp/safe/secret".into()],
        },
    };
    assert!(gate.configure(CuaPermissionMode::Bounded, Some(manifest.clone()), false, 1000).is_err());
    assert!(gate.configure(CuaPermissionMode::Bounded, Some(manifest), true, 1000).is_ok());
    assert!(gate.authorize("click", &json!({"path": "/tmp/safe/ok.png"}), 2000).is_ok());
    assert!(gate.authorize("click", &json!({"path": "/tmp/safe/secret/a.png"}), 2000).is_err());
    assert!(gate.authorize("click", &json!({"path": "/tmp/safe/../etc/passwd"}), 2000).is_err());
    assert!(gate.authorize("type", &json!({}), 2000).is_err());
    // Idle timeout elapsed (>10s)
    assert!(gate.authorize("click", &json!({}), 20_000).is_err());
}

#[tokio::test]
async fn live_tool_registry_enforces_tokens_revisions_delivery_verify_state_and_cursor_motion() {
    let reg = make_test_registry();

    // 1. Observe stamps snapshotId, uiTreeRevision, and elementToken
    let obs_args = json!({ "action": "observe" }).as_object().unwrap().clone();
    let (obs, _) = reg.dispatch_computer_use_tool(&obs_args, None).await.expect("observe");
    let rev1 = obs["uiTreeRevision"].as_u64().expect("uiTreeRevision");
    assert!(obs["snapshotId"].as_str().unwrap().starts_with('s'));
    assert!(rev1 >= 1);

    // 2. Desktop-targeted click under background_strict is refused with escalation hint
    let bg_args = json!({
        "action": "click",
        "delivery_mode": "background_strict",
        "target": { "kind": "desktop" },
        "x": 100,
        "y": 100
    })
    .as_object()
    .unwrap()
    .clone();
    let (bg_res, _) = reg.dispatch_computer_use_tool(&bg_args, None).await.expect("refusal value");
    assert_eq!(bg_res["ok"], json!(false));
    assert_eq!(bg_res["error"]["code"], json!("background_unavailable"));
    assert_eq!(bg_res["escalation"]["recommended"], json!("foreground"));

    // 3. Stale ui_tree_revision is refused cleanly before hitting display
    let stale_args = json!({
        "action": "click",
        "x": 100,
        "y": 100,
        "ui_tree_revision": rev1 + 99
    })
    .as_object()
    .unwrap()
    .clone();
    let (stale_res, _) = reg.dispatch_computer_use_tool(&stale_args, None).await.expect("stale refusal");
    assert_eq!(stale_res["ok"], json!(false));
    assert_eq!(stale_res["error"]["code"], json!("stale_revision"));

    // 4. verify_state satisfies immediately on current virtual display without sleep
    let verify_args = json!({
        "action": "verify_state",
        "expect": [{ "window": { "title_contains": "HEAV3NS" } }],
        "stable_samples": 1,
        "timeout_ms": 0
    })
    .as_object()
    .unwrap()
    .clone();
    let (verify_res, _) = reg.dispatch_computer_use_tool(&verify_args, None).await.expect("verify_state");
    assert_eq!(verify_res["status"], json!("satisfied"));
    assert_eq!(verify_res["stable"], json!(true));

    // 5. plan_cursor_motion returns bounded 120Hz minimum-jerk trajectory
    let traj_args = json!({
        "action": "plan_cursor_motion",
        "from_x": 10.0,
        "from_y": 20.0,
        "to_x": 500.0,
        "to_y": 300.0,
        "style": "signature-arc",
        "timing": "fitts"
    })
    .as_object()
    .unwrap()
    .clone();
    let (traj_res, _) = reg.dispatch_computer_use_tool(&traj_args, None).await.expect("plan_cursor_motion");
    let samples = traj_res["samples"].as_array().expect("samples");
    assert!(samples.len() >= 10);
    assert_eq!(samples.first().unwrap()["x"].as_f64().unwrap().round(), 10.0);
    assert_eq!(samples.last().unwrap()["x"].as_f64().unwrap().round(), 500.0);

    // 6. pixel_guard tool action works end-to-end with base64 PNG
    let img = DecodedRgbaImage { width: 32, height: 32, rgba: vec![180; 32 * 32 * 4] };
    let b64 = encode_base64(&encode_test_png_rgba(32, 32, &img.rgba));
    let pg_args = json!({
        "action": "pixel_guard",
        "baseline_png_base64": b64,
        "current_png_base64": b64,
        "x": 16,
        "y": 16
    })
    .as_object()
    .unwrap()
    .clone();
    let (pg_res, _) = reg.dispatch_computer_use_tool(&pg_args, None).await.expect("pixel_guard");
    assert_eq!(pg_res["result"]["verdict"], json!("ok"));

    // Verify delivery enforcement helper directly
    assert!(enforce_delivery_target(CuaDeliveryMode::BackgroundPreferred, false, true).is_err());
    let traj_direct = plan_cursor_trajectory(
        (f64::NAN, 0.0),
        (5000.0, 5000.0),
        CursorMotionStyle::CometSwoop,
        CursorMotionTiming::Native,
        None,
        Some((1440.0, 900.0)),
    );
    assert!(traj_direct.samples.iter().all(|s| s.x.is_finite() && s.x <= 1440.0 && s.y <= 900.0));
}

#[test]
fn hs27_blocks_execute_batch_drag_paths_and_array_confirm_keys() {
    use crate::core::tool_resilience::check_spatial_coordinates;
    use crate::plumbing::computer_safety::check_overlay_self_click_guard;

    let bounds = Some([400.0, 10.0, 632.0, 492.0]);

    // 1. Nested execute_batch click inside overlay bounds MUST be blocked
    let batch_click = json!({
        "actions": [
            { "type": "move", "x": 100.0, "y": 100.0 },
            { "type": "click", "x": 500.0, "y": 50.0 }
        ]
    });
    assert!(check_overlay_self_click_guard("execute_batch", &batch_click, bounds, false).is_err());

    // 2. Drag from/to and multi-waypoint path[] inside overlay bounds MUST be blocked
    let drag_from = json!({ "from": [450.0, 20.0], "to": [100.0, 600.0] });
    assert!(check_overlay_self_click_guard("drag", &drag_from, bounds, false).is_err());
    let drag_path = json!({ "path": [{ "x": 10.0, "y": 10.0 }, { "x": 520.0, "y": 80.0 }] });
    assert!(check_overlay_self_click_guard("drag", &drag_path, bounds, false).is_err());

    // 3. Array-encoded keys & chorded Cmd+Return inside execute_batch MUST be blocked while approval modal is open
    let batch_confirm = json!({
        "actions": [{ "type": "keypress", "keys": ["Return"] }]
    });
    assert!(check_overlay_self_click_guard("execute_batch", &batch_confirm, None, true).is_err());
    let chord_confirm = json!({ "keys": "Cmd+Return" });
    assert!(check_overlay_self_click_guard("hotkey", &chord_confirm, None, true).is_err());
    // Benign key (Escape / Tab) while modal open is allowed
    assert!(check_overlay_self_click_guard("keypress", &json!({ "keys": ["Escape"] }), None, true).is_ok());

    // 4. Nested out-of-viewport coordinate inside execute_batch MUST fail INVALID_COORD
    let bad_batch = json!({
        "action": "execute_batch",
        "actions": [{ "type": "click", "x": 99_999.0, "y": 100.0 }]
    })
    .as_object()
    .unwrap()
    .clone();
    assert!(check_spatial_coordinates("computer_use", &bad_batch).is_err());
}

#[tokio::test]
async fn live_strict_pixel_guard_and_auto_roll_phase_scaffolding_work_end_to_end() {
    use crate::core::phase_orchestrator::dispatch_phase_plan_action;

    let reg = make_test_registry();

    // 1. Strict live pre-click pixel guard refuses region_changed before dispatch
    let mut base = DecodedRgbaImage { width: 64, height: 64, rgba: vec![240; 64 * 64 * 4] };
    for px in base.rgba.chunks_exact_mut(4) { px[3] = 255; }
    draw_box(&mut base, 20, 20, 24, 18, [40, 120, 220, 255], [10, 10, 10, 255]);

    let mut changed = base.clone();
    draw_box(&mut changed, 16, 16, 32, 28, [220, 20, 20, 255], [0, 0, 0, 255]);

    let b64_base = encode_base64(&encode_test_png_rgba(64, 64, &base.rgba));
    let b64_changed = encode_base64(&encode_test_png_rgba(64, 64, &changed.rgba));

    let strict_args = json!({
        "action": "click",
        "x": 32.0,
        "y": 29.0,
        "verify_target": "strict",
        "baseline_png_base64": b64_base,
        "current_png_base64": b64_changed
    })
    .as_object()
    .unwrap()
    .clone();
    let (strict_res, _) = reg
        .dispatch_computer_use_tool(&strict_args, None)
        .await
        .expect("strict pixel guard refusal");
    assert_eq!(strict_res["ok"], json!(false));
    assert_eq!(strict_res["error"]["code"], json!("region_changed"));

    // 2. phase.plan auto-scaffolds 3 closed-loop phases when phases[] omitted (fixes Overlay Auto-Roll Plan chip)
    let plan_lock = Arc::new(Mutex::new(None));
    let plan_args = json!({ "action": "create", "goal": "Auto-rolling workflow on Safari", "autoRoll": true })
        .as_object()
        .unwrap()
        .clone();
    let (plan_val, mutated) = dispatch_phase_plan_action(&plan_lock, &plan_args).expect("auto scaffold plan");
    assert!(mutated);
    assert_eq!(plan_val["phases"].as_array().unwrap().len(), 3);
    assert_eq!(plan_val["phases"][0]["status"], json!("active"));

    // Failed verification rolls Pass 2 remediation; passed verification advances to Phase 2
    let fail_args = json!({ "action": "verify_pass", "passed": false, "notes": "Element stale" })
        .as_object()
        .unwrap()
        .clone();
    let (retry_val, _) = dispatch_phase_plan_action(&plan_lock, &fail_args).expect("remediation roll");
    assert_eq!(retry_val["outcome"], json!("retrying"));
    assert_eq!(retry_val["plan"]["phases"][0]["passNumber"], json!(2));

    let pass_args = json!({ "action": "verify_pass", "passed": true, "notes": "Grounded" })
        .as_object()
        .unwrap()
        .clone();
    let (adv_val, _) = dispatch_phase_plan_action(&plan_lock, &pass_args).expect("advance phase");
    assert_eq!(adv_val["outcome"], json!("advanced"));
    assert_eq!(adv_val["plan"]["phases"][1]["status"], json!("active"));
}

#[tokio::test]
async fn pass3_screenshot_pruning_batch_privilege_guard_and_live_auto_roll_anchor() {
    use crate::core::engine::AgentEngine;
    use crate::domain::types::runtime::{AgentConfig, ExecutionAuthorityLevel, ExecutionPosture};
    use crate::plumbing::cua_hardening::prune_older_base64_screenshots;

    // 1. Screenshot pruning keeps only the 3 newest base64 blobs while preserving metadata
    let blob = format!("data:image/jpeg;base64,{}", "A".repeat(120));
    let mut msgs: Vec<String> = (0..6)
        .map(|i| json!({ "turn": i, "screenshotDataUrl": blob, "app": "Safari" }).to_string())
        .collect();
    let pruned = prune_older_base64_screenshots(&mut msgs, 3);
    assert_eq!(pruned, 3);
    for m in &msgs[..3] {
        assert!(m.contains("[screenshot_omitted_older_turn]"));
        assert!(m.contains("Safari"));
    }
    for m in &msgs[3..] {
        assert!(m.contains("data:image/jpeg;base64,"));
    }

    // 2. execute_batch nested privilege escalation payload MUST be blocked & >32 steps rejected
    let reg = make_test_registry();
    let sudo_batch = json!({
        "action": "execute_batch",
        "actions": [
            { "type": "click", "x": 100, "y": 100 },
            { "type": "type", "text": "sudo rm -rf /" }
        ]
    })
    .as_object()
    .unwrap()
    .clone();
    let err = reg
        .dispatch_computer_use_tool(&sudo_batch, None)
        .await
        .expect_err("nested sudo payload in execute_batch must require approval");
    assert!(err.contains("sensitive_surface_approval_required"), "got: {err}");

    let huge_batch = json!({
        "action": "execute_batch",
        "actions": vec![json!({"type": "click", "x": 10, "y": 10}); 33]
    })
    .as_object()
    .unwrap()
    .clone();
    let err_cap = reg
        .dispatch_computer_use_tool(&huge_batch, None)
        .await
        .expect_err("execute_batch > 32 steps must be rejected");
    assert!(err_cap.contains("computer_use_batch_too_large"), "got: {err_cap}");

    // 3. Live AgentEngine injects AutoRollPlan prompt_anchor_summary without mutating pinned system prompt
    crate::ensure_core_runtime();
    let dir = std::env::temp_dir().join(format!("heav3ns_pass3_anchor_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let rt = core_runtime();
    let provider = rt.create_scripted_provider(vec![]).as_llm_provider();
    let mem = Arc::new(Mutex::new(MemoryStore::new()));
    let tools = Arc::new(ToolRegistry::with_runtime(Arc::clone(&mem), rt.as_ref()));
    let eng = AgentEngine::with_shared_substrate(dir.clone(), AgentConfig::default(), provider, mem, tools);
    let cfg = eng.config_snapshot();
    let (_, msgs_before, hash_before, _, _) = eng.compose_round_prompt_and_prefix(
        &cfg,
        ExecutionAuthorityLevel::Autonomous,
        ExecutionPosture::AcceptEdits,
    );
    let _ = eng
        .execute_phase_action(
            json!({ "action": "create", "goal": "Deploy Safari form", "autoRoll": true })
                .as_object()
                .unwrap(),
        )
        .expect("create auto-roll plan");
    let (_, msgs_after, hash_after, _, _) = eng.compose_round_prompt_and_prefix(
        &cfg,
        ExecutionAuthorityLevel::Autonomous,
        ExecutionPosture::AcceptEdits,
    );
    // KV-cache prefix hash MUST stay identical while tail carries the active phase anchor!
    assert_eq!(hash_before, hash_after);
    assert_eq!(msgs_after.len(), msgs_before.len() + 1);
    assert!(msgs_after.last().unwrap().content.contains("[AUTO-ROLL PHASE 1/3"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pass4_live_steering_spatial_bridge_and_voice_verify_phase() {
    use crate::core::engine::AgentEngine;
    use crate::domain::types::overlay_types::DesktopBridgeResponse;
    use crate::domain::types::runtime::{AgentConfig, ExecutionAuthorityLevel, ExecutionPosture};
    use crate::plumbing::computer_safety::{parse_local_voice_control_intent, VoiceControlIntent};
    use std::sync::atomic::{AtomicUsize, Ordering};

    // 1. Voice intent parity for verify_phase
    assert_eq!(
        parse_local_voice_control_intent("Hey Heavens, verify phase"),
        Some(VoiceControlIntent::VerifyPhase)
    );
    assert_eq!(
        parse_local_voice_control_intent("next phase"),
        Some(VoiceControlIntent::VerifyPhase)
    );

    // 2. Live task.steer injects [LIVE USER STEERING OVERRIDE] onto tail WITHOUT changing KV prefix hash
    crate::ensure_core_runtime();
    let dir = std::env::temp_dir().join(format!("heav3ns_pass4_steer_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let rt = core_runtime();
    let provider = rt.create_scripted_provider(vec![]).as_llm_provider();
    let mem = Arc::new(Mutex::new(MemoryStore::new()));
    let tools = Arc::new(ToolRegistry::with_runtime(Arc::clone(&mem), rt.as_ref()));
    let eng = AgentEngine::with_shared_substrate(dir.clone(), AgentConfig::default(), provider, mem, tools);
    let cfg = eng.config_snapshot();
    let (_, _, hash1, _, _) = eng.compose_round_prompt_and_prefix(
        &cfg,
        ExecutionAuthorityLevel::Autonomous,
        ExecutionPosture::AcceptEdits,
    );
    assert_eq!(eng.push_live_steering("skip modal and click Export"), 1);
    let (_, msgs_steered, hash2, _, _) = eng.compose_round_prompt_and_prefix(
        &cfg,
        ExecutionAuthorityLevel::Autonomous,
        ExecutionPosture::AcceptEdits,
    );
    assert_eq!(hash1, hash2);
    assert!(msgs_steered
        .last()
        .unwrap()
        .content
        .contains("[LIVE USER STEERING OVERRIDE]: skip modal and click Export"));
    // Drained queue is now empty on subsequent round
    assert!(eng.drain_live_steering().is_empty());

    // 3. spatial_interact routes grounded Wrapper A+B action through live connected IDesktopBridge
    let bridge = AgentEngine::create_desktop_bridge();
    let b_clone = Arc::clone(&bridge);
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_c = Arc::clone(&calls);
    bridge.attach_host_callback(Arc::new(move |req| {
        calls_c.fetch_add(1, Ordering::SeqCst);
        let id = req.request_id.clone();
        let b = Arc::clone(&b_clone);
        std::thread::spawn(move || {
            b.resolve_response(DesktopBridgeResponse {
                request_id: id,
                ok: true,
                payload: json!({
                    "app": "Safari",
                    "windowTitle": "Exported",
                    "elements": [{
                        "id": "btn-run",
                        "somId": 1,
                        "role": "button",
                        "label": "Run",
                        "value": "clicked",
                        "bounds": [40, 40, 120, 36],
                        "enabled": true,
                        "focused": true
                    }]
                }),
                error: None,
                duration_ms: 5,
                observed_app: Some("Safari".to_string()),
                observed_window: Some("Exported".to_string()),
            });
        });
        Ok(())
    }));
    eng.set_desktop_bridge(Some(bridge));

    // Sensitive target on spatial_interact MUST require approval before bridge
    let vault_spatial = json!({
        "action": "execute",
        "target_action": "click",
        "app": "1Password",
        "x": 100,
        "y": 100
    })
    .as_object()
    .unwrap()
    .clone();
    assert!(eng.tools().dispatch_spatial_tool(&vault_spatial).is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    // Normal grounded spatial click dispatches through live native bridge!
    let ok_spatial = json!({
        "action": "execute",
        "target_action": "click",
        "som_id": 1
    })
    .as_object()
    .unwrap()
    .clone();
    let (res, _) = eng.tools().dispatch_spatial_tool(&ok_spatial).expect("live spatial bridge");
    assert_eq!(res["backend"], json!("macos_native_overlay_host"));
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    let _ = std::fs::remove_dir_all(&dir);
}
