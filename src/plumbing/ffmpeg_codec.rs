// [LAYER: PLUMBING]
//! Pure, stateless FFmpeg command-line builders, AVFoundation device-list parser,
//! cross-platform capture backend selectors (macOS AVFoundation, Windows GDI/DDA, Linux X11/Wayland),
//! and ffprobe metadata parser for computer-use screenshots, crash-safe fragmented MP4
//! recordings, scene-change keyframe extraction, and contact sheets.

/// Cross-platform screen capture input backend for FFmpeg.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FfmpegCaptureBackend {
    MacOsAvFoundation {
        device_index: usize,
    },
    WindowsGdiGrab {
        offset_x: i32,
        offset_y: i32,
        capture_width: Option<u32>,
        capture_height: Option<u32>,
    },
    WindowsDdaGrab {
        output_idx: usize,
    },
    LinuxX11Grab {
        display: String,
        offset_x: i32,
        offset_y: i32,
        capture_width: u32,
        capture_height: u32,
    },
}

/// Hardware or software H.264 encoder detected from `ffmpeg -encoders` / `-version`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FfmpegVideoEncoder {
    VideoToolbox,
    Nvenc,
    Qsv,
    Amf,
    Vaapi,
    LibX264,
}

impl FfmpegVideoEncoder {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::VideoToolbox => "h264_videotoolbox",
            Self::Nvenc => "h264_nvenc",
            Self::Qsv => "h264_qsv",
            Self::Amf => "h264_amf",
            Self::Vaapi => "h264_vaapi",
            Self::LibX264 => "libx264",
        }
    }

    pub fn detect_from_encoders_output(output: &str, os: &str) -> Self {
        match os {
            "macos" if output.contains("h264_videotoolbox") || output.contains("enable-videotoolbox") => {
                Self::VideoToolbox
            }
            "windows" if output.contains("h264_nvenc") => Self::Nvenc,
            "windows" if output.contains("h264_qsv") => Self::Qsv,
            "windows" if output.contains("h264_amf") => Self::Amf,
            "linux" if output.contains("h264_nvenc") => Self::Nvenc,
            "linux" if output.contains("h264_vaapi") => Self::Vaapi,
            _ => Self::LibX264,
        }
    }
}

/// Builds cross-platform FFmpeg single-frame JPEG screenshot args for macOS, Windows, and Linux X11.
pub fn build_cross_platform_screenshot_args(
    backend: &FfmpegCaptureBackend,
    output_path: &str,
    logical_width: u32,
    logical_height: u32,
    jpeg_quality: u8,
) -> Vec<String> {
    let w = (logical_width.clamp(320, 3840) / 2) * 2;
    let h = (logical_height.clamp(200, 2160) / 2) * 2;
    let q = jpeg_quality.clamp(2, 12);
    let mut args = vec!["-hide_banner".into(), "-loglevel".into(), "error".into()];
    match backend {
        FfmpegCaptureBackend::MacOsAvFoundation { device_index } => {
            return build_ffmpeg_screenshot_args(*device_index, output_path, w, h, q);
        }
        FfmpegCaptureBackend::WindowsGdiGrab {
            offset_x,
            offset_y,
            capture_width,
            capture_height,
        } => {
            args.extend([
                "-f".into(),
                "gdigrab".into(),
                "-framerate".into(),
                "30".into(),
                "-draw_mouse".into(),
                "1".into(),
                "-offset_x".into(),
                offset_x.to_string(),
                "-offset_y".into(),
                offset_y.to_string(),
            ]);
            if let (Some(cw), Some(ch)) = (capture_width, capture_height) {
                args.extend(["-video_size".into(), format!("{cw}x{ch}")]);
            }
            args.extend([
                "-i".into(),
                "desktop".into(),
                "-frames:v".into(),
                "1".into(),
                "-vf".into(),
                format!("scale={w}:{h}:flags=lanczos"),
            ]);
        }
        FfmpegCaptureBackend::WindowsDdaGrab { output_idx } => {
            args.extend([
                "-filter_complex".into(),
                format!("ddagrab=output_idx={output_idx}:framerate=30:draw_mouse=1,hwdownload,format=bgra,scale={w}:{h}:flags=lanczos"),
                "-frames:v".into(),
                "1".into(),
            ]);
        }
        FfmpegCaptureBackend::LinuxX11Grab {
            display,
            offset_x,
            offset_y,
            capture_width,
            capture_height,
        } => {
            args.extend([
                "-f".into(),
                "x11grab".into(),
                "-framerate".into(),
                "30".into(),
                "-draw_mouse".into(),
                "1".into(),
                "-video_size".into(),
                format!("{capture_width}x{capture_height}"),
                "-i".into(),
                format!("{display}+{offset_x},{offset_y}"),
                "-frames:v".into(),
                "1".into(),
                "-vf".into(),
                format!("scale={w}:{h}:flags=lanczos"),
            ]);
        }
    }
    args.extend(["-q:v".into(), q.to_string(), "-y".into(), output_path.to_string()]);
    args
}

