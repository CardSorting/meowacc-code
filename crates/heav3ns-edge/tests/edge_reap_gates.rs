// [LAYER: UI]
//! REAP Tier-3 Mechanical Zero-Allocation Gate + 2,048-Iter Hostile Wire Fuzz Gate for `heav3ns-edge`.
//! Proves mechanically that `heav3ns-edge`'s ENTIRE steady-state control loop (HCTL v1 RX/TX,
//! zero-copy JSONL envelope scan, `EdgeEquilibriumGate`, and `dispatch_edge_control_into`)
//! performs **0 heap allocations** and survives 2,048 hostile mutated wire frames without panics/OOMs.

use heav3ns_edge::kernel::{
    decode_hctl_frame_into, dispatch_edge_control_into, encode_hctl_frame_into,
    scan_jsonl_envelope_zero_copy, EdgeEquilibriumGate, EdgeLoadState, ENCODING_ZLIB,
    HCTL_FLAG_JSON, HCTL_MAGIC, HCTL_VERSION,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct CountingAlloc;

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<usize> = const { Cell::new(0) };
    static BYTES: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ACTIVE.with(|a| {
            if a.get() {
                COUNT.with(|c| c.set(c.get().saturating_add(1)));
                BYTES.with(|b| b.set(b.get().saturating_add(layout.size())));
            }
        });
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ACTIVE.with(|a| {
            if a.get() {
                COUNT.with(|c| c.set(c.get().saturating_add(1)));
                BYTES.with(|b| b.set(b.get().saturating_add(new_size)));
            }
        });
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL_ALLOC: CountingAlloc = CountingAlloc;

#[test]
fn test_edge_t3_zero_alloc_full_control_loop() {
    let mut eq = EdgeEquilibriumGate::default();
    let mut tx_slab = Vec::with_capacity(1024);
    let mut rx_slab = Vec::with_capacity(1024);
    let mut resp_slab = Vec::with_capacity(1024);
    let req_ping = br#"{"v":1,"id":"p1","method":"ping"}"#;
    let req_eq = br#"{"v":1,"id":"e1","method":"equilibrium.status"}"#;
    let req_offload = br#"{"v":1,"id":"o1","method":"cua.click"}"#;

    // Warm one cycle
    encode_hctl_frame_into(req_ping, HCTL_FLAG_JSON, 64 * 1024, &mut tx_slab).unwrap();
    decode_hctl_frame_into(&tx_slab, 64 * 1024, &mut rx_slab).unwrap();
    let _ = dispatch_edge_control_into(std::str::from_utf8(&rx_slab).unwrap(), &mut eq, &mut resp_slab);

    COUNT.with(|c| c.set(0));
    BYTES.with(|b| b.set(0));
    ACTIVE.with(|a| a.set(true));

    for i in 0..256u64 {
        let payload: &[u8] = match i % 3 {
            0 => req_ping,
            1 => req_eq,
            _ => req_offload,
        };
        encode_hctl_frame_into(payload, HCTL_FLAG_JSON, 64 * 1024, &mut tx_slab).unwrap();
        decode_hctl_frame_into(&tx_slab, 64 * 1024, &mut rx_slab).unwrap();
        let line = std::str::from_utf8(&rx_slab).unwrap();
        assert!(!dispatch_edge_control_into(line, &mut eq, &mut resp_slab));
        assert_eq!(eq.record_latency_us(100 + (i % 150)), EdgeLoadState::Normal);
    }

    ACTIVE.with(|a| a.set(false));
    let allocs = COUNT.with(Cell::get);
    let bytes = BYTES.with(Cell::get);
    assert_eq!(
        allocs, 0,
        "heav3ns-edge full HCTL RX/TX + Equilibrium + JSON dispatch loop must perform 0 heap allocations (got {allocs} allocs / {bytes}B)"
    );
}

#[test]
fn test_edge_t3_2048_iter_hostile_wire_fuzz() {
    let mut seed: u64 = 0xDEAD_BEEF_CAFE_BABE;
    let mut next_u64 = || {
        seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };
    let mut raw = [0u8; 256];
    let mut out = Vec::with_capacity(512);
    let mut resp = Vec::with_capacity(512);
    let mut eq = EdgeEquilibriumGate::default();

    for iter in 0..2_048usize {
        let len = (next_u64() as usize) % 240;
        for chunk in raw[..len].chunks_mut(8) {
            let v = next_u64().to_le_bytes();
            chunk.copy_from_slice(&v[..chunk.len()]);
        }
        if iter % 4 == 0 && len >= 16 {
            raw[0..4].copy_from_slice(&HCTL_MAGIC);
            raw[4] = HCTL_VERSION;
            raw[5] = ENCODING_ZLIB;
            raw[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        }
        let _ = decode_hctl_frame_into(&raw[..len], 64 * 1024, &mut out);
        let text = String::from_utf8_lossy(&raw[..len]);
        let _ = scan_jsonl_envelope_zero_copy(&text);
        let _ = dispatch_edge_control_into(&text, &mut eq, &mut resp);
    }
}
