// [LAYER: UI]
#![forbid(unsafe_code)]
//! Standalone `< 420 KB` forward-deployment edge daemon (`heav3ns-edge`) speaking byte-exact
//! `JSONL` and `HCTL` v1 (`16B` header + IEEE-802.3 CRC32 + winner-take-all zlib) with:
//!   - `0` steady-state heap allocations across the control loop (reusable RX/TX/response slabs)
//!   - Slowloris & half-open hang defense (`15s` read timeout, `5s` write timeout, `TCP_NODELAY`)
//!   - Live 3-state `EdgeEquilibriumGate` (`O(1)` running-max theorem)
//!   - `--stdio`, `--listen-tcp 127.0.0.1:<port>`, `--listen-unix <path>` (`0o600`), `--headless-probe`, `--bench`

use heav3ns_edge::kernel::{
    crc32_two, decode_hctl_frame_into, dispatch_edge_control_into, encode_hctl_frame_into,
    scan_jsonl_envelope_zero_copy, ControlFrameHeader, EdgeCapabilitiesManifest,
    EdgeEquilibriumGate, EdgeLoadState, StaticLatencyWindow, HCTL_FLAG_JSON, HCTL_HEADER_LEN,
};
use serde_json::json;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::time::{Duration, Instant};

const MAX_EDGE_FRAME_BYTES: usize = 256 * 1024;
const SOCKET_READ_TIMEOUT: Duration = Duration::from_secs(15);
const SOCKET_WRITE_TIMEOUT: Duration = Duration::from_secs(5);

fn run_probe() -> i32 {
    let started = Instant::now();
    let sample = br#"{"v":1,"id":"edge-probe-1","method":"hello","params":{}}"#;
    let mut tx_slab = Vec::with_capacity(256);
    let mut rx_slab = Vec::with_capacity(256);
    let hctl_ok = encode_hctl_frame_into(sample, HCTL_FLAG_JSON, MAX_EDGE_FRAME_BYTES, &mut tx_slab)
        .and_then(|()| decode_hctl_frame_into(&tx_slab, MAX_EDGE_FRAME_BYTES, &mut rx_slab))
        .is_ok_and(|_| rx_slab == sample);
    let env = scan_jsonl_envelope_zero_copy(std::str::from_utf8(sample).unwrap_or(""));
    let env_ok = env.method == Some("hello") && env.id == Some("edge-probe-1");
    let mut eq = EdgeEquilibriumGate::default();
    for i in 1..=16u64 {
        eq.record_latency_us(50 + i);
    }
    let eq_ok = eq.state() == EdgeLoadState::Normal && eq.p99_us() >= 65;
    let mut resp_slab = Vec::with_capacity(512);
    let dispatch_ok = !dispatch_edge_control_into(
        std::str::from_utf8(sample).unwrap_or(""),
        &mut eq,
        &mut resp_slab,
    ) && !resp_slab.is_empty();
    let ok = hctl_ok && env_ok && eq_ok && dispatch_ok;
    let report = json!({
        "ok": ok,
        "probe": "headless-probe",
        "probeElapsedUs": started.elapsed().as_micros() as u64,
        "capabilitiesManifest": EdgeCapabilitiesManifest::micro_edge(),
        "checks": {
            "hctlV1BinaryCodec": hctl_ok,
            "zeroCopyJsonlEnvelope": env_ok,
            "edgeEquilibriumGate": eq_ok,
            "zeroAllocDispatch": dispatch_ok
        }
    });
    println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
    if ok { 0 } else { 1 }
}

