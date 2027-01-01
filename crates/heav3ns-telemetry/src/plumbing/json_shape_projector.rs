// [LAYER: PLUMBING]
//! Pure stateless JSON-to-shape structural projector (0% I/O).
//! Strips ALL values AND sanitizes object keys against secret/PII/path/high-entropy key injection.

use crate::plumbing::encoded_secret_scanner::find_encoded_secret_matches;
use crate::plumbing::host_path_redactor::contains_host_path_or_url_secret;
use crate::plumbing::internal_host_redactor::contains_internal_hostname;
use crate::plumbing::pii_detectors::find_pii_matches;
use crate::plumbing::secret_detectors::{find_secret_matches, shannon_entropy_bits};
use serde_json::{json, Map, Value};

/// Projects any arbitrary JSON value into a **zero-value, key-scrubbed structural shape**
/// safe for Tier-2 harness diagnostics.
pub fn project_json_shape(value: &Value, max_depth: usize) -> Value {
    project_inner(value, 0, max_depth.min(6))
}

fn project_inner(value: &Value, depth: usize, max_depth: usize) -> Value {
    if depth >= max_depth {
        return json!("<depth_cap>");
    }
    match value {
        Value::Null => json!("null"),
        Value::Bool(_) => json!("bool"),
        Value::Number(n) => json!(if n.is_i64() || n.is_u64() { "int" } else { "float" }),
        Value::String(s) => json!(format!("str:{}", size_bucket(s.len()))),
        Value::Array(arr) => {
            let sample = arr
                .first()
                .map(|v| project_inner(v, depth + 1, max_depth))
                .unwrap_or_else(|| json!("empty"));
            json!({
                "kind": "array",
                "lenBucket": count_bucket(arr.len()),
                "sample": sample
            })
        }
        Value::Object(map) => project_object_shape(map, depth, max_depth),
    }
}

fn project_object_shape(map: &Map<String, Value>, depth: usize, max_depth: usize) -> Value {
    let mut keys: Vec<&String> = map.keys().collect();
    keys.sort();
    let mut shape = Map::new();
    for (idx, k) in keys.into_iter().take(24).enumerate() {
        let safe_key = sanitize_shape_key(k, idx);
        shape.insert(safe_key, project_inner(&map[k], depth + 1, max_depth));
    }
    Value::Object(shape)
}

fn sanitize_shape_key(raw_key: &str, idx: usize) -> String {
    let leaky = !find_secret_matches(raw_key).is_empty()
        || !find_encoded_secret_matches(raw_key).is_empty()
        || !find_pii_matches(raw_key).is_empty()
        || contains_host_path_or_url_secret(raw_key)
        || contains_internal_hostname(raw_key)
        || (raw_key.len() >= 18 && shannon_entropy_bits(raw_key) >= 3.5);
    if leaky {
        return format!("redacted_key_{idx}");
    }
    let clean: String = raw_key
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        .take(32)
        .collect();
    if clean.is_empty() {
        format!("key_{idx}")
    } else {
        clean
    }
}

/// Logarithmic byte-size bucket preventing exact-length side-channel fingerprinting.
pub fn size_bucket(bytes: usize) -> &'static str {
    match bytes {
        0 => "0",
        1..=32 => "1_32",
        33..=128 => "33_128",
        129..=512 => "129_512",
        513..=2048 => "513_2k",
        2049..=8192 => "2k_8k",
        8193..=32768 => "8k_32k",
        _ => "gt_32k",
    }
}

/// Logarithmic element-count bucket.
pub fn count_bucket(n: usize) -> &'static str {
    match n {
        0 => "0",
        1 => "1",
        2..=4 => "2_4",
        5..=16 => "5_16",
        17..=64 => "17_64",
        _ => "gt_64",
    }
}
