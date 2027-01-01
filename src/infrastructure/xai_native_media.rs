// [LAYER: INFRASTRUCTURE]
//! Pinned xAI Imagine (image generation, image editing, async image-to-video with SSRF-safe
//! public-IP MP4 download) and xAI Voice (text-to-speech & speech-to-text) adapters.

use crate::domain::types::runtime::CancellationToken;
use crate::domain::types::xai_tool_types::{
    XAI_IMAGE_EDIT_ASPECT_RATIOS, XAI_STT_LANGUAGES, XAI_TTS_FORMATS, XAI_TTS_VOICES,
};
use crate::infrastructure::codex_oauth_http::random_bytes_32;
use crate::infrastructure::xai_oauth_extras::resolve_xai_api_base_url;
use crate::infrastructure::xai_oauth_http::xai_user_agent;
use crate::plumbing::egress_guard::enforce_local_only_egress;
use crate::plumbing::oauth_pkce::encode_hex_lower;
use crate::plumbing::text_tokens::encode_base64;
use crate::plumbing::xai_media::{
    build_stt_multipart_body, classify_xai_transport_error, decode_base64_strict,
    has_mp4_ftyp_evidence, inspect_png_jpeg_bytes, is_public_routable_ip, is_safe_https_url,
    is_valid_xai_video_request_id, parse_bounded_image_data_url, sniff_audio_container,
    strip_transcript_controls, InspectedPngJpeg, XAI_MEDIA_MAX_OUTPUT_BYTES,
    XAI_MEDIA_MAX_OUTPUT_PIXELS, XAI_MEDIA_MAX_OUTPUT_SIDE_PX, XAI_MEDIA_MAX_SOURCE_BYTES,
    XAI_MEDIA_MAX_SOURCE_PIXELS, XAI_STT_MAX_UPLOAD_BYTES, XAI_TTS_MAX_OUTPUT_BYTES,
    XAI_VIDEO_MAX_OUTPUT_BYTES,
};
use futures::StreamExt;
use serde_json::{json, Map, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

const DEFAULT_IMAGE_MODEL: &str = "grok-imagine-image-2.0";
const DEFAULT_VIDEO_MODEL: &str = "grok-imagine-video-1.5-preview";

fn media_http_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    crate::infrastructure::ssrf_http::build_fail_closed_http_client(
        Duration::from_secs(15),
        Some(Duration::from_secs(timeout_secs)),
        4,
        false,
    )
    .map_err(|e| format!("Failed to construct xAI media HTTP client: {e}"))
}

async fn read_bounded_bytes(
    resp: reqwest::Response,
    max_bytes: usize,
    label: &str,
) -> Result<Vec<u8>, String> {
    let mut stream = resp.bytes_stream();
    let mut buf = Vec::new();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("xAI {label} stream read error: {e}"))?;
        if buf.len().saturating_add(bytes.len()) > max_bytes {
            return Err(format!("xAI {label} response exceeded the {max_bytes}-byte safety cap."));
        }
        buf.extend_from_slice(&bytes);
    }
    Ok(buf)
}

