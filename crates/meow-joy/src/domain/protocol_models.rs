// [LAYER: DOMAIN]
//! Versioned, transport-agnostic `meow-joy/v1` protocol models (`ProtocolRequest`, `ProtocolResponse`).
//! Shared identically across zero-copy in-process Rust library dispatch and persistent
//! out-of-process NDJSON stdio daemon mode (`meow-joy serve`) so hosts never need tight coupling.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const PROTOCOL_VERSION: &str = "meow-joy/v1";
pub const PROTOCOL_WIRE_MAJOR: u32 = 1;

fn default_wire_major() -> u32 {
    PROTOCOL_WIRE_MAJOR
}

fn default_empty_object() -> Value {
    Value::Object(serde_json::Map::new())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProtocolRequest {
    #[serde(default = "default_wire_major")]
    pub v: u32,
    #[serde(default)]
    pub id: String,
    pub method: String,
    #[serde(default = "default_empty_object")]
    pub params: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProtocolError {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProtocolResponse {
    pub v: u32,
    pub id: String,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ProtocolError>,
}

impl ProtocolResponse {
    pub fn ok(id: impl Into<String>, result: Value) -> Self {
        Self {
            v: PROTOCOL_WIRE_MAJOR,
            id: id.into(),
            ok: true,
            result: Some(result),
            error: None,
        }
    }

    pub fn err(id: impl Into<String>, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            v: PROTOCOL_WIRE_MAJOR,
            id: id.into(),
            ok: false,
            result: None,
            error: Some(ProtocolError {
                code: code.into(),
                message: message.into(),
            }),
        }
    }
}
