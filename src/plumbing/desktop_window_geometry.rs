// [LAYER: PLUMBING]
//! Pure deterministic macOS window-selection and canvas polyline-stroke geometry helpers.
//! Zero I/O, zero FFI, 100% unit-testable:
//! - Selects the exact target application window (`CGWindowID`) for window-isolated screenshots
//!   even when the user switches to another foreground app (e.g., IDE/Terminal).
//! - Densifies arbitrary multi-point polylines into smooth evenly spaced HID drag samples with
//!   optional window-relative coordinate translation and strict safety bounds.

use serde::{Deserialize, Serialize};

/// Maximum independent polylines accepted in a single `draw_strokes` / `stroke_path` call.
pub const MAX_CANVAS_STROKES_PER_CALL: usize = 64;
/// Maximum input waypoints across all polylines in a single `draw_strokes` call.
pub const MAX_CANVAS_INPUT_POINTS_PER_CALL: usize = 512;
/// Maximum densified HID samples emitted per polyline (prevents HID tap flooding).
pub const MAX_CANVAS_SAMPLES_PER_STROKE: usize = 1024;
/// Default spacing (in points) between consecutive `LEFT_MOUSE_DRAGGED` samples for smooth brushes.
pub const DEFAULT_STROKE_STEP_PX: f64 = 8.0;

/// Serializable descriptor of an on-screen OS window (populated from `CGWindowListCopyWindowInfo`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesktopWindowDescriptor {
    pub window_id: u32,
    pub owner_name: String,
    pub owner_pid: i32,
    pub title: String,
    pub layer: i32,
    /// `[x, y, width, height]` in global macOS display coordinates.
    pub bounds: [f64; 4],
    pub is_onscreen: bool,
}

impl DesktopWindowDescriptor {
    #[inline]
    pub fn width(&self) -> f64 {
        self.bounds[2]
    }

    #[inline]
    pub fn height(&self) -> f64 {
        self.bounds[3]
    }

    #[inline]
    pub fn area(&self) -> f64 {
        self.width().max(0.0) * self.height().max(0.0)
    }

    #[inline]
    pub fn is_standard_visible_window(&self) -> bool {
        self.is_onscreen
            && self.layer == 0
            && self.width() >= 32.0
            && self.height() >= 32.0
    }
}

fn app_name_match_rank(owner: &str, requested: &str) -> Option<u8> {
    let o = owner.trim().to_ascii_lowercase();
    let r = requested.trim().to_ascii_lowercase();
    if o.is_empty() || r.is_empty() {
        return None;
    }
    if o == r {
        return Some(0);
    }
    let o_base = o.strip_suffix(".app").unwrap_or(&o);
    let r_base = r.strip_suffix(".app").unwrap_or(&r);
    if o_base == r_base {
        return Some(0);
    }
    if o_base.starts_with(r_base) || r_base.starts_with(o_base) {
        return Some(1);
    }
    if o_base.contains(r_base) || r_base.contains(o_base) {
        return Some(2);
    }
    None
}

/// Deterministically selects the best matching on-screen application window from `windows`
/// (expected in front-to-back Z-order as returned by `CGWindowListCopyWindowInfo`).
///
/// Priority:
/// 1. Exact `explicit_window_id` if provided.
/// 2. Standard layer-0 visible windows (`>= 32×32`) matching `app_filter` (exact > prefix > contains)
///    and optional `title_filter` (case-insensitive substring).
/// 3. Among matching windows, skips tiny floating palettes (`< 240×180`) when a primary document
///    window exists for the same app, otherwise picks the frontmost match.
pub fn select_target_window<'a>(
    windows: &'a [DesktopWindowDescriptor],
    app_filter: Option<&str>,
    title_filter: Option<&str>,
    explicit_window_id: Option<u32>,
) -> Option<&'a DesktopWindowDescriptor> {
    if let Some(wid) = explicit_window_id {
        return windows.iter().find(|w| w.window_id == wid && w.width() >= 16.0 && w.height() >= 16.0);
    }
    let req_app = app_filter.map(str::trim).filter(|s| !s.is_empty());
    let req_title = title_filter.map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty());

    let mut candidates: Vec<(u8, usize, &DesktopWindowDescriptor)> = Vec::new();
    for (z_idx, win) in windows.iter().enumerate() {
        if !win.is_standard_visible_window() {
            continue;
        }
        let app_rank = match req_app {
            Some(app) => match app_name_match_rank(&win.owner_name, app) {
                Some(r) => r,
                None => continue,
            },
            None => 0,
        };
        if let Some(ref tf) = req_title {
            if !win.title.to_ascii_lowercase().contains(tf) {
                continue;
            }
        }
        candidates.push((app_rank, z_idx, win));
    }
    if candidates.is_empty() {
        return None;
    }
    let best_rank = candidates.iter().map(|(r, _, _)| *r).min().unwrap_or(0);
    let tier: Vec<(usize, &DesktopWindowDescriptor)> = candidates
        .into_iter()
        .filter(|(r, _, _)| *r == best_rank)
        .map(|(_, z, w)| (z, w))
        .collect();

    // Prefer the frontmost substantial document window (>= 240x180) over tiny tool palettes/dialogs.
    if let Some((_, primary)) = tier
        .iter()
        .find(|(_, w)| w.width() >= 240.0 && w.height() >= 180.0)
    {
        return Some(*primary);
    }
    tier.first().map(|(_, w)| *w)
}

