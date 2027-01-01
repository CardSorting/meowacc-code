// [LAYER: PLUMBING]
//! Pure, stateless leaf helpers for xAI native media, voice, video, usage CSV,
//! SSRF-safe download IP checks, and non-reflective transport error classification.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

pub const XAI_MEDIA_MAX_SOURCE_BYTES: usize = 8 * 1024 * 1024;
pub const XAI_MEDIA_MAX_SOURCE_PIXELS: u64 = 12_000_000;
pub const XAI_MEDIA_MAX_OUTPUT_BYTES: usize = 16 * 1024 * 1024;
pub const XAI_MEDIA_MAX_OUTPUT_PIXELS: u64 = 16_000_000;
pub const XAI_MEDIA_MAX_OUTPUT_SIDE_PX: u32 = 4_096;
pub const XAI_MEDIA_MAX_DATA_URL_CHARS: usize = 12 * 1024 * 1024;
pub const XAI_STT_MAX_UPLOAD_BYTES: usize = 20 * 1024 * 1024;
pub const XAI_TTS_MAX_OUTPUT_BYTES: usize = 32 * 1024 * 1024;
pub const XAI_VIDEO_MAX_OUTPUT_BYTES: usize = 256 * 1024 * 1024;

pub const XAI_ENCRYPTED_CONTENT_MISMATCH_MESSAGE: &str =
    "xAI could not replay encrypted reasoning for this model. Start a clean session or turn using the same xAI model.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InspectedPngJpeg {
    pub mime_type: &'static str,
    pub extension: &'static str,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SniffedAudio {
    pub mime_type: &'static str,
    pub extension: &'static str,
}

/// Inspects raw PNG or JPEG bytes from leading magic headers (never trusts extensions)
/// and enforces decoded pixel and side budgets.
pub fn inspect_png_jpeg_bytes(
    bytes: &[u8],
    max_pixels: u64,
    max_side_px: Option<u32>,
) -> Result<InspectedPngJpeg, String> {
    if bytes.is_empty() {
        return Err("Image contains no data.".to_string());
    }
    let inspected = if let Some(png) = inspect_png(bytes)? {
        png
    } else if let Some(jpeg) = inspect_jpeg(bytes)? {
        jpeg
    } else {
        return Err("Only byte-validated PNG and JPEG images are supported.".to_string());
    };
    if inspected.width == 0 || inspected.height == 0 {
        return Err("Image dimensions are invalid.".to_string());
    }
    let pixels = (inspected.width as u64).saturating_mul(inspected.height as u64);
    if pixels > max_pixels {
        return Err("Image exceeds the decoded-pixel limit.".to_string());
    }
    if let Some(max_side) = max_side_px {
        if inspected.width.max(inspected.height) > max_side {
            return Err("Image exceeds the maximum dimension limit.".to_string());
        }
    }
    Ok(inspected)
}

