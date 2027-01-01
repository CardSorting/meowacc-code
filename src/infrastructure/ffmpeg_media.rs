// [LAYER: INFRASTRUCTURE]
//! Lean FFmpeg computer-use screen capture, recording, keyframe extraction, and contact-sheet
//! engine (`IFfmpegMediaEngine`) writing artifacts atomically in the external workspace runtime dir (`media/`).

use crate::domain::interfaces::{IFfmpegMediaEngine, IFfmpegMediaEngineAdapter};
use crate::domain::types::cua_media_sweeper_types::CuaMediaSweepPolicy;
use crate::domain::types::media_types::{
    CapturedFrameArtifact, FfmpegCapabilityProbe, RecordingSessionState,
};
use crate::infrastructure::cua_media_sweeper::sweep_workspace_media_dir;
use crate::plumbing::ffmpeg_codec::{
    build_cross_platform_recording_args, build_cross_platform_screenshot_args,
    build_ffmpeg_contact_sheet_args, build_ffmpeg_keyframe_extract_args, build_ffprobe_video_args,
    parse_avfoundation_screen_device, parse_ffprobe_video_json, FfmpegCaptureBackend,
    FfmpegVideoEncoder,
};
use crate::plumbing::hash_and_math::{fnv1a_32, lock_unpoison, now_ms};
use crate::plumbing::platform_desktop::DesktopOs;
use crate::plumbing::text_tokens::encode_base64;
use crate::plumbing::vision_and_dom::decode_image_metadata;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

const MAX_RECORDING_FILES: usize = 16;

/// RAII guard guaranteeing transient FFmpeg image captures (`shot_*.jpg`, `kf_*.jpg`, `sheet_*.jpg`)
/// are immediately unlinked after their bytes are read into `CapturedFrameArtifact.data_url` in memory
/// — eliminating unbounded disk accumulation at the root instead of chasing it post-hoc.
struct EphemeralCaptureGuard(PathBuf);
impl Drop for EphemeralCaptureGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

struct ActiveRecording {
    child: Child,
    session_id: String,
    output_path: PathBuf,
    started_at_ms: u64,
    fps: u8,
    width: u32,
    height: u32,
    max_duration_secs: u32,
    codec: String,
}

/// Concrete FFmpeg media capture and screen-recording adapter (`IFfmpegMediaEngine`).
pub struct FfmpegMediaEngine {
    media_root: PathBuf,
    active: Mutex<Option<ActiveRecording>>,
    last_recording_path: Mutex<Option<PathBuf>>,
}

impl FfmpegMediaEngine {
    pub fn open_for_workspace(workspace_root: &Path) -> Self {
        Self {
            media_root: crate::infrastructure::workspace_state_dir::resolve_workspace_runtime_dir(
                workspace_root,
            )
            .join("media"),
            active: Mutex::new(None),
            last_recording_path: Mutex::new(None),
        }
    }

    pub fn resolve_binary(name: &str) -> Option<PathBuf> {
        let mut candidates = Vec::new();
        if let Ok(path_env) = std::env::var("PATH") {
            for dir in std::env::split_paths(&path_env) {
                candidates.push(dir.join(name));
            }
        }
        #[cfg(target_os = "macos")]
        {
            candidates.push(PathBuf::from("/opt/homebrew/bin").join(name));
            candidates.push(PathBuf::from("/usr/local/bin").join(name));
        }
        candidates.into_iter().find(|p| p.is_file())
    }

    fn detect_backend(&self, ffmpeg_bin: &Path, screen_ordinal: usize) -> FfmpegCaptureBackend {
        match DesktopOs::current() {
            DesktopOs::MacOs => {
                let devices_out = Command::new(ffmpeg_bin)
                    .args(["-f", "avfoundation", "-list_devices", "true", "-i", ""])
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .output()
                    .ok()
                    .map(|o| String::from_utf8_lossy(&o.stderr).to_string())
                    .unwrap_or_default();
                let device_index = parse_avfoundation_screen_device(&devices_out, screen_ordinal)
                    .map(|(idx, _)| idx)
                    .unwrap_or(1);
                FfmpegCaptureBackend::MacOsAvFoundation { device_index }
            }
            DesktopOs::Windows => FfmpegCaptureBackend::WindowsGdiGrab {
                offset_x: 0,
                offset_y: 0,
                capture_width: None,
                capture_height: None,
            },
            DesktopOs::Linux | DesktopOs::Other => FfmpegCaptureBackend::LinuxX11Grab {
                display: std::env::var("DISPLAY").unwrap_or_else(|_| ":0.0".to_string()),
                offset_x: 0,
                offset_y: 0,
                capture_width: 1920,
                capture_height: 1080,
            },
        }
    }

