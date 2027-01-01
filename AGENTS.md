<!-- [LAYER: UI] -->
# AGENTS.md — Contributor & Coding-Agent Architecture Protocol (`HEAV3NS-MICRO`)

This file is the operational entrypoint for contributors and coding agents working in **HEAV3NS-MICRO**, the open-source Rust runtime and native macOS client of **[`HEAV3NS — The Sovereign Intelligence Architecture`](doc.md)**.

<!-- joy:begin agents -->
## Joyzoning — 5-Zone Architecture Protocol (`MEOW-JOY`)

Every source file belongs to exactly one zone, tagged in its first 10,000 characters
(`// [LAYER: DOMAIN]`, `/** [LAYER: UI] */`, `<!-- [LAYER: UI] -->`, …) and matching its folder.

| Zone | Folder | Rule |
| :--- | :--- | :--- |
| `DOMAIN` | `src/domain/` | Pure business rules and interfaces (`src/domain/interfaces/I*`); zero I/O; imports nothing from `infrastructure` or `ui` |
| `CORE` | `src/core/` | Use-case orchestration; depends on domain interfaces, never on `ui` |
| `INFRASTRUCTURE` | `src/infrastructure/` | Concrete I/O adapters implementing domain interfaces; never imports `ui` |
| `PLUMBING` | `src/plumbing/` | Stateless leaf helpers; imports no other zone; no mutable top-level state |
| `UI` | `src/ui/`, `native/` | Presentation, CLI, RPC/MCP dispatch, and user intent; reaches `infrastructure` only through `core` |

Additional structural invariants:
- Relative imports stay shallow (`<= 3` `../`); zero runtime import cycles.
- `CORE` binds exclusively to `I<Name>` traits in `src/domain/interfaces/`.
- Every source file stays in **Tier 1 Optimal (`< 800` lines)**; `src/domain/` files hold `<= 3` structs (`<= 1` if `> 500` lines).
- Build producers (`plumbing`, `domain`, `infrastructure`) before consumers (`core`, `ui`).

### Scoped Check Loop
1. Before editing: `node bin/meow-joy.mjs check . --phase pre-edit --scope <file> --format compact`
2. After editing: `node bin/meow-joy.mjs check . --phase post-edit --scope <file> --format compact`
3. Exit `0` = clean · `1` = resolve each blocking finding · `2` = check CLI invocation.
4. Explain any diagnostic code: `node bin/meow-joy.mjs explain SPI-206`.
5. Never weaken configuration floors to force a pass; fix the underlying boundary.

See [`SOUL.md`](SOUL.md) for working principles and [`docs/README.md`](docs/README.md) for the public documentation portal. Health check: `node bin/meow-joy.mjs doctor .`.
<!-- joy:end agents -->

---

## Five-Zone Workspace Topology

1. **`PLUMBING` (`src/plumbing/`)** — Stateless leaf primitives (`// [LAYER: PLUMBING]`):
   - Hashing, token budgeting, UTF-8-safe slicing, unified diffing, PKCE helpers, streaming JSON repair, SSE parsing, secret redaction, Seatbelt SBPL generation, shell guards, spatial geometry, accessibility parsing, and concurrency primitives.
2. **`DOMAIN` (`src/domain/`)** — Pure domain entities, state models, and formal `I<Name>` port traits in `src/domain/interfaces/` (`// [LAYER: DOMAIN]`, **0% I/O**, `<= 3` structs/file):
   - Provider registries (`65+` descriptors), model catalog schemas, execution posture contracts, Arena allocator, compaction/memory models, tool schemas, spatial mediation contracts, and turn receipts.
3. **`INFRASTRUCTURE` (`src/infrastructure/`)** — Concrete I/O adapters implementing `src/domain/interfaces/` (`// [LAYER: INFRASTRUCTURE]`):
   - Multi-dialect HTTP/SSE providers, OAuth PKCE loopback flows, confined filesystem & atomic persistence, SHA-256 `WorkspaceSnapshotCas`, `SessionVfs`, transaction journals, durable job queues, OS secret vault, and desktop/browser bridges.
4. **`CORE` (`src/core/`)** — Application use-case orchestration (`// [LAYER: CORE]`):
   - Turn orchestrator & ReAct engine, DAG wave scheduler, tool registry/governor, capability bulkheads, resilience controllers, spatial/computer-use orchestration, session storage, and offline flight/benchmark runners.
5. **`UI` (`src/ui/`, `src/lib.rs`, `src/main.rs`, `native/`)** — Presenters, CLI/REPL, stdio JSONL worker, MCP surface, Composition Roots, and Native macOS AppKit client (`// [LAYER: UI]`):
   - Zero direct production `src/ui/ -> infrastructure` imports.

---

## Five Mandatory Coding Rules

1. **Line-1 `[LAYER: <ZONE>]` Header Tag**: Every `.rs` and `.swift` file starts with `// [LAYER: <ZONE>]`; every `.md` file starts with `<!-- [LAYER: <ZONE>] -->`.
2. **Geographic Alignment**: Every file's physical path (`src/<zone>/...` or `native/...`) matches its `[LAYER: <ZONE>]` tag.
3. **Single-Line `use` & Acyclic Imports**: Keep `use crate::...;` imports clean and acyclic; never introduce cross-zone cycles.
4. **Contractual Sovereignty (`I<Name>`)**: Every concrete adapter in `src/infrastructure/` consumed by `src/core/` implements a formal trait in `src/domain/interfaces/`.
5. **Module Simplicity Caps**: Keep files under `800` lines; keep `src/domain/` pure (`0%` I/O, `<= 3` structs/file).

---

## Pre-Commit Verification Checklist

Run these portable commands from the repository root before submitting a PR:

```bash
# 1. Full multi-crate verification gauntlet (Clippy -D warnings, Rust tests, edge + wasm32, Doctor, Trust, Docs, Public Surface)
node bin/verify.mjs

# 2. Fixed-floor architecture gates & 16-thread stress soak
node bin/auto-roll.mjs --strict
node bin/soak-bench.mjs --secs 3 --concurrency 16

# 3. Native macOS AppKit test suite (macOS 14+)
swift test --package-path native

# 4. Portable Joyzoning, Trust, Docs & Public Exposure guardrails
node bin/meow-joy.mjs check . --rot --theme zenith
node bin/meow-joy.mjs doctor .
node bin/docs-check.mjs
node bin/verify-public-surface.mjs
```
