<!-- [LAYER: UI] -->
<!-- [DOC-VERSION: v2.0.0] -->
# HEAV3NS-MICRO — Verification & Conformance Report (`v1.1.52`)

This document summarizes the reproducible architectural conformance checks, automated test suites, and local release benchmarks that any user or contributor can verify directly on their own hardware with zero API keys.

---

## 1. 5-Zone Joyzoning Architectural Conformance

- **Command**: `node bin/meow-joy.mjs check . --rot --theme zenith`
- **Status**: **`SOVEREIGN`**
- **Repo Rot Index**: **`100.0% (SPOTLESS)`**
- **Blocking Violations (`SPI-200`, `SPI-201`, `SPI-206`, `SPI-208`)**: **`0`**
- **Module Size Compliance**: **`0` source files > 800 lines** · **`0` production `src/ui/ -> infrastructure` edges**
- **Workspace Doctor**: `node bin/meow-joy.mjs doctor .` (Architecture & Rot, Security & Trust, Documentation Sovereignty, Build Hygiene)
- **Public Exposure Guard**: `node bin/verify-public-surface.mjs` (`0` leaked internal docs, paths, or excluded artifacts)

---

## 2. Automated Verification Suites

Every check below runs locally with zero external API keys:

```bash
# Full multi-crate verification suite (Clippy -D warnings, Rust tests, edge 410 KB + wasm32, Doctor, Trust, Docs, Public Surface)
node bin/verify.mjs

# Strict fixed-floor architecture gates
node bin/auto-roll.mjs --strict

# Native macOS AppKit client test suite (macOS 14+)
swift test --package-path native

# Offline Agent Flight Test & smoke self-check
cargo run --release -- --flight
cargo run --release -- --smoke
```

| Suite | Scope | Verification Result |
| :--- | :--- | :--- |
| **Rust Library Suite (`cargo test --lib`)** | Core engine, arena, parser, VFS, CAS, scheduler, resilience, failover, CUA, security | **`724` passed, `0` failed** |
| **Security & Concurrency Integration Suites** | Zero-alloc gates, fuzzing, cross-binary interop, kernel confinement, SSRF pinning, bulkhead CAS | **100% passing** |
| **Standalone Sub-Crates** | `crates/heav3ns-edge` (`410.1 KB` + `wasm32`), `crates/heav3ns-telemetry` (`52/52`), `crates/meow-joy` (`35/35`) | **100% passing, `0` Clippy warnings** |
| **Native macOS AppKit Suite** | `swift test --package-path native` | **`462` executed, `0` failures** |
| **Documentation & Exposure Gates** | `bin/docs-check.mjs`, `bin/meow-joy.mjs docs-check .`, `bin/verify-public-surface.mjs` | **100% passing** |

---

## 3. Reproducible Local Release Benchmarks

Run directly against `./target/release/heav3ns-micro`:

```bash
./target/release/heav3ns-micro --headless-probe --resource-profile micro-edge
./target/release/heav3ns-micro queue-bench --iterations 5000
./target/release/heav3ns-micro resilience-bench --iterations 2000
node bin/soak-bench.mjs --secs 3 --concurrency 16
```

- **Pre-Runtime Headless Probe (`--headless-probe`)**: **`< 0.5 ms`** (`preTokioSync: true`)
- **16-Thread Composite Resilience Soak (`bin/soak-bench.mjs`)**: **`825,562 ops/s`** (`0` failures)
- **Durable Priority Queue (`queue-bench`)**: **`> 130,000` end-to-end jobs/s** (in-memory) with verified priority ordering and fencing rejection
- **Resilience Primitives (`resilience-bench`)**: Multi-million ops/s across action budget, observability, sequence guard, striped bus, and IEEE CRC32 WAL

See [`docs/README.md`](docs/README.md) and [`docs/GETTING_STARTED.md`](docs/GETTING_STARTED.md) to run these benchmarks yourself.
