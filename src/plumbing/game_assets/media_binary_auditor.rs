// [LAYER: PLUMBING]
//! Pure stateless binary media inspector for game images (PNG/JPEG/WebP + alpha channel +
//! Power-of-Two + sprite-sheet cell divisibility + RGBA8/mipmap VRAM MB + Shannon entropy)
//! and game audio (WAV RIFF/fmt/data sample-rate/channels/duration, OGG Vorbis/Opus, MP3, FLAC,
//! and adaptive vertical-remix stem duration parity). Zero external crates, zero I/O.

use crate::plumbing::editorial_audit_leaf::audit_image_bytes;
use crate::plumbing::game_assets::palette_and_waveform_analyzer::analyze_wav_pcm_signal;
use serde_json::{json, Value};

#[derive(Debug, Clone)]
pub struct AssetBinarySample {
    pub rel_path: String,
    pub bytes: Vec<u8>,
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Checks if a PNG or WebP image carries an alpha/transparency channel (critical for sprites/UI).
pub fn detect_image_alpha_channel(bytes: &[u8]) -> bool {
    // PNG: color_type 4 (GrayAlpha) or 6 (RGBA), or indexed/RGB with tRNS transparency chunk
    if bytes.len() >= 26 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" && &bytes[12..16] == b"IHDR" {
        let color_type = bytes[25];
        if color_type == 4 || color_type == 6 {
            return true;
        }
        return find_subslice(bytes, b"tRNS").is_some();
    }
    // WebP VP8X flags byte 20 bit 4 (0x10) indicates alpha; VP8L supports alpha
    if bytes.len() >= 24 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        if &bytes[12..16] == b"VP8X" {
            return (bytes[20] & 0x10) != 0;
        }
        if &bytes[12..16] == b"VP8L" {
            return true;
        }
    }
    false
}