fn inspect_png(bytes: &[u8]) -> Result<Option<InspectedPngJpeg>, String> {
    const PNG_SIG: [u8; 8] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
    if bytes.len() < 24 || bytes[..8] != PNG_SIG {
        return Ok(None);
    }
    let ihdr_len = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    if ihdr_len != 13 || &bytes[12..16] != b"IHDR" {
        return Err("PNG image has an invalid IHDR header.".to_string());
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    Ok(Some(InspectedPngJpeg {
        mime_type: "image/png",
        extension: "png",
        width,
        height,
    }))
}

fn inspect_jpeg(bytes: &[u8]) -> Result<Option<InspectedPngJpeg>, String> {
    if bytes.len() < 4 || bytes[0] != 0xff || bytes[1] != 0xd8 {
        return Ok(None);
    }
    let mut offset = 2usize;
    while offset < bytes.len() {
        if bytes[offset] != 0xff {
            return Err("JPEG image contains an invalid marker.".to_string());
        }
        while offset < bytes.len() && bytes[offset] == 0xff {
            offset += 1;
        }
        if offset >= bytes.len() {
            break;
        }
        let marker = bytes[offset];
        offset += 1;
        if marker == 0xd9 || marker == 0xda {
            break;
        }
        if marker == 0x01 || marker == 0xd8 || (0xd0..=0xd7).contains(&marker) {
            continue;
        }
        if offset + 2 > bytes.len() {
            return Err("JPEG image has a truncated segment.".to_string());
        }
        let seg_len = u16::from_be_bytes([bytes[offset], bytes[offset + 1]]) as usize;
        if seg_len < 2 || offset + seg_len > bytes.len() {
            return Err("JPEG image has an invalid segment length.".to_string());
        }
        let is_sof = matches!(
            marker,
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf
        );
        if is_sof {
            if seg_len < 7 {
                return Err("JPEG image has a truncated frame header.".to_string());
            }
            let height = u16::from_be_bytes([bytes[offset + 3], bytes[offset + 4]]) as u32;
            let width = u16::from_be_bytes([bytes[offset + 5], bytes[offset + 6]]) as u32;
            return Ok(Some(InspectedPngJpeg {
                mime_type: "image/jpeg",
                extension: "jpg",
                width,
                height,
            }));
        }
        offset += seg_len;
    }
    Err("JPEG image has no supported frame header.".to_string())
}

/// Identifies an audio container strictly from its leading magic bytes (never file name).
pub fn sniff_audio_container(bytes: &[u8]) -> Option<SniffedAudio> {
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        return Some(SniffedAudio {
            mime_type: "audio/wav",
            extension: "wav",
        });
    }
    if bytes.len() >= 4 && &bytes[0..4] == b"fLaC" {
        return Some(SniffedAudio {
            mime_type: "audio/flac",
            extension: "flac",
        });
    }
    if bytes.len() >= 4 && &bytes[0..4] == b"OggS" {
        return Some(SniffedAudio {
            mime_type: "audio/ogg",
            extension: "ogg",
        });
    }
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        let brand = &bytes[8..12];
        if matches!(
            brand,
            b"M4A " | b"M4B " | b"mp41" | b"mp42" | b"isom" | b"iso2" | b"dash"
        ) {
            return Some(SniffedAudio {
                mime_type: "audio/mp4",
                extension: "m4a",
            });
        }
        return None;
    }
    if bytes.len() >= 4 && bytes[0..4] == [0x1a, 0x45, 0xdf, 0xa3] {
        let head = &bytes[..bytes.len().min(64)];
        if head.windows(4).any(|w| w == b"webm") {
            return Some(SniffedAudio {
                mime_type: "audio/webm",
                extension: "webm",
            });
        }
        return None;
    }
    if bytes.len() >= 3 && &bytes[0..3] == b"ID3" {
        return Some(SniffedAudio {
            mime_type: "audio/mpeg",
            extension: "mp3",
        });
    }
    if bytes.len() >= 2 && bytes[0] == 0xff {
        let second = bytes[1];
        if (second & 0xf6) == 0xf0 {
            return Some(SniffedAudio {
                mime_type: "audio/aac",
                extension: "aac",
            });
        }
        let version = (second >> 3) & 0b11;
        let layer = (second >> 1) & 0b11;
        if (second & 0xe0) == 0xe0 && version != 0b01 && layer != 0b00 {
            return Some(SniffedAudio {
                mime_type: "audio/mpeg",
                extension: "mp3",
            });
        }
    }
    None
}

/// Verifies leading ISO-BMFF `ftyp` evidence inside the first 4 KiB of a downloaded MP4 file.
pub fn has_mp4_ftyp_evidence(prefix: &[u8]) -> bool {
    let head = &prefix[..prefix.len().min(4096)];
    if head.len() < 12 {
        return false;
    }
    if &head[4..8] == b"ftyp" {
        return true;
    }
    head.windows(4).any(|w| w == b"ftyp")
}

