<!-- [LAYER: UI] -->
<!-- [DOC-VERSION: v2.1.0] -->
# Continuous Integration & Verification

<p align="center">
  <a href="README.md">Docs Hub</a> ·
  <a href="MAINTAINER.md">Maintainer Guide</a> ·
  <a href="CODEBASE_STANDARDS.md">Standards</a> ·
  <a href="../AGENTS.md">AGENTS.md</a>
</p>

Guidelines for automated continuous integration, decoupled parallel test lanes, branch protection, and local pre-commit verification for **HEAV3NS-MICRO** and the AppKit Native Desktop client (`native/`).

---

## 1. Decoupled 4-Lane Parallel CI Pipeline

HEAV3NS-MICRO runs 4 decoupled CI lanes concurrently in `.github/workflows/ci.yml` so architectural sovereignty, docs checks, and pure unit tests return sub-minute feedback without waiting behind release builds or heavy integration suites:

```mermaid
flowchart LR
  PR["Pull Request / Push"] --> L1["Lane 1: architecture-and-docs<br/>docs-check + public-surface + Joyzoning"]
  PR --> L2["Lane 2: fast-unit-lane<br/>plumbing + domain fast unit suites"]
  PR --> L3["Lane 3: full-lib-tests<br/>Full Rust library test suite"]
  PR --> L4["Lane 4: release-flight-smoke<br/>Release build + --flight + --smoke"]
  L1 --> GATE["All 4 Lanes Green -> Merge Ready"]
  L2 --> GATE
  L3 --> GATE
  L4 --> GATE
```

### Cargo Test Profile Optimization

`Cargo.toml` configures `[profile.dev.package."*"] opt-level = 2` and `[profile.test] debug = "line-tables-only"`. External crates (`sha2`, `flate2`, `serde_json`, `regex`, `tokio`, `reqwest`) compile once at `opt-level = 2`, accelerating crypto/compression-heavy tests while keeping workspace incremental rebuilds fast and backtraces intact.

---

## 2. Fast Inner-Loop vs. Full Pre-Commit Verification

### Fast Inner-Loop Lane

```bash
cargo test --lib plumbing:: --quiet
cargo test --lib domain:: --quiet
```

### Full Pre-Commit Verification Checklist

```bash
# 1. Unified multi-crate verification gauntlet (4-crate Clippy -D warnings,
#    Rust lib & integration tests, telemetry, meow-joy, heav3ns-edge + wasm32,
#    Doctor, Trust, Docs, Public Surface, Auto-Roll)
node bin/verify.mjs

# 2. Strict fixed-floor architecture gates & 16-thread composite stress soak
node bin/auto-roll.mjs --strict
node bin/soak-bench.mjs --secs 3 --concurrency 16

# 3. Native macOS AppKit test suite (macOS 14+)
swift test --package-path native

# 4. Portable MEOW-JOY, Docs & Public Exposure guardrails
node bin/meow-joy.mjs check . --rot --theme zenith
node bin/meow-joy.mjs doctor .
node bin/docs-check.mjs
node bin/verify-public-surface.mjs
```

### Explicit Release Micro-Benchmarks & Constrained-Edge Matrix

Heavy micro-benchmarks are gated behind `#[ignore]` so they never slow down debug unit runs:

```bash
# Multi-tier binary footprint matrix (full, headless-edge, heav3ns-edge, wasm32)
node bin/build-edge-matrix.mjs

# Synchronous headless probe (< 0.5 ms)
./target/release/heav3ns-micro --headless-probe --resource-profile micro-edge

# Explicit ignored release micro-benchmark
cargo test --release test_rigorous_ab_benchmarks -- --ignored --nocapture
```