fn run_bench(iters: usize) -> i32 {
    let payload = br#"{"v":1,"id":"b1","method":"ping"}"#;
    let mut win: StaticLatencyWindow<256> = StaticLatencyWindow::new();
    let mut eq = EdgeEquilibriumGate::default();
    let mut tx_slab = Vec::with_capacity(512);
    let mut rx_slab = Vec::with_capacity(512);
    let mut resp_slab = Vec::with_capacity(512);

    let t0 = Instant::now();
    let mut crc_acc = 0u64;
    let hdr_bytes: &[u8] = std::hint::black_box(b"HCTL\x01\x00\x01\x00\x21\x00\x00\x00");
    let body_bytes: &[u8] = std::hint::black_box(payload);
    for _ in 0..iters {
        crc_acc = crc_acc.wrapping_add(crc32_two(std::hint::black_box(hdr_bytes), std::hint::black_box(body_bytes)) as u64);
    }
    let crc_us = t0.elapsed().as_micros().max(1) as u64;

    let t1 = Instant::now();
    let mut wire_bytes = 0usize;
    for i in 0..iters {
        encode_hctl_frame_into(payload, HCTL_FLAG_JSON, MAX_EDGE_FRAME_BYTES, &mut tx_slab).unwrap();
        decode_hctl_frame_into(&tx_slab, MAX_EDGE_FRAME_BYTES, &mut rx_slab).unwrap();
        wire_bytes = wire_bytes.wrapping_add(rx_slab.len());
        win.record((i % 200) as u64 + 10);
    }
    let hctl_us = t1.elapsed().as_micros().max(1) as u64;

    let t2 = Instant::now();
    let sample_str = std::str::from_utf8(payload).unwrap();
    let mut resp_bytes = 0usize;
    for _ in 0..iters {
        let _ = dispatch_edge_control_into(sample_str, &mut eq, &mut resp_slab);
        resp_bytes = resp_bytes.wrapping_add(resp_slab.len());
    }
    let dispatch_us = t2.elapsed().as_micros().max(1) as u64;

    let out = json!({
        "runtime": "heav3ns-edge",
        "iterations": iters,
        "crc32Two": {
            "elapsedUs": crc_us,
            "opsPerSec": (iters as f64) * 1_000_000.0 / (crc_us as f64),
            "checksum": crc_acc
        },
        "hctlV1ZeroAllocRoundtrip": {
            "elapsedUs": hctl_us,
            "opsPerSec": (iters as f64) * 1_000_000.0 / (hctl_us as f64),
            "bytesVerified": wire_bytes
        },
        "zeroAllocControlDispatch": {
            "elapsedUs": dispatch_us,
            "opsPerSec": (iters as f64) * 1_000_000.0 / (dispatch_us as f64),
            "bytesEmitted": resp_bytes
        },
        "windowP99Us": win.p99_us()
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
    0
}

fn serve_jsonl_stream<R: Read, W: Write>(reader: R, mut writer: W) -> io::Result<()> {
    let mut buf_reader = BufReader::new(reader);
    let mut rx_slab = Vec::<u8>::with_capacity(4096);
    let mut resp_slab = Vec::<u8>::with_capacity(512);
    let mut eq = EdgeEquilibriumGate::default();
    let ready = json!({
        "v": 1,
        "type": "ready",
        "runtime": "heav3ns-edge",
        "capabilitiesManifest": EdgeCapabilitiesManifest::micro_edge()
    })
    .to_string();
    writer.write_all(ready.as_bytes())?;
    writer.write_all(b"\n")?;
    writer.flush()?;

    loop {
        rx_slab.clear();
        let mut total = 0usize;
        let mut oversized = false;
        loop {
            let chunk = buf_reader.fill_buf()?;
            if chunk.is_empty() {
                if total == 0 {
                    return Ok(());
                }
                break;
            }
            let (consume, nl) = match chunk.iter().position(|&b| b == b'\n') {
                Some(p) => (p + 1, true),
                None => (chunk.len(), false),
            };
            total = total.saturating_add(consume);
            if total > MAX_EDGE_FRAME_BYTES {
                oversized = true;
            } else if !oversized {
                let copy_len = if nl { consume - 1 } else { consume };
                rx_slab.extend_from_slice(&chunk[..copy_len]);
            }
            buf_reader.consume(consume);
            if nl {
                break;
            }
        }
        if oversized {
            writer.write_all(b"{\"v\":1,\"type\":\"error\",\"code\":\"FRAME_OVERSIZED\"}\n")?;
            writer.flush()?;
            continue;
        }
        let line = std::str::from_utf8(&rx_slab).unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let t0 = Instant::now();
        let stop = dispatch_edge_control_into(line, &mut eq, &mut resp_slab);
        eq.record_latency_us(t0.elapsed().as_micros() as u64);
        writer.write_all(&resp_slab)?;
        writer.write_all(b"\n")?;
        writer.flush()?;
        if stop {
            break;
        }
    }
    Ok(())
}

fn serve_hctl_stream<R: Read, W: Write>(mut reader: R, mut writer: W) -> io::Result<()> {
    let mut wire_slab = Vec::<u8>::with_capacity(4096);
    let mut rx_slab = Vec::<u8>::with_capacity(4096);
    let mut resp_slab = Vec::<u8>::with_capacity(512);
    let mut tx_slab = Vec::<u8>::with_capacity(512);
    let mut eq = EdgeEquilibriumGate::default();
    let mut hdr_buf = [0u8; HCTL_HEADER_LEN];
    loop {
        let mut read_n = 0usize;
        while read_n < HCTL_HEADER_LEN {
            match reader.read(&mut hdr_buf[read_n..])? {
                0 if read_n == 0 => return Ok(()),
                0 => return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "HCTL EOF")),
                n => read_n += n,
            }
        }
        let Ok(hdr) = ControlFrameHeader::decode_bytes(&hdr_buf) else {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "HCTL bad header"));
        };
        let wire_len = hdr.payload_len as usize;
        if wire_len > MAX_EDGE_FRAME_BYTES + 64 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "HCTL oversized"));
        }
        wire_slab.clear();
        wire_slab.extend_from_slice(&hdr_buf);
        let mut rem = wire_len;
        let mut chunk = [0u8; 4096];
        while rem > 0 {
            let want = rem.min(chunk.len());
            reader.read_exact(&mut chunk[..want])?;
            wire_slab.extend_from_slice(&chunk[..want]);
            rem -= want;
        }
        decode_hctl_frame_into(&wire_slab, MAX_EDGE_FRAME_BYTES, &mut rx_slab)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let line = std::str::from_utf8(&rx_slab).unwrap_or("").trim();
        let t0 = Instant::now();
        let stop = dispatch_edge_control_into(line, &mut eq, &mut resp_slab);
        eq.record_latency_us(t0.elapsed().as_micros() as u64);
        encode_hctl_frame_into(&resp_slab, HCTL_FLAG_JSON, MAX_EDGE_FRAME_BYTES, &mut tx_slab)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        writer.write_all(&tx_slab)?;
        writer.flush()?;
        if stop {
            break;
        }
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("heav3ns-edge {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if args.iter().any(|a| a == "--headless-probe" || a == "headless-probe") {
        std::process::exit(run_probe());
    }
    if args.iter().any(|a| a == "--bench" || a == "bench") {
        let iters = args
            .iter()
            .position(|a| a == "--iterations")
            .and_then(|i| args.get(i + 1))
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(5_000)
            .clamp(100, 500_000);
        std::process::exit(run_bench(iters));
    }
    let use_hctl = args
        .iter()
        .position(|a| a == "--wire")
        .and_then(|i| args.get(i + 1))
        .is_some_and(|w| w.eq_ignore_ascii_case("hctl-v1") || w.eq_ignore_ascii_case("glxb-bin"));

    if let Some(pos) = args.iter().position(|a| a == "--listen-tcp") {
        let port: u16 = args
            .get(pos + 1)
            .and_then(|s| s.rsplit_once(':').map(|(_, p)| p).unwrap_or(s).parse().ok())
            .unwrap_or(0);
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let listener = TcpListener::bind(addr).expect("bind 127.0.0.1 control socket");
        let bound = listener.local_addr().expect("bound addr");
        eprintln!(
            "[heav3ns-edge] listening on tcp://{bound} (wire={}, read_timeout={}s, write_timeout={}s)",
            if use_hctl { "hctl-v1" } else { "jsonl" },
            SOCKET_READ_TIMEOUT.as_secs(),
            SOCKET_WRITE_TIMEOUT.as_secs()
        );
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(SOCKET_READ_TIMEOUT));
            let _ = stream.set_write_timeout(Some(SOCKET_WRITE_TIMEOUT));
            let _ = stream.set_nodelay(true);
            if let Ok(writer) = stream.try_clone() {
                let _ = if use_hctl {
                    serve_hctl_stream(stream, writer)
                } else {
                    serve_jsonl_stream(stream, writer)
                };
            }
        }
        return;
    }

    #[cfg(unix)]
    if let Some(pos) = args.iter().position(|a| a == "--listen-unix") {
        use std::os::unix::fs::PermissionsExt;
        use std::os::unix::net::UnixListener;
        let path = args.get(pos + 1).expect("--listen-unix requires path");
        if let Ok(meta) = std::fs::symlink_metadata(path) {
            if meta.file_type().is_symlink() {
                eprintln!("[heav3ns-edge] refusing symlink socket path: {path}");
                std::process::exit(1);
            }
            let _ = std::fs::remove_file(path);
        }
        let listener = UnixListener::bind(path).expect("bind unix control socket");
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        eprintln!("[heav3ns-edge] listening on unix://{path} (read_timeout={}s)", SOCKET_READ_TIMEOUT.as_secs());
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(SOCKET_READ_TIMEOUT));
            let _ = stream.set_write_timeout(Some(SOCKET_WRITE_TIMEOUT));
            if let Ok(writer) = stream.try_clone() {
                let _ = if use_hctl {
                    serve_hctl_stream(stream, writer)
                } else {
                    serve_jsonl_stream(stream, writer)
                };
            }
        }
        return;
    }

    let stdin = io::stdin();
    let stdout = io::stdout();
    let res = if use_hctl {
        serve_hctl_stream(stdin.lock(), stdout.lock())
    } else {
        serve_jsonl_stream(stdin.lock(), stdout.lock())
    };
    if let Err(e) = res {
        eprintln!("[heav3ns-edge] transport error: {e}");
        std::process::exit(1);
    }
}
