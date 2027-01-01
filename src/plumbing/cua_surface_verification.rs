// [LAYER: PLUMBING]
//! Pure stateless Closed-Shadow / Canvas / WebGL Surface Classification, Clipped Visual
//! Framebuffer Digest Comparison, and Blink `DOM.getNodeForLocation` Hit-Test Verification.
//! Zero I/O, zero external image crates, deterministic FNV-1a framebuffer fingerprinting.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Classification of the resolved browser rendering surface behind a target coordinate/element.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CuaSurfaceKind {
    StandardDom,
    #[serde(rename = "canvas_2d")]
    Canvas2d,
    #[serde(rename = "webgl")]
    WebGl,
    #[serde(rename = "webgl2")]
    WebGl2,
    #[serde(rename = "webgpu")]
    WebGpu,
    SvgCanvas,
    ClosedShadowHost,
}

impl CuaSurfaceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::StandardDom => "standard_dom",
            Self::Canvas2d => "canvas_2d",
            Self::WebGl => "webgl",
            Self::WebGl2 => "webgl2",
            Self::WebGpu => "webgpu",
            Self::SvgCanvas => "svg_canvas",
            Self::ClosedShadowHost => "closed_shadow_host",
        }
    }

    pub fn parse(raw: &str) -> Self {
        let s = raw.trim();
        if s.eq_ignore_ascii_case("canvas")
            || s.eq_ignore_ascii_case("canvas_2d")
            || s.eq_ignore_ascii_case("2d")
        {
            Self::Canvas2d
        } else if s.eq_ignore_ascii_case("webgl") {
            Self::WebGl
        } else if s.eq_ignore_ascii_case("webgl2") {
            Self::WebGl2
        } else if s.eq_ignore_ascii_case("webgpu") {
            Self::WebGpu
        } else if s.eq_ignore_ascii_case("svg") || s.eq_ignore_ascii_case("svg_canvas") {
            Self::SvgCanvas
        } else if s.eq_ignore_ascii_case("closed_shadow")
            || s.eq_ignore_ascii_case("closed_shadow_host")
        {
            Self::ClosedShadowHost
        } else {
            Self::StandardDom
        }
    }

    /// True when the surface renders state visually into pixels rather than mutating standard DOM nodes.
    pub fn requires_visual_delta_probe(&self) -> bool {
        matches!(self, Self::Canvas2d | Self::WebGl | Self::WebGl2 | Self::WebGpu | Self::SvgCanvas)
    }
}

/// Bounded viewport clip rectangle for fast `Page.captureScreenshot` visual delta probes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VisualProbeClip {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Computes a bounded clip rectangle centered around a click point `(x, y)`.
pub fn compute_click_visual_probe_clip(x: f64, y: f64, vp_w: f64, vp_h: f64) -> VisualProbeClip {
    let vw = if vp_w.is_finite() && vp_w >= 32.0 { vp_w } else { 1280.0 };
    let vh = if vp_h.is_finite() && vp_h >= 32.0 { vp_h } else { 800.0 };
    let half = 96.0;
    let x0 = (x - half).clamp(0.0, (vw - 32.0).max(0.0));
    let y0 = (y - half).clamp(0.0, (vh - 32.0).max(0.0));
    let x1 = (x + half).clamp(x0 + 32.0, vw);
    let y1 = (y + half).clamp(y0 + 32.0, vh);
    VisualProbeClip {
        x: x0.floor(),
        y: y0.floor(),
        width: (x1 - x0).ceil().clamp(32.0, 512.0),
        height: (y1 - y0).ceil().clamp(32.0, 512.0),
    }
}

/// Computes a bounded clip rectangle spanning a drag gesture from `from` to `to` with margin.
pub fn compute_drag_visual_probe_clip(
    from: (f64, f64),
    to: (f64, f64),
    vp_w: f64,
    vp_h: f64,
) -> VisualProbeClip {
    let vw = if vp_w.is_finite() && vp_w >= 32.0 { vp_w } else { 1280.0 };
    let vh = if vp_h.is_finite() && vp_h >= 32.0 { vp_h } else { 800.0 };
    let pad = 48.0;
    let x0 = (from.0.min(to.0) - pad).clamp(0.0, (vw - 32.0).max(0.0));
    let y0 = (from.1.min(to.1) - pad).clamp(0.0, (vh - 32.0).max(0.0));
    let x1 = (from.0.max(to.0) + pad).clamp(x0 + 32.0, vw);
    let y1 = (from.1.max(to.1) + pad).clamp(y0 + 32.0, vh);
    VisualProbeClip {
        x: x0.floor(),
        y: y0.floor(),
        width: (x1 - x0).ceil().clamp(32.0, 960.0),
        height: (y1 - y0).ceil().clamp(32.0, 720.0),
    }
}

/// Deterministic digest of a captured clipped PNG/JPEG framebuffer surface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisualFrameDigest {
    pub fnv1a_hex: String,
    pub byte_len: usize,
    pub png_width: u32,
    pub png_height: u32,
}

