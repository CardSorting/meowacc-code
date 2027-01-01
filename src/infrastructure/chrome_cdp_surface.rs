// [LAYER: INFRASTRUCTURE]
//! Blink CDP Engine-Level Surface Verification:
//! 1. Closed Shadow DOM piercing via `DOM.getDocument(pierce: true)` + `DOM.getBoxModel`,
//! 2. Blink layout hit-testing via `DOM.getNodeForLocation` + `DOM.resolveNode` (catches
//!    closed-shadow modal/backdrop occlusions that page JS `elementFromPoint` cannot inspect),
//! 3. Empirical `<canvas>` / WebGL / SVG visual framebuffer delta verification via clipped
//!    `Page.captureScreenshot` before and after interaction (2x `requestAnimationFrame` flush).

use crate::domain::types::runtime::CancellationToken;
use crate::infrastructure::chrome_cdp_transport::{decode_base64_std, CdpConnection};
use crate::plumbing::cua_page_identity::validate_resolved_element_actionability;
use crate::plumbing::cua_surface_verification::{
    assess_cdp_hit_test_node, cdp_attr_value, compute_click_visual_probe_clip,
    compute_drag_visual_probe_clip, compute_visual_frame_digest, evaluate_visual_frame_delta,
    CuaSurfaceKind, VisualDeltaVerdict, VisualFrameDigest, VisualProbeClip,
};
use serde_json::{json, Value};
use std::time::Duration;

/// Pre-action visual baseline captured before interacting with an opaque canvas/WebGL surface.
#[derive(Debug, Clone)]
pub(crate) struct PendingCanvasVisualProbe {
    pub surface_kind: CuaSurfaceKind,
    pub clip: VisualProbeClip,
    pub before: VisualFrameDigest,
}

/// Queries Blink's layout hit-test engine at `(x, y)` using `DOM.getNodeForLocation` +
/// `DOM.describeNode(pierce: true)` + `DOM.resolveNode`, enriching `target_meta` with true
/// closed-shadow occlusion and canvas/WebGL surface classification.
pub(crate) fn probe_cdp_hit_test_and_surface(
    conn: &mut CdpConnection,
    sid: &str,
    x: f64,
    y: f64,
    target_meta: &mut Value,
    cancel: Option<&CancellationToken>,
) {
    let Ok(loc) = conn.send_cdp(
        "DOM.getNodeForLocation",
        json!({
            "x": x.round() as i64,
            "y": y.round() as i64,
            "includeUserAgentShadowDOM": false,
            "ignorePointerEventsNone": false
        }),
        Some(sid),
        Duration::from_secs(2),
        cancel,
    ) else {
        return;
    };
    let Some(backend_id) = loc.get("backendNodeId").and_then(Value::as_i64).filter(|&id| id > 0) else {
        return;
    };
    let Ok(desc_resp) = conn.send_cdp(
        "DOM.describeNode",
        json!({ "backendNodeId": backend_id, "depth": 0, "pierce": true }),
        Some(sid),
        Duration::from_secs(2),
        cancel,
    ) else {
        return;
    };
    let mut node = desc_resp.get("node").cloned().unwrap_or(Value::Null);
    if !node.is_object() {
        return;
    }

    // Resolve the Blink-hit node via V8 RemoteObject to check `getRootNode().mode === 'closed'`
    // (100% exact O(1) closed-shadow detection without walking the full DOM tree!).
    if let Ok(resolved) = conn.send_cdp(
        "DOM.resolveNode",
        json!({ "backendNodeId": backend_id }),
        Some(sid),
        Duration::from_secs(2),
        cancel,
    ) {
        if let Some(obj_id) = resolved.pointer("/object/objectId").and_then(Value::as_str) {
            if let Ok(call_res) = conn.send_cdp(
                "Runtime.callFunctionOn",
                json!({
                    "objectId": obj_id,
                    "functionDeclaration": r#"function() {
  const r = this.getRootNode ? this.getRootNode() : null;
  const isClosed = Boolean(r && r.nodeType === 11 && r.mode === 'closed');
  const tag = String(this.tagName || '').toUpperCase();
  let canvasKind = '';
  if (tag === 'CANVAS') {
    const hint = ((this.getAttribute && (this.getAttribute('data-renderer') || this.getAttribute('data-context') || this.id || this.className)) || '').toString().toLowerCase();
    canvasKind = hint.includes('webgl2') ? 'webgl2' : (hint.includes('webgl') || hint.includes('three') || hint.includes('gl')) ? 'webgl' : hint.includes('webgpu') ? 'webgpu' : 'canvas_2d';
  }
  return { isClosed, canvasKind };
}"#,
                    "returnByValue": true
                }),
                Some(sid),
                Duration::from_secs(2),
                cancel,
            ) {
                if let Some(val) = call_res.pointer("/result/value") {
                    if val.get("isClosed").and_then(Value::as_bool) == Some(true) {
                        if let Some(no) = node.as_object_mut() {
                            no.insert("isInsideClosedShadow".into(), json!(true));
                        }
                    }
                    if let Some(ck) = val.get("canvasKind").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                        if let Some(to) = target_meta.as_object_mut() {
                            to.insert("surfaceKind".into(), json!(ck));
                        }
                    }
                }
            }
            let _ = conn.send_cdp("Runtime.releaseObject", json!({ "objectId": obj_id }), Some(sid), Duration::from_secs(1), cancel);
        }
    }

    let is_coord_only = target_meta.get("source").and_then(Value::as_str) == Some("coordinates");
    let assessment = assess_cdp_hit_test_node(&node, target_meta, is_coord_only);
    if let Some(obj) = target_meta.as_object_mut() {
        obj.insert("surfaceKind".into(), json!(assessment.surface_kind.as_str()));
        obj.insert(
            "cdpHitNode".into(),
            json!({
                "nodeName": assessment.hit_node_name,
                "id": assessment.hit_id,
                "role": assessment.hit_role,
                "insideClosedShadow": assessment.inside_closed_shadow
            }),
        );
        if assessment.occluded && obj.get("occluded").and_then(Value::as_bool) != Some(true) {
            obj.insert("occluded".into(), json!(true));
            obj.insert("occludedBy".into(), json!(assessment.occluded_by));
        }
    }
}