/// Strict RFC 4648 Base64 decoder with bounded character and output byte limits.
pub fn decode_base64_strict(
    raw: &str,
    max_chars: usize,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > max_chars || trimmed.len() % 4 != 0 {
        return Err("Base64 payload is empty, misaligned, or exceeds size limit.".to_string());
    }
    let approx = (trimmed.len() / 4) * 3;
    if approx > max_bytes + 2 {
        return Err("Base64 decoded output exceeds byte limit.".to_string());
    }
    let val = |b: u8| -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let bytes = trimmed.as_bytes();
    let mut out = Vec::with_capacity(approx.min(max_bytes));
    for (idx, chunk) in bytes.chunks_exact(4).enumerate() {
        let is_last = (idx + 1) * 4 == bytes.len();
        let a = val(chunk[0]).ok_or_else(|| "Invalid Base64 character.".to_string())?;
        let b = val(chunk[1]).ok_or_else(|| "Invalid Base64 character.".to_string())?;
        if chunk[2] == b'=' {
            if !is_last || chunk[3] != b'=' {
                return Err("Invalid Base64 padding.".to_string());
            }
            out.push((a << 2) | (b >> 4));
        } else {
            let c = val(chunk[2]).ok_or_else(|| "Invalid Base64 character.".to_string())?;
            if chunk[3] == b'=' {
                if !is_last {
                    return Err("Invalid Base64 padding.".to_string());
                }
                out.push((a << 2) | (b >> 4));
                out.push((b << 4) | (c >> 2));
            } else {
                let d = val(chunk[3]).ok_or_else(|| "Invalid Base64 character.".to_string())?;
                out.push((a << 2) | (b >> 4));
                out.push((b << 4) | (c >> 2));
                out.push((c << 6) | d);
            }
        }
        if out.len() > max_bytes {
            return Err("Base64 decoded output exceeds byte limit.".to_string());
        }
    }
    Ok(out)
}

/// Parses and byte-verifies a strict `data:image/(png|jpeg);base64,...` data URL.
pub fn parse_bounded_image_data_url(
    raw: &str,
) -> Result<(Vec<u8>, InspectedPngJpeg), String> {
    let trimmed = raw.trim();
    if trimmed.len() > XAI_MEDIA_MAX_DATA_URL_CHARS {
        return Err("Image data URL exceeds the size limit.".to_string());
    }
    let (declared_mime, b64) = if let Some(rest) = trimmed.strip_prefix("data:image/png;base64,") {
        ("image/png", rest)
    } else if let Some(rest) = trimmed.strip_prefix("data:image/jpeg;base64,") {
        ("image/jpeg", rest)
    } else {
        return Err(
            "Image data URL must start with data:image/png;base64, or data:image/jpeg;base64,."
                .to_string(),
        );
    };
    let bytes = decode_base64_strict(b64, XAI_MEDIA_MAX_DATA_URL_CHARS, XAI_MEDIA_MAX_SOURCE_BYTES)?;
    let inspected = inspect_png_jpeg_bytes(&bytes, XAI_MEDIA_MAX_SOURCE_PIXELS, None)?;
    if inspected.mime_type != declared_mime {
        return Err("Image data URL MIME header does not match leading image bytes.".to_string());
    }
    Ok((bytes, inspected))
}

/// Validates that a URL is plain, credential-free printable-ASCII HTTPS safe for display or download.
pub fn is_safe_https_url(value: &str, max_len: usize) -> bool {
    if value.is_empty() || value.len() > max_len {
        return false;
    }
    if !value.bytes().all(|b| (0x21..=0x7e).contains(&b)) {
        return false;
    }
    let Some(rest) = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("HTTPS://"))
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    !authority.is_empty()
        && !authority.contains('@')
        && !authority.contains('\\')
        && !authority.starts_with('.')
}

/// Validates an xAI asynchronous video job `request_id` before interpolating into `/v1/videos/<id>`.
pub fn is_valid_xai_video_request_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// SSRF guard for unauthenticated temporary CDN downloads (video MP4s): permits only public routable IPs.
pub fn is_public_routable_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_ipv4(v4),
        IpAddr::V6(v6) => is_public_ipv6(v6),
    }
}