/// Resolves and reads one workspace-contained file strictly inside `cwd` (no URL schemes, no symlinks escaping root).
pub(crate) fn read_workspace_contained_bytes(
    cwd: &Path,
    raw_path: &str,
    max_bytes: usize,
    label: &str,
) -> Result<(PathBuf, Vec<u8>), String> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err(format!("{label} path must be a non-empty workspace path."));
    }
    let looks_like_scheme = trimmed
        .split_once(':')
        .is_some_and(|(scheme, _)| {
            scheme.len() > 1
                && scheme
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
        });
    if looks_like_scheme {
        return Err(format!("{label} paths do not accept URL schemes."));
    }
    let root = cwd
        .canonicalize()
        .map_err(|e| format!("Failed to resolve workspace root: {e}"))?;
    let candidate = if Path::new(trimmed).is_absolute() {
        PathBuf::from(trimmed)
    } else {
        root.join(trimmed)
    };
    let canonical = candidate
        .canonicalize()
        .map_err(|_| format!("{label} '{trimmed}' does not exist inside the workspace."))?;
    if !canonical.starts_with(&root) {
        return Err(format!(
            "{label} '{trimmed}' resolves outside the active workspace and was rejected."
        ));
    }
    let meta = fs::metadata(&canonical)
        .map_err(|_| format!("Unable to inspect {label} '{trimmed}'."))?;
    if !meta.is_file() {
        return Err(format!("{label} '{trimmed}' must be a regular file."));
    }
    if meta.len() == 0 || meta.len() as usize > max_bytes {
        return Err(format!(
            "{label} '{trimmed}' must be between 1 byte and {max_bytes} bytes."
        ));
    }
    let bytes =
        fs::read(&canonical).map_err(|_| format!("Failed to read {label} '{trimmed}'."))?;
    if bytes.is_empty() || bytes.len() > max_bytes {
        return Err(format!("{label} exceeds the {max_bytes}-byte limit."));
    }
    Ok((canonical, bytes))
}

/// Loads and byte-verifies one image reference (`{ "path": "..." }` or `{ "data_url": "..." }` or plain string).
pub(crate) fn load_verified_image_reference(
    cwd: &Path,
    value: &Value,
) -> Result<(String, InspectedPngJpeg), String> {
    let (bytes, inspected) = if let Some(obj) = value.as_object() {
        if let Some(p) = obj.get("path").and_then(Value::as_str) {
            let (_, raw) =
                read_workspace_contained_bytes(cwd, p, XAI_MEDIA_MAX_SOURCE_BYTES, "Image file")?;
            let info = inspect_png_jpeg_bytes(&raw, XAI_MEDIA_MAX_SOURCE_PIXELS, None)?;
            (raw, info)
        } else if let Some(du) = obj.get("data_url").and_then(Value::as_str) {
            parse_bounded_image_data_url(du)?
        } else {
            return Err("Image reference must contain either 'path' or 'data_url'.".to_string());
        }
    } else if let Some(s) = value.as_str() {
        let trimmed = s.trim();
        if trimmed.starts_with("data:image/") {
            parse_bounded_image_data_url(trimmed)?
        } else {
            let (_, raw) = read_workspace_contained_bytes(
                cwd,
                trimmed,
                XAI_MEDIA_MAX_SOURCE_BYTES,
                "Image file",
            )?;
            let info = inspect_png_jpeg_bytes(&raw, XAI_MEDIA_MAX_SOURCE_PIXELS, None)?;
            (raw, info)
        }
    } else {
        return Err("Image reference must be an object ({path|data_url}) or path string.".to_string());
    };
    let data_url = format!("data:{};base64,{}", inspected.mime_type, encode_base64(&bytes));
    Ok((data_url, inspected))
}

/// Atomically writes verified private media bytes (`0700` dir, `0600` file) inside `<cwd>/.heav3ns/xai-media/<subdir>/`.
fn save_private_media_output(
    cwd: &Path,
    subdir: &str,
    stem_prefix: &str,
    extension: &str,
    bytes: &[u8],
) -> Result<PathBuf, String> {
    let dir = cwd.join(".heav3ns").join("xai-media").join(subdir);
    fs::create_dir_all(&dir).map_err(|e| format!("Failed creating media output dir: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
    }
    let rand_hex = random_bytes_32()
        .map(|b| encode_hex_lower(&b[..8]))
        .unwrap_or_else(|_| format!("{}", crate::plumbing::hash_and_math::now_ms()));
    let final_path = dir.join(format!("{stem_prefix}-{rand_hex}.{extension}"));
    let tmp_path = dir.join(format!(".{stem_prefix}-{rand_hex}.tmp"));
    let _ = fs::remove_file(&tmp_path);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp_path)
            .and_then(|mut f| {
                f.write_all(bytes)?;
                f.sync_all()
            })
            .map_err(|e| format!("Failed writing media output: {e}"))?;
    }
    #[cfg(not(unix))]
    fs::write(&tmp_path, bytes).map_err(|e| format!("Failed writing media output: {e}"))?;
    fs::rename(&tmp_path, &final_path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("Failed committing media output: {e}")
    })?;
    Ok(final_path)
}

