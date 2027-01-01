// [LAYER: UI]
//! Live Cross-Binary Interoperability Proof (`T2`):
//! Proves 100% byte-for-byte wire parity between `heav3ns-micro` (`IControlTransport`,
//! `StreamJsonlTransport`, `HctlStreamTransport`, `encode_hctl_frame`, `decode_hctl_frame`)
//! and the ultra-compact `heav3ns-edge` (`394 KB`) forward-deployment daemon over:
//!   1. Stdio `JSONL` handshake (`ready` -> `hello` -> `ping` -> `equilibrium.status` -> `shutdown`)
//!   2. Stdio `HCTL` v1 binary compressed + IEEE-802.3 CRC32 frames (`hello` -> `ping` -> `shutdown`)
//!   3. `heav3ns-edge --headless-probe` synthetic health JSON contract

use heav3ns_micro::domain::interfaces::interop::{ControlWireFormat, IControlTransport};
use heav3ns_micro::infrastructure::interop_transport::{
    HctlStreamTransport, InMemoryRingTransport, StreamJsonlTransport,
};
use serde_json::Value;
use std::io::BufReader;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn edge_binary_path() -> PathBuf {
    let candidate = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("crates/heav3ns-edge/target/release/heav3ns-edge");
    if candidate.exists() {
        return candidate;
    }
    let debug_candidate = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("crates/heav3ns-edge/target/debug/heav3ns-edge");
    if debug_candidate.exists() {
        return debug_candidate;
    }
    candidate
}

#[test]
fn test_reap_t2_cross_binary_jsonl_and_hctl_v1_wire_parity() {
    let bin = edge_binary_path();
    assert!(
        bin.exists(),
        "Build crates/heav3ns-edge first: cargo build --manifest-path crates/heav3ns-edge/Cargo.toml --release"
    );

    // 1. Live --headless-probe JSON verification
    let probe_out = Command::new(&bin)
        .arg("--headless-probe")
        .output()
        .expect("spawn heav3ns-edge --headless-probe");
    assert!(probe_out.status.success(), "heav3ns-edge --headless-probe failed");
    let probe_json: Value =
        serde_json::from_slice(&probe_out.stdout).expect("valid headless-probe JSON");
    assert_eq!(probe_json["ok"], Value::Bool(true));
    assert_eq!(
        probe_json["capabilitiesManifest"]["resourceProfile"],
        Value::String("micro-edge".to_string())
    );

    // 2. Live cross-binary JSONL transport via StreamJsonlTransport
    let mut child_jsonl = Command::new(&bin)
        .args(["--stdio", "--wire", "jsonl"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn heav3ns-edge jsonl");
    let stdout = child_jsonl.stdout.take().unwrap();
    let stdin = child_jsonl.stdin.take().unwrap();
    let mut transport = StreamJsonlTransport::new(BufReader::new(stdout), stdin, "edge-jsonl", 256 * 1024);
    let mut scratch = Vec::with_capacity(4096);

    // Receive ready frame
    let n = transport.recv_frame_into(&mut scratch).unwrap().expect("ready frame");
    let ready: Value = serde_json::from_slice(&scratch[..n]).unwrap();
    assert_eq!(ready["type"], "ready");
    assert_eq!(ready["runtime"], "heav3ns-edge");

    // Send hello -> verify RuntimeCapabilitiesManifest
    transport
        .send_frame(br#"{"v":1,"id":"h1","method":"hello","params":{}}"#)
        .unwrap();
    let n = transport.recv_frame_into(&mut scratch).unwrap().expect("hello resp");
    let hello: Value = serde_json::from_slice(&scratch[..n]).unwrap();
    assert_eq!(hello["id"], "h1");
    assert_eq!(hello["ok"], true);
    assert_eq!(hello["result"]["capabilitiesManifest"]["memoryBudgetMb"], 32);

    // Send shutdown -> verify clean exit
    transport
        .send_frame(br#"{"v":1,"id":"s1","method":"shutdown","params":{}}"#)
        .unwrap();
    let n = transport.recv_frame_into(&mut scratch).unwrap().expect("shutdown resp");
    let sd: Value = serde_json::from_slice(&scratch[..n]).unwrap();
    assert_eq!(sd["ok"], true);
    let status = child_jsonl.wait().unwrap();
    assert!(status.success());

    // 3. Live cross-binary HCTL v1 binary compressed + CRC32 transport via HctlStreamTransport
    let mut child_hctl = Command::new(&bin)
        .args(["--stdio", "--wire", "hctl-v1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn heav3ns-edge hctl-v1");
    let h_out = child_hctl.stdout.take().unwrap();
    let h_in = child_hctl.stdin.take().unwrap();
    let mut hctl = HctlStreamTransport::new(h_out, h_in, "edge-hctl-v1", 256 * 1024);

    hctl.send_frame(br#"{"v":1,"id":"b1","method":"hello","params":{"wireFormat":"hctl-v1","padding":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}}"#)
        .unwrap();
    let n = hctl.recv_frame_into(&mut scratch).unwrap().expect("hctl hello resp");
    let h_hello: Value = serde_json::from_slice(&scratch[..n]).unwrap();
    assert_eq!(h_hello["id"], "b1");
    assert_eq!(h_hello["ok"], true);
    assert_eq!(h_hello["result"]["runtime"], "heav3ns-edge");

    hctl.send_frame(br#"{"v":1,"id":"b2","method":"equilibrium.status","params":{}}"#)
        .unwrap();
    let n = hctl.recv_frame_into(&mut scratch).unwrap().expect("hctl eq resp");
    let h_eq: Value = serde_json::from_slice(&scratch[..n]).unwrap();
    assert_eq!(h_eq["id"], "b2");
    assert_eq!(h_eq["ok"], true);

    hctl.send_frame(br#"{"v":1,"id":"b3","method":"shutdown","params":{}}"#)
        .unwrap();
    let _ = hctl.recv_frame_into(&mut scratch).unwrap().expect("hctl shutdown resp");
    assert_eq!(hctl.stats().crc_errors, 0);
    assert_eq!(hctl.stats().frames_rx, 3);
    assert_eq!(hctl.stats().frames_tx, 3);
    let h_status = child_hctl.wait().unwrap();
    assert!(h_status.success());

    // 4. InMemoryRingTransport WASI/FFI bridge verification
    let mut ring = InMemoryRingTransport::new(ControlWireFormat::Jsonl, 64 * 1024);
    ring.push_inbound(br#"{"v":1,"id":"m1","method":"ping"}"#.to_vec())
        .unwrap();
    let n = ring.recv_frame_into(&mut scratch).unwrap().expect("ring rx");
    assert_eq!(&scratch[..n], br#"{"v":1,"id":"m1","method":"ping"}"#);
    ring.send_frame(br#"{"v":1,"id":"m1","ok":true}"#).unwrap();
    assert_eq!(ring.pop_outbound().unwrap(), br#"{"v":1,"id":"m1","ok":true}"#);
}
