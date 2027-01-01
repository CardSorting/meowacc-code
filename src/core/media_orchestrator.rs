// [LAYER: CORE]
//! FFmpeg screen-capture, recording, keyframe, and contact-sheet orchestrator (`media.*` RPCs)
//! with a bounded FIFO visual context ring (`MAX = 16` frames).

use crate::domain::interfaces::IFfmpegMediaEngine;
use crate::domain::types::media_types::CapturedFrameArtifact;
use crate::plumbing::fifo_queue::{BoundedFifoQueue, FifoOverflowPolicy};
use crate::plumbing::hash_and_math::lock_unpoison;
use serde_json::{json, Map, Value};
use std::path::Path;
use std::sync::{Arc, Mutex};

pub const MAX_VISUAL_CONTEXT_FRAMES: usize = 16;

pub fn new_visual_context_ring() -> Arc<Mutex<BoundedFifoQueue<CapturedFrameArtifact>>> {
    Arc::new(Mutex::new(BoundedFifoQueue::new(
        MAX_VISUAL_CONTEXT_FRAMES,
        8 * 1024 * 1024,
        FifoOverflowPolicy::DropOldest,
    )))
}

/// Executes a `media.*` / `screen_record` action through `IFfmpegMediaEngine`.
pub fn dispatch_media_action(
    media: &dyn IFfmpegMediaEngine,
    ring: &Arc<Mutex<BoundedFifoQueue<CapturedFrameArtifact>>>,
    args: &Map<String, Value>,
) -> Result<(Value, bool), String> {
    let action = args
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("probe")
        .trim()
        .to_ascii_lowercase();
    match action.as_str() {
        "probe" | "status" => {
            let caps = media.probe_capabilities();
            let rec = media.recording_status();
            let ring_len = lock_unpoison(ring).len();
            Ok((
                json!({
                    "capabilities": caps,
                    "recording": rec,
                    "visualContextFrames": ring_len
                }),
                false,
            ))
        }
        "screenshot" | "capture" => {
            let w = args.get("width").and_then(Value::as_u64).unwrap_or(1280) as u32;
            let h = args.get("height").and_then(Value::as_u64).unwrap_or(800) as u32;
            let q = args.get("quality").and_then(Value::as_u64).unwrap_or(75) as u8;
            let ord = args.get("screen").and_then(Value::as_u64).unwrap_or(0) as usize;
            let art = media.capture_screenshot(w, h, q, ord)?;
            let sz = art.byte_size.max(64);
            let _ = lock_unpoison(ring).try_enqueue(art.clone(), sz);
            Ok((serde_json::to_value(&art).unwrap_or(json!({})), true))
        }
        "start_recording" => {
            let fps = args.get("fps").and_then(Value::as_u64).unwrap_or(4) as u8;
            let w = args.get("width").and_then(Value::as_u64).unwrap_or(1280) as u32;
            let h = args.get("height").and_then(Value::as_u64).unwrap_or(800) as u32;
            let max_s = args
                .get("maxDurationSecs")
                .and_then(Value::as_u64)
                .unwrap_or(120) as u32;
            let ord = args.get("screen").and_then(Value::as_u64).unwrap_or(0) as usize;
            let st = media.start_recording(fps, w, h, max_s, ord)?;
            Ok((serde_json::to_value(&st).unwrap_or(json!({})), true))
        }
        "stop_recording" => {
            let st = media.stop_recording()?;
            Ok((serde_json::to_value(&st).unwrap_or(json!({})), true))
        }
        "extract_keyframes" => {
            let vpath = args.get("videoPath").and_then(Value::as_str).map(Path::new);
            let fps = args.get("fps").and_then(Value::as_f64).unwrap_or(1.0) as f32;
            let max_frames = args.get("maxFrames").and_then(Value::as_u64).unwrap_or(8) as usize;
            let max_width = args.get("maxWidth").and_then(Value::as_u64).unwrap_or(960) as u32;
            let thresh = args
                .get("sceneThreshold")
                .and_then(Value::as_f64)
                .map(|v| v as f32);
            let frames = media.extract_keyframes(vpath, fps, max_frames, max_width, thresh)?;
            {
                let mut r = lock_unpoison(ring);
                for f in &frames {
                    let _ = r.try_enqueue(f.clone(), f.byte_size.max(64));
                }
            }
            Ok((json!({ "count": frames.len(), "frames": frames }), true))
        }
        "contact_sheet" => {
            let vpath = args.get("videoPath").and_then(Value::as_str).map(Path::new);
            let cols = args.get("cols").and_then(Value::as_u64).unwrap_or(3) as u8;
            let rows = args.get("rows").and_then(Value::as_u64).unwrap_or(2) as u8;
            let tile_w = args.get("tileWidth").and_then(Value::as_u64).unwrap_or(320) as u32;
            let fps = args.get("fps").and_then(Value::as_f64).unwrap_or(0.5) as f32;
            let art = media.build_contact_sheet(vpath, cols, rows, tile_w, fps)?;
            let sz = art.byte_size.max(64);
            let _ = lock_unpoison(ring).try_enqueue(art.clone(), sz);
            Ok((serde_json::to_value(&art).unwrap_or(json!({})), true))
        }
        "probe_video" => {
            let vpath = args
                .get("videoPath")
                .and_then(Value::as_str)
                .ok_or_else(|| "videoPath is required for probe_video".to_string())?;
            let (dur, w, h, codec) = media.probe_video_metadata(Path::new(vpath))?;
            Ok((
                json!({
                    "durationSecs": dur,
                    "width": w,
                    "height": h,
                    "codec": codec
                }),
                false,
            ))
        }
        "prune" => {
            let (removed, freed) = media.prune_recordings();
            Ok((json!({ "removed": removed, "freedBytes": freed }), removed > 0))
        }
        other => Err(format!("Unsupported media action '{other}'")),
    }
}