pub(crate) async fn execute_generate_image(
    bearer: &str,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    let prompt = args
        .get("prompt")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "generate_image requires a non-empty 'prompt'.".to_string())?;
    if args.get("size").is_some() {
        return Err("The xAI image API does not support the 'size' parameter; omit it.".to_string());
    }
    let n = match args.get("n").and_then(Value::as_u64) {
        Some(v) if (1..=4).contains(&v) => Some(v),
        Some(_) => return Err("The 'n' parameter must be an integer from 1 to 4.".to_string()),
        None => None,
    };
    let model = args
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_IMAGE_MODEL);
    let mut body = json!({ "model": model, "prompt": prompt });
    if let Some(count) = n {
        body["n"] = json!(count);
    }
    let url = format!("{}/images/generations", resolve_xai_api_base_url());
    enforce_local_only_egress(&url)?;
    crate::infrastructure::ssrf_http::validate_whatwg_url_ssrf(&url, true)?;
    let resp = media_http_client(180)?
        .post(&url)
        .header("Accept", "application/json")
        .header("Content-Type", "application/json")
        .header("User-Agent", xai_user_agent())
        .bearer_auth(bearer)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("xAI image generation failed: {}", e.without_url()))?;
    let status = resp.status().as_u16();
    let bytes = read_bounded_bytes(resp, XAI_MEDIA_MAX_OUTPUT_BYTES, "image generation").await?;
    let text = String::from_utf8_lossy(&bytes);
    if !(200..300).contains(&status) {
        return Err(classify_xai_transport_error(
            status,
            "image generation",
            false,
            &text,
        ));
    }
    let parsed: Value = serde_json::from_str(&text)
        .map_err(|_| "xAI image generation returned invalid JSON.".to_string())?;
    let mut urls = Vec::new();
    let mut omitted = 0usize;
    if let Some(arr) = parsed.get("data").and_then(Value::as_array) {
        for item in arr {
            if let Some(u) = item.get("url").and_then(Value::as_str) {
                if is_safe_https_url(u, 8192) {
                    urls.push(u.to_string());
                } else {
                    omitted += 1;
                }
            }
        }
    }
    Ok(json!({
        "action": "generate_image",
        "model": model,
        "count": urls.len(),
        "urls": urls,
        "omittedUnsafeUrls": omitted,
    }))
}

