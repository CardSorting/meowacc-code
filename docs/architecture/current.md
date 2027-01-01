<!-- [LAYER: UI] -->
# Architecture (Current) — `HEAV3NS-MICRO` & The Seven Sovereign Pillars

This document describes the high-level public architecture of **HEAV3NS-MICRO** (`v1.1.52` · standalone **`410.1 KB` `heav3ns-edge`** · native macOS Swift/AppKit client), the open-source Rust runtime of **[`HEAV3NS — The Sovereign Intelligence Architecture`](../../doc.md)** across its five canonical Joyzoning layers (`PLUMBING`, `DOMAIN`, `INFRASTRUCTURE`, `CORE`, `UI`).

---

## 1. Dual-Layer System Topology & The Seven Sovereign Pillars

The system operates across two cleanly separated layers uniting the seven sovereign pillars (`HEAV3NS-MICRO`, `SPIDER`, `REWIND`, `BROCCOLI`, `SYNTHETIC SWARM`, `COMPUTER USE`, `THE HARNESS`):

```text
┌─────────────────────────────────────────────────────────────────┐
│         Native macOS AppKit Client (native/ · HEAV3NS-CODE)     │
│                                                                 │
│  ┌───────────────────────┐             ┌─────────────────────┐  │
│  │ Unified Left Navigator│             │ Task Context Panel  │  │
│  │ - Chats / Projects    │             │ - Live Walkthrough  │  │
│  │ - Files & Outline     │             │ - Changes (Diffs)   │  │
│  │ - Git Changes         │             │ - Inspect & Spider  │  │
│  └───────────┬───────────┘             └──────────┬──────────┘  │
│              ▼                                    ▼             │
│  ┌───────────────────────────────────────────────────────────┐  │
│  │ WorkspaceWindow (Tier 1 Optimal Swift/AppKit Modules)     │  │
│  │  - 5-Stop Posture Dial (Shift+Tab) & Approval Bar         │  │
│  │  - Live TurnReceipt Summary & Instant Rewind Controls     │  │
│  │  - RuntimeClient & ControlFrameReader (JSON-RPC v1)       │  │
│  └─────────────────────────────┬─────────────────────────────┘  │
└────────────────────────────────┼────────────────────────────────┘
                                 │ stdio JSON-RPC (v: 1 framing)
┌────────────────────────────────▼────────────────────────────────┐
│              Rust Sovereign Runtime (heav3ns-micro)             │
│                                                                 │
│  UI (`src/ui/`): CLI/REPL · Headless Probe · Stdio · 29 MCP     │
│       │ (0 direct production UI -> Infrastructure imports)      │
│       ▼                                                         │
│  CORE (`src/core/`): Engine · DAG Wavefront · Resilience · CUA  │
│       │ (50+ Formal I<Name> DIP Port Traits)                    │
│       ▼                                                         │
│  DOMAIN (`src/domain/`, 0% I/O) & PLUMBING (`src/plumbing/`)    │
│       ▲ (implements domain contracts)                           │
│  INFRASTRUCTURE (`src/infrastructure/`):                        │
│    HTTP/SSE · SSRF Guard · Confined FS · CAS · VFS · WAL · Queue│
└─────────────────────────────────────────────────────────────────┘
```

---

## 2. Five-Zone Responsibility Overview