/// Builds cross-platform crash-safe fragmented MP4 recording args for macOS, Windows, and Linux X11.
pub fn build_cross_platform_recording_args(
    backend: &FfmpegCaptureBackend,
    encoder: FfmpegVideoEncoder,
    output_path: &str,
    fps: u8,
    logical_width: u32,
    logical_height: u32,
    max_duration_secs: u32,
) -> Vec<String> {
    let clamped_fps = fps.clamp(1, 30);
    let w = (logical_width.clamp(320, 3840) / 2) * 2;
    let h = (logical_height.clamp(200, 2160) / 2) * 2;
    let dur = max_duration_secs.clamp(5, 600);
    if let FfmpegCaptureBackend::MacOsAvFoundation { device_index } = backend {
        return build_ffmpeg_recording_args(
            *device_index,
            output_path,
            clamped_fps,
            w,
            h,
            dur,
            encoder == FfmpegVideoEncoder::VideoToolbox,
        );
    }
    let mut args = vec!["-hide_banner".into(), "-loglevel".into(), "error".into()];
    match backend {
        FfmpegCaptureBackend::WindowsGdiGrab {
            offset_x,
            offset_y,
            capture_width,
            capture_height,
        } => {
            args.extend([
                "-f".into(),
                "gdigrab".into(),
                "-framerate".into(),
                clamped_fps.to_string(),
                "-draw_mouse".into(),
                "1".into(),
                "-offset_x".into(),
                offset_x.to_string(),
                "-offset_y".into(),
                offset_y.to_string(),
            ]);
            if let (Some(cw), Some(ch)) = (capture_width, capture_height) {
                args.extend(["-video_size".into(), format!("{cw}x{ch}")]);
            }
            args.extend([
                "-i".into(),
                "desktop".into(),
                "-t".into(),
                dur.to_string(),
                "-vf".into(),
                format!("scale={w}:{h}:flags=bilinear,format=yuv420p"),
            ]);
        }
        FfmpegCaptureBackend::WindowsDdaGrab { output_idx } => {
            args.extend([
                "-filter_complex".into(),
                format!("ddagrab=output_idx={output_idx}:framerate={clamped_fps}:draw_mouse=1,hwdownload,format=bgra,scale={w}:{h}:flags=bilinear,format=yuv420p"),
                "-t".into(),
                dur.to_string(),
            ]);
        }
        FfmpegCaptureBackend::LinuxX11Grab {
            display,
            offset_x,
            offset_y,
            capture_width,
            capture_height,
        } => {
            args.extend([
                "-f".into(),
                "x11grab".into(),
                "-framerate".into(),
                clamped_fps.to_string(),
                "-draw_mouse".into(),
                "1".into(),
                "-video_size".into(),
                format!("{capture_width}x{capture_height}"),
                "-i".into(),
                format!("{display}+{offset_x},{offset_y}"),
                "-t".into(),
                dur.to_string(),
                "-vf".into(),
                format!("scale={w}:{h}:flags=bilinear,format=yuv420p"),
            ]);
        }
        FfmpegCaptureBackend::MacOsAvFoundation { .. } => unreachable!(),
    }
    match encoder {
        FfmpegVideoEncoder::Nvenc => {
            args.extend(["-c:v".into(), "h264_nvenc".into(), "-preset".into(), "p1".into(), "-b:v".into(), "2500k".into()]);
        }
        FfmpegVideoEncoder::Qsv => {
            args.extend(["-c:v".into(), "h264_qsv".into(), "-preset".into(), "veryfast".into(), "-b:v".into(), "2500k".into()]);
        }
        FfmpegVideoEncoder::Amf => {
            args.extend(["-c:v".into(), "h264_amf".into(), "-quality".into(), "speed".into(), "-b:v".into(), "2500k".into()]);
        }
        _ => {
            args.extend(["-c:v".into(), "libx264".into(), "-preset".into(), "ultrafast".into(), "-crf".into(), "28".into()]);
        }
    }
    args.extend([
        "-g".into(),
        (clamped_fps as u32 * 2).to_string(),
        "-movflags".into(),
        "+frag_keyframe+empty_moov+default_base_moof".into(),
        "-y".into(),
        output_path.to_string(),
    ]);
    args
}

