// [LAYER: PLUMBING]
//! Pure-Rust 8-bit PNG decoder (`flate2` + IEEE CRC32), decoded RGBA crop Pixel Guard
//! with real `(dx, dy)` template-relocation search, and connected-component + IoU NMS
//! visual Set-of-Marks UI region perception (zero Python/PyTorch/external-image-crate deps).

use crate::plumbing::crc32::crc32;
use flate2::read::ZlibDecoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;

pub const MAX_PERCEPTION_IMAGE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_PERCEPTION_DIMENSION: u32 = 8192;
pub const MAX_PERCEPTION_PIXELS: u64 = 32_000_000;
const MAX_DECOMPRESSED_PNG_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct DecodedRgbaImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

fn paeth_predictor(a: u8, b: u8, c: u8) -> u8 {
    let p = a as i32 + b as i32 - c as i32;
    let pa = (p - a as i32).abs();
    let pb = (p - b as i32).abs();
    let pc = (p - c as i32).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Decodes standard non-interlaced 8-bit PNG images (Grayscale, RGB, GrayAlpha, RGBA) into RGBA8
/// using only `flate2` + IEEE CRC32.
pub fn decode_png_rgba(png_bytes: &[u8]) -> Result<DecodedRgbaImage, String> {
    if png_bytes.len() > MAX_PERCEPTION_IMAGE_BYTES {
        return Err("image exceeds MAX_PERCEPTION_IMAGE_BYTES (8 MiB)".into());
    }
    const PNG_SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
    if png_bytes.len() < 33 || png_bytes[..8] != PNG_SIG {
        return Err("invalid PNG signature".into());
    }
    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut color_type = 0u8;
    let mut saw_ihdr = false;
    let mut idat = Vec::new();

    while pos + 12 <= png_bytes.len() {
        let len = u32::from_be_bytes([
            png_bytes[pos],
            png_bytes[pos + 1],
            png_bytes[pos + 2],
            png_bytes[pos + 3],
        ]) as usize;
        let ctype = &png_bytes[pos + 4..pos + 8];
        let data_start = pos + 8;
        let data_end = data_start
            .checked_add(len)
            .ok_or_else(|| "PNG chunk length overflow".to_string())?;
        let crc_end = data_end
            .checked_add(4)
            .ok_or_else(|| "PNG chunk CRC overflow".to_string())?;
        if crc_end > png_bytes.len() {
            return Err("truncated PNG chunk".into());
        }
        let expected_crc = u32::from_be_bytes([
            png_bytes[data_end],
            png_bytes[data_end + 1],
            png_bytes[data_end + 2],
            png_bytes[data_end + 3],
        ]);
        let actual_crc = crc32(&png_bytes[pos + 4..data_end]);
        if actual_crc != expected_crc {
            return Err("PNG chunk CRC mismatch".into());
        }
        let chunk = &png_bytes[data_start..data_end];
        match ctype {
            b"IHDR" => {
                if chunk.len() != 13 {
                    return Err("malformed IHDR chunk".into());
                }
                width = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                height = u32::from_be_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
                let bit_depth = chunk[8];
                color_type = chunk[9];
                let interlace = chunk[12];
                if width == 0
                    || height == 0
                    || width > MAX_PERCEPTION_DIMENSION
                    || height > MAX_PERCEPTION_DIMENSION
                    || (width as u64) * (height as u64) > MAX_PERCEPTION_PIXELS
                {
                    return Err("PNG dimensions exceed perception bounds".into());
                }
                if bit_depth != 8 || interlace != 0 {
                    return Err("only non-interlaced 8-bit PNG images are supported".into());
                }
                saw_ihdr = true;
            }
            b"IDAT" => {
                if idat.len().saturating_add(chunk.len()) > MAX_PERCEPTION_IMAGE_BYTES {
                    return Err("IDAT stream exceeds maximum bound".into());
                }
                idat.extend_from_slice(chunk);
            }
            b"IEND" => break,
            _ => {}
        }
        pos = crc_end;
    }

    if !saw_ihdr || idat.is_empty() {
        return Err("PNG missing IHDR or IDAT".into());
    }
    let bpp: usize = match color_type {
        0 => 1,
        2 => 3,
        4 => 2,
        6 => 4,
        other => return Err(format!("unsupported PNG color type {other}")),
    };
    let stride = (width as usize)
        .checked_mul(bpp)
        .ok_or_else(|| "PNG stride overflow".to_string())?;
    let expected_raw = (height as usize)
        .checked_mul(stride + 1)
        .ok_or_else(|| "PNG raw buffer overflow".to_string())?;
    if expected_raw > MAX_DECOMPRESSED_PNG_BYTES {
        return Err("PNG decompressed buffer exceeds 64 MiB cap".into());
    }

    let mut decoder = ZlibDecoder::new(idat.as_slice());
    let mut raw = Vec::with_capacity(expected_raw.min(4 * 1024 * 1024));
    let mut limited = (&mut decoder).take((expected_raw + 1) as u64);
    limited
        .read_to_end(&mut raw)
        .map_err(|e| format!("PNG zlib inflate failed: {e}"))?;
    if raw.len() != expected_raw {
        return Err(format!(
            "PNG decompressed length mismatch: expected {expected_raw}, got {}",
            raw.len()
        ));
    }

    let mut rgba = Vec::with_capacity((width as usize) * (height as usize) * 4);

    #[inline]
    fn unfilter_scanline(filter: u8, src: &[u8], prev: &[u8], cur: &mut [u8], bpp: usize) -> Result<(), String> {
        let stride = src.len();
        match filter {
            0 => cur.copy_from_slice(src),
            1 => {
                cur[..bpp].copy_from_slice(&src[..bpp]);
                for i in bpp..stride {
                    cur[i] = src[i].wrapping_add(cur[i - bpp]);
                }
            }
            2 => {
                for i in 0..stride {
                    cur[i] = src[i].wrapping_add(prev[i]);
                }
            }
            3 => {
                for i in 0..bpp {
                    cur[i] = src[i].wrapping_add(prev[i] >> 1);
                }
                for i in bpp..stride {
                    cur[i] = src[i].wrapping_add(((cur[i - bpp] as u16 + prev[i] as u16) >> 1) as u8);
                }
            }
            4 => {
                for i in 0..bpp {
                    cur[i] = src[i].wrapping_add(paeth_predictor(0, prev[i], 0));
                }
                for i in bpp..stride {
                    cur[i] = src[i].wrapping_add(paeth_predictor(cur[i - bpp], prev[i], prev[i - bpp]));
                }
            }
            other => return Err(format!("invalid PNG filter type {other}")),
        }
        Ok(())
    }

    if color_type == 6 {
        // Fast path for RGBA8 (99% of macOS/Chrome screenshots): decode directly into `rgba`
        // in-place — 0 `prev`/`cur` scanline heap allocations and 0 per-row memcpy into `rgba`.
        rgba.resize((width as usize) * (height as usize) * 4, 0);
        let zero_row = vec![0u8; stride];
        for row in 0..height as usize {
            let row_start = row * (stride + 1);
            let filter = raw[row_start];
            let src = &raw[row_start + 1..row_start + 1 + stride];
            if row == 0 {
                unfilter_scanline(filter, src, &zero_row, &mut rgba[..stride], 4)?;
            } else {
                let (head, tail) = rgba.split_at_mut(row * stride);
                let prev_row = &head[(row - 1) * stride..];
                let cur_row = &mut tail[..stride];
                unfilter_scanline(filter, src, prev_row, cur_row, 4)?;
            }
        }
    } else {
        let mut prev = vec![0u8; stride];
        let mut cur = vec![0u8; stride];
        for row in 0..height as usize {
            let row_start = row * (stride + 1);
            let filter = raw[row_start];
            let src = &raw[row_start + 1..row_start + 1 + stride];
            unfilter_scanline(filter, src, &prev, &mut cur, bpp)?;
            match color_type {
                0 => {
                    for &g in &cur {
                        rgba.extend_from_slice(&[g, g, g, 255]);
                    }
                }
                2 => {
                    for px in cur.chunks_exact(3) {
                        rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
                    }
                }
                4 => {
                    for px in cur.chunks_exact(2) {
                        rgba.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
                    }
                }
                _ => unreachable!(),
            }
            std::mem::swap(&mut prev, &mut cur);
        }
    }

    Ok(DecodedRgbaImage {
        width,
        height,
        rgba,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum PixelGuardVerdict {
    Ok,
    Relocated { dx: i32, dy: i32 },
    Animating,
    RegionChanged,
}

#[allow(clippy::too_many_arguments)]
fn crop_mad_bounded(
    base: &DecodedRgbaImage,
    cur: &DecodedRgbaImage,
    cx: i32,
    cy: i32,
    half: i32,
    dx: i32,
    dy: i32,
    early_exit_mad: Option<f64>,
) -> Option<f64> {
    let oy_start = (-half).max(-cy).max(-cy - dy);
    let oy_end = half
        .min(base.height as i32 - 1 - cy)
        .min(cur.height as i32 - 1 - cy - dy);
    let ox_start = (-half).max(-cx).max(-cx - dx);
    let ox_end = half
        .min(base.width as i32 - 1 - cx)
        .min(cur.width as i32 - 1 - cx - dx);
    if oy_start > oy_end || ox_start > ox_end {
        return None;
    }
    let rows = (oy_end - oy_start + 1) as u64;
    let cols = (ox_end - ox_start + 1) as u64;
    let total_channels = rows * cols * 3;
    let max_sum = early_exit_mad.map(|t| (t * total_channels as f64) as u64 + 1);
    let bw = base.width as usize;
    let cw = cur.width as usize;
    let b_rgba = base.rgba.as_slice();
    let c_rgba = cur.rgba.as_slice();

    let mut sum = 0u64;
    for oy in oy_start..=oy_end {
        let b_row = ((cy + oy) as usize) * bw;
        let c_row = ((cy + oy + dy) as usize) * cw;
        for ox in ox_start..=ox_end {
            let bi = (b_row + (cx + ox) as usize) * 4;
            let ci = (c_row + (cx + ox + dx) as usize) * 4;
            sum += b_rgba[bi].abs_diff(c_rgba[ci]) as u64
                + b_rgba[bi + 1].abs_diff(c_rgba[ci + 1]) as u64
                + b_rgba[bi + 2].abs_diff(c_rgba[ci + 2]) as u64;
        }
        if let Some(limit) = max_sum {
            if sum > limit {
                return None;
            }
        }
    }
    Some(sum as f64 / total_channels as f64)
}

/// Decoded RGBA crop Pixel Guard around `(target_x, target_y)` supporting `Ok`, `Relocated { dx, dy }`,
/// `Animating`, and `RegionChanged`.
pub fn evaluate_pixel_guard_rgba(
    baseline: &DecodedRgbaImage,
    current: &DecodedRgbaImage,
    target_x: u32,
    target_y: u32,
    crop_half_px: u32,
    search_radius: i32,
) -> PixelGuardVerdict {
    if baseline.width == 0
        || baseline.height == 0
        || current.width == 0
        || current.height == 0
    {
        return PixelGuardVerdict::RegionChanged;
    }
    let cx = (target_x.min(baseline.width - 1)) as i32;
    let cy = (target_y.min(baseline.height - 1)) as i32;
    let half = (crop_half_px.clamp(4, 32)) as i32;
    let Some(exact_mad) = crop_mad_bounded(baseline, current, cx, cy, half, 0, 0, None) else {
        return PixelGuardVerdict::RegionChanged;
    };
    if exact_mad <= 2.5 {
        return PixelGuardVerdict::Ok;
    }

    let rad = search_radius.clamp(0, 16);
    if rad > 0 {
        let mut best: Option<(i32, i32, f64)> = None;
        for dy in -rad..=rad {
            for dx in -rad..=rad {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let bound = best.map_or(3.05, |(_, _, bm)| (bm + 0.06).min(3.05));
                if let Some(m) = crop_mad_bounded(baseline, current, cx, cy, half, dx, dy, Some(bound)) {
                    if m <= 3.0 {
                        let better = match best {
                            None => true,
                            Some((bdx, bdy, bm)) => {
                                m + 0.05 < bm
                                    || ((m - bm).abs() <= 0.05
                                        && (dx * dx + dy * dy) < (bdx * bdx + bdy * bdy))
                            }
                        };
                        if better {
                            best = Some((dx, dy, m));
                        }
                    }
                }
            }
        }
        if let Some((dx, dy, _)) = best {
            return PixelGuardVerdict::Relocated { dx, dy };
        }
    }

    if exact_mad <= 18.0 {
        PixelGuardVerdict::Animating
    } else {
        PixelGuardVerdict::RegionChanged
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VisualRegionKind {
    Icon,
    Text,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualRegionBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl VisualRegionBounds {
    pub fn iou(&self, other: &Self) -> f64 {
        let x1 = self.x.max(other.x);
        let y1 = self.y.max(other.y);
        let x2 = (self.x + self.width).min(other.x + other.width);
        let y2 = (self.y + self.height).min(other.y + other.height);
        let inter = (x2 - x1).max(0.0) * (y2 - y1).max(0.0);
        let area_a = self.width.max(0.0) * self.height.max(0.0);
        let area_b = other.width.max(0.0) * other.height.max(0.0);
        let union = (area_a + area_b - inter).max(1e-6);
        inter / union
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedVisualRegion {
    pub id: String,
    pub som_id: u32,
    pub kind: VisualRegionKind,
    pub confidence: f64,
    pub bounds: VisualRegionBounds,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualPerceptionOutput {
    pub schema: String,
    pub image_sha256: String,
    pub width: u32,
    pub height: u32,
    pub action_authority: String,
    pub action_eligible: bool,
    pub regions: Vec<DetectedVisualRegion>,
}

pub fn nms_visual_regions(
    mut regions: Vec<DetectedVisualRegion>,
    iou_threshold: f64,
) -> Vec<DetectedVisualRegion> {
    regions.sort_by(|a, b| {
        b.confidence
            .partial_cmp(&a.confidence)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.id.cmp(&b.id))
    });
    let mut kept: Vec<DetectedVisualRegion> = Vec::new();
    for cand in regions {
        if !kept
            .iter()
            .any(|k| k.bounds.iou(&cand.bounds) > iou_threshold)
        {
            kept.push(cand);
        }
    }
    for (idx, reg) in kept.iter_mut().enumerate() {
        reg.som_id = (idx + 1) as u32;
        reg.id = format!("vis-{}", idx + 1);
    }
    kept
}

/// Pure-Rust connected-component + NMS visual UI region detector over decoded RGBA8 buffers.
pub fn parse_visual_regions_rgba(
    img: &DecodedRgbaImage,
    digest_hex: String,
    min_confidence: f64,
    max_regions: usize,
    action_eligible: bool,
) -> Result<VisualPerceptionOutput, String> {
    let w = img.width;
    let h = img.height;
    if w == 0
        || h == 0
        || w > MAX_PERCEPTION_DIMENSION
        || h > MAX_PERCEPTION_DIMENSION
        || (w as u64) * (h as u64) > MAX_PERCEPTION_PIXELS
    {
        return Err("image dimensions exceed perception bounds".into());
    }
    if img.rgba.len() != (w as usize) * (h as usize) * 4 {
        return Err("RGBA buffer length does not match width * height * 4".into());
    }

    let cell = 8u32;
    let gw = w.div_ceil(cell) as usize;
    let gh = h.div_ceil(cell) as usize;
    let w_usize = w as usize;
    let rgba = img.rgba.as_slice();
    // Single merged grid buffer (`0 = inactive`, `1 = active_unvisited`, `2 = visited`) — cuts grid RAM by 50%.
    let mut grid = vec![0u8; gw * gh];
    // Row-major band scan: streams each RGBA row sequentially through L1 cache with zero per-pixel
    // bounds checks (`chunks_exact(4)`), avoiding 2D tile-striding cache misses.
    let mut band_min = vec![255u8; gw];
    let mut band_max = vec![0u8; gw];
    let row_stride = w_usize * 4;

    for gy in 0..gh {
        let y0 = (gy as u32) * cell;
        let y1 = (y0 + cell).min(h);
        band_min.fill(255);
        band_max.fill(0);
        let grid_row = &mut grid[gy * gw..(gy + 1) * gw];
        for py in y0..y1 {
            let row_start = (py as usize) * row_stride;
            let row_bytes = &rgba[row_start..row_start + row_stride];
            for (gx, tile_bytes) in row_bytes.chunks(cell as usize * 4).enumerate() {
                if grid_row[gx] != 0 {
                    continue;
                }
                let mut min_l = band_min[gx];
                let mut max_l = band_max[gx];
                for px in tile_bytes.chunks_exact(4) {
                    let luma = ((px[0] as u32 * 77 + px[1] as u32 * 150 + px[2] as u32 * 29) >> 8) as u8;
                    if luma < min_l { min_l = luma; }
                    if luma > max_l { max_l = luma; }
                }
                band_min[gx] = min_l;
                band_max[gx] = max_l;
                if max_l.saturating_sub(min_l) >= 24 {
                    grid_row[gx] = 1;
                }
            }
        }
    }

    let mut raw_regions = Vec::new();
    let mut stack = Vec::with_capacity(64);

    for sy in 0..gh {
        for sx in 0..gw {
            let idx = sy * gw + sx;
            if grid[idx] != 1 {
                continue;
            }
            grid[idx] = 2;
            stack.clear();
            stack.push((sx, sy));
            let (mut min_x, mut min_y, mut max_x, mut max_y) = (sx, sy, sx, sy);
            let mut cells = 0usize;
            while let Some((cx, cy)) = stack.pop() {
                cells += 1;
                min_x = min_x.min(cx);
                min_y = min_y.min(cy);
                max_x = max_x.max(cx);
                max_y = max_y.max(cy);
                if cx > 0 {
                    let nidx = cy * gw + (cx - 1);
                    if grid[nidx] == 1 {
                        grid[nidx] = 2;
                        stack.push((cx - 1, cy));
                    }
                }
                if cx + 1 < gw {
                    let nidx = cy * gw + (cx + 1);
                    if grid[nidx] == 1 {
                        grid[nidx] = 2;
                        stack.push((cx + 1, cy));
                    }
                }
                if cy > 0 {
                    let nidx = (cy - 1) * gw + cx;
                    if grid[nidx] == 1 {
                        grid[nidx] = 2;
                        stack.push((cx, cy - 1));
                    }
                }
                if cy + 1 < gh {
                    let nidx = (cy + 1) * gw + cx;
                    if grid[nidx] == 1 {
                        grid[nidx] = 2;
                        stack.push((cx, cy + 1));
                    }
                }
            }
            let bx = (min_x as u32 * cell) as f64;
            let by = (min_y as u32 * cell) as f64;
            let bw = (((max_x - min_x + 1) as u32 * cell).min(w - min_x as u32 * cell)) as f64;
            let bh = (((max_y - min_y + 1) as u32 * cell).min(h - min_y as u32 * cell)) as f64;
            if bw >= 12.0 && bh >= 12.0 {
                let area_cells = ((max_x - min_x + 1) * (max_y - min_y + 1)).max(1);
                let fill_ratio = cells as f64 / area_cells as f64;
                let conf = (0.55 + 0.40 * fill_ratio).min(0.99);
                if conf >= min_confidence {
                    let kind = if bw / bh > 2.2 {
                        VisualRegionKind::Text
                    } else {
                        VisualRegionKind::Icon
                    };
                    let n = raw_regions.len() + 1;
                    raw_regions.push(DetectedVisualRegion {
                        id: format!("vis-{n}"),
                        som_id: n as u32,
                        kind,
                        confidence: conf,
                        bounds: VisualRegionBounds {
                            x: bx,
                            y: by,
                            width: bw,
                            height: bh,
                        },
                    });
                }
            }
        }
    }

    let mut regions = nms_visual_regions(raw_regions, 0.5);
    regions.truncate(max_regions.clamp(1, 256));

    Ok(VisualPerceptionOutput {
        schema: "heav3ns.visual_regions_v1".into(),
        image_sha256: digest_hex,
        width: w,
        height: h,
        action_authority: if action_eligible {
            "capture_bound".into()
        } else {
            "none".into()
        },
        action_eligible,
        regions,
    })
}

/// Decodes an 8-bit PNG and extracts high-contrast UI regions with NMS and SHA-256 provenance.
pub fn parse_visual_regions_png(
    png_bytes: &[u8],
    min_confidence: f64,
    max_regions: usize,
    action_eligible: bool,
) -> Result<VisualPerceptionOutput, String> {
    let img = decode_png_rgba(png_bytes)?;
    let digest = format!("{:x}", Sha256::digest(png_bytes));
    parse_visual_regions_rgba(&img, digest, min_confidence, max_regions, action_eligible)
}
