<!-- [LAYER: DOMAIN] -->
# The Sovereign Constitution of HEAV3NS-MICRO

This document defines the immutable architectural laws of structural integrity, kernel confinement, connect-time transport defense, spatial sovereignty, and verifiable execution for **HEAV3NS-MICRO (`v1.1.52`)**, aligned with **[`HEAV3NS — The Sovereign Intelligence Architecture`](../doc.md)** and the **MEOW-JOY** framework.

## I. The Law of Purity (`DOMAIN` & `PLUMBING` Sovereignty)
The **`DOMAIN`** layer (`src/domain/`) is the pure state, behavioral entity, and contract layer; the **`PLUMBING`** layer (`src/plumbing/`) is its stateless algorithmic foundation.
- **Rule**: Direct imports of concrete infrastructure, filesystem/network/process I/O (`std::fs`, `std::net`, `std::process`, `reqwest`, `tokio::fs`), or UI in `src/domain/` are strictly forbidden (`SPI-206`). `src/plumbing/` modules must have zero upward imports and zero mutable module-scope state (`SPI-205`).
- **Enforcement**: Zero-tolerance blocking in `node bin/meow-joy.mjs check . --rot --theme zenith` and `node bin/auto-roll.mjs --strict`.

## II. The Law of Contractual Identity (`I<ClassName>` Dependency Inversion)
Modules shall depend upon abstractions, not concretions.
- **Rule**: Every concrete adapter in `src/infrastructure/` consumed by `src/core/` implements a formal `I<Name>` trait declared in [`src/domain/interfaces/mod.rs`](../src/domain/interfaces/mod.rs) and sibling `src/domain/interfaces/*.rs` files (`50+` pure DIP port traits). Production `src/ui/` modules never bypass `src/core/` to import `src/infrastructure/` directly (`0` edges enforced by `bin/auto-roll.mjs`).
- **Enforcement**: Verified by `SpiderEngine` (`SPI-107`), `node bin/meow-joy.mjs doctor .`, and `no_ui_infra_imports`.

## III. The Law of Geographic Alignment & Tier 1 Simplicity
Physical directory geography and file size must remain transparent to humans and coding agents alike.
- **Rule**: Every source file carries its `[LAYER: <ZONE>]` header at line 1 matching its folder (`SPI-208`). Source files remain in **Tier 1 Optimal (`< 800` lines, `SPI-203`)**, `unbounded_state == 0`, `boundary_violations == 0`, and `src/domain/` files define at most `3` structs (`<= 1` struct if `> 500` lines).

## IV. The Law of Kernel-Enforced Filesystem Confinement
Security-sensitive persistence never relies solely on userspace path checks across symlinkable parent directories.
- **Rule**: Private runtime state, credential stores, disaster-recovery catalogs, and write-ahead logs traverse directory components via non-following file descriptors (`O_DIRECTORY | O_NOFOLLOW`), verify regular files, enforce owner-only (`0o600`) atomic writes, and sync parent directories on rename.

## V. The Law of Connect-Time SSRF & Cloud-IMDS Defense
Outbound network transports fail closed at connect time rather than relying solely on pre-flight URL regexes or default HTTP clients.
- **Rule**: Outbound HTTP clients route through [`src/infrastructure/ssrf_http.rs`](../src/infrastructure/ssrf_http.rs) with explicit SSRF/IMDS resolution policies, `.redirect(Policy::none())`, `.no_proxy()`, and chunk-bounded response body reads (`read_bounded_http_body`).

## VI. The Law of Grounded Embodied Agency (`COMPUTER USE` & `SPIDER`)
No pointer or keyboard interaction is dispatched without spatial grounding and observable postcondition verification.
- **Rule**: Embodied actions mediated through [`SpatialActionMediator`](../src/domain/spatial_mediator.rs) and [`ComputerUseOrchestrator`](../src/core/computer_use_orchestrator.rs) verify target freshness, occlusion, viewport visibility, and post-action state deltas, while live observations (`SPIDER`) override conflicting cached assumptions (`BROCCOLI`).

## VII. The Law of Transactional & Temporal Continuity (`REWIND`)
Workspace, memory, and display mutations must be baseline-verified and reversible.
- **Rule**: Scratch allocations unwind in $O(1)$ via lazy [`ArenaAllocator`](../src/domain/arena.rs); SHA-256 [`WorkspaceSnapshotCas`](../src/infrastructure/workspace_cas.rs) captures pre/post-turn snapshots with `WouldBlock` undo safety; staged VFS overlays ([`SessionVfs`](../src/infrastructure/vfs_store.rs)) verify disk baselines before commit; direct file mutations record undo patches in [`TransactionJournal`](../src/infrastructure/transaction_journal.rs); and `VirtualDisplayState` maintains a 32-deep undo/redo ring.

## VIII. The Law of Deterministic Lifecycle & Posture Sovereignty (`THE HARNESS`)
Long-lived controllers, execution postures, hot-path synchronization, and processes operate under fail-closed, bounded governance.
- **Rule**: Tool execution is governed by `ExecutionPosture` (`Ask -> AcceptEdits -> Plan -> AutoReview -> FullAccess`) without altering wire tool schemas. Hot-path concurrency uses bounded, deadlock-free synchronization and cancellation-safe bulkheads. AppKit window controllers and managers in `native/` implement explicit `dispose()` teardown routines.

## IX. The Law of Reproducible Proof-Before-Mutation
No architectural, security, or runtime change is complete without automated verification against fixed floors.
- **Rule**: Release-bound changes must pass `node bin/verify.mjs` (multi-crate Clippy `-D warnings`, Rust unit/integration/edge/telemetry/`meow-joy` suites, `bin/docs-check.mjs`, `bin/verify-public-surface.mjs`, and `bin/auto-roll.mjs --strict`) and `swift test --package-path native` on macOS. Never weaken configuration floors to force a pass.
