<!-- [LAYER: UI] -->
# ROADMAP — Toward The Ascendant Computational Intelligence (`HEAV3NS`)

<p align="center">
  <a href="doc.md">Sovereign Charter (doc.md)</a> ·
  <a href="README.md">README</a> ·
  <a href="docs/papers/ascendant-intelligence.md">Ascendant Intelligence Paper</a> ·
  <a href="docs/architecture/current.md">Current Architecture</a> ·
  <a href="native/ROADMAP.md">Native AppKit Roadmap</a>
</p>

This roadmap charts the shipped engineering milestones of **HEAV3NS-MICRO (`v1.1.52`)** and defines the public horizons ahead for **[`doc.md`](doc.md) — HEAV3NS: The Sovereign Intelligence Architecture**.

---

## Completed Foundation (`v0.1.0` → `v1.1.52` — Verified & Sovereign)

- [x] **Pillar 1 (`HEAV3NS-MICRO` — Distilled Intelligence Runtime)**:
  - Self-contained Rust micro-runtime with lazy 16-MiB `ArenaAllocator`, self-healing `ToolCallArgParser`, multi-provider failover across `65+` descriptors, KV-cache-stable prompt assembly, reasoning truncation recovery, and zero-key `FT-01..FT-05` Flight Test suite.
- [x] **Pillar 2 (`SPIDER` — Structural Perception & Environmental Understanding)**:
  - Viewport region classification, UI affordance detection (including modal and disabled-control guards), relational graph extraction, and `spider.check` static AST/cycle verification.
- [x] **Pillar 3 (`REWIND` — Temporal Cognition, Continuity & Recoverability)**:
  - $O(1)$ arena pointer rewind, pure-Rust SHA-256 `WorkspaceSnapshotCas` (`WouldBlock`-protected `/undo`, `/restore`, non-Git `/diff`), two-phase `SessionVfs` with disk-baseline verification, `TransactionJournal` atomic rollback, and 32-deep display undo/redo history.
- [x] **Pillar 4 (`BROCCOLI` — Persistent Knowledge, Memory & Historical Evolution)**:
  - Durable behavioral memory and workflow recall, hybrid TF-IDF + FNV-1a retrieval, priority-scheduled durable job queue, and topological skill catalog management.
- [x] **Pillar 5 (`SYNTHETIC SWARM` — Distributed Collective Intelligence)**:
  - Multi-specialist consultation with conflict resolution, parallel read / fenced write execution lanes, and isolated workspace task coordination.
- [x] **Pillar 6 (`COMPUTER USE` — Embodied Agency & Grounded Action Verification)**:
  - Closed-loop observe/plan/act/verify execution, pre-click hitbox & occlusion verification, post-action outcome verification, native macOS accessibility observation, and instant Human Override pause.
- [x] **Pillar 7 (`THE HARNESS` — Sovereign Computational Substrate & Native Desktop Client)**:
  - 5-Zone Joyzoning architecture (`PLUMBING`, `DOMAIN`, `INFRASTRUCTURE`, `CORE`, `UI`), `5-stop ExecutionPosture` (`Shift+Tab`), macOS Seatbelt `sandbox-exec`, structured `TurnReceipt` verification, multiplexed stdio JSON-RPC bridge, `29` native MCP tools, and the pure Swift/AppKit macOS desktop client (`native/`).
- [x] **Hardened Confinement, Transport Security & Constrained-Edge Deployment (`v1.1.x`)**:
  - Kernel-enforced workspace path confinement, connect-time SSRF/IMDS protection, fail-closed zero-redirect HTTP perimeter, bounded streaming I/O, compact `heav3ns-edge` micro-daemon (`410.1 KB` / `wasm32-unknown-unknown` clean), sub-millisecond headless health probes (`< 0.5 ms`), and multi-crate zero-warning verification (`node bin/verify.mjs`).

---

## Horizon I (`v0.2.0`): Native OS Kernel-Bridge & 60 Hz Hardware Embodiment

**Objective**: Bind spatial perception and display contracts directly to live macOS hardware framebuffers and Accessibility APIs with zero-copy throughput.

- [ ] **H1.1 — Zero-Copy `ScreenCaptureKit` & `AXUIElement` Adapter (`src/infrastructure/`)**:
  - Stream live `AXUIElement` hierarchies and `CGWindowList` bounds directly into `SpatialScene` while preserving deterministic offline replay for flight tests.
- [ ] **H1.2 — Hardware-Accelerated Set-of-Marks & Optical Glyph Grounding**:
  - Fuse CoreText / Vision bounding-box detection with DOM and Accessibility trees for `< 16.6 ms` (60 Hz) perception-to-grounding latency.
- [ ] **H1.3 — Full Bidirectional MCP Federation (`--mcp`)**:
  - Expand bidirectional Model Context Protocol tooling and external client federation over JSON-RPC 2.0 streams.

---

## Horizon II (`v0.3.0`): Causal `SPIDER` Code-to-Pixel Tracing & Universal `REWIND`

**Objective**: Unify structural code perception with visual UI perception and enable instant branching time-travel across workspace timelines.

- [ ] **H2.1 — Bi-Directional Code-to-Pixel `SPIDER` Graph**:
  - Link interactive UI targets in live previews back to the exact source declaration and line (`Rust`, `Swift`, `TypeScript`) that produced them.
- [ ] **H2.2 — Universal Branching Time-Travel (`REWIND` Universe Forking)**:
  - Unify arena, VFS overlay, transaction journal, and display snapshots into a single `CausalTimelineSnapshot` supporting $O(1)$ speculative forks.
- [ ] **H2.3 — Parallel Speculative Swarm Execution**:
  - Fork parallel `REWIND` universes, test competing fixes concurrently, verify postconditions, and merge only the highest-scoring verified outcome.

---

## Horizon III (`v0.4.0`): Federated `BROCCOLI` Vault & Autonomous Skill Distillation

**Objective**: Enable continuous improvement where verified recoveries compound into reusable, security-linted workspace capabilities.

- [ ] **H3.1 — Cross-Pod Federated `BROCCOLI` Knowledge Graph**:
  - Share verified interaction procedures across workspace pods with cryptographic provenance.
- [ ] **H3.2 — Closed-Loop Skill Synthesis & Verification**:
  - Distill recovered edge cases into replay-verified, security-linted skill nodes automatically.
- [ ] **H3.3 — Red-Blue Adversarial Verification Waves**:
  - Pair mutating implementation waves with independent adversarial test verification prior to commit.

---

## Horizon IV (`v1.0.0`): Hybrid Local + Frontier Sovereign Intelligence

**Objective**: Full realization of the `HEAV3NS` charter (`BILLIONS MUST COMPUTE`).

- [ ] **H4.1 — Hybrid Neural-Engine + Frontier Routing**:
  - Run routine perception, safety grounding, and fast checks locally on Apple Silicon at `$0` while reserving frontier models for deep architectural synthesis.
- [ ] **H4.2 — Continuous Architectural Homeostasis**:
  - Background structural audits that detect drift early and preserve clean 5-Zone modularity continuously.