/// Parses `ffmpeg -f avfoundation -list_devices true -i ""` stderr output and returns
/// `(device_index, device_name)` for the requested screen capture index (default `0` -> `"Capture screen 0"`).
pub fn parse_avfoundation_screen_device(stderr: &str, screen_ordinal: usize) -> Option<(usize, String)> {
    let mut in_video_section = false;
    let target_needle = format!("capture screen {screen_ordinal}");
    let mut first_screen: Option<(usize, String)> = None;

    for raw_line in stderr.lines() {
        let line = raw_line.trim();
        let lower = line.to_ascii_lowercase();
        if lower.contains("avfoundation video devices:") {
            in_video_section = true;
            continue;
        }
        if lower.contains("avfoundation audio devices:") {
            in_video_section = false;
            continue;
        }
        if !in_video_section {
            continue;
        }
        // Match lines like `[AVFoundation indev @ 0x...] [2] Capture screen 0`
        if let Some(bracket_pos) = line.rfind('[') {
            let after = &line[bracket_pos + 1..];
            if let Some(close_pos) = after.find(']') {
                let idx_str = after[..close_pos].trim();
                let name = after[close_pos + 1..].trim();
                if let Ok(idx) = idx_str.parse::<usize>() {
                    let name_lower = name.to_ascii_lowercase();
                    if name_lower.contains(&target_needle) {
                        return Some((idx, name.to_string()));
                    }
                    if first_screen.is_none() && name_lower.contains("capture screen") {
                        first_screen = Some((idx, name.to_string()));
                    }
                }
            }
        }
    }
    first_screen
}

/// Builds deterministic FFmpeg arguments for a 1x-logical-Retina single-frame JPEG screenshot.
pub fn build_ffmpeg_screenshot_args(
    device_index: usize,
    output_path: &str,
    logical_width: u32,
    logical_height: u32,
    jpeg_quality: u8,
) -> Vec<String> {
    let w = (logical_width.clamp(320, 3840) / 2) * 2;
    let h = (logical_height.clamp(200, 2160) / 2) * 2;
    let q = jpeg_quality.clamp(2, 12);
    vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-f".into(),
        "avfoundation".into(),
        "-framerate".into(),
        "30".into(),
        "-capture_cursor".into(),
        "1".into(),
        "-i".into(),
        format!("{device_index}:none"),
        "-frames:v".into(),
        "1".into(),
        "-vf".into(),
        format!("scale={w}:{h}:flags=lanczos"),
        "-q:v".into(),
        q.to_string(),
        "-y".into(),
        output_path.to_string(),
    ]
}

/// Builds FFmpeg arguments for crash-safe fragmented MP4 desktop recording (`+frag_keyframe+empty_moov`)
/// with bounded duration cap (`max_duration_secs`) and Apple VideoToolbox or ultrafast x264 encoding.
pub fn build_ffmpeg_recording_args(
    device_index: usize,
    output_path: &str,
    fps: u8,
    logical_width: u32,
    logical_height: u32,
    max_duration_secs: u32,
    use_videotoolbox: bool,
) -> Vec<String> {
    let clamped_fps = fps.clamp(1, 30);
    let w = (logical_width.clamp(320, 3840) / 2) * 2;
    let h = (logical_height.clamp(200, 2160) / 2) * 2;
    let dur = max_duration_secs.clamp(5, 600);
    let mut args = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-f".into(),
        "avfoundation".into(),
        "-framerate".into(),
        clamped_fps.to_string(),
        "-capture_cursor".into(),
        "1".into(),
        "-i".into(),
        format!("{device_index}:none"),
        "-t".into(),
        dur.to_string(),
        "-vf".into(),
        format!("scale={w}:{h}:flags=bilinear,format=yuv420p"),
    ];
    if use_videotoolbox {
        args.extend([
            "-c:v".into(),
            "h264_videotoolbox".into(),
            "-b:v".into(),
            "2500k".into(),
            "-realtime".into(),
            "1".into(),
        ]);
    } else {
        args.extend([
            "-c:v".into(),
            "libx264".into(),
            "-preset".into(),
            "ultrafast".into(),
            "-crf".into(),
            "28".into(),
        ]);
    }
    args.extend([
        "-g".into(),
        (clamped_fps as u32 * 2).to_string(),
        "-movflags".into(),
        "+frag_keyframe+empty_moov+default_base_moof".into(),
        "-y".into(),
        output_path.to_string(),
    ]);
    args
}

