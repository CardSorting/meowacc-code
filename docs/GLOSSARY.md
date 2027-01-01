<!-- [LAYER: UI] -->
# Glossary

<p align="center">
  <a href="README.md">Docs Hub</a> ·
  <a href="../doc.md">Sovereign Charter (doc.md)</a> ·
  <a href="CONSTITUTION.md">Constitution</a> ·
  <a href="CODEBASE_STANDARDS.md">Codebase Standards</a> ·
  <a href="api/public-api.md">Public API</a>
</p>

Definitions of core terms, sovereign pillars, architectural concepts, and public runtime primitives used across **HEAV3NS — The Sovereign Intelligence Architecture** and **HEAV3NS-MICRO**.

---

| Term | Definition |
| :--- | :--- |
| **HEAV3NS** | **The Sovereign Intelligence Architecture** ([`doc.md`](../doc.md)) — seven cooperating pillars (`HEAV3NS-MICRO`, `SPIDER`, `REWIND`, `BROCCOLI`, `SYNTHETIC SWARM`, `COMPUTER USE`, `THE HARNESS`). |
| **`HEAV3NS-MICRO`** | The pure-Rust runtime (`src/`) providing a lazy 16-MiB memory arena, self-healing tool parser, transactional VFS, SHA-256 snapshot undo, wave scheduler, and embodied spatial action engine. |
| **`SPIDER`** | The structural perception pillar (`environmental_diff.rs`, `spider.check`) analyzing UI viewport regions/affordances and static codebase AST dependency graphs. |
| **`REWIND`** | The temporal cognition and continuity pillar providing $O(1)$ `ArenaAllocator` pointer rewind, pure-Rust SHA-256 `WorkspaceSnapshotCas`, `SessionVfs` baseline checks, `TransactionJournal` rollback, and display undo/redo. |
| **`BROCCOLI`** | The persistent knowledge and memory pillar (`BehavioralKnowledgeStore`, `MemoryStore`, `BroccoliJobQueue`, `SkillTreeCatalog`). |
| **`SYNTHETIC SWARM`** | The distributed collective intelligence pillar coordinating parallel specialist consultations, conflict resolution, and isolated task lanes. |
| **`COMPUTER USE`** | The embodied agency pillar executing closed-loop perception, spatial grounding, action verification, native macOS accessibility sight, and instant Human Override ([ADR-0011](adr/0011-sovereign-intelligence-and-spatial-computer-use.md)). |
| **`THE HARNESS`** | The computational substrate binding the pillars together (`ToolRegistry` wave scheduler, `ToolOutputGovernor`, `DeterministicSecretRedactor`, `"v": 1` stdio JSON-RPC bridge, MCP server, and native AppKit client). |
| **Double-Wrapped Action Mediation** | Two-stage spatial action gate in [`SpatialActionMediator`](../src/domain/spatial_mediator.rs): pre-action spatial grounding (freshness, occlusion, visibility, safe coordinates) paired with post-action outcome verification. |
| **Grounding Sovereignty** | The rule enforced by `ConflictResolver` requiring live environmental observations (`SPIDER`) to take precedence over conflicting cached assumptions (`BROCCOLI`). |
| **Joyzoning** | The architectural discipline dividing code into five canonical zones (`PLUMBING`, `DOMAIN`, `INFRASTRUCTURE`, `CORE`, `UI`) tagged with line-1 `[LAYER: <ZONE>]` headers ([ADR-0001](adr/0001-five-canonical-zones-and-geographic-alignment.md)). |
| **PGA** (Principle of Geographic Alignment) | The rule requiring a file's physical directory path (`src/<zone>/`) to match its declared `[LAYER: <ZONE>]` header tag (`SPI-208`). |
| **Contractual Sovereignty** | The rule requiring `CORE` orchestrators to depend on formal `I<Name>` traits in `src/domain/interfaces/`, never directly on concrete infrastructure adapters ([ADR-0007](adr/0007-contractual-sovereignty-and-i-interfaces.md)). |
| **`ExecutionPosture`** | The 5-stop governance state (`Ask`, `AcceptEdits`, `Plan`, `AutoReview`, `FullAccess`) cycled via `Shift+Tab` in native UI or `/posture` in REPL, enforcing read-only planning without mutating wire tool schemas ([ADR-0012](adr/0012-lean-system-prompt-and-kv-cache-prefix-determinism.md)). |
| **`RepoConstitution`** | Declarative workspace governance rules in `.heav3ns/constitution.json`, parsed strictly with fail-closed security guarantees. |
| **`WorkspaceSnapshotCas`** | Pure-Rust SHA-256 content-addressable storage capturing pre/post-turn file trees for `/diff`, `/restore`, and `WouldBlock`-safe `/undo`. |
| **`ModelPricingCatalog` & `ModelPricingRegistry`** | Auto-refreshing frontier model capability and pricing catalog (`heav3ns.model_catalog/v1`) with local `0600` caching and honest `BillingMetering`. |
| **`RequestManifest` & `TurnReceipt`** | Deterministic audit envelopes capturing outbound canonical request byte sums and verifiable turn diffs, command outcomes, and billing records. |
| **`ArenaAllocator`** | Contiguous lazy memory slab with linear bump-pointer allocation and $O(1)$ tick unwinding ([ADR-0002](adr/0002-arena-allocator-and-o1-tick-rewind.md)). |
| **`SessionVfs`** | In-memory Virtual File System staging modifications and verifying FNV-1a disk baselines (`VfsDiskBaseline`) before disk commit ([ADR-0004](adr/0004-two-phase-vfs-staging-and-transaction-journal.md)). |
| **`TransactionJournal`** | Append-only rollback ledger recording committed file modifications with reverse patch data for deterministic undo. |
| **`WaveScheduler`** | Concurrency engine in `ToolRegistry` partitioning tool calls into parallel read wavefronts and serialized write barriers ([ADR-0005](adr/0005-dag-wave-scheduler-concurrency.md)). |
| **Set-of-Marks (SoM)** | Visual and DOM target indexing scheme assigning monotonic `som_id` badges and frame-fenced `element_token` identifiers to interactive UI controls. |
| **Tier 1 Optimal** | Module complexity standard keeping all source files under 800 lines (`SPI-203`). |
| **`ResourceBudgetProfile`** | Pure domain resource tier (`Desktop`, `Constrained`, `MicroEdge`) in [`resource_profile.rs`](../src/domain/types/resource_profile.rs) scaling lazy arena, WAL, and frame limits deterministically. |
| **`HCTL` v1 Wire Protocol** | Compact binary control framing (`16 B` header + IEEE-802.3 CRC32) shared between [`wire_cursor.rs`](../src/plumbing/wire_cursor.rs) and [`crates/heav3ns-edge/src/kernel.rs`](../crates/heav3ns-edge/src/kernel.rs). |
| **`heav3ns-edge`** | Standalone **`410.1 KB`** `#![forbid(unsafe_code)]` micro-edge control daemon (`crates/heav3ns-edge/`, `wasm32-unknown-unknown` clean, `FROM scratch` non-root container) interoperable with `heav3ns-micro`. |
| **`ControlSocketPolicy`** | Slowloris defense policy (`15s` read / `5s` write timeouts, `TCP_NODELAY`, `0o600` Unix socket permissions, symlink refusal) enforced on local control sockets. |
