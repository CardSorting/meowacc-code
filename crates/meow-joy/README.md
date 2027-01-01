<!-- [LAYER: UI] -->
<!-- [DOC-VERSION: v1.0.0] -->
# MEOW-JOY

**Standalone, memory-safe Rust package library and native CLI for multi-million-LOC Joyzoning architectural conformance, Repo Rot & Sediment forensics, surgical healing, and bounded Zenith convergence loops.**

Designed intentionally to live **outside** target repositories and agent harnesses:

- **Zero harness entanglement**: Fix rules or upgrade analysis once in `MEOW-JOY`, rebuild one binary/crate, and every target repo immediately benefits.
- **Zero target-repo pollution**: Persistent incremental `bincode` caches (`~/.cache/meow-joy`) and Zenith session ledgers (`~/.local/state/meow-joy`) live strictly outside target git trees by default.
- **Zero memory-safety crashes**: Enforced with `#![forbid(unsafe_code)]`, zero `mmap` (`SIGBUS`-immune on concurrent git checkouts), UTF-8 binary filtering, and per-file `catch_unwind` panic isolation.
- **True Multi-Million-LOC speed**: Parallel `ignore` (ripgrep) traversal + `rayon` multi-core execution + pure-Rust `oxc_parser`/`oxc_semantic` JS/TS AST analysis + SIMD `blake3` incremental caching + flat `u32` CSR dependency graphs + $O(N \log N)$ Gini + iterative stack-overflow-proof Tarjan SCC.

---

## Install & Build

```bash
cargo build --release
# Binary is at ./target/release/meow-joy
# Optional: install globally on PATH
cargo install --path .
```

## CLI Usage (Against Any External Repository)

```bash
# One-command onboarding: deploy skills + scaffolds, capture baselines & run 5-pillar doctor
meow-joy init /path/to/any-repo

# Unified 5-pillar workspace diagnostic (Architecture/Rot, Security/Trust, Docs, Hygiene, Agent Skills)
meow-joy doctor /path/to/any-repo

# Full architectural + Repo Rot audit with zero-rot blocking Zenith theme
meow-joy check /path/to/any-repo --rot --doctor --theme zenith

# Machine-readable JSON / SARIF / GitHub Actions / Compact output
meow-joy check /path/to/any-repo --json
meow-joy check /path/to/any-repo --format sarif
meow-joy check /path/to/any-repo --format compact

# Post-edit fast neighborhood audit (warm incremental cache: milliseconds)
meow-joy check /path/to/any-repo --rot-local --scope src/core/engine.ts --neighborhood 1

# Surgically heal missing/misaligned [LAYER: <ZONE>] headers & unused JS/TS imports (SPI-112)
meow-joy heal /path/to/any-repo --headers --rot --dry-run
meow-joy heal /path/to/any-repo --headers --rot

# Bounded self-judging Zenith convergence loop (external state dir)
meow-joy zenith start /path/to/any-repo --id z1 --max-passes 4 --min-gravity 1.0
meow-joy zenith observe z1 --tests-passed true --summary "Pruned dead imports and dead feature island"
meow-joy zenith status z1
meow-joy zenith finish z1

# Explain any SPI-xxx, SEC-xxx, TRUST, or ZENITH protocol
meow-joy explain SPI-115
meow-joy explain TRUST
meow-joy explain SEC-001

# TRUST & INTEGRITY — Zenith Assurance security scanning, drift diff, §43 review, verification & skill deployment
meow-joy trust scan /path/to/any-repo --mode full-audit --fail-on high --save
meow-joy trust scan /path/to/any-repo --mode supply-chain --format sarif
meow-joy trust diff /path/to/any-repo --fail-on-new
meow-joy trust zenith-review /path/to/any-repo
meow-joy trust rules --category supply_chain
meow-joy trust ledger /path/to/any-repo
meow-joy trust decide /path/to/any-repo --id DEC-001 --finding TF-xxxxxxxxxxxx --action remediate --owner sec-eng --rationale "Remove shell interpolation"
meow-joy trust verify /path/to/any-repo --finding TF-xxxxxxxxxxxx --level 4 --verifier independent-rev --implementer dev-agent --reproduced --evidence "Reproduced pre-fix; regression test passes"
meow-joy trust report /path/to/any-repo --audience executive
meow-joy trust deploy /path/to/any-repo --scaffold
meow-joy skills deploy all /path/to/any-repo
```

## Rust Library Usage (`Cargo.toml`)

```toml
[dependencies]
meow-joy = { path = "../MEOW-JOY" }
```

```rust
use meow_joy::domain::models::{AuditOptions, Theme};

let report = meow_joy::audit_project(
    "/path/to/target-repo",
    &AuditOptions {
        theme: Some(Theme::Zenith),
        ..AuditOptions::default()
    },
)?;
println!("Status: {} | Rot Index: {:.1}% | {:.1}ms",
    report.summary.status, report.summary.rot_index, report.telemetry.total_ms);
```

## Release Benchmarks & Zenith Documentation

Empirical measurements for `./target/release/meow-joy` (`7.12 MB` stripped LTO binary, macOS-26.5.1-arm64, 10 CPUs, `rustc 1.88.0`, auditing MEOW-JOY's 98 source files / 41,122 LOC / 278 edges):

| Workload | Median Wall Time | Highlight |
| :--- | :---: | :--- |
| `docs-check . --json` | **6.79 ms** | Fail-closed Markdown & relative link verification |
| `check --rot-local --neighborhood 1` | **19.27 ms** | 1-hop neighborhood rot check (**1.97x** vs cold) |
| `check --theme zenith` (warm cache) | **19.98 ms** | **1.90x** faster than cold (`38.02 ms`), `96.02%` stability, `100.0%` rot |
| `trust scan . --mode full-audit` | **33.04 ms** | 125 files, 17 `SEC-xxx` rules, `+0.28 ms` BLAKE3 ledger seal (`--save`) |
| `doctor .` (parallel 5-pillar) | **346.88 ms** | **1.61x** faster than sequential (`560.0 ms`), includes `target/` hygiene scan |
| `init <external-repo> --force` | **214.64 ms** | One-command onboarding (skills, baselines, 5-pillar doctor) |

## Self-Joyzoned 5-Zone Architecture

Every source file in `MEOW-JOY` obeys Joyzoning's 5 canonical zones (`src/plumbing`, `src/domain`, `src/infrastructure`, `src/core`, `src/ui`) with `#![forbid(unsafe_code)]`, formal Domain traits (`IWorkspaceScanner`, `IAnalysisCache`, `IZenithStore`), and Tier-1 file size caps (`<= 800` lines).