/// Audits a single game image binary for dimensions, POT alignment, alpha channel, sprite-sheet
/// grid divisibility, uncompressed GPU VRAM MB (with mipmap overhead), and flat-placeholder entropy.
pub fn audit_game_image_asset(
    bytes: &[u8],
    require_alpha: bool,
    require_pot: bool,
    expected_grid: Option<(u32, u32)>,
) -> Value {
    let base = audit_image_bytes(bytes);
    let passed_base = base["passed"].as_bool().unwrap_or(false);
    let w = base["width"].as_u64().unwrap_or(0) as u32;
    let h = base["height"].as_u64().unwrap_or(0) as u32;
    let is_pot = w > 0 && h > 0 && w.is_power_of_two() && h.is_power_of_two();
    let has_alpha = detect_image_alpha_channel(bytes);
    let vram_rgba8_mb = (((w as f64) * (h as f64) * 4.0 * 1.333) / (1024.0 * 1024.0) * 1000.0).round() / 1000.0;
    let likely_flat = base["likelyFlatPlaceholder"].as_bool().unwrap_or(false);

    let mut findings: Vec<String> = base["findings"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default();
    let mut critique: Vec<String> = Vec::new();

    if passed_base && require_alpha && !has_alpha {
        findings.push("Sprite/UI asset lacks an alpha transparency channel (export RGBA PNG or WebP with alpha)".to_string());
    }
    if passed_base && require_pot && !is_pot {
        critique.push(format!("[P1 POLISH · POT Alignment] Dimensions {w}x{h} are not Power-of-Two (e.g. 64/128/256/512/1024); pack into POT atlas for optimal GPU sampling"));
    }
    let mut grid_divisible = true;
    if let (true, Some((cols, rows))) = (passed_base, expected_grid) {
        if cols > 0 && rows > 0 && (w % cols != 0 || h % rows != 0) {
            grid_divisible = false;
            findings.push(format!("Sprite sheet {w}x{h} is not evenly divisible by grid {cols}x{rows} (causes half-pixel frame bleed)"));
        }
    }
    if likely_flat {
        critique.push("[P1 POLISH · Visual Richness] Low Shannon entropy suggests a flat geometric placeholder rather than finished game art".to_string());
    }
    if vram_rgba8_mb > 32.0 {
        critique.push(format!("[P1 POLISH · VRAM Budget] Single image consumes ~{vram_rgba8_mb:.1} MB uncompressed RGBA8+mipmaps; downscale unless hero 4K skybox"));
    }

    json!({
        "passed": findings.is_empty(),
        "format": base["format"],
        "width": w,
        "height": h,
        "sizeBytes": bytes.len(),
        "hasAlphaChannel": has_alpha,
        "isPowerOfTwo": is_pot,
        "gridDivisible": grid_divisible,
        "estimatedVramMb": vram_rgba8_mb,
        "shannonEntropyBits": base["shannonEntropyBits"],
        "likelyFlatPlaceholder": likely_flat,
        "directorCritique": critique,
        "findings": findings,
    })
}

/// Audits a game audio binary (WAV RIFF/WAVE `fmt ` & `data`, OGG Vorbis/Opus, MP3, FLAC)
/// for header validity, sample rate, channel count, bit depth, and exact WAV duration.
pub fn audit_game_audio_asset(bytes: &[u8], expected_role: &str) -> Value {
    let mut findings: Vec<String> = Vec::new();
    let mut critique: Vec<String> = Vec::new();
    let role = expected_role.trim().to_ascii_lowercase();

    // 1. WAV (RIFF....WAVE)
    if bytes.len() >= 44 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        let mut channels = 0u16;
        let mut sample_rate = 0u32;
        let mut byte_rate = 0u32;
        let mut bits_per_sample = 0u16;
        let mut data_bytes = 0u32;
        let mut data_slice: &[u8] = &[];

        let mut pos = 12usize;
        while pos + 8 <= bytes.len() {
            let chunk_id = &bytes[pos..pos + 4];
            let chunk_sz = u32::from_le_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]]) as usize;
            let payload_start = pos + 8;
            if chunk_id == b"fmt " && payload_start + 16 <= bytes.len() {
                channels = u16::from_le_bytes([bytes[payload_start + 2], bytes[payload_start + 3]]);
                sample_rate = u32::from_le_bytes([bytes[payload_start + 4], bytes[payload_start + 5], bytes[payload_start + 6], bytes[payload_start + 7]]);
                byte_rate = u32::from_le_bytes([bytes[payload_start + 8], bytes[payload_start + 9], bytes[payload_start + 10], bytes[payload_start + 11]]);
                bits_per_sample = u16::from_le_bytes([bytes[payload_start + 14], bytes[payload_start + 15]]);
            } else if chunk_id == b"data" {
                data_bytes = chunk_sz as u32;
                let end = (payload_start + chunk_sz).min(bytes.len());
                if payload_start < end {
                    data_slice = &bytes[payload_start..end];
                }
            }
            let step = 8 + chunk_sz + (chunk_sz % 2);
            if step == 0 || pos + step > bytes.len() {
                break;
            }
            pos += step;
        }
        let pcm_signal = analyze_wav_pcm_signal(data_slice, channels, sample_rate, bits_per_sample, &role);
        if let Some(arr) = pcm_signal["directorCritique"].as_array() {
            for c in arr.iter().filter_map(Value::as_str) {
                critique.push(c.to_string());
            }
        }
        let duration_sec = if byte_rate > 0 {
            ((data_bytes as f64 / byte_rate as f64) * 1000.0).round() / 1000.0
        } else {
            0.0
        };
        if sample_rate == 0 || channels == 0 || data_bytes == 0 {
            findings.push("Corrupt or zero-length WAV audio chunk (missing valid fmt/data)".to_string());
        }
        if sample_rate > 0 && sample_rate != 44_100 && sample_rate != 48_000 {
            critique.push(format!("[P2 ELEVATION · Audio Sample Rate] WAV is {sample_rate}Hz; standardize on 44.1kHz or 48kHz to prevent runtime resampling cost"));
        }
        if role == "sfx" && channels > 1 {
            critique.push("[P2 ELEVATION · Spatial SFX] SFX is stereo; mono WAV/OGG enables cleaner 3D/2D positional panning and halves memory".to_string());
        }
        if role == "bgm" && channels == 1 {
            critique.push("[P2 ELEVATION · BGM Depth] BGM track is mono; stereo output from Flow Music creates richer spatial immersion".to_string());
        }
        return json!({
            "passed": findings.is_empty(),
            "format": "wav",
            "sizeBytes": bytes.len(),
            "channels": channels,
            "sampleRateHz": sample_rate,
            "bitsPerSample": bits_per_sample,
            "durationSec": duration_sec,
            "pcmSignal": pcm_signal,
            "directorCritique": critique,
            "findings": findings,
        });
    }

    // 2. OGG Vorbis / Opus
    if bytes.len() >= 32 && &bytes[0..4] == b"OggS" {
        let codec = if find_subslice(bytes, b"OpusHead").is_some() {
            "opus"
        } else if find_subslice(bytes, b"vorbis").is_some() {
            "vorbis"
        } else {
            "ogg"
        };
        return json!({
            "passed": true,
            "format": "ogg",
            "codec": codec,
            "sizeBytes": bytes.len(),
            "directorCritique": critique,
            "findings": findings,
        });
    }

    // 3. MP3 (ID3 tag or MPEG frame sync 0xFF 0xE0+)
    if bytes.len() >= 16 && (&bytes[0..3] == b"ID3" || (bytes[0] == 0xFF && (bytes[1] & 0xE0) == 0xE0)) {
        if role == "bgm" {
            critique.push("[P2 ELEVATION · Seamless Loop] MP3 adds encoder padding gaps on loop boundaries; prefer OGG Vorbis/Opus or WAV for seamless adaptive loops".to_string());
        }
        return json!({
            "passed": true,
            "format": "mp3",
            "sizeBytes": bytes.len(),
            "directorCritique": critique,
            "findings": findings,
        });
    }

    // 4. FLAC
    if bytes.len() >= 16 && &bytes[0..4] == b"fLaC" {
        return json!({
            "passed": true,
            "format": "flac",
            "sizeBytes": bytes.len(),
            "directorCritique": critique,
            "findings": findings,
        });
    }

    json!({
        "passed": false,
        "format": "unknown",
        "sizeBytes": bytes.len(),
        "directorCritique": [],
        "findings": ["Unrecognized or truncated WAV/OGG/MP3/FLAC audio header"],
    })
}

