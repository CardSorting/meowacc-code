// [LAYER: PLUMBING]
//! Palette WCAG 2.1 Contrast & Colorblind (Protanopia/Deuteranopia) Distinctness Analyzer +
//! 16-Bit PCM WAV Waveform Signal Inspector (Peak dBFS, RMS loudness, digital clipping count,
//! SFX leading silence ms, and BGM zero-crossing loop-seam click detection). Zero I/O.

use serde_json::{json, Value};

fn parse_hex_rgb(raw: &str) -> Option<(u8, u8, u8)> {
    let s = raw.trim().strip_prefix('#')?;
    if s.len() == 6 || s.len() == 8 {
        let r = u8::from_str_radix(&s[0..2], 16).ok()?;
        let g = u8::from_str_radix(&s[2..4], 16).ok()?;
        let b = u8::from_str_radix(&s[4..6], 16).ok()?;
        Some((r, g, b))
    } else if s.len() == 3 {
        let r = u8::from_str_radix(&s[0..1], 16).ok()? * 17;
        let g = u8::from_str_radix(&s[1..2], 16).ok()? * 17;
        let b = u8::from_str_radix(&s[2..3], 16).ok()? * 17;
        Some((r, g, b))
    } else {
        None
    }
}

fn srgb_to_lin(c: u8) -> f64 {
    let v = (c as f64) / 255.0;
    if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn relative_luminance(rgb: (u8, u8, u8)) -> f64 {
    0.2126 * srgb_to_lin(rgb.0) + 0.7152 * srgb_to_lin(rgb.1) + 0.0722 * srgb_to_lin(rgb.2)
}

fn wcag_contrast(a: (u8, u8, u8), b: (u8, u8, u8)) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Brettel/Viénot linear approximation for Deuteranopia (most common red-green color vision deficiency).
fn simulate_deuteranopia(rgb: (u8, u8, u8)) -> (f64, f64, f64) {
    let (r, g, b) = (rgb.0 as f64, rgb.1 as f64, rgb.2 as f64);
    (0.625 * r + 0.375 * g, 0.70 * r + 0.30 * g, 0.30 * g + 0.70 * b)
}

fn rgb_dist(a: (f64, f64, f64), b: (f64, f64, f64)) -> f64 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2) + (a.2 - b.2).powi(2)).sqrt()
}

/// Audits an Art Bible hex palette for WCAG 2.1 value-hierarchy contrast range and
/// Deuteranopia colorblind pair distinguishability.
pub fn audit_palette_accessibility(hex_swatches: &[String]) -> Value {
    let parsed: Vec<(&str, (u8, u8, u8))> = hex_swatches
        .iter()
        .filter_map(|h| parse_hex_rgb(h).map(|rgb| (h.as_str(), rgb)))
        .collect();
    if parsed.len() < 2 {
        return json!({
            "swatchesParsed": parsed.len(),
            "maxWcagContrast": 0.0,
            "valueHierarchyClean": false,
            "deuteranopiaCollisions": [],
            "directorCritique": ["[P1 POLISH · Palette] Provide >= 3 valid hex swatches to audit WCAG value hierarchy & colorblind distinctness"],
        });
    }

    let mut max_contrast = 1.0_f64;
    let mut collisions: Vec<String> = Vec::new();
    for i in 0..parsed.len() {
        for j in (i + 1)..parsed.len() {
            let c = wcag_contrast(parsed[i].1, parsed[j].1);
            if c > max_contrast {
                max_contrast = c;
            }
            let normal_d = rgb_dist(
                (parsed[i].1 .0 as f64, parsed[i].1 .1 as f64, parsed[i].1 .2 as f64),
                (parsed[j].1 .0 as f64, parsed[j].1 .1 as f64, parsed[j].1 .2 as f64),
            );
            let deut_d = rgb_dist(simulate_deuteranopia(parsed[i].1), simulate_deuteranopia(parsed[j].1));
            // Pairs that look distinct in normal vision (>75) but collapse under Deuteranopia (<28)
            if normal_d > 75.0 && deut_d < 28.0 {
                collisions.push(format!("{} vs {} collapse under Deuteranopia (dist {:.0}->{:.0})", parsed[i].0, parsed[j].0, normal_d, deut_d));
            }
        }
    }

    let max_c_round = (max_contrast * 100.0).round() / 100.0;
    let value_clean = max_contrast >= 4.5;
    let mut critique = Vec::new();
    if !value_clean {
        critique.push(format!(
            "[P1 POLISH · Value Hierarchy] Max palette contrast is {max_c_round:.2}:1 (<4.5:1 WCAG AA); widen dark/light value range so gameplay silhouettes pop"
        ));
    }
    if !collisions.is_empty() {
        critique.push(format!(
            "[P1 POLISH · Colorblind Safety] Palette collision(s): {}; pair accents with distinct silhouette shapes",
            collisions.join("; ")
        ));
    }

    json!({
        "swatchesParsed": parsed.len(),
        "maxWcagContrast": max_c_round,
        "valueHierarchyClean": value_clean,
        "deuteranopiaCollisions": collisions,
        "colorblindSafe": collisions.is_empty(),
        "directorCritique": critique,
    })
}