/// Builds FFmpeg arguments to extract bounded JPEG keyframes from a recording for multimodal context.
/// When `scene_threshold` is `Some(t)` (e.g. `0.06`), uses scene-change detection (`eq(n,0)+gt(scene,t)`)
/// with variable-frame-rate output so UI transitions are captured without redundant static frames.
pub fn build_ffmpeg_keyframe_extract_args(
    input_video_path: &str,
    output_pattern: &str,
    sample_fps: f32,
    max_frames: usize,
    max_width: u32,
    scene_threshold: Option<f32>,
) -> Vec<String> {
    let frames = max_frames.clamp(1, 24);
    let w = (max_width.clamp(320, 1920) / 2) * 2;
    if let Some(thresh) = scene_threshold {
        let t = thresh.clamp(0.01, 0.90);
        return vec![
            "-hide_banner".into(),
            "-loglevel".into(),
            "error".into(),
            "-i".into(),
            input_video_path.to_string(),
            "-vf".into(),
            format!("select='eq(n,0)+gt(scene,{t:.3})',scale='min({w},iw)':-2"),
            "-fps_mode".into(),
            "vfr".into(),
            "-frames:v".into(),
            frames.to_string(),
            "-q:v".into(),
            "5".into(),
            "-y".into(),
            output_pattern.to_string(),
        ];
    }
    let fps = sample_fps.clamp(0.1, 4.0);
    vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-i".into(),
        input_video_path.to_string(),
        "-vf".into(),
        format!("fps={fps:.2},scale='min({w},iw)':-2"),
        "-frames:v".into(),
        frames.to_string(),
        "-q:v".into(),
        "5".into(),
        "-y".into(),
        output_pattern.to_string(),
    ]
}

/// Builds deterministic `ffprobe` arguments to verify video container duration, codec, and dimensions.
pub fn build_ffprobe_video_args(input_video_path: &str) -> Vec<String> {
    vec![
        "-v".into(),
        "error".into(),
        "-select_streams".into(),
        "v:0".into(),
        "-show_entries".into(),
        "format=duration,size:stream=width,height,codec_name".into(),
        "-of".into(),
        "json".into(),
        input_video_path.to_string(),
    ]
}

/// Parses `ffprobe -of json` output into `(duration_secs, width, height, codec_name)`.
pub fn parse_ffprobe_video_json(stdout: &str) -> Option<(f64, u32, u32, String)> {
    let val: serde_json::Value = serde_json::from_str(stdout).ok()?;
    let duration = val
        .get("format")
        .and_then(|f| f.get("duration"))
        .and_then(|d| {
            d.as_str()
                .and_then(|s| s.parse::<f64>().ok())
                .or_else(|| d.as_f64())
        })
        .unwrap_or(0.0);
    let stream = val.get("streams")?.as_array()?.first()?;
    let width = stream.get("width")?.as_u64()? as u32;
    let height = stream.get("height")?.as_u64()? as u32;
    let codec = stream
        .get("codec_name")
        .and_then(|c| c.as_str())
        .unwrap_or("h264")
        .to_string();
    Some((duration, width, height, codec))
}

/// Builds FFmpeg arguments to compose a compact `cols x rows` visual timeline contact sheet
/// from a video recording so a single multimodal image conveys temporal desktop evolution.
pub fn build_ffmpeg_contact_sheet_args(
    input_video_path: &str,
    output_jpeg_path: &str,
    cols: u8,
    rows: u8,
    tile_width: u32,
    sample_fps: f32,
) -> Vec<String> {
    let c = cols.clamp(2, 6);
    let r = rows.clamp(1, 4);
    let tw = (tile_width.clamp(160, 640) / 2) * 2;
    let fps = sample_fps.clamp(0.2, 4.0);
    vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-i".into(),
        input_video_path.to_string(),
        "-vf".into(),
        format!("fps={fps:.2},scale={tw}:-2,tile={c}x{r}:padding=4:margin=4"),
        "-frames:v".into(),
        "1".into(),
        "-q:v".into(),
        "4".into(),
        "-y".into(),
        output_jpeg_path.to_string(),
    ]
}

/// Builds deterministic FFmpeg `lavfi` synthetic fragmented-MP4 args for hardware-free CI verification.
pub fn build_ffmpeg_synthetic_test_video_args(
    output_path: &str,
    duration_secs: u8,
    width: u32,
    height: u32,
) -> Vec<String> {
    let dur = duration_secs.clamp(1, 5);
    let w = (width.clamp(160, 1280) / 2) * 2;
    let h = (height.clamp(120, 720) / 2) * 2;
    vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-f".into(),
        "lavfi".into(),
        "-i".into(),
        format!("testsrc=duration={dur}:size={w}x{h}:rate=4"),
        "-c:v".into(),
        "libx264".into(),
        "-preset".into(),
        "ultrafast".into(),
        "-pix_fmt".into(),
        "yuv420p".into(),
        "-movflags".into(),
        "+frag_keyframe+empty_moov+default_base_moof".into(),
        "-y".into(),
        output_path.to_string(),
    ]
}