/// Densifies a polyline `points` into evenly spaced coordinates (max spacing `max_step_px`) so
/// raster painting engines (GIMP, Photoshop, Figma, Procreate) render smooth continuous strokes.
/// When `window_origin` is `Some((wx, wy))`, input coordinates are treated as window-relative
/// offsets and translated into global macOS display coordinates.
pub fn plan_polyline_stroke_samples(
    points: &[(f64, f64)],
    max_step_px: f64,
    window_origin: Option<(f64, f64)>,
) -> Result<Vec<(f64, f64)>, String> {
    if points.len() < 2 {
        return Err("STROKE_TOO_SHORT: each stroke polyline requires at least 2 [x, y] points".into());
    }
    let (ox, oy) = window_origin.unwrap_or((0.0, 0.0));
    let step = if max_step_px.is_finite() {
        max_step_px.clamp(2.0, 64.0)
    } else {
        DEFAULT_STROKE_STEP_PX
    };
    let mut translated = Vec::with_capacity(points.len());
    for &(px, py) in points {
        if !px.is_finite() || !py.is_finite() {
            return Err("INVALID_COORD: non-finite stroke point".into());
        }
        let gx = px + ox;
        let gy = py + oy;
        if gx.abs() > 16_384.0 || gy.abs() > 16_384.0 {
            return Err(format!("INVALID_COORD: stroke point ({gx:.1}, {gy:.1}) out of display bounds"));
        }
        translated.push((gx, gy));
    }

    let mut out = Vec::with_capacity(translated.len() * 4);
    out.push(translated[0]);
    for seg in translated.windows(2) {
        let (x0, y0) = seg[0];
        let (x1, y1) = seg[1];
        let dist = (x1 - x0).hypot(y1 - y0);
        if dist < 0.5 {
            continue;
        }
        let subdivs = (dist / step).ceil().max(1.0) as usize;
        let rem_cap = MAX_CANVAS_SAMPLES_PER_STROKE.saturating_sub(out.len());
        if rem_cap == 0 {
            break;
        }
        let eff_subdivs = subdivs.min(rem_cap);
        for i in 1..=eff_subdivs {
            let u = i as f64 / eff_subdivs as f64;
            out.push((x0 + (x1 - x0) * u, y0 + (y1 - y0) * u));
        }
    }
    if out.len() < 2 {
        out.push(*translated.last().unwrap());
    }
    Ok(out)
}

