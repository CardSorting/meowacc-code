<!-- [LAYER: UI] -->
# Project Map & Architecture (`HEAV3NS-MICRO`)

This map outlines the 5-Zone layout of the **HEAV3NS-MICRO (`v1.1.52`)** open-source workspace, spanning the core Rust runtime (`src/`), standalone crates (`crates/`), native macOS Swift/AppKit client (`native/`), portable verification scripts (`bin/`), and public documentation (`docs/`).

## Workspace Overview

| Directory / File | Architectural Zone | Sovereign Pillars & Role |
| :--- | :--- | :--- |
| **`doc.md` & `ROADMAP.md`** | `UI` | Foundational charter of **HEAV3NS — The Sovereign Intelligence Architecture** and public multi-horizon roadmap |
| **`src/plumbing/`** | `PLUMBING` | Stateless leaf primitives (`0%` mutable global state, `0` upward imports): hashing, token budgets, UTF-8 slicing, streaming JSON repair, SSE parsing, secret redaction, Seatbelt SBPL generation, shell command guards, spatial geometry, accessibility parsing, and zero-alloc sync/crypto primitives |
| **`src/domain/`** | `DOMAIN` | Pure domain models, state machines & value types (`0%` I/O, `<= 3` structs/file): Arena allocator, memory/compaction models, execution posture contracts, provider registry (`65+` descriptors), model catalog, tool parser, spatial mediation, and turn receipts |
| **`src/domain/interfaces/`** | `DOMAIN` | Formal Dependency Inversion `I<Name>` port traits (`mod.rs`, `bots.rs`, `looping.rs`, `overlay.rs`, `storage.rs`, `runtime_port.rs`) decoupling core orchestration from concrete I/O |
| **`src/infrastructure/`** | `INFRASTRUCTURE` | Concrete I/O adapters implementing `domain/interfaces`: multi-dialect HTTP/SSE providers, OAuth PKCE clients, SSRF-guarded HTTP transport, kernel-confined atomic filesystem & WAL storage, SHA-256 `WorkspaceSnapshotCas`, two-phase `SessionVfs`, transaction journals, durable job queue, OS secret vault, and desktop/browser adapters |
| **`src/core/`** | `CORE` | Application use-case orchestration: ReAct engine & turn orchestrator, DAG wavefront tool scheduler, capability bulkheads, action budget & equilibrium controllers, spatial/computer-use orchestration, session storage, and offline flight/benchmark runners |
| **`src/ui/` & Roots** | `UI` | Synchronous headless probe, CLI/REPL, multiplexed stdio JSON-RPC worker, `29` MCP tools, and Composition Roots (`src/main.rs`, `src/lib.rs`) with `0` production `src/ui/ -> infrastructure` imports |
| **`native/Sources/Heav3nsCode/`** | `UI` / `PLUMBING` | Native macOS Swift/AppKit client (workspaces, conversations, diff/code inspection, posture dial, overlay controls, and runtime JSON-RPC client) |
| **`native/Tests/Heav3nsCodeTests/`** | `UI` | Native AppKit automated test suite (`swift test --package-path native`) |
| **`crates/heav3ns-edge/`** | `#![forbid(unsafe_code)]` Standalone Edge Daemon | Ultra-compact **`410.1 KB`** standalone edge daemon (`wasm32-unknown-unknown` clean, `FROM scratch` non-root container) interoperable over JSONL and binary control framing |
| **`crates/heav3ns-telemetry/`** | All 5 Zones | Opt-in, fail-closed (`Off` by default) local telemetry and diagnostic storage crate |
| **`crates/meow-joy/`** | All 5 Zones | Embedded 5-Zone Joyzoning architectural analyzer, documentation sovereignty verifier, and workspace doctor |
| **`spec/` & `bin/`** | `DOMAIN` / `UI` | Portable verification & governance scripts: `spec/public-gates.matrix.json`, `bin/verify.mjs`, `bin/auto-roll.mjs`, `bin/soak-bench.mjs`, `bin/meow-joy.mjs`, `bin/docs-check.mjs`, and `bin/verify-public-surface.mjs` |
| **`docs/`** | `UI` / `DOMAIN` | Public Diátaxis documentation portal (`README.md`, `adr/` `0001..0013`, `playbooks/` `PB-01..06`, `wiki/` `4` chapters, `postmortems/` `PM-001..005`, `kb/`, `api/`, `papers/`, `i18n/`) |

---

## High-Level Execution Topology

```text
native/Sources/Heav3nsCode/ (Native macOS AppKit Client)
  │  stdio JSON-RPC (v: 1 buffered JSONL)
  ▼
src/main.rs & src/lib.rs (Composition Roots)
  └─ src/ui/ (CLI/REPL · Headless Probe · Stdio Worker · 29 MCP Tools · 0 UI->Infra Edges)
       └─ src/core/ (Engine · DAG Wave Scheduler · Resilience · Capability Bulkheads · CUA · Swarm)
            ├─ src/domain/ (Pure State, Contracts & 50+ I* Port Traits — 0% I/O)
            ├─ src/plumbing/ (Stateless Leaf Parsers, Safety Rules, Crypto & Geometry)
            └─ src/infrastructure/ (HTTP/SSE · Confined FS · CAS Undo · VFS · WAL · Job Queue · Vault)
```