/// Computes a deterministic 64-bit FNV-1a digest over raw captured image bytes plus PNG dimensions.
pub fn compute_visual_frame_digest(bytes: &[u8]) -> VisualFrameDigest {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let (png_w, png_h) = if bytes.len() >= 24 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h_px = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        (w, h_px)
    } else {
        (0, 0)
    };
    VisualFrameDigest {
        fnv1a_hex: format!("{h:016x}"),
        byte_len: bytes.len(),
        png_width: png_w,
        png_height: png_h,
    }
}

/// Result of comparing pre- and post-action visual frame digests over an opaque canvas/WebGL surface.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisualDeltaVerdict {
    pub surface_kind: CuaSurfaceKind,
    pub visual_delta_verified: bool,
    pub before_hash: String,
    pub after_hash: String,
    pub before_bytes: usize,
    pub after_bytes: usize,
    pub byte_delta: usize,
    pub clip: VisualProbeClip,
}

/// Evaluates whether the clipped framebuffer image changed across a canvas/WebGL interaction.
pub fn evaluate_visual_frame_delta(
    surface_kind: CuaSurfaceKind,
    before: &VisualFrameDigest,
    after: &VisualFrameDigest,
    clip: VisualProbeClip,
) -> VisualDeltaVerdict {
    let valid = before.byte_len > 0 && after.byte_len > 0;
    let changed = valid && (before.fnv1a_hex != after.fnv1a_hex || before.byte_len != after.byte_len);
    VisualDeltaVerdict {
        surface_kind,
        visual_delta_verified: changed,
        before_hash: before.fnv1a_hex.clone(),
        after_hash: after.fnv1a_hex.clone(),
        before_bytes: before.byte_len,
        after_bytes: after.byte_len,
        byte_delta: before.byte_len.abs_diff(after.byte_len),
        clip,
    }
}

/// Pure assessment of Blink's `DOM.getNodeForLocation` + `DOM.describeNode(pierce: true)` response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CdpHitTestAssessment {
    pub hit_node_name: String,
    pub hit_id: String,
    pub hit_role: String,
    pub hit_aria_label: String,
    pub inside_closed_shadow: bool,
    pub surface_kind: CuaSurfaceKind,
    pub occluded: bool,
    pub occluded_by: String,
}

/// Extracts a named attribute from CDP's flat `[k0, v0, k1, v1, ...]` attribute array.
pub fn cdp_attr_value<'a>(node: &'a Value, attr_name: &str) -> &'a str {
    let Some(arr) = node.get("attributes").and_then(Value::as_array) else {
        return "";
    };
    let mut i = 0;
    while i + 1 < arr.len() {
        if arr[i].as_str().is_some_and(|k| k.eq_ignore_ascii_case(attr_name)) {
            return arr[i + 1].as_str().unwrap_or("");
        }
        i += 2;
    }
    ""
}