/// Checks duration parity across WAV adaptive music stems (e.g. `explore_stem.wav` vs `combat_stem.wav`).
pub fn audit_adaptive_stem_parity(audio_reports: &[Value]) -> Value {
    let mut stem_durations: Vec<(String, f64)> = Vec::new();
    for item in audio_reports {
        let file = item["file"].as_str().unwrap_or("");
        let low = file.to_ascii_lowercase();
        if (low.contains("stem") || low.contains("bgm") || low.contains("loop")) && item["audit"]["format"] == "wav" {
            if let Some(dur) = item["audit"]["durationSec"].as_f64().filter(|&d| d > 0.0) {
                stem_durations.push((file.to_string(), dur));
            }
        }
    }
    let mut max_drift_sec = 0.0f64;
    if stem_durations.len() >= 2 {
        let min_d = stem_durations.iter().map(|(_, d)| *d).fold(f64::INFINITY, f64::min);
        let max_d = stem_durations.iter().map(|(_, d)| *d).fold(0.0_f64, f64::max);
        max_drift_sec = ((max_d - min_d) * 1000.0).round() / 1000.0;
    }
    let synced = max_drift_sec <= 0.5;
    json!({
        "stemsCompared": stem_durations.len(),
        "maxDurationDriftSec": max_drift_sec,
        "verticalRemixSynced": synced,
        "stems": stem_durations.iter().map(|(f, d)| json!({"file": f, "durationSec": d})).collect::<Vec<_>>(),
    })
}
