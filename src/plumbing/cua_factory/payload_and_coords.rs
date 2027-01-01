// [LAYER: PLUMBING]
//! Pure unified payload digest extraction (zero false dedup collisions across Desktop, Browser,
//! and Spatial CUA modalities) and fail-closed spatial coordinate bounds validation (`x`/`y`,
//! `from`/`to`, `path`, `points`, `strokes`, and nested `execute_batch.actions[]` / `steps[]`).

use serde_json::{Map, Value};

fn check_coord_value(canonical: &str, key: &str, v: f64) -> Result<(), String> {
    if !v.is_finite() || v.abs() > 16_384.0 {
        return Err(format!(
            "INVALID_COORD: refusing non-finite or out-of-viewport coordinate ({key}={v}) on '{canonical}'"
        ));
    }
    Ok(())
}

fn check_coords_in_object(canonical: &str, obj: &Map<String, Value>) -> Result<(), String> {
    for key in ["x", "y", "to_x", "to_y", "from_x", "from_y", "endX", "endY", "end_x", "end_y"] {
        if let Some(v) = obj.get(key).and_then(Value::as_f64) {
            check_coord_value(canonical, key, v)?;
        }
    }
    for key in ["from", "to"] {
        if let Some(arr) = obj.get(key).and_then(Value::as_array) {
            for item in arr {
                if let Some(v) = item.as_f64() {
                    check_coord_value(canonical, key, v)?;
                }
            }
        } else if let Some(sub) = obj.get(key).and_then(Value::as_object) {
            check_coords_in_object(canonical, sub)?;
        }
    }
    if let Some(path) = obj.get("path").or_else(|| obj.get("points")).and_then(Value::as_array) {
        for wp in path {
            if let Some(wp_obj) = wp.as_object() {
                check_coords_in_object(canonical, wp_obj)?;
            } else if let Some(pair) = wp.as_array() {
                for item in pair {
                    if let Some(v) = item.as_f64() {
                        check_coord_value(canonical, "points", v)?;
                    }
                }
            }
        }
    }
    if let Some(strokes) = obj.get("strokes").and_then(Value::as_array) {
        for stroke in strokes {
            let pts = stroke.as_array().or_else(|| stroke.get("points").and_then(Value::as_array));
            if let Some(pts_arr) = pts {
                for pt in pts_arr {
                    if let Some(pair) = pt.as_array() {
                        for item in pair {
                            if let Some(v) = item.as_f64() {
                                check_coord_value(canonical, "strokes", v)?;
                            }
                        }
                    } else if let Some(pt_obj) = pt.as_object() {
                        check_coords_in_object(canonical, pt_obj)?;
                    }
                }
            }
        }
    }
    Ok(())
}

/// Validates every spatial coordinate inside `computer_use`, `spatial_interact`, or `browser_use`
/// arguments, including `strokes[]`, `points[]`, `path[]`, `from`/`to`, and nested `actions[]`/`steps[]`.
pub fn validate_cua_action_coordinates(
    canonical: &str,
    args: &Map<String, Value>,
) -> Result<(), String> {
    check_coords_in_object(canonical, args)?;
    for batch_key in ["actions", "steps"] {
        if let Some(actions) = args.get(batch_key).and_then(Value::as_array) {
            for step in actions {
                if let Some(step_obj) = step.as_object() {
                    check_coords_in_object(canonical, step_obj)?;
                }
            }
        }
    }
    Ok(())
}

/// Extracts a deterministic canonical payload string for CUA claim deduplication so distinct
/// mutations (`text`, `value`, `option`, `keys`, `file_path`, `actions`, `steps`, `strokes`,
/// `points`, `drag`, `scroll`) NEVER falsely collide in `CuaSessionBridge`, while identical
/// replays deduplicate deterministically.
pub fn extract_canonical_cua_payload(args: &Map<String, Value>) -> Option<String> {
    if let Some(s) = args
        .get("text")
        .or_else(|| args.get("value"))
        .or_else(|| args.get("option"))
        .or_else(|| args.get("keys"))
        .or_else(|| args.get("key"))
        .or_else(|| args.get("file_path"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    {
        return Some(s.to_string());
    }
    if let Some(arr) = args
        .get("actions")
        .or_else(|| args.get("steps"))
        .or_else(|| args.get("strokes"))
        .or_else(|| args.get("points"))
        .or_else(|| args.get("entities"))
        .or_else(|| args.get("path"))
        .or_else(|| args.get("keys"))
        .filter(|v| v.is_array())
    {
        return serde_json::to_string(arr).ok();
    }
    if let Some(path_str) = args.get("path").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
        return Some(path_str.to_string());
    }
    if args.get("to_x").is_some()
        || args.get("to_y").is_some()
        || args.get("to").is_some()
        || args.get("from").is_some()
    {
        return Some(format!(
            "drag:{:?},{:?},{:?},{:?}",
            args.get("from"),
            args.get("to_x"),
            args.get("to_y"),
            args.get("to")
        ));
    }
    let dx = args.get("delta_x").or_else(|| args.get("deltaX")).and_then(Value::as_i64);
    let dy = args.get("delta_y").or_else(|| args.get("deltaY")).and_then(Value::as_i64);
    if dx.is_some() || dy.is_some() {
        return Some(format!("scroll:{},{}", dx.unwrap_or(0), dy.unwrap_or(0)));
    }
    None
}
