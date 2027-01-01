<!-- [LAYER: UI] -->
# Symptom & Diagnostic Code Resolution Matrix

<p align="center">
  <a href="README.md">KB Hub</a> ·
  <a href="../playbooks/README.md">Playbooks Hub</a> ·
  <a href="../api/errors.md">Error Catalog</a> ·
  <a href="../OPERATIONS.md">Operations</a> ·
  <a href="../architecture/current.md">Architecture</a>
</p>

Master lookup table mapping common runtime symptoms, CLI error codes, desktop IPC faults, security blocks, and architectural audit failures directly to their root causes, one-line fix commands, and public references.

---

## Master Symptom Resolution Table

| Symptom / Error Code | Root Cause | Immediate One-Line Fix Command | Reference Link |
| :--- | :--- | :--- | :--- |
| `SPI-208: Missing Layer Header` | File missing `// [LAYER: <ZONE>]` on line 1 | Add `// [LAYER: <ZONE>]` to line 1 | [PB-01](../playbooks/architectural-violation-remediation.md) |
| `SPI-206: Domain I/O Impurity` | `src/domain/` module directly imports I/O | Move I/O adapter to `src/infrastructure/` | [ADR-0001](../adr/0001-five-canonical-zones-and-geographic-alignment.md) |
| `SPI-203: File Exceeds 800 Lines` | Monolithic module violating Tier 1 Optimal limit | Modularize into focused modules | [ADR-0010](../adr/0010-native-desktop-integration-and-rpc-protocol.md) |
| `SPI-201: Circular Dependency` | Mutual import loop across source modules | Extract shared types to `domain/types/` | [PB-01](../playbooks/architectural-violation-remediation.md) |
| `SPI-205: Mutable State in Plumbing` | Global or module-level mutable variable | Remove mutable state; make functions pure | [CONSTITUTION](../CONSTITUTION.md) |
| `SPI-110: Missing Dispose Hook` | Class defines `init` without lifecycle cleanup | Implement `func dispose()` and call in `deinit` | [ADR-0010](../adr/0010-native-desktop-integration-and-rpc-protocol.md) |
| `Desktop: Check Status Pill Appears` | Worker restarted before confirming instruction acceptance | Click "Check Status" to reconcile state without replay | [PB-06](../playbooks/desktop-ipc-and-unconfirmed-submission-recovery.md) |
| `Desktop: Frame Parser Desync` | Non-JSON text or diagnostic log leaked to stdout | Divert all tracing and logs to `stderr` | [ADR-0006](../adr/0006-stdio-jsonl-and-flight-test-harness.md) |
| `Desktop: Missing "v": 1 Marker` | Worker emitted legacy frame without protocol version | Ensure all stdout frames include `"v": 1` | [ADR-0010](../adr/0010-native-desktop-integration-and-rpc-protocol.md) |
| `ArenaOom: Out of Memory` | Arena capacity exhausted by turns | Run `/compact` to summarize history | [PB-02](../playbooks/arena-exhaustion-and-oom-triage.md) |
| `FT-01 Failure: File Discovery` | File scanner cannot locate test files | Verify workspace root directory path | [ADR-0006](../adr/0006-stdio-jsonl-and-flight-test-harness.md) |
| `FT-03 Failure: Parser Desync` | JSON bracket mismatch or unescaped quote | Check `src/plumbing/json_repair.rs` | [PB-03](../playbooks/flight-test-failures-and-parser-desync.md) |
| `VfsBaselineMismatch` | External disk edit occurred while staging | Re-read target file with `view_file` | [PB-04](../playbooks/vfs-commit-conflict-and-journal-rollback.md) |
| `SensitivePathBlocked` | Tool attempted to access protected system path | Confine path to `workspace_root` | [PB-05](../playbooks/secret-leakage-and-security-interdiction.md) |
| `AuthorityDenied` | Tool requires higher execution posture | Switch posture via `Shift+Tab` or `/posture` | [api/cli.md](../api/cli.md) |
| `Broken Markdown Link` | Relative Markdown link does not resolve on disk | Correct link target and run `node bin/docs-check.mjs` | [ADR-0009](../adr/0009-diataxis-documentation-and-knowledge-governance.md) |
| `Exit Code 1 on Flight Test` | Assertion failure in flight scenario | Run `cargo run -- --flight` for detailed trace | [ADR-0006](../adr/0006-stdio-jsonl-and-flight-test-harness.md) |
| `UndoError: WouldBlock` | User edited file after turn finished; undo refused to clobber edits | Review manual changes or pass `--force` to `/undo` | [OPERATIONS](../OPERATIONS.md) |
| `ErrorCategory: Budget (HTTP 402)` | Provider credit quota exhausted (`insufficient_quota`) | Refill account credits or switch model via `/models` | [api/errors.md](../api/errors.md) |
| `llm_auth_rejected_unsent` | Request blocked before sending due to missing or invalid credentials | Configure API key or run `heav3ns-micro init` | [GETTING_STARTED](../GETTING_STARTED.md) |
| `FileReadTracker: ReadBeforeWrite` | Mutating tool attempted write to file before reading its contents | Call `view_file` or `grep_search` before modifying file | [SECURITY_BEST_PRACTICES](../SECURITY_BEST_PRACTICES.md) |
| `Model Catalog Offline Fallback` | Network fetch timed out or `HEAV3NS_OFFLINE_PRICING=1` | Runs on embedded baseline; refresh with `heav3ns-micro models --refresh` | [OPERATIONS](../OPERATIONS.md) |
| `SeatbeltSandboxDenial` | Child process attempted write to `.git/hooks` or `~/.ssh` | Confine shell file operations to permitted workspace directory | [SECURITY_BEST_PRACTICES](../SECURITY_BEST_PRACTICES.md) |
| `CHROME_JS_DIALOG_OPEN` | Unexpected `alert`/`confirm`/`prompt` blocked active browser tab | Dismiss/accept dialog or switch tabs; run `heav3ns-micro cdp-broker --status` | [OPERATIONS](../OPERATIONS.md) |
| `CDP_BROKER_RPC_TIMEOUT` / `CDP_BROKER_UNAVAILABLE` | Local CDP broker unreachable or locked | Run `heav3ns-micro cdp-broker --status` (or `--connect`) | [OPERATIONS](../OPERATIONS.md) |
| `HCTL_CRC32_MISMATCH` / `UNIX_SYMLINK_REFUSED` | Corrupt binary frame or symlinked control socket path | Verify `0o600` non-symlink path and run `cargo test --test reap_cross_binary_interop` | [api/errors.md](../api/errors.md) |
| `wasm32-unknown-unknown` missing `core` crate | Shell `PATH` resolved non-rustup `rustc` | Prefix with `RUSTC=$(rustup which rustc) cargo check ... --target wasm32-unknown-unknown --no-default-features` | [CI_INTEGRATION](../CI_INTEGRATION.md) |
| `HTTP_WORKER_SSRF_BLOCKED` / `SSRF_IMDS_IP_LITERAL_BLOCKED` | Connect-time SSRF or cloud-IMDS guard blocked private/metadata endpoint or redirect | Use a valid public HTTPS or permitted local endpoint | [SECURITY_BEST_PRACTICES](../SECURITY_BEST_PRACTICES.md) |
| `CONFINED_*` / `OAUTH_SYMLINK_REFUSED` | Kernel non-following confinement refused symlinked state/credential path | Replace symlinked state path with a regular `0o600` file inside the state directory | [SECURITY_BEST_PRACTICES](../SECURITY_BEST_PRACTICES.md) |
| `node bin/auto-roll.mjs --strict` exits `1` | A fixed-floor architectural gate or proof test regressed | Run `node bin/auto-roll.mjs && node bin/meow-joy.mjs doctor .` and fix listed deficits | [MAINTAINER](../MAINTAINER.md) |
| `node bin/verify-public-surface.mjs` exits `1` | Internal doc, local path, or gitignored artifact entered tracked Git tree | Remove from Git tracking (`git rm --cached`) or sanitize path references | [MAINTAINER](../MAINTAINER.md) |
