<!-- [LAYER: UI] -->
# Mental Models & Visual Analogies

<p align="center">
  <a href="README.md">Wiki Hub</a> ·
  <a href="../../doc.md">Sovereign Charter (doc.md)</a> ·
  <a href="../README.md">Docs Hub</a> ·
  <a href="../CONSTITUTION.md">Constitution</a> ·
  <a href="rust-substrate-architecture.md">Substrate Architecture</a>
</p>

To reason accurately about **HEAV3NS-MICRO** and **[`HEAV3NS — The Sovereign Intelligence Architecture`](../../doc.md)**, humans and AI coding agents should internalize these twelve core mental models:

---

## 1. The Arena Slab & Watermark Rewind (`REWIND`)

Think of the runtime's memory not as a chaotic ocean of scattered heap allocations, but as a clean, pre-carved **16-MiB notebook** ([`ArenaAllocator`](../../src/domain/arena.rs)):
- When an agent tick begins, the runtime places a bookmark (`SlabBufferSnapshot`) on the current page.
- As the model streams tokens, parses ASTs, and manipulates JSON fragments, it writes linearly down the page (bump-pointer allocation).
- When the turn concludes and permanent state is saved, the runtime snaps the bookmark back to the turn boundary ($O(1)$ rewind).

---

## 2. The Two-Phase VFS Reality Shield (`REWIND`)

When an agent modifies code on disk, it never writes directly to the underlying filesystem. Instead, it enters an **airlock** ([`SessionVfs`](../../src/infrastructure/vfs_store.rs)):
- **Phase 1 (Staging)**: The agent creates an in-memory overlay and captures an FNV-1a 32-bit hash and byte length fingerprint (`VfsDiskBaseline`) of the disk file *before* modification.
- **Phase 2 (Commit Verification)**: Before flushing the overlay to disk, the runtime re-verifies the disk fingerprint. If a human developer edited the file in their IDE while the agent was thinking, the airlock aborts the commit safely.

---

## 3. The Wavefront (`THE HARNESS`)

When an agent emits multiple tool calls across our 29 native tools in one turn, [`ToolRegistry::partition_waves`](../../src/core/tool_registry.rs) creates an execution wavefront:
- **Calm Waters (Parallel Reads)**: Read-only tools (`view_file`, `grep_search`, `search_symbols`) execute concurrently across asynchronous worker futures.
- **The Floodgate (Mutating Barrier)**: Mutating operations (`write_file`, `run_command`, `computer_use`, `spatial_interact`) execute in deterministic serialized waves.

---

## 4. The Self-Healing Bracket Balancer (`HEAV3NS-MICRO`)