/// Runs Blink hit-test enrichment + Playwright actionability validation + captures pre-action
/// clipped framebuffer digest when targeting `<canvas>` / WebGL / SVG surfaces.
#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare_cdp_surface_probe(
    conn: &mut CdpConnection,
    sid: &str,
    action: &str,
    from: (f64, f64),
    to: Option<(f64, f64)>,
    target_meta: &mut Value,
    args: &Value,
    cancel: Option<&CancellationToken>,
) -> Result<Option<PendingCanvasVisualProbe>, String> {
    probe_cdp_hit_test_and_surface(conn, sid, from.0, from.1, target_meta, cancel);
    validate_resolved_element_actionability(action, target_meta, args)?;

    let surface_kind = CuaSurfaceKind::parse(
        target_meta.get("surfaceKind").and_then(Value::as_str).unwrap_or(""),
    );
    let force_visual = args
        .get("verify_visual_delta")
        .or_else(|| args.get("verifyVisualDelta"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if matches!(action, "hover" | "move") || (!surface_kind.requires_visual_delta_probe() && !force_visual) {
        return Ok(None);
    }
    let vp_w = target_meta
        .pointer("/windowScreenBounds/2")
        .and_then(Value::as_f64)
        .unwrap_or(1280.0);
    let vp_h = target_meta
        .pointer("/windowScreenBounds/3")
        .and_then(Value::as_f64)
        .unwrap_or(800.0);
    let clip = match to {
        Some(dst) => compute_drag_visual_probe_clip(from, dst, vp_w, vp_h),
        None => compute_click_visual_probe_clip(from.0, from.1, vp_w, vp_h),
    };
    let Some(before) = capture_cdp_clip_visual_digest(conn, sid, clip, cancel) else {
        return Ok(None);
    };
    Ok(Some(PendingCanvasVisualProbe { surface_kind, clip, before }))
}

/// Waits 2 `requestAnimationFrame` swapchain ticks, captures the post-action clipped PNG, and
/// evaluates empirical framebuffer pixel delta for `<canvas>` / WebGL surfaces.
pub(crate) fn finish_cdp_surface_probe(
    conn: &mut CdpConnection,
    sid: &str,
    pending: Option<PendingCanvasVisualProbe>,
    cancel: Option<&CancellationToken>,
) -> Option<VisualDeltaVerdict> {
    let p = pending?;
    let _ = conn.send_cdp(
        "Runtime.evaluate",
        json!({
            "expression": "new Promise(r => requestAnimationFrame(() => requestAnimationFrame(() => r(true))))",
            "awaitPromise": true,
            "returnByValue": true
        }),
        Some(sid),
        Duration::from_secs(2),
        cancel,
    );
    let after = capture_cdp_clip_visual_digest(conn, sid, p.clip, cancel)?;
    Some(evaluate_visual_frame_delta(p.surface_kind, &p.before, &after, p.clip))
}

fn capture_cdp_clip_visual_digest(
    conn: &mut CdpConnection,
    sid: &str,
    clip: VisualProbeClip,
    cancel: Option<&CancellationToken>,
) -> Option<VisualFrameDigest> {
    let res = conn
        .send_cdp(
            "Page.captureScreenshot",
            json!({
                "format": "png",
                "fromSurface": true,
                "optimizeForSpeed": true,
                "clip": { "x": clip.x, "y": clip.y, "width": clip.width, "height": clip.height, "scale": 1 }
            }),
            Some(sid),
            Duration::from_secs(4),
            cancel,
        )
        .ok()?;
    let b64 = res.get("data").and_then(Value::as_str)?;
    let bytes = decode_base64_std(b64).ok()?;
    Some(compute_visual_frame_digest(&bytes))
}

/// Fallback locator that pierces **closed Shadow DOM** (`attachShadow({ mode: 'closed' })`)
/// via Blink's `DOM.getDocument(depth: -1, pierce: true)` + `DOM.getBoxModel`, enabling clicks
/// and drags on elements invisible to page JavaScript (`document.querySelector` / `el.shadowRoot`).
pub(crate) fn resolve_closed_shadow_target_cdp(
    conn: &mut CdpConnection,
    sid: &str,
    selector: Option<&str>,
    label: Option<&str>,
    role: Option<&str>,
    nth: usize,
    cancel: Option<&CancellationToken>,
) -> Result<Option<(f64, f64, Value)>, String> {
    if selector.is_none() && label.is_none() && role.is_none() {
        return Ok(None);
    }
    let _ = conn.send_cdp("DOM.enable", json!({}), Some(sid), Duration::from_secs(2), cancel);
    let Ok(doc) = conn.send_cdp(
        "DOM.getDocument",
        json!({ "depth": -1, "pierce": true }),
        Some(sid),
        Duration::from_secs(4),
        cancel,
    ) else {
        return Ok(None);
    };
    let Some(root) = doc.get("root") else {
        return Ok(None);
    };
    let mut matches: Vec<(i64, String, String, String, String)> = Vec::new();
    let mut visited = 0usize;
    collect_closed_shadow_matches(root, false, selector, label, role, &mut visited, &mut matches);
    let Some((backend_id, tag, id, resolved_role, resolved_label)) = matches.get(nth).or_else(|| matches.first()).cloned() else {
        return Ok(None);
    };
    let _ = conn.send_cdp(
        "DOM.scrollIntoViewIfNeeded",
        json!({ "backendNodeId": backend_id }),
        Some(sid),
        Duration::from_secs(2),
        cancel,
    );
    let Ok(bm) = conn.send_cdp(
        "DOM.getBoxModel",
        json!({ "backendNodeId": backend_id }),
        Some(sid),
        Duration::from_secs(2),
        cancel,
    ) else {
        return Ok(None);
    };
    let quad = bm
        .pointer("/model/border")
        .or_else(|| bm.pointer("/model/content"))
        .and_then(Value::as_array)
        .filter(|q| q.len() >= 8);
    let Some(q) = quad else {
        return Ok(None);
    };
    let xs = [q[0].as_f64().unwrap_or(0.0), q[2].as_f64().unwrap_or(0.0), q[4].as_f64().unwrap_or(0.0), q[6].as_f64().unwrap_or(0.0)];
    let ys = [q[1].as_f64().unwrap_or(0.0), q[3].as_f64().unwrap_or(0.0), q[5].as_f64().unwrap_or(0.0), q[7].as_f64().unwrap_or(0.0)];
    let (min_x, max_x) = (xs.iter().copied().fold(f64::INFINITY, f64::min), xs.iter().copied().fold(f64::NEG_INFINITY, f64::max));
    let (min_y, max_y) = (ys.iter().copied().fold(f64::INFINITY, f64::min), ys.iter().copied().fold(f64::NEG_INFINITY, f64::max));
    let w = (max_x - min_x).max(0.0);
    let h = (max_y - min_y).max(0.0);
    if w < 2.0 || h < 2.0 {
        return Ok(None);
    }
    let cx = ((min_x + max_x) / 2.0).round();
    let cy = ((min_y + max_y) / 2.0).round();
    let meta = json!({
        "found": true,
        "x": cx,
        "y": cy,
        "width": w.round(),
        "height": h.round(),
        "bounds": [min_x.round(), min_y.round(), w.round(), h.round()],
        "id": id,
        "tag": tag,
        "role": resolved_role,
        "label": resolved_label,
        "backendNodeId": backend_id,
        "closedShadowPierced": true,
        "surfaceKind": "closed_shadow_host",
        "disabled": false,
        "occluded": false,
        "isDraggable": false,
        "isPassword": false
    });
    Ok(Some((cx, cy, meta)))
}

fn collect_closed_shadow_matches(
    node: &Value,
    in_closed_shadow: bool,
    selector: Option<&str>,
    label: Option<&str>,
    role: Option<&str>,
    visited: &mut usize,
    out: &mut Vec<(i64, String, String, String, String)>,
) {
    if *visited >= 2_500 || out.len() >= 16 {
        return;
    }
    *visited += 1;
    let node_type = node.get("nodeType").and_then(Value::as_i64).unwrap_or(0);
    if in_closed_shadow && node_type == 1 {
        let tag = node.get("nodeName").and_then(Value::as_str).unwrap_or("").to_ascii_uppercase();
        let id = cdp_attr_value(node, "id").to_string();
        let cls = cdp_attr_value(node, "class");
        let aria_label = cdp_attr_value(node, "aria-label");
        let attr_role = cdp_attr_value(node, "role").to_ascii_lowercase();
        let eff_role = if !attr_role.is_empty() {
            attr_role
        } else {
            match tag.as_str() {
                "BUTTON" => "button".to_string(),
                "A" => "link".to_string(),
                "INPUT" => "textbox".to_string(),
                _ => tag.to_ascii_lowercase(),
            }
        };
        let text = collect_cdp_node_text(node);
        let eff_label = if !aria_label.is_empty() { aria_label.to_string() } else { text };
        let sel_ok = selector.is_none_or(|s| {
            let st = s.trim();
            if let Some(want_id) = st.strip_prefix('#') {
                id.eq_ignore_ascii_case(want_id)
            } else if let Some(want_cls) = st.strip_prefix('.') {
                cls.split_whitespace().any(|c| c.eq_ignore_ascii_case(want_cls))
            } else {
                tag.eq_ignore_ascii_case(st)
            }
        });
        let role_ok = role.is_none_or(|r| eff_role.eq_ignore_ascii_case(r.trim()));
        let lbl_ok = label.is_none_or(|l| {
            let nl = l.trim().to_ascii_lowercase();
            let el = eff_label.trim().to_ascii_lowercase();
            el == nl || (!el.is_empty() && el.contains(&nl))
        });
        if sel_ok && role_ok && lbl_ok {
            if let Some(bid) = node.get("backendNodeId").and_then(Value::as_i64).filter(|&b| b > 0) {
                out.push((bid, tag, id, eff_role, eff_label));
            }
        }
    }
    if let Some(srs) = node.get("shadowRoots").and_then(Value::as_array) {
        for sr in srs {
            let is_closed = sr
                .get("shadowRootType")
                .and_then(Value::as_str)
                .is_some_and(|t| t.eq_ignore_ascii_case("closed"));
            collect_closed_shadow_matches(sr, in_closed_shadow || is_closed, selector, label, role, visited, out);
        }
    }
    if let Some(children) = node.get("children").and_then(Value::as_array) {
        for ch in children {
            collect_closed_shadow_matches(ch, in_closed_shadow, selector, label, role, visited, out);
        }
    }
}

fn collect_cdp_node_text(node: &Value) -> String {
    let mut parts = Vec::new();
    if let Some(children) = node.get("children").and_then(Value::as_array) {
        for ch in children {
            if ch.get("nodeType").and_then(Value::as_i64) == Some(3) {
                if let Some(v) = ch.get("nodeValue").and_then(Value::as_str) {
                    let t = v.trim();
                    if !t.is_empty() {
                        parts.push(t.to_string());
                    }
                }
            }
        }
    }
    parts.join(" ")
}
