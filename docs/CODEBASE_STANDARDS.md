<!-- [LAYER: UI] -->
# Codebase Standards & Rules (`HEAV3NS-MICRO`)

This guide defines the engineering standards and architectural invariants enforced across **HEAV3NS-MICRO (`v1.1.52`)**.

## 1. 5-Zone Workspace Layout

| Directory | Zone | Header Tag | Invariants |
| :--- | :--- | :--- | :--- |
| `src/plumbing/` | `PLUMBING` | `// [LAYER: PLUMBING]` | Stateless leaf helpers (`striped_sync`, `streaming_crypto`, `io_loop_guard`, parsers, safety rules); 0 upward imports; `< 800` lines |
| `src/domain/` | `DOMAIN` | `// [LAYER: DOMAIN]` | Pure entities, value objects, & `50+` `I<Name>` traits; 0% I/O; `<= 3` structs/file; `< 800` lines |
| `src/infrastructure/` | `INFRASTRUCTURE` | `// [LAYER: INFRASTRUCTURE]` | Concrete kernel-confined FS, SSRF-guarded HTTP, WAL, DR, VFS, CAS snapshots, and shell adapters implementing `domain/interfaces`; 0 `ui` imports; `< 800` lines |
| `src/core/` | `CORE` | `// [LAYER: CORE]` | ReAct engine, budget guard, capability bulkhead, CUA orchestrator, swarm, session store, tool registry, and Flight Test runner; 0 `ui` imports; `< 800` lines |
| `src/ui/`, `src/lib.rs`, `src/main.rs` | `UI` | `// [LAYER: UI]` | Synchronous `--headless-probe`, CLI/REPL, stdio JSONL worker, `29` MCP tools, and Composition Roots; **0** direct production `src/ui/ -> infrastructure` imports |

## 2. Rust + Joyzoning Conventions

1. **Line-1 `[LAYER: <ZONE>]` Tags**: Every `.rs` and `.swift` file starts with `// [LAYER: <ZONE>]` on line 1; every `.md` file starts with `<!-- [LAYER: <ZONE>] -->` on line 1 (except `docs/CONSTITUTION.md`, which is `<!-- [LAYER: DOMAIN] -->`).
2. **Single-Line `use` Declarations**: Write `use crate::...;` and `pub use crate::...;` on a single line so polyglot dependency scanners resolve all symbol edges cleanly.
3. **Role-Specific Symbol Naming (`SPI-106`)**: Avoid exporting identical `pub fn` symbol names across distinct zones.
4. **Formal `I<StructName>` Traits (`SPI-107`)**: Whenever `src/core/` consumes a concrete adapter from `src/infrastructure/`, define and implement `pub trait I<Name>` in `src/domain/interfaces/`.
5. **Module Size & Modularity**: Keep every source file under `800` lines (`SPI-203`) and decompose large handlers cleanly across cohesive helpers.

## 3. Security, Reliability & Concurrency Standards

Every code review audits `PLUMBING`, `DOMAIN`, `INFRASTRUCTURE`, `CORE`, `UI`, and `native/` against these mechanical invariants:

1. **Kernel-Enforced Filesystem Confinement**: Route private state, credential stores, DR snapshots, and WAL files through [`confined_fs_core.rs`](../src/infrastructure/confined_fs_core.rs) with non-following descriptor traversal, regular-file checks, `0o600` atomic writes, and parent `fsync`.
2. **Connect-Time SSRF & Cloud-IMDS Pinning**: Construct outbound HTTP clients through [`ssrf_http.rs`](../src/infrastructure/ssrf_http.rs) with `Policy::none()`, `.no_proxy()`, and chunk-bounded `read_bounded_http_body` reads — never falling back to default `reqwest::Client::new()`.
3. **Bounded State & Synchronization Hygiene**: Maintain `0` `unbounded_state` findings (`node bin/meow-joy.mjs arch baseline .`). Use bounded lock stripes, O(1)-memory rate limiters, cancellation-safe bulkheads, and `IoCycleGuard` bounds on recursive directory scans.
4. **Bounded I/O & Linear Complexity**: Enforce regular-file checks and byte caps on disk reads; keep streaming parsers `O(N)` without quadratic rescans.
5. **Arithmetic & UTF-8 Boundary Safety**: Validate finite floats, use saturating/checked integer arithmetic, and slice strings strictly on UTF-8 char boundaries.
6. **Concurrency & Lifecycle Hygiene**: Never hold a `MutexGuard` across `.await`; use `wait_timeout` instead of unbounded `Condvar::wait`; implement explicit `dispose()`/`deinit` teardown across `native/`.
7. **Multi-Crate Zero-Warning Discipline**: All 4 workspace crates (`heav3ns-micro`, `heav3ns-edge`, `heav3ns-telemetry`, `meow-joy`) must pass `cargo clippy --all-targets -- -D warnings` with `0` warnings.
8. **Behavioral Proof Coverage**: Pair every security or concurrency invariant with deterministic automated tests referenced in `spec/public-gates.matrix.json`.

## 4. Portable Pre-Commit Verification Commands

Never embed machine-specific absolute paths in docs or scripts. Always run the portable workspace entrypoints from the repository root:

```bash
# 1. Full multi-crate verification gauntlet
node bin/verify.mjs

# 2. Strict fixed-floor architecture gates & 16-thread stress soak
node bin/auto-roll.mjs --strict
node bin/soak-bench.mjs --secs 3 --concurrency 16

# 3. Native macOS AppKit suite (macOS 14+)
swift test --package-path native

# 4. Portable MEOW-JOY, Docs & Public Exposure guardrails
node bin/meow-joy.mjs check . --rot --theme zenith
node bin/meow-joy.mjs doctor .
node bin/docs-check.mjs
node bin/verify-public-surface.mjs
```