pub(crate) async fn execute_edit_image(
    bearer: &str,
    cwd: &Path,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    let prompt = args
        .get("prompt")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 4000)
        .ok_or_else(|| "edit_image requires a non-empty 'prompt' (<= 4000 chars).".to_string())?;
    let raw_refs = match args.get("image").or_else(|| args.get("images")) {
        Some(Value::Array(arr)) => arr.clone(),
        Some(single) => vec![single.clone()],
        None => return Err("edit_image requires 1-3 image references in 'image'.".to_string()),
    };
    if raw_refs.is_empty() || raw_refs.len() > 3 {
        return Err("edit_image requires between 1 and 3 image references.".to_string());
    }
    let aspect_ratio = args
        .get("aspect_ratio")
        .or_else(|| args.get("aspectRatio"))
        .and_then(Value::as_str);
    if let Some(ar) = aspect_ratio {
        if !XAI_IMAGE_EDIT_ASPECT_RATIOS.contains(&ar) {
            return Err(format!(
                "Unsupported aspect_ratio '{ar}'. Allowed: {}",
                XAI_IMAGE_EDIT_ASPECT_RATIOS.join(", ")
            ));
        }
    }
    if raw_refs.len() > 1 && aspect_ratio.is_none() {
        return Err("Multiple image references require a supported 'aspect_ratio'.".to_string());
    }
    let mut wire_refs = Vec::with_capacity(raw_refs.len());
    for item in &raw_refs {
        let (data_url, _) = load_verified_image_reference(cwd, item)?;
        wire_refs.push(json!({ "url": data_url }));
    }
    let mut payload = json!({
        "model": DEFAULT_IMAGE_MODEL,
        "prompt": prompt,
        "n": 1,
        "resolution": "1k",
        "response_format": "b64_json",
    });
    if wire_refs.len() == 1 {
        payload["image"] = wire_refs.remove(0);
    } else {
        payload["images"] = Value::Array(wire_refs);
        if let Some(ar) = aspect_ratio {
            payload["aspect_ratio"] = json!(ar);
        }
    }
    let url = format!("{}/images/edits", resolve_xai_api_base_url());
    enforce_local_only_egress(&url)?;
    crate::infrastructure::ssrf_http::validate_whatwg_url_ssrf(&url, true)?;
    let resp = media_http_client(120)?
        .post(&url)
        .header("Accept", "application/json")
        .header("Content-Type", "application/json")
        .header("User-Agent", xai_user_agent())
        .bearer_auth(bearer)
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("xAI image edit failed: {}", e.without_url()))?;
    let status = resp.status().as_u16();
    let bytes = read_bounded_bytes(resp, 24 * 1024 * 1024, "image edit").await?;
    let text = String::from_utf8_lossy(&bytes);
    if !(200..300).contains(&status) {
        return Err(classify_xai_transport_error(status, "image editing", false, &text));
    }
    let parsed: Value = serde_json::from_str(&text)
        .map_err(|_| "xAI image edit returned invalid JSON.".to_string())?;
    let b64 = parsed
        .pointer("/data/0/b64_json")
        .and_then(Value::as_str)
        .ok_or_else(|| "xAI image edit response missing data[0].b64_json.".to_string())?;
    let decoded = decode_base64_strict(b64, 24 * 1024 * 1024, XAI_MEDIA_MAX_OUTPUT_BYTES)?;
    let info = inspect_png_jpeg_bytes(
        &decoded,
        XAI_MEDIA_MAX_OUTPUT_PIXELS,
        Some(XAI_MEDIA_MAX_OUTPUT_SIDE_PX),
    )?;
    let saved = save_private_media_output(cwd, "image-edits", "xai-edit", info.extension, &decoded)?;
    Ok(json!({
        "action": "edit_image",
        "path": saved.display().to_string(),
        "mimeType": info.mime_type,
        "width": info.width,
        "height": info.height,
        "byteLength": decoded.len(),
    }))
}