| Zone | Directory | Architectural Responsibility |
| :--- | :--- | :--- |
| **`PLUMBING`** | `src/plumbing/` | Stateless leaf primitives (zero upward imports, zero mutable global state): hashing, token estimation, UTF-8 slicing, streaming JSON repair, SSE parsing, secret redaction, Seatbelt SBPL generation, shell guards, spatial geometry, accessibility parsing, and zero-alloc sync/crypto utilities. |
| **`DOMAIN`** | `src/domain/` | Pure entities, state machines, and `50+` `I<Name>` port traits in `src/domain/interfaces/` (`0%` I/O, `<= 3` structs/file): lazy `ArenaAllocator`, `ExecutionPosture`, `ProviderRegistry` (`65+` descriptors), `ModelPricingCatalog`, `SystemPromptSpec`, `TurnReceipt`, `SpatialActionMediator`, and `ResourceBudgetProfile`. |
| **`INFRASTRUCTURE`** | `src/infrastructure/` | Concrete I/O adapters implementing `domain/interfaces/`: multi-dialect HTTP/SSE providers (`ChatCompletions`, `OpenAiResponses`, `AnthropicMessages`, `GoogleGemini`), pure-Rust OAuth PKCE, connect-time SSRF-guarded HTTP (`ssrf_http.rs`), kernel-confined atomic persistence (`confined_fs_core.rs`), SHA-256 `WorkspaceSnapshotCas`, two-phase `SessionVfs`, `TransactionJournal`, IEEE CRC32 WAL, 4-heap `BroccoliJobQueue`, OS secret vault, and desktop/browser bridges. |
| **`CORE`** | `src/core/` | Application orchestration: `AgentEngine` ReAct turn loop, `ToolRegistry` parallel-read / fenced-write DAG wave scheduler (`37` native tools), `CapabilityBulkhead`, `ActionBudgetGuard`, `EquilibriumController`, `ComputerUseOrchestrator`, `SpatialInteractionEngine`, session storage, and offline Flight Test & benchmark runners. |
| **`UI`** | `src/ui/`, `src/main.rs`, `src/lib.rs`, `native/` | Synchronous pre-runtime `--headless-probe` (`< 0.5 ms`), CLI/REPL (`cli_repl.rs`), multiplexed stdio JSON-RPC worker (`stdio_worker.rs`), `29` annotated MCP tools (`mcp_tools.rs`), Composition Roots, and the native macOS Swift/AppKit client (`native/`). |

---

## 3. Companion Workspace Crates

- **`crates/heav3ns-edge/`**: Standalone `#![forbid(unsafe_code)]` **`410.1 KB`** micro-edge control daemon (`wasm32-unknown-unknown` clean, non-root `FROM scratch` container) interoperable with `heav3ns-micro` over `JSONL` and `HCTL` v1 control framing.
- **`crates/heav3ns-telemetry/`**: Opt-in, fail-closed (`Off` by default) standalone 5-zone crate for local diagnostic telemetry and privacy-screened storage.
- **`crates/meow-joy/`**: Embedded 5-Zone Joyzoning architectural analyzer, documentation sovereignty verifier, and workspace doctor.

---

## 4. Core Runtime Guarantees

1. **Reversible Workspace Execution (`REWIND`)**: Every edit can stage in `SessionVfs` RAM with FNV-1a disk-baseline checks before commit and snaps into SHA-256 `WorkspaceSnapshotCas` checkpoints supporting `WouldBlock`-safe `/undo` even outside Git ([ADR-0002](../adr/0002-arena-allocator-and-o1-tick-rewind.md), [ADR-0004](../adr/0004-two-phase-vfs-staging-and-transaction-journal.md)).
2. **Parallel Read / Fenced Write Scheduling (`THE HARNESS`)**: Read-only tool calls execute in parallel wavefronts while mutations serialize behind explicit resource barriers ([ADR-0005](../adr/0005-dag-wave-scheduler-concurrency.md)).
3. **KV-Cache Prefix Stability & Multi-Provider Failover (`HEAV3NS-MICRO`)**: Static system prompt prefixes remain byte-identical across turns and posture switches while supporting `65+` providers and local models at 0% token markup ([ADR-0012](../adr/0012-lean-system-prompt-and-kv-cache-prefix-determinism.md)).
4. **Grounded Computer Use & Instant Human Override (`COMPUTER USE`)**: Actions verify spatial coordinates, occlusion, and post-action state deltas, yielding control immediately on user mouse or keyboard input ([ADR-0011](../adr/0011-sovereign-intelligence-and-spatial-computer-use.md)).
5. **Physical Containment & Transport Defense**: Kernel-confined state persistence, connect-time SSRF/IMDS pinning, zero-redirect HTTP, macOS Seatbelt / Linux Bubblewrap sandboxing, deterministic secret scrubbing, and `--local-only` air-gap mode ([Security Best Practices](../SECURITY_BEST_PRACTICES.md)).