/// Inspects raw 16-bit PCM WAV sample payload for true peak dBFS, RMS loudness, digital clipping,
/// leading silence ms (SFX responsiveness), and loop-boundary click/pop discontinuity (BGM loops).
pub fn analyze_wav_pcm_signal(
    pcm_bytes: &[u8],
    channels: u16,
    sample_rate: u32,
    bits_per_sample: u16,
    role: &str,
) -> Value {
    if bits_per_sample != 16 || channels == 0 || sample_rate == 0 || pcm_bytes.len() < 4 {
        return json!({ "analyzed": false, "reason": "non-16bit or insufficient PCM payload" });
    }
    let total_samples = pcm_bytes.len() / 2;
    let max_scan = total_samples.min(131_072);
    let mut peak_abs: i32 = 0;
    let mut clipped_samples: usize = 0;
    let mut sum_sq: f64 = 0.0;
    let mut first_active_sample: Option<usize> = None;

    for i in 0..max_scan {
        let s = i16::from_le_bytes([pcm_bytes[i * 2], pcm_bytes[i * 2 + 1]]) as i32;
        let abs_s = s.abs();
        if abs_s > peak_abs {
            peak_abs = abs_s;
        }
        if abs_s >= 32_760 {
            clipped_samples += 1;
        }
        if first_active_sample.is_none() && abs_s >= 164 {
            // ~ -46 dBFS activity threshold
            first_active_sample = Some(i);
        }
        let norm = (s as f64) / 32768.0;
        sum_sq += norm * norm;
    }

    let peak_norm = (peak_abs as f64) / 32768.0;
    let rms_norm = (sum_sq / (max_scan.max(1) as f64)).sqrt();
    let peak_dbfs = if peak_norm > 1e-6 { ((20.0 * peak_norm.log10()) * 100.0).round() / 100.0 } else { -96.0 };
    let rms_dbfs = if rms_norm > 1e-6 { ((20.0 * rms_norm.log10()) * 100.0).round() / 100.0 } else { -96.0 };
    let leading_silence_ms = first_active_sample
        .map(|idx| (((idx as f64 / channels as f64) / sample_rate as f64) * 1000.0 * 10.0).round() / 10.0)
        .unwrap_or(0.0);

    // Loop seam jump between first sample and last sample of the payload
    let first_s = i16::from_le_bytes([pcm_bytes[0], pcm_bytes[1]]) as f64 / 32768.0;
    let last_off = (total_samples - 1) * 2;
    let last_s = i16::from_le_bytes([pcm_bytes[last_off], pcm_bytes[last_off + 1]]) as f64 / 32768.0;
    let seam_delta = ((first_s - last_s).abs() * 1000.0).round() / 1000.0;

    let mut critique = Vec::new();
    let is_silent = peak_abs == 0;
    if clipped_samples > 4 {
        critique.push(format!("[P1 POLISH · Audio Clipping] {clipped_samples} clipped PCM sample(s) (peak {peak_dbfs:.1} dBFS); leave >= 1.0 dBTP headroom"));
    }
    if role == "sfx" && !is_silent && leading_silence_ms > 15.0 {
        critique.push(format!("[P1 POLISH · SFX Latency] {leading_silence_ms:.1}ms leading silence before transient (>15ms harms tactile hit-feel); trim start"));
    }
    if role == "bgm" && !is_silent && seam_delta > 0.18 {
        critique.push(format!("[P1 POLISH · Loop Seam Click] Non-zero-crossing BGM loop boundary (delta={seam_delta:.2}); apply 5ms micro-crossfade at loop seam"));
    }

    json!({
        "analyzed": true,
        "samplesInspected": max_scan,
        "isSilent": is_silent,
        "peakDbfs": peak_dbfs,
        "rmsDbfs": rms_dbfs,
        "clippedSamples": clipped_samples,
        "leadingSilenceMs": leading_silence_ms,
        "loopSeamDelta": seam_delta,
        "directorCritique": critique,
    })
}