LLMs are probabilistic token generators, not strict JSON serializers. Under token limits, models frequently omit closing braces (`}`) or wrap output in Markdown fences (` ```json `).
- [`ToolCallArgParser`](../../src/domain/tool_parser.rs) and [`json_repair.rs`](../../src/plumbing/json_repair.rs) strip code fences, track delimiter depth outside string literals, repair unescaped newlines, and canonicalize 60+ parameter aliases.

---

## 5. The Double-Wrapped Spatial Gate (`COMPUTER USE`)

Embodied GUI and DOM interaction is never an unverified `(x, y)` leap of faith. Every action passes through two independent security checkpoints in [`SpatialActionMediator`](../../src/domain/spatial_mediator.rs):
- **Wrapper A (The Grounding Gate)**: Verifies that the layout epoch is fresh, computes the exact 2D sweep-line union area of any higher z-order occluding dialogs, automatically scrolls off-screen targets into the viewport (`requires_scroll`), and calculates a 15% inset interior safe point in $\le 0.40\ \mu\text{s}$.
- **Wrapper B (The Assurance Gate)**: Blocks clicks on disabled elements (`TargetDisabled`), prevents typing into non-input controls (`ActionNotPermittedForRole`), and compares before-and-after scene snapshots (`focus`, `value`, `frame_seq`, `scroll_offset`) to confirm the action actually took effect.

---

## 6. The `SPIDER` $\times$ `BROCCOLI` $\times$ `SWARM` Cybernetic Loop

Intelligence emerges from the interplay of perception, memory, and collective deliberation:
- **`SPIDER`** perceives the structural hierarchy of the screen (modal traps, regions, affordances) and codebase.
- **`BROCCOLI`** remembers which interaction patterns and multi-step recovery procedures (`LearnedWorkflowProcedure`) have succeeded historically.
- **`SYNTHETIC SWARM`** convenes 5 specialist lenses (`VisualPerceiver`, `StructuralAnalyst`, `WorkflowNavigator`, `RiskAssessor`, `RecoverySpecialist`) when obstacles arise, while **`ConflictResolver`** guarantees **Grounding Sovereignty**: live observation always overrides stale memory.

---

## 7. The 5-Stop Posture Dial & KV-Cache Pinning (`THE HARNESS`)

Toggling an agent between planning and execution shouldn't reset the model's memory or discard the prompt's KV cache.
- The 5-stop dial (`Ask -> AcceptEdits -> Plan -> AutoReview -> FullAccess`, stepped with `Shift+Tab`) acts as a central execution gate inside `evaluate_tool_posture`.
- In `Plan` mode, mutating tool calls are blocked at the engine layer *without* mutating the wire `tools[]` schema.
- System prompt updates are appended as `<context_update>` blocks rather than mutating `Role::System`. The static prefix remains 100% bit-for-bit identical (`PrefixStabilityTracker`), guaranteeing full cache hits on provider hardware.

---

## 8. The Content-Addressable Undo Time Capsule (`REWIND`)

When the agent completes a turn, pure-Rust SHA-256 [`WorkspaceSnapshotCas`](../../src/infrastructure/workspace_cas.rs) captures the repository's exact state:
- If the operator wants to rewind changes, `/undo` checks disk files against the post-turn snapshot.
- If the operator made manual edits after the turn, `/undo` returns `WouldBlock` rather than blindly destroying work.
- It operates completely independently of Git, providing instant diffing and rollback in any workspace directory.

---

## 9. The Five Sovereign Rooms (Joyzoning)

The repository is partitioned into five rooms with strict one-way doors (`0` files over `800` lines, `0` boundary violations, `0` production `src/ui/ -> infrastructure` edges, repo peak cyclomatic complexity `<= 78`):
1. **`PLUMBING`** (`src/plumbing/`): Stateless leaf algorithms (`CachePadded`, `StripedLocks`, `IoCycleGuard`, `StreamingAead`, CRC32, JSON/SSE/CDP/spatial leaves). Reaches into nothing.
2. **`DOMAIN`** (`src/domain/`): Pure entities, behavioral models, auto-refreshing model catalog, and `50+` formal `I<Name>` traits. Zero I/O.
3. **`INFRASTRUCTURE`** (`src/infrastructure/`): Concrete kernel-confined filesystem (`confined_fs_core.rs` + `confined_fs_openat.rs`), 3-mode SSRF-pinned HTTP (`ssrf_http.rs`), `WorkspaceSnapshotCas`, single-FD CRC32 WAL, DR, and `BroccoliJobQueue` adapters.
4. **`CORE`** (`src/core/`): Orchestrators (`AgentEngine`, `ComputerUseOrchestrator`, `SpatialInteractionEngine`, `ActionBudgetGuard`, `CapabilityBulkhead`, `ToolRegistry`, `TurnOrchestrator`).
5. **`UI`** (`src/ui/` + `native/` AppKit IDE): Pre-Tokio `--headless-probe` (`409 µs`), CLI, `"v": 1` multiplexed stdio JSON-RPC worker, `29` MCP tools, and `MEOWACC` desktop station.

---

## 10. Root-to-Leaf Kernel `openat` Confinement (Zero-TOCTOU Airlocks)

Checking `Path::is_symlink()` or `Path::canonicalize()` before opening a file is an illusion—an attacker can swap a parent directory or leaf file between the check and `open()`, or abuse POSIX trailing `/` / `/.` dereferencing.
- [`confined_fs_core.rs`](../../src/infrastructure/confined_fs_core.rs) and [`confined_fs_openat.rs`](../../src/infrastructure/confined_fs_openat.rs) walk **every segment from root to leaf via `openat(dirfd, seg, O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)`**.
- Leaf files open with `O_NOFOLLOW | O_NONBLOCK`, pass `fstat(fd) == S_IFREG` (rejecting FIFOs/symlinks/devices), clear `O_NONBLOCK` via `fcntl(F_SETFL)`, receive `fchmod(0o600)`, and commit via `renameat(parent_fd, tmp, parent_fd, final)` + `fsync(parent_fd)`.
- [`FileActionEventJournal`](../../src/infrastructure/action_event_journal.rs) performs all WAL read/truncate/write/sync operations on a **single verified file descriptor**. See [Security Best Practices](../SECURITY_BEST_PRACTICES.md).

---

## 11. Connect-Time SSRF & Raw IP-Literal Cloud-IMDS Pinning

Checking a URL string before `reqwest` dials does not protect against `TTL=0` DNS rebinding, `302` redirect hops, ambient `HTTP_PROXY` variables, or unbounded response OOM.
- [`ssrf_http.rs`](../../src/infrastructure/ssrf_http.rs) enforces connect-time IP validation inside `reqwest::dns::Resolve` across three explicit modes (`Strict`, `AllowLoopback`, `BlockCloudImdsOnly`), blocks raw IP-literal IMDS URLs (`SSRF_IMDS_IP_LITERAL_BLOCKED`), mandates `Policy::none()` + `.no_proxy()`, forbids fail-open `Client::new()` fallbacks, and streams bodies through `read_bounded_http_body`.

---

## 12. Fixed-Floor Auto-Rolling Convergence & Independent Verification (`verifier != implementer`)

Engineering gains decay unless enforced mechanically:
- [`spec/public-gates.matrix.json`](../../spec/public-gates.matrix.json) + [`bin/auto-roll.mjs`](../../bin/auto-roll.mjs) assert fixed-floor capabilities (`files`, `symbols`, behavioral `test_proof`, `no_ui_infra_imports`, `unbounded_state == 0`, `boundary_violations == 0`, `oversized_src_files == 0`) on every commit (`bin/verify.mjs`).
- Security and substrate changes are verified against automated regression suites and `node bin/verify-public-surface.mjs`.
