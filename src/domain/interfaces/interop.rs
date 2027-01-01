// [LAYER: DOMAIN]
//! Contractual Sovereignty (`IControlTransport`) for cross-environment control-plane
//! interoperability across Stdio JSONL, compact `HCTL` v1 binary framing (`glxb-bin`),
//! `AF_UNIX` / loopback TCP sidecar sockets, and WASI / in-memory ring-channel bridges.

use serde::{Deserialize, Serialize};

/// Negotiated control-plane wire framing format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ControlWireFormat {
    /// Newline-delimited UTF-8 JSON frames (default backward-compatible desktop/MCP/ACP wire).
    Jsonl,
    /// Compact 16-byte `HCTL` v1 header + IEEE-802.3 CRC32 + winner-take-all zlib framing.
    HctlV1,
}

impl ControlWireFormat {
    #[inline]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Jsonl => "jsonl",
            Self::HctlV1 => "hctl-v1",
        }
    }

    pub fn parse_label(raw: &str) -> Option<Self> {
        let t = raw.trim();
        if t.eq_ignore_ascii_case("jsonl") || t.eq_ignore_ascii_case("json") {
            Some(Self::Jsonl)
        } else if t.eq_ignore_ascii_case("hctl")
            || t.eq_ignore_ascii_case("hctl-v1")
            || t.eq_ignore_ascii_case("glxb-bin")
            || t.eq_ignore_ascii_case("binary")
        {
            Some(Self::HctlV1)
        } else {
            None
        }
    }
}

/// Compact runtime telemetry counters for an active `IControlTransport` endpoint.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlTransportStats {
    pub frames_rx: u64,
    pub frames_tx: u64,
    pub bytes_rx: u64,
    pub bytes_tx: u64,
    pub rejected_oversized: u64,
    pub crc_errors: u64,
}

/// Zero-allocation-friendly control-plane transport contract (`SPI-107` DIP port).
///
/// Readers reuse the caller-provided `scratch: &mut Vec<u8>` slab (REAP Pattern 2) so
/// steady-state RPC traffic performs zero per-frame buffer allocations.
pub trait IControlTransport: Send {
    fn transport_kind(&self) -> &'static str;
    fn wire_format(&self) -> ControlWireFormat;
    fn max_frame_bytes(&self) -> usize;
    /// Reads the next complete frame payload into `scratch` (clearing `scratch` first).
    /// Returns `Ok(None)` on clean EOF, or `Ok(Some(byte_len))` when a frame is ready.
    fn recv_frame_into(&mut self, scratch: &mut Vec<u8>) -> Result<Option<usize>, String>;
    /// Writes one framed payload according to `self.wire_format()`.
    fn send_frame(&mut self, payload: &[u8]) -> Result<(), String>;
    fn stats(&self) -> ControlTransportStats;
}

// Tier-4 compile-time layout proofs.
const _: () = {
    assert!(std::mem::size_of::<ControlWireFormat>() == 1);
    assert!(std::mem::size_of::<ControlTransportStats>() == 48);
};