    fn ensure_media_dir(&self) -> Result<PathBuf, String> {
        fs::create_dir_all(&self.media_root)
            .map_err(|e| format!("ffmpeg media mkdir failed: {e}"))?;
        Ok(self.media_root.clone())
    }

    fn build_artifact_from_file(
        &self,
        path: &Path,
        object_key: String,
        source: &str,
        caption: String,
    ) -> Result<CapturedFrameArtifact, String> {
        let bytes = fs::read(path).map_err(|e| format!("read captured frame failed: {e}"))?;
        let meta = decode_image_metadata(&bytes).ok();
        let width = meta
            .as_ref()
            .and_then(|v| v.get("width").and_then(|n| n.as_u64()))
            .unwrap_or(1280) as u32;
        let height = meta
            .as_ref()
            .and_then(|v| v.get("height").and_then(|n| n.as_u64()))
            .unwrap_or(800) as u32;
        let mime_type = meta
            .as_ref()
            .and_then(|v| v.get("mimeType").and_then(|s| s.as_str()))
            .unwrap_or("image/jpeg")
            .to_string();
        let b64 = encode_base64(&bytes);
        Ok(CapturedFrameArtifact {
            artifact_id: format!("frame-{:08x}", fnv1a_32(&bytes)),
            object_key,
            source: source.to_string(),
            mime_type: mime_type.clone(),
            width,
            height,
            byte_size: bytes.len(),
            timestamp_ms: now_ms(),
            data_url: Some(format!("data:{mime_type};base64,{b64}")),
            caption,
        })
    }
}

impl IFfmpegMediaEngine for FfmpegMediaEngine {
    fn probe_capabilities(&self) -> FfmpegCapabilityProbe {
        let ffmpeg = Self::resolve_binary("ffmpeg");
        let ffprobe = Self::resolve_binary("ffprobe");
        let version_line = ffmpeg.as_ref().and_then(|bin| {
            Command::new(bin)
                .arg("-version")
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .output()
                .ok()
                .and_then(|o| {
                    String::from_utf8_lossy(&o.stdout)
                        .lines()
                        .next()
                        .map(str::to_string)
                })
        });
        let os = DesktopOs::current();
        let capture_backend = match os {
            DesktopOs::MacOs => "avfoundation",
            DesktopOs::Windows => "gdigrab",
            DesktopOs::Linux => "x11grab",
            DesktopOs::Other => "unknown",
        };
        let encoder = FfmpegVideoEncoder::detect_from_encoders_output(
            version_line.as_deref().unwrap_or(""),
            os.as_str(),
        );
        FfmpegCapabilityProbe {
            available: ffmpeg.is_some(),
            platform: os.as_str().to_string(),
            capture_backend: capture_backend.to_string(),
            hardware_encoder: encoder.as_str().to_string(),
            ffmpeg_path: ffmpeg.map(|p| p.display().to_string()),
            ffprobe_path: ffprobe.map(|p| p.display().to_string()),
            version_line,
            videotoolbox_available: encoder == FfmpegVideoEncoder::VideoToolbox,
            screen_device_index: None,
            screen_device_name: None,
        }
    }