pub(crate) async fn execute_image_to_video(
    bearer: &str,
    cwd: &Path,
    args: &Map<String, Value>,
    cancel: Option<&CancellationToken>,
) -> Result<Value, String> {
    let raw_image = args
        .get("image")
        .or_else(|| args.get("path"))
        .ok_or_else(|| "image_to_video requires one workspace 'image' reference.".to_string())?;
    let (data_url, _) = load_verified_image_reference(cwd, raw_image)?;
    let prompt = args
        .get("prompt")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if prompt.len() > 4000 {
        return Err("image_to_video prompt exceeds 4000 characters.".to_string());
    }
    let duration = args.get("duration").and_then(Value::as_u64).unwrap_or(6);
    if duration != 6 && duration != 10 {
        return Err("image_to_video duration must be 6 or 10 seconds.".to_string());
    }
    let resolution = args
        .get("resolution")
        .and_then(Value::as_str)
        .unwrap_or("480p");
    if resolution != "480p" && resolution != "720p" {
        return Err("image_to_video resolution must be '480p' or '720p'.".to_string());
    }
    let base = resolve_xai_api_base_url();
    let create_url = format!("{base}/videos/generations");
    enforce_local_only_egress(&create_url)?;
    crate::infrastructure::ssrf_http::validate_whatwg_url_ssrf(&create_url, true)?;
    let client = media_http_client(60)?;
    let create_resp = client
        .post(&create_url)
        .header("Accept", "application/json")
        .header("Content-Type", "application/json")
        .header("User-Agent", xai_user_agent())
        .bearer_auth(bearer)
        .json(&json!({
            "model": DEFAULT_VIDEO_MODEL,
            "prompt": prompt,
            "image": { "url": data_url },
            "duration": duration,
            "resolution": resolution,
        }))
        .send()
        .await
        .map_err(|e| format!("xAI video create failed: {}", e.without_url()))?;
    let status = create_resp.status().as_u16();
    let create_bytes = read_bounded_bytes(create_resp, 64 * 1024, "video generation").await?;
    let create_text = String::from_utf8_lossy(&create_bytes);
    if !(200..300).contains(&status) {
        return Err(classify_xai_transport_error(
            status,
            "video generation",
            false,
            &create_text,
        ));
    }
    let created: Value = serde_json::from_str(&create_text)
        .map_err(|_| "xAI video generation returned invalid JSON.".to_string())?;
    let request_id = created
        .get("request_id")
        .and_then(Value::as_str)
        .filter(|id| is_valid_xai_video_request_id(id))
        .ok_or_else(|| "xAI video generation returned an invalid request_id.".to_string())?;

    let poll_interval_ms = std::env::var("HEAV3NS_XAI_VIDEO_POLL_MS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(5_000)
        .clamp(10, 15_000);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(300);
    let status_url = format!("{base}/videos/{request_id}");

    while tokio::time::Instant::now() < deadline {
        if let Some(tok) = cancel {
            tokio::select! {
                _ = tok.cancelled() => return Err("Local video waiting cancelled (submitted remote xAI job was not cancelled).".to_string()),
                _ = tokio::time::sleep(Duration::from_millis(poll_interval_ms)) => {}
            }
        } else {
            tokio::time::sleep(Duration::from_millis(poll_interval_ms)).await;
        }
        let poll_resp = client
            .get(&status_url)
            .header("Accept", "application/json")
            .header("User-Agent", xai_user_agent())
            .bearer_auth(bearer)
            .send()
            .await
            .map_err(|e| format!("xAI video status poll failed: {}", e.without_url()))?;
        let p_status = poll_resp.status().as_u16();
        let p_bytes = read_bounded_bytes(poll_resp, 64 * 1024, "video status").await?;
        let p_text = String::from_utf8_lossy(&p_bytes);
        if p_status != 200 && p_status != 202 {
            return Err(classify_xai_transport_error(
                p_status,
                "video status",
                false,
                &p_text,
            ));
        }
        let sjson: Value = serde_json::from_str(&p_text)
            .map_err(|_| "xAI video status returned invalid JSON.".to_string())?;
        let state = sjson.get("status").and_then(Value::as_str).unwrap_or("");
        if state == "failed" || state == "expired" {
            return Err(format!("xAI video generation {state}."));
        }
        if state != "done" {
            continue;
        }
        let download_url = sjson
            .pointer("/video/url")
            .and_then(Value::as_str)
            .ok_or_else(|| "xAI video completed without a download URL.".to_string())?;
        let saved = download_ssrf_safe_mp4(cwd, download_url).await?;
        let size = fs::metadata(&saved).map(|m| m.len()).unwrap_or(0);
        return Ok(json!({
            "action": "image_to_video",
            "path": saved.display().to_string(),
            "mimeType": "video/mp4",
            "duration": duration,
            "resolution": resolution,
            "byteLength": size,
        }));
    }
    Err("xAI video generation exceeded the 5-minute deadline; remote job may still continue.".to_string())
}

/// Shared SSRF-safe video download client with connect-time `SsrfSafeDnsResolver` + `Policy::none()`
/// + `no_proxy()`, eliminating per-download TLS/rustls client reconstruction (`MEOW96 ADR-0008`).
fn shared_ssrf_media_download_client() -> Result<&'static reqwest::Client, String> {
    static DL_CLIENT: std::sync::OnceLock<Result<reqwest::Client, String>> =
        std::sync::OnceLock::new();
    DL_CLIENT
        .get_or_init(|| {
            crate::infrastructure::ssrf_http::build_fail_closed_http_client(
                Duration::from_secs(15),
                Some(Duration::from_secs(120)),
                4,
                true,
            )
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Downloads temporary MP4 without bearer auth, rejecting redirects and private/non-public IPs
/// via both WHATWG IP-literal validation and connect-time `SsrfSafeDnsResolver`.
async fn download_ssrf_safe_mp4(cwd: &Path, url: &str) -> Result<PathBuf, String> {
    if !is_safe_https_url(url, 8192) {
        return Err("xAI video download URL is not a valid HTTPS URL.".to_string());
    }
    enforce_local_only_egress(url)?;
    crate::infrastructure::ssrf_http::validate_whatwg_url_ssrf(url, false)?;
    let parsed = reqwest::Url::parse(url)
        .map_err(|_| "xAI video download URL failed parsing.".to_string())?;
    let host = parsed
        .host_str()
        .ok_or_else(|| "xAI video download URL has no host.".to_string())?;
    let port = parsed.port_or_known_default().unwrap_or(443);
    let addrs: Vec<std::net::SocketAddr> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|_| "Failed to resolve xAI video download host.".to_string())?
        .collect();
    if addrs.is_empty() || !addrs.iter().all(|a| is_public_routable_ip(a.ip())) {
        return Err("Refused xAI video download from non-public IP address (SSRF guard).".to_string());
    }
    let dl_client = shared_ssrf_media_download_client()?;
    let resp = dl_client
        .get(url)
        .header("Accept", "video/mp4")
        .header("User-Agent", xai_user_agent())
        .send()
        .await
        .map_err(|_| "xAI temporary video download failed.".to_string())?;
    if !resp.status().is_success() {
        return Err(format!(
            "xAI temporary video download failed with status {}.",
            resp.status().as_u16()
        ));
    }
    let bytes = read_bounded_bytes(resp, XAI_VIDEO_MAX_OUTPUT_BYTES, "video download").await?;
    if !has_mp4_ftyp_evidence(&bytes) {
        return Err("Downloaded xAI video did not contain valid MP4 ftyp header.".to_string());
    }
    save_private_media_output(cwd, "videos", "xai-video", "mp4", &bytes)
}

pub(crate) async fn execute_text_to_speech(
    bearer: &str,
    cwd: &Path,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    let text = args
        .get("text")
        .or_else(|| args.get("prompt"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "text_to_speech requires non-empty 'text'.".to_string())?;
    if text.chars().count() > 5_000 || text.len() > 20 * 1024 {
        return Err("text_to_speech text exceeds the 5,000-character limit.".to_string());
    }
    let voice = args.get("voice").and_then(Value::as_str).unwrap_or("eve");
    if !XAI_TTS_VOICES.contains(&voice) {
        return Err(format!(
            "Unsupported voice '{voice}'. Allowed: {}",
            XAI_TTS_VOICES.join(", ")
        ));
    }
    let format = args.get("format").and_then(Value::as_str).unwrap_or("mp3");
    if !XAI_TTS_FORMATS.contains(&format) {
        return Err("text_to_speech format must be 'mp3' or 'wav'.".to_string());
    }
    let language = args
        .get("language")
        .and_then(Value::as_str)
        .unwrap_or("auto");
    let mut payload = json!({
        "text": text,
        "voice_id": voice,
        "language": language,
        "output_format": { "codec": format },
    });
    if let Some(speed) = args.get("speed").and_then(Value::as_f64) {
        if !speed.is_finite() || !(0.7..=1.5).contains(&speed) {
            return Err("text_to_speech speed must be between 0.7 and 1.5.".to_string());
        }
        payload["speed"] = json!(speed);
    }
    let url = format!("{}/tts", resolve_xai_api_base_url());
    enforce_local_only_egress(&url)?;
    crate::infrastructure::ssrf_http::validate_whatwg_url_ssrf(&url, true)?;
    let resp = media_http_client(120)?
        .post(&url)
        .header("Accept", "*/*")
        .header("Content-Type", "application/json")
        .header("User-Agent", xai_user_agent())
        .bearer_auth(bearer)
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("xAI text-to-speech failed: {}", e.without_url()))?;
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(classify_xai_transport_error(status, "text to speech", false, ""));
    }
    let bytes = read_bounded_bytes(resp, XAI_TTS_MAX_OUTPUT_BYTES, "text to speech").await?;
    let expected_mime = if format == "wav" {
        "audio/wav"
    } else {
        "audio/mpeg"
    };
    let sniffed = sniff_audio_container(&bytes);
    if sniffed.map(|s| s.mime_type) != Some(expected_mime) {
        return Err(format!(
            "xAI text-to-speech response bytes did not match expected {} container.",
            format.to_ascii_uppercase()
        ));
    }
    let saved = save_private_media_output(cwd, "audio", "xai-speech", format, &bytes)?;
    Ok(json!({
        "action": "text_to_speech",
        "path": saved.display().to_string(),
        "mimeType": expected_mime,
        "byteLength": bytes.len(),
        "voice": voice,
        "language": language,
        "format": format,
    }))
}

pub(crate) async fn execute_transcribe_audio(
    bearer: &str,
    cwd: &Path,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    let raw_path = args
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| "transcribe_audio requires a workspace 'path'.".to_string())?;
    let language = args.get("language").and_then(Value::as_str);
    if let Some(lang) = language {
        if !XAI_STT_LANGUAGES.contains(&lang) {
            return Err(format!(
                "Unsupported STT language '{lang}'. Allowed: {}",
                XAI_STT_LANGUAGES.join(", ")
            ));
        }
    }
    let (_, bytes) = read_workspace_contained_bytes(
        cwd,
        raw_path,
        XAI_STT_MAX_UPLOAD_BYTES,
        "Audio file",
    )?;
    let sniffed = sniff_audio_container(&bytes).ok_or_else(|| {
        "Audio file bytes did not match WAV, MP3, FLAC, OGG/Opus, M4A/MP4, WebM, or AAC.".to_string()
    })?;
    let boundary_hex = random_bytes_32()
        .map(|b| encode_hex_lower(&b[..12]))
        .unwrap_or_else(|_| "heav3nsxai01".to_string());
    let boundary = format!("----Heav3nsXaiStt{boundary_hex}");
    let body = build_stt_multipart_body(
        &boundary,
        &bytes,
        sniffed.mime_type,
        sniffed.extension,
        language,
    );
    let url = format!("{}/stt", resolve_xai_api_base_url());
    enforce_local_only_egress(&url)?;
    crate::infrastructure::ssrf_http::validate_whatwg_url_ssrf(&url, true)?;
    let resp = media_http_client(240)?
        .post(&url)
        .header("Accept", "application/json")
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .header("User-Agent", xai_user_agent())
        .bearer_auth(bearer)
        .body(body)
        .send()
        .await
        .map_err(|e| format!("xAI speech-to-text failed: {}", e.without_url()))?;
    let status = resp.status().as_u16();
    let resp_bytes = read_bounded_bytes(resp, 1024 * 1024, "speech to text").await?;
    let resp_text = String::from_utf8_lossy(&resp_bytes);
    if !(200..300).contains(&status) {
        return Err(classify_xai_transport_error(
            status,
            "speech to text",
            false,
            &resp_text,
        ));
    }
    let parsed: Value = serde_json::from_str(&resp_text)
        .map_err(|_| "xAI speech-to-text returned invalid JSON.".to_string())?;
    let raw_transcript = parsed
        .get("text")
        .and_then(Value::as_str)
        .filter(|s| s.len() <= 200_000)
        .ok_or_else(|| "xAI speech-to-text response missing valid transcript.".to_string())?;
    let cleaned = strip_transcript_controls(raw_transcript);
    Ok(json!({
        "action": "transcribe_audio",
        "path": raw_path,
        "mimeType": sniffed.mime_type,
        "byteLength": bytes.len(),
        "text": cleaned,
        "language": parsed.get("language").and_then(Value::as_str),
        "duration": parsed.get("duration").and_then(Value::as_f64),
    }))
}