/// Computes the exact Retina pixel crop rectangle `(x, y, width, height)` for a window's logical
/// `win_bounds: [wx, wy, ww, wh]` inside a full-display capture of size `image_px` over a display
/// with logical bounds `display_bounds: [dx, dy, dw, dh]`. Returns `None` if invalid or off-display.
pub fn compute_window_crop_rect_px(
    win_bounds: [f64; 4],
    display_bounds: [f64; 4],
    image_px: (u32, u32),
) -> Option<(u32, u32, u32, u32)> {
    let [dx, dy, dw, dh] = display_bounds;
    let (iw, ih) = image_px;
    if !dx.is_finite() || !dy.is_finite() || !dw.is_finite() || !dh.is_finite() || dw < 64.0 || dh < 64.0 || iw < 64 || ih < 64 {
        return None;
    }
    let scale_x = (iw as f64) / dw;
    let scale_y = (ih as f64) / dh;
    let rx0 = win_bounds[0] - dx;
    let ry0 = win_bounds[1] - dy;
    let rx1 = (win_bounds[0] + win_bounds[2]) - dx;
    let ry1 = (win_bounds[1] + win_bounds[3]) - dy;
    let x0 = (rx0 * scale_x).round().clamp(0.0, (iw - 1) as f64) as u32;
    let y0 = (ry0 * scale_y).round().clamp(0.0, (ih - 1) as f64) as u32;
    let x1 = (rx1 * scale_x).round().clamp(0.0, iw as f64) as u32;
    let y1 = (ry1 * scale_y).round().clamp(0.0, ih as f64) as u32;
    let cw = x1.saturating_sub(x0);
    let ch = y1.saturating_sub(y0);
    if cw < 32 || ch < 32 {
        return None;
    }
    Some((x0, y0, cw, ch))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_win(id: u32, owner: &str, title: &str, layer: i32, w: f64, h: f64) -> DesktopWindowDescriptor {
        DesktopWindowDescriptor {
            window_id: id,
            owner_name: owner.into(),
            owner_pid: 100 + id as i32,
            title: title.into(),
            layer,
            bounds: [0.0, 25.0, w, h],
            is_onscreen: true,
        }
    }

    #[test]
    fn select_target_window_isolates_background_app_even_when_ide_is_frontmost() {
        let wins = vec![
            mk_win(10, "Antigravity", "HEAV3NS-MICRO copy", 0, 1440.0, 900.0),
            mk_win(11, "GIMP", "Tool Palette", 0, 180.0, 120.0),
            mk_win(12, "GIMP", "*[Untitled]-2.0 – GIMP", 0, 1440.0, 860.0),
            mk_win(13, "Google Chrome", "Figma", 0, 1280.0, 800.0),
        ];
        // Requesting GIMP ignores frontmost Antigravity AND skips tiny palette to pick main canvas window!
        let picked = select_target_window(&wins, Some("GIMP"), None, None).expect("match GIMP");
        assert_eq!(picked.window_id, 12);
        assert_eq!(picked.owner_name, "GIMP");

        // Requesting Chrome ignores frontmost Antigravity & GIMP!
        let chrome = select_target_window(&wins, Some("Chrome"), None, None).expect("match Chrome");
        assert_eq!(chrome.window_id, 13);

        // Missing app fails closed with None instead of returning wrong window!
        assert!(select_target_window(&wins, Some("Blender"), None, None).is_none());
    }

    #[test]
    fn plan_polyline_stroke_samples_densifies_and_translates_window_relative_coords() {
        let pts = vec![(10.0, 20.0), (90.0, 20.0), (90.0, 60.0)];
        let samples = plan_polyline_stroke_samples(&pts, 8.0, Some((100.0, 50.0))).unwrap();
        assert_eq!(samples.first().copied(), Some((110.0, 70.0)));
        assert_eq!(samples.last().copied(), Some((190.0, 110.0)));
        // 80px horizontal (10 steps) + 40px vertical (5 steps) + start = 16 samples
        assert_eq!(samples.len(), 16);
        assert!(plan_polyline_stroke_samples(&[(1.0, 2.0)], 8.0, None).is_err());
        assert!(plan_polyline_stroke_samples(&[(f64::NAN, 0.0), (1.0, 1.0)], 8.0, None).is_err());
    }

    #[test]
    fn compute_window_crop_rect_px_scales_retina_and_clamps_bounds() {
        let crop = compute_window_crop_rect_px([0.0, 26.0, 1312.0, 731.0], [0.0, 0.0, 1312.0, 848.0], (2624, 1696)).unwrap();
        assert_eq!(crop, (0, 52, 2624, 1462));
        // Secondary display offset + negative clamping
        let clamped = compute_window_crop_rect_px([1420.0, 10.0, 420.0, 300.0], [1440.0, 0.0, 1000.0, 800.0], (2000, 1600)).unwrap();
        assert_eq!(clamped, (0, 20, 800, 600));
    }
}