    fn capture_screenshot(
        &self,
        logical_width: u32,
        logical_height: u32,
        jpeg_quality: u8,
        screen_ordinal: usize,
    ) -> Result<CapturedFrameArtifact, String> {
        let ffmpeg = Self::resolve_binary("ffmpeg")
            .ok_or_else(|| "ffmpeg binary not found in PATH".to_string())?;
        let dir = self.ensure_media_dir()?;
        let backend = self.detect_backend(&ffmpeg, screen_ordinal);
        let key = format!("shot_{}.jpg", now_ms());
        let out_path = dir.join(&key);
        let _ephemeral_guard = EphemeralCaptureGuard(out_path.clone());
        let args = build_cross_platform_screenshot_args(
            &backend,
            &out_path.to_string_lossy(),
            logical_width,
            logical_height,
            jpeg_quality,
        );
        let output = Command::new(&ffmpeg)
            .args(&args)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("ffmpeg screenshot spawn failed: {e}"))?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(format!(
                "ffmpeg screenshot failed: {}",
                err.chars().take(240).collect::<String>()
            ));
        }
        let art = self.build_artifact_from_file(
            &out_path,
            key,
            "ffmpeg_avfoundation",
            "Live screen capture".to_string(),
        )?;
        let _ = sweep_workspace_media_dir(&self.media_root, &CuaMediaSweepPolicy::default());
        Ok(art)
    }

    fn start_recording(
        &self,
        fps: u8,
        logical_width: u32,
        logical_height: u32,
        max_duration_secs: u32,
        screen_ordinal: usize,
    ) -> Result<RecordingSessionState, String> {
        let mut active = lock_unpoison(&self.active);
        if let Some(ref rec) = *active {
            return Ok(RecordingSessionState {
                session_id: rec.session_id.clone(),
                status: "recording".to_string(),
                output_path: rec.output_path.display().to_string(),
                device_label: "screen".to_string(),
                codec: rec.codec.clone(),
                fps: rec.fps,
                width: rec.width,
                height: rec.height,
                max_duration_secs: rec.max_duration_secs,
                started_at_ms: rec.started_at_ms,
                stopped_at_ms: None,
                duration_secs: Some(now_ms().saturating_sub(rec.started_at_ms) as f64 / 1000.0),
                bytes_written: fs::metadata(&rec.output_path).map(|m| m.len()).unwrap_or(0),
                keyframe_keys: Vec::new(),
                contact_sheet_key: None,
                last_error: None,
            });
        }
        let ffmpeg = Self::resolve_binary("ffmpeg")
            .ok_or_else(|| "ffmpeg binary not found in PATH".to_string())?;
        let dir = self.ensure_media_dir()?;
        let backend = self.detect_backend(&ffmpeg, screen_ordinal);
        let caps = self.probe_capabilities();
        let encoder = if DesktopOs::current() == DesktopOs::MacOs && caps.videotoolbox_available {
            FfmpegVideoEncoder::VideoToolbox
        } else {
            FfmpegVideoEncoder::LibX264
        };
        let now = now_ms();
        let session_id = format!("rec_{now}");
        let output_path = dir.join(format!("{session_id}.mp4"));
        let fps_clamped = fps.clamp(1, 30);
        let max_s = max_duration_secs.clamp(5, 600);
        let args = build_cross_platform_recording_args(
            &backend,
            encoder,
            &output_path.to_string_lossy(),
            fps_clamped,
            logical_width,
            logical_height,
            max_s,
        );
        let child = Command::new(&ffmpeg)
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("ffmpeg start_recording spawn failed: {e}"))?;
        let codec = encoder.as_str().to_string();
        *active = Some(ActiveRecording {
            child,
            session_id: session_id.clone(),
            output_path: output_path.clone(),
            started_at_ms: now,
            fps: fps_clamped,
            width: logical_width,
            height: logical_height,
            max_duration_secs: max_s,
            codec: codec.clone(),
        });
        *lock_unpoison(&self.last_recording_path) = Some(output_path.clone());
        Ok(RecordingSessionState {
            session_id,
            status: "recording".to_string(),
            output_path: output_path.display().to_string(),
            device_label: "screen".to_string(),
            codec,
            fps: fps_clamped,
            width: logical_width,
            height: logical_height,
            max_duration_secs: max_s,
            started_at_ms: now,
            stopped_at_ms: None,
            duration_secs: Some(0.0),
            bytes_written: 0,
            keyframe_keys: Vec::new(),
            contact_sheet_key: None,
            last_error: None,
        })
    }

    fn stop_recording(&self) -> Result<RecordingSessionState, String> {
        let rec_opt = lock_unpoison(&self.active).take();
        let Some(mut rec) = rec_opt else {
            return Ok(self.recording_status());
        };
        terminate_ffmpeg_child_bounded(&mut rec.child, 2500);
        let stopped_at = now_ms();
        let dur_secs = stopped_at.saturating_sub(rec.started_at_ms) as f64 / 1000.0;
        let bytes_written = fs::metadata(&rec.output_path).map(|m| m.len()).unwrap_or(0);
        *lock_unpoison(&self.last_recording_path) = Some(rec.output_path.clone());
        Ok(RecordingSessionState {
            session_id: rec.session_id,
            status: "stopped".to_string(),
            output_path: rec.output_path.display().to_string(),
            device_label: "screen".to_string(),
            codec: rec.codec,
            fps: rec.fps,
            width: rec.width,
            height: rec.height,
            max_duration_secs: rec.max_duration_secs,
            started_at_ms: rec.started_at_ms,
            stopped_at_ms: Some(stopped_at),
            duration_secs: Some(dur_secs),
            bytes_written,
            keyframe_keys: Vec::new(),
            contact_sheet_key: None,
            last_error: None,
        })
    }

    fn recording_status(&self) -> RecordingSessionState {
        let active = lock_unpoison(&self.active);
        if let Some(ref rec) = *active {
            RecordingSessionState {
                session_id: rec.session_id.clone(),
                status: "recording".to_string(),
                output_path: rec.output_path.display().to_string(),
                device_label: "screen".to_string(),
                codec: rec.codec.clone(),
                fps: rec.fps,
                width: rec.width,
                height: rec.height,
                max_duration_secs: rec.max_duration_secs,
                started_at_ms: rec.started_at_ms,
                stopped_at_ms: None,
                duration_secs: Some(now_ms().saturating_sub(rec.started_at_ms) as f64 / 1000.0),
                bytes_written: fs::metadata(&rec.output_path).map(|m| m.len()).unwrap_or(0),
                keyframe_keys: Vec::new(),
                contact_sheet_key: None,
                last_error: None,
            }
        } else {
            let last = lock_unpoison(&self.last_recording_path).clone();
            let mut st = RecordingSessionState::default();
            if let Some(path) = last {
                st.bytes_written = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                st.output_path = path.display().to_string();
            }
            st
        }
    }

    fn extract_keyframes(
        &self,
        video_path: Option<&Path>,
        sample_fps: f32,
        max_frames: usize,
        max_width: u32,
        scene_threshold: Option<f32>,
    ) -> Result<Vec<CapturedFrameArtifact>, String> {
        let ffmpeg = Self::resolve_binary("ffmpeg")
            .ok_or_else(|| "ffmpeg binary not found in PATH".to_string())?;
        let target_video = video_path
            .map(Path::to_path_buf)
            .or_else(|| lock_unpoison(&self.last_recording_path).clone())
            .ok_or_else(|| "no video path available for keyframe extraction".to_string())?;
        let out_dir = self.ensure_media_dir()?.join(format!("kf_{}", now_ms()));
        fs::create_dir_all(&out_dir).map_err(|e| format!("keyframe mkdir failed: {e}"))?;
        let pattern = out_dir.join("frame_%03d.jpg");
        let args = build_ffmpeg_keyframe_extract_args(
            &target_video.to_string_lossy(),
            &pattern.to_string_lossy(),
            sample_fps,
            max_frames.clamp(1, 24),
            max_width,
            scene_threshold,
        );
        let status = Command::new(&ffmpeg)
            .args(&args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| format!("ffmpeg keyframe extract failed: {e}"))?;
        if !status.success() {
            return Err("ffmpeg keyframe extraction exited non-zero".to_string());
        }
        let mut files: Vec<PathBuf> = fs::read_dir(&out_dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("jpg"))
            .collect();
        files.sort();
        let mut out = Vec::new();
        for (idx, path) in files.iter().take(max_frames.clamp(1, 24)).enumerate() {
            let key = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| format!("frame_{idx}.jpg"));
            if let Ok(art) = self.build_artifact_from_file(
                path,
                key,
                "ffmpeg_keyframe",
                format!("Keyframe #{}", idx + 1),
            ) {
                out.push(art);
            }
        }
        // Unlink ALL transient extracted keyframe JPEGs immediately after in-memory base64 load!
        for path in &files {
            let _ = fs::remove_file(path);
        }
        let _ = sweep_workspace_media_dir(&self.media_root, &CuaMediaSweepPolicy::default());
        Ok(out)
    }

    fn build_contact_sheet(
        &self,
        video_path: Option<&Path>,
        cols: u8,
        rows: u8,
        tile_width: u32,
        sample_fps: f32,
    ) -> Result<CapturedFrameArtifact, String> {
        let ffmpeg = Self::resolve_binary("ffmpeg")
            .ok_or_else(|| "ffmpeg binary not found in PATH".to_string())?;
        let target_video = video_path
            .map(Path::to_path_buf)
            .or_else(|| lock_unpoison(&self.last_recording_path).clone())
            .ok_or_else(|| "no video path available for contact sheet".to_string())?;
        let dir = self.ensure_media_dir()?;
        let key = format!("sheet_{}.jpg", now_ms());
        let out_path = dir.join(&key);
        let _ephemeral_guard = EphemeralCaptureGuard(out_path.clone());
        let args = build_ffmpeg_contact_sheet_args(
            &target_video.to_string_lossy(),
            &out_path.to_string_lossy(),
            cols.clamp(2, 6),
            rows.clamp(1, 6),
            tile_width.clamp(160, 640),
            sample_fps,
        );
        let status = Command::new(&ffmpeg)
            .args(&args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| format!("ffmpeg contact sheet failed: {e}"))?;
        if !status.success() {
            return Err("ffmpeg contact sheet generation exited non-zero".to_string());
        }
        let art = self.build_artifact_from_file(
            &out_path,
            key,
            "ffmpeg_contact_sheet",
            format!("Contact sheet {cols}x{rows}"),
        )?;
        let _ = sweep_workspace_media_dir(&self.media_root, &CuaMediaSweepPolicy::default());
        Ok(art)
    }

    fn probe_video_metadata(&self, video_path: &Path) -> Result<(f64, u32, u32, String), String> {
        let ffprobe = Self::resolve_binary("ffprobe")
            .ok_or_else(|| "ffprobe binary not found in PATH".to_string())?;
        let args = build_ffprobe_video_args(&video_path.to_string_lossy());
        let out = Command::new(&ffprobe)
            .args(&args)
            .output()
            .map_err(|e| format!("ffprobe failed: {e}"))?;
        let text = String::from_utf8_lossy(&out.stdout);
        parse_ffprobe_video_json(&text)
            .ok_or_else(|| "ffprobe returned unrecognized video metadata".to_string())
    }

    fn prune_recordings(&self) -> (usize, u64) {
        let Ok(rd) = fs::read_dir(&self.media_root) else {
            return (0, 0);
        };
        let mut files: Vec<(u64, u64, PathBuf)> = rd
            .flatten()
            .filter_map(|e| {
                let path = e.path();
                if !path.is_file() {
                    return None;
                }
                let meta = fs::metadata(&path).ok()?;
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                Some((mtime, meta.len(), path))
            })
            .collect();
        if files.len() <= MAX_RECORDING_FILES {
            return (0, 0);
        }
        files.sort_by_key(|(mtime, _, _)| *mtime);
        let to_remove = files.len() - MAX_RECORDING_FILES;
        let mut count = 0usize;
        let mut bytes = 0u64;
        for (_, sz, path) in files.into_iter().take(to_remove) {
            if fs::remove_file(&path).is_ok() {
                count += 1;
                bytes = bytes.saturating_add(sz);
            }
        }
        (count, bytes)
    }
}

impl Drop for FfmpegMediaEngine {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.active.lock() {
            if let Some(mut rec) = guard.take() {
                terminate_ffmpeg_child_bounded(&mut rec.child, 1000);
            }
        }
    }
}

fn terminate_ffmpeg_child_bounded(child: &mut Child, grace_ms: u64) {
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(b"q\n");
        let _ = stdin.flush();
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(grace_ms);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return;
            }
        }
    }
}

impl IFfmpegMediaEngineAdapter for FfmpegMediaEngine {}