fn is_public_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    let is_cgnat = o[0] == 100 && (64..=127).contains(&o[1]);
    let is_benchmark = o[0] == 198 && (o[1] == 18 || o[1] == 19);
    let is_reserved_future = o[0] >= 240;
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || ip.is_unspecified()
        || o[0] == 0
        || is_cgnat
        || is_benchmark
        || is_reserved_future)
}

fn is_public_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_ipv4(v4);
    }
    let segs = ip.segments();
    let is_ula = (segs[0] & 0xfe00) == 0xfc00;
    let is_link_local = (segs[0] & 0xffc0) == 0xfe80;
    let is_doc = segs[0] == 0x2001 && segs[1] == 0x0db8;
    !(ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() || is_ula || is_link_local || is_doc)
}

/// Strips C0/C1 terminal control characters (keeping `\t` and `\n`) from STT transcripts.
pub fn strip_transcript_controls(raw: &str) -> String {
    raw.chars()
        .filter(|&c| {
            let code = c as u32;
            c == '\t' || c == '\n' || !(code <= 0x1f || (0x7f..=0x9f).contains(&code))
        })
        .collect::<String>()
        .trim()
        .to_string()
}

/// Encodes one CSV cell with RFC 4180 quoting and spreadsheet formula-injection protection.
pub fn encode_safe_csv_cell(raw: &str, is_text: bool) -> String {
    let mut text = raw.to_string();
    if is_text {
        let trimmed_start = text.trim_start();
        if trimmed_start.starts_with(['=', '+', '-', '@']) {
            text.insert(0, '\'');
        }
    }
    if text.contains([',', '"', '\r', '\n']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

/// Builds a deterministic RFC 2046 `multipart/form-data` body for `/v1/stt` audio upload without external crates.
pub fn build_stt_multipart_body(
    boundary: &str,
    audio_bytes: &[u8],
    mime_type: &str,
    extension: &str,
    language: Option<&str>,
) -> Vec<u8> {
    let mut body = Vec::with_capacity(audio_bytes.len() + 512);
    if let Some(lang) = language {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"language\"\r\n\r\n{lang}\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"format\"\r\n\r\ntrue\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"audio.{extension}\"\r\nContent-Type: {mime_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(audio_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

/// Non-reflective xAI HTTP status classifier preserving actionable 402 credit/plan,
/// 426 proxy version-gate, and 400 encrypted_content mismatch guidance without leaking raw bodies.
pub fn classify_xai_transport_error(
    status: u16,
    route_label: &str,
    is_oauth_proxy: bool,
    detail: &str,
) -> String {
    let lower = detail.to_ascii_lowercase();
    if is_oauth_proxy && status == 400 && lower.contains("encrypted_content") {
        return XAI_ENCRYPTED_CONTENT_MISMATCH_MESSAGE.to_string();
    }
    let is_version_gate = status == 426
        || (matches!(status, 400 | 401 | 403)
            && [
                "client-version",
                "client_version",
                "minimum-version",
                "minimum_version",
                "outdated-client",
                "outdated_client",
                "unsupported-client",
                "unsupported_client",
                "update-required",
                "version-gate",
            ]
            .iter()
            .any(|needle| lower.contains(needle)));
    if is_oauth_proxy && is_version_gate {
        return format!(
            "xAI proxy rejected client/version contract (HTTP {status}). Update HEAV3NS-MICRO or check xAI Grok CLI compatibility."
        );
    }
    if status == 402 {
        let guidance = if is_oauth_proxy {
            "The xAI account is out of credits, or its plan does not include this model. Try another model or check xAI usage."
        } else {
            "The xAI account is out of credits, or its plan does not include this public API route. Sign in with xAI OAuth or add xAI API credits."
        };
        return format!("xAI {route_label} failed with status 402. {guidance}");
    }
    if status == 401 || status == 403 {
        return format!(
            "xAI {route_label} rejected credentials (HTTP {status}). Re-authenticate xAI Grok OAuth or verify your xAI API key."
        );
    }
    if status == 429 {
        return format!("xAI {route_label} is rate-limited (HTTP 429). Retry shortly or switch xAI accounts.");
    }
    format!("xAI {route_label} failed with status {status}.")
}