/// Classifies Blink's engine-level hit-test result at `(x, y)` against the resolved target metadata.
/// Catches **closed Shadow DOM** overlays (`dialog`, `aria-modal="true"`, backdrop blockers) that
/// page JS `document.elementFromPoint` cannot see inside, while avoiding false occlusion on `<canvas>`.
pub fn assess_cdp_hit_test_node(
    described_node: &Value,
    target_meta: &Value,
    is_coordinate_only: bool,
) -> CdpHitTestAssessment {
    let raw_name = described_node
        .get("nodeName")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_uppercase();
    let hit_id = cdp_attr_value(described_node, "id").to_string();
    let hit_role = cdp_attr_value(described_node, "role").to_ascii_lowercase();
    let hit_aria = cdp_attr_value(described_node, "aria-label").to_string();
    let hit_modal = cdp_attr_value(described_node, "aria-modal").eq_ignore_ascii_case("true");
    let hit_class = cdp_attr_value(described_node, "class").to_ascii_lowercase();
    let shadow_type = described_node
        .get("shadowRootType")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    let inside_closed_shadow = shadow_type == "closed"
        || described_node.get("isInsideClosedShadow").and_then(Value::as_bool) == Some(true);

    let existing_surface = CuaSurfaceKind::parse(
        target_meta.get("surfaceKind").and_then(Value::as_str).unwrap_or(""),
    );
    let surface_kind = if raw_name == "CANVAS" {
        if existing_surface.requires_visual_delta_probe() {
            existing_surface
        } else {
            CuaSurfaceKind::Canvas2d
        }
    } else if raw_name == "SVG" && existing_surface == CuaSurfaceKind::StandardDom {
        CuaSurfaceKind::SvgCanvas
    } else if inside_closed_shadow && existing_surface == CuaSurfaceKind::StandardDom {
        CuaSurfaceKind::ClosedShadowHost
    } else {
        existing_surface
    };

    let target_tag = target_meta.get("tag").and_then(Value::as_str).unwrap_or("").to_ascii_uppercase();
    let target_id = target_meta.get("id").and_then(Value::as_str).unwrap_or("");
    let target_backend = target_meta.get("backendNodeId").and_then(Value::as_i64);
    let hit_backend = described_node.get("backendNodeId").and_then(Value::as_i64);
    let is_overlay_blocker = raw_name == "DIALOG"
        || hit_modal
        || matches!(hit_role.as_str(), "dialog" | "alertdialog")
        || hit_class.contains("backdrop")
        || hit_class.contains("modal-overlay")
        || hit_class.contains("cookie-banner");

    let mut occluded = false;
    let mut occluded_by = String::new();
    let same_backend = target_backend.is_some() && target_backend == hit_backend;
    let same_id = !target_id.is_empty() && !hit_id.is_empty() && target_id == hit_id;

    if !raw_name.is_empty() && !same_backend && !same_id {
        let overlay_blocks_non_dialog = is_overlay_blocker
            && target_tag != "DIALOG"
            && !matches!(
                target_meta.get("role").and_then(Value::as_str),
                Some("dialog" | "alertdialog")
            );
        let non_canvas_blocks_canvas =
            !is_coordinate_only && target_tag == "CANVAS" && raw_name != "CANVAS";
        if overlay_blocks_non_dialog || non_canvas_blocks_canvas {
            occluded = true;
            occluded_by = format_hit_blocker(&raw_name, &hit_role, &hit_aria, &hit_id, inside_closed_shadow);
        } else if !is_coordinate_only
            && inside_closed_shadow
            && target_meta.get("closedShadowPierced").and_then(Value::as_bool) != Some(true)
            && !target_tag.is_empty()
            && !target_tag.contains('-')
        {
            // Target is a light-DOM element, yet Blink's layout hit-test struck a node inside a
            // closed Shadow DOM positioned on top of it (invisible to page JS elementFromPoint!).
            occluded = true;
            occluded_by = format_hit_blocker(&raw_name, &hit_role, &hit_aria, &hit_id, true);
        }
    }

    CdpHitTestAssessment {
        hit_node_name: raw_name,
        hit_id,
        hit_role,
        hit_aria_label: hit_aria,
        inside_closed_shadow,
        surface_kind,
        occluded,
        occluded_by,
    }
}

fn format_hit_blocker(tag: &str, role: &str, aria: &str, id: &str, closed_shadow: bool) -> String {
    let prefix = if closed_shadow { "closed-shadow " } else { "" };
    let kind = if !role.is_empty() { role } else { tag };
    let name = if !aria.is_empty() { aria } else if !id.is_empty() { id } else { "" };
    if name.is_empty() {
        format!("{prefix}{kind}")
    } else {
        format!("{prefix}{kind} \"{name}\"")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn visual_frame_digest_detects_canvas_framebuffer_mutation() {
        let clip = compute_drag_visual_probe_clip((120.0, 140.0), (420.0, 260.0), 1280.0, 800.0);
        assert!(clip.width >= 300.0 && clip.height >= 120.0);
        let before = compute_visual_frame_digest(b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x01\x00\x00\x00\x00\x80AAA");
        let same = compute_visual_frame_digest(b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x01\x00\x00\x00\x00\x80AAA");
        let after = compute_visual_frame_digest(b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x01\x00\x00\x00\x00\x80BBB");
        assert_eq!((before.png_width, before.png_height), (256, 128));
        assert!(!evaluate_visual_frame_delta(CuaSurfaceKind::WebGl, &before, &same, clip).visual_delta_verified);
        let changed = evaluate_visual_frame_delta(CuaSurfaceKind::WebGl, &before, &after, clip);
        assert!(changed.visual_delta_verified);
        assert_ne!(changed.before_hash, changed.after_hash);
    }

    #[test]
    fn blink_hit_test_catches_closed_shadow_modal_occlusion_and_canvas_overlay() {
        let hit = json!({
            "nodeName": "DIV",
            "backendNodeId": 99,
            "isInsideClosedShadow": true,
            "attributes": ["role", "dialog", "aria-modal", "true", "aria-label", "Privacy Gate"]
        });
        let target = json!({ "tag": "BUTTON", "id": "buy-btn", "role": "button", "label": "Buy" });
        let res = assess_cdp_hit_test_node(&hit, &target, false);
        assert!(res.occluded);
        assert!(res.occluded_by.contains("closed-shadow"));
        assert!(res.occluded_by.contains("Privacy Gate"));

        let canvas_hit = json!({ "nodeName": "CANVAS", "backendNodeId": 44, "attributes": ["id", "figma-canvas"] });
        let canvas_target = json!({ "source": "coordinates", "x": 300, "y": 240 });
        let cv = assess_cdp_hit_test_node(&canvas_hit, &canvas_target, true);
        assert!(!cv.occluded);
        assert_eq!(cv.surface_kind, CuaSurfaceKind::Canvas2d);
    }
}
