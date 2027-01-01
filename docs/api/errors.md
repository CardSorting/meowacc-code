<!-- [LAYER: UI] -->
# Error Catalog & Diagnostics

<p align="center">
  <a href="README.md">API Hub</a> ·
  <a href="public-api.md">Public API</a> ·
  <a href="cli.md">CLI Reference</a> ·
  <a href="../kb/symptom-diagnosis-matrix.md">Symptom Matrix</a> ·
  <a href="../playbooks/README.md">Playbooks</a>
</p>

Comprehensive catalog of runtime error variants, provider codes, VFS conflict causes, desktop JSON-RPC codes, and remediation guidance in **HEAV3NS-MICRO**.

---

## 1. Substrate Error Taxonomy

Errors in HEAV3NS-MICRO are organized into domain-specific error enums providing actionable diagnostics:

```mermaid
flowchart TD
  ERROR["Runtime Error"] --> SUB{"Category"}
  SUB -->|"Memory Arena"| ARENA["ArenaError (Oom, InvalidCheckpoint, AlignmentFault)"]
  SUB -->|"LLM Provider"| PROV["ProviderError (Network, RateLimit, Authentication, MalformedResponse)"]
  SUB -->|"VFS & Transactions"| VFS["VfsError (BaselineMismatch, StagingConflict, JournalCorrupt)"]
  SUB -->|"Tool Execution"| TOOL["ToolExecutionError (AuthorityDenied, ParameterInvalid, ExecutionFailed)"]
  SUB -->|"Desktop JSON-RPC"| RPC["RpcError (ParseError, MethodNotFound, UnconfirmedSubmission, Timeout)"]
```

---

## 2. Arena Errors (`src/domain/arena.rs`)

| Code / Variant | Description | Remediation |
| :--- | :--- | :--- |
| `ArenaOom` | The 16-MiB memory slab is exhausted. | Run `/compact` to summarize dialogue history, or increase `HEAV3NS_ARENA_CAPACITY_BYTES`. See [PB-02](../playbooks/arena-exhaustion-and-oom-triage.md). |
| `InvalidCheckpoint` | Attempted to rewind to a watermark pointer greater than the current allocation offset. | Verify turn lifecycle invariant ordering. |
| `AlignmentFault` | Requested alignment is not a power of two. | Use 8-byte alignment for 64-bit platform compatibility. |

---

## 3. Provider Errors & Error Taxonomy (`src/domain/pricing_and_taxonomy.rs`)

| Code / Variant | Description | Remediation |
| :--- | :--- | :--- |
| `ErrorCategory::Budget` | HTTP 402 / `insufficient_quota`. Marked non-recoverable with 0 retries. | Refill provider account credits or switch to economy/local model. |
| `ErrorCategory::RateLimit` | HTTP 429 status. Evaluated with jittered exponential backoff delay. | Wait for backoff window or switch model tier. |
| `llm_auth_rejected_unsent` (`CREDENTIAL_REJECTED_UNSENT_CODE`) | Request blocked prior to sending due to missing or invalid credentials. | Reconnect provider API key in AppKit composer or export environment variable. |
| `ProviderError::Authentication` | Invalid or missing API key in environment (`OPENAI_API_KEY`, etc.). | Export the required credential variable. |
| `ProviderError::MalformedResponse` | Upstream provider emitted non-JSON or unsupported envelope. | Handled automatically by self-healing parser; inspect raw debug logs. |
| `ProviderError::Timeout` | Provider request exceeded configured timeout duration. | Check network connectivity or provider service status. |

---

## 4. CAS Undo, VFS & Staging Errors (`src/infrastructure/workspace_cas.rs`, `src/infrastructure/vfs_store.rs`)

| Code / Variant | Description | Remediation |
| :--- | :--- | :--- |
| `UndoError::WouldBlock` | User or external process modified workspace file after turn finished. | Safe guard against clobbering user work. Review manual diff or pass `--force`. |
| `UndoError::NoSnapshots` | No pre/post turn CAS trees found for the active session. | Ensure turn was executed and recorded in `.heav3ns/cas/`. |
| `FileReadTracker::ReadBeforeWrite` | Mutating tool attempted write to file without reading current contents. | Read file before editing to ensure context coherence. |
| `FileReadTracker::StaleExternalModification` | File modified on disk externally after initial read. | Re-read file to synchronize external edits before writing. |
| `VfsBaselineMismatch` | Target file was modified on disk by an external process between staging and commit. | Review conflicting changes; re-read target file and re-stage overlay. See [PB-04](../playbooks/vfs-commit-conflict-and-journal-rollback.md). |
| `StagingConflict` | Multiple mutating tools staged conflicting hunks for the same file in the same turn. | Ensure wave scheduler partitions conflicting write tools. |
| `JournalRollbackFailed` | The reverse patch could not be applied cleanly during transaction rollback. | Inspect file manually or restore from git snapshot. |

---

## 5. Security & Tool Errors (`src/core/tool_governor.rs`)

| Code / Variant | Description | Remediation |
| :--- | :--- | :--- |
| `AuthorityDenied` | Tool invocation requires an authority level higher than current session setting. | Elevate session authority via `--authority` or adjust prompt scope. |
| `SensitivePathBlocked` | Attempted access to protected filesystem path (`~/.ssh`, etc.). | Path interdicted by deterministic security policy. See [PB-05](../playbooks/secret-leakage-and-security-interdiction.md). |
| `SecretDetected` | Sensitive credential identified in tool input or output. | Redacted automatically by `DeterministicSecretRedactor`. |

---

## 6. Desktop JSON-RPC Error Codes (`src/ui/rpc_dispatch.rs`)

When communicating with the AppKit Native Desktop client via `--stdio --desktop-worker`, errors conform to standard JSON-RPC 2.0 error specifications:

| Code | Label | Meaning | Client Handling in AppKit |
| :---: | :--- | :--- | :--- |
| `-32700` | `PARSE_ERROR` | Received invalid JSON framing or unclosed quote. | Reconnects transport stream; logs raw bytes. |
| `-32600` | `INVALID_REQUEST` | Message is not a valid JSON-RPC 2.0 object. | Discards malformed frame; preserves composer draft. |
| `-32601` | `METHOD_NOT_FOUND` | Method not supported by active runtime capabilities. | Disables UI action; presents warning pill. |
| `-32602` | `INVALID_PARAMS` | Method parameters failed schema validation. | Rejects client request without updating state. |
| `-32603` | `INTERNAL_ERROR` | Unhandled runtime panic or internal substrate fault. | Presents non-blocking notice with copyable error. |
| `-32001` | `FILE_NOT_FOUND` | Inspected file does not exist in workspace tree. | Resets inspection viewport to parent directory. |
| `-32002` | `FILE_READ_FAILED` | File exceeds maximum byte limit or is inaccessible. | Shows truncation notice or binary fallback. |
| `-32003` | `MEMORY_SAVE_UNCERTAIN` | Persistence of conversation memory timed out. | Flushes input stream; leaves memory draft dirty. |
| `-32004` | `SUBMISSION_UNCONFIRMED` | Runtime was interrupted before task acceptance. | Enables "Check Status" button; prevents replay. |
| `-32005` | `TASK_LOOKUP_TIMEOUT` | Querying unconfirmed task status exceeded 200ms. | Keeps draft preserved; allows manual status check. |
| `-32006` | `APPROVAL_REQUIRED` | Tool requires user verification before execution. | Docked approval bar displays operation details. |
| `—` | `TURN_IN_PROGRESS` | Attempted `conversation.{select,create,delete}` while a turn holds `legacy_turn_gate`. | Rejects switch cleanly; preserves active conversation and transcript. |
| `—` | `RUNTIME_QUEUE_FULL` | Pending `task.submit` tasks reached the `32`-task worker cap. | Displays queue capacity notice; prevents unbounded task allocation. |

---

## 7. Multi-Agent Coordination, Firewall & Tenant Stream Errors

| Error Code | Owning Subsystem | Meaning | Remediation |
| :--- | :--- | :--- | :--- |
| `GOVERNOR_TRIBUNAL_CHAT_BLOCKED` | `orchestration_governor_rules.rs` / `bot_dispatcher.rs` | Prompt attempted direct bot-to-bot messaging or recursive voting loop. | Rephrase as a structured Kanban brief or Blackboard contract. |
| `GOVERNOR_SELF_HANDOFF_BLOCKED` | `orchestration_governor.rs` | Bot attempted to hand off a job to itself. | Complete work in current turn or hand off to a distinct target specialist. |
| `GOVERNOR_PING_PONG_LOOP_BLOCKED` | `orchestration_governor.rs` | BFS handoff graph detected a 2-bot ping-pong or N-hop cycle (`A→B→C→A`). | Break cycle via PM/CEO scoping. |
| `GOVERNOR_DELEGATION_DEPTH_EXCEEDED` | `orchestration_governor.rs` | Nested delegation exceeded configured depth cap. | Consolidate scope at PM/CEO level. |
| `GOVERNOR_QUEUE_SATURATED` | `orchestration_governor.rs` | Live queue depth hit saturation ceiling. | Drain active jobs or call `orchestration.sweepZombies`. |
| `TITAN_FIREWALL_BLOCKED` / `TITAN_FIREWALL_QUARANTINED` | `titan_firewall_engine.rs` | Destructive prod/DB command, AST anti-cheat, or injection blocked; critical violations freeze & auto-rewind bot. | Review via `firewall.status`; confirm once with `firewall.approveBypass(ticketId, causeOfAction)` or deny via `firewall.denyBypass`. |
| `FILE_LEASE_HELD_BY_BOT` / `BUILD_LOCK_BUSY` | `bot_coordinate_tool.rs` | Another bot holds an active fenced file or build/VCS lock. | Read Blackboard (`bot_coordinate(read_blackboard)`) or defer via MEOW DAG wavefront. |
| `CONTEXT_POOL_ISOLATION_DENIED` | `arbiter_sovereign_vault.rs` | Specialist attempted to access another bot's `GLXB` v2 context pool. | Specialists may query only their own pool (`bot_id == owner`). |
| `TENANT_IDENTITY_MISMATCH` | `tenant_stream_guard.rs` / `engine.rs` | Engine `bot_id` and `ToolRegistry::bot_owner_id` diverged. | Fail-closed; worker aborts job and records `identityViolations`. |
| `TENANT_CARD_OWNERSHIP_DENIED` | `tenant_stream_guard.rs` / `bot_coordinate_tool.rs` | Specialist attempted to move another bot's Kanban card. | Post a Blackboard contract or let CEO/PM/Arbiter reassign. |
| `TENANT_STREAM_BOT_MISMATCH` / `TENANT_STREAM_LANE_MISMATCH` / `TENANT_STREAM_SEQ_GAP` / `TENANT_STREAM_CHAIN_BROKEN` / `TENANT_STREAM_TAMPERED` | `tenant_stream_seal.rs` | Cryptographic SHA-256 tenant stream envelope validation failed. | Inspect `orchestration.streamIntegrity` and recover via `orchestration.replayStream`. |
| `PREMATURE_STREAM_EOF` | `sse_and_response_parsers.rs` | Upstream SSE connection dropped (0 frames, cut-off JSON, or truncated tool-call args without terminal marker). | Automatically retried with per-tenant decorrelated jitter (`compute_tenant_jittered_retry_delay_ms`). |

---

## 8. Constrained-Edge, `HCTL` v1 & Interop Errors

| Error Code | Owning Subsystem | Meaning | Remediation |
| :--- | :--- | :--- | :--- |
| `HCTL_CRC32_MISMATCH` | `wire_cursor.rs` / `heav3ns-edge/src/kernel.rs` | Wire payload failed IEEE-802.3 CRC32 verification inside a `16 B` `HCTL` v1 frame. | Inspect transport framing or run `cargo test --test reap_cross_binary_interop`. |
| `JSONL_FRAME_OVERSIZED` | `stdio_worker.rs` / `interop_transport.rs` | Inbound `JSONL` or `HCTL` v1 frame exceeded `ResourceBudgetLimits::stdio_max_frame_bytes`. | Chunk payload or raise profile via `--resource-profile constrained\|desktop`. |
| `EQUILIBRIUM_SHED_ZERO_ALLOC` | `wire_cursor.rs` / `stdio_worker.rs` | Saturated Equilibrium controller shed a Class-C RPC before `serde_json::Value` DOM allocation. | Wait for Class-A p99 latency recovery; Class-A operator RPCs remain admitted. |
| `EDGE_OFFLOAD_REQUIRED` | `crates/heav3ns-edge/src/kernel.rs` | `heav3ns-edge` received an operation requiring cloud LLM HTTP, OXC AST, or desktop CUA. | Route the request to an upstream `heav3ns-micro` (`full` or `headless-edge`) hub. |
| `UNIX_SYMLINK_REFUSED` | `interop_transport.rs` / `heav3ns-edge/src/main.rs` | Target Unix control socket path was a symlink (refused fail-closed). | Remove symlink and bind a clean `0o600` socket inside an owner-only directory. |

---

## 9. Kernel Confinement, Single-FD WAL & Connect-Time SSRF Errors

| Error Code | Owning Subsystem | Meaning | Remediation |
| :--- | :--- | :--- | :--- |
| `CONFINED_ANCHOR_SYMLINK_REFUSED` | `confined_fs_core.rs` | Confined storage anchor directory (or ancestor component) is a symlink. | Point storage root to a real directory without symlinked ancestors. See [Security Best Practices](../SECURITY_BEST_PRACTICES.md). |
| `CONFINED_PARENT_SYMLINK_REFUSED` | `confined_fs_core.rs` / `confined_fs_openat.rs` | Intermediate directory segment traversed by `openat(O_DIRECTORY \| O_NOFOLLOW)` is a symlink. | Remove intermediate symlink; do not bypass root-to-leaf kernel confinement. |
| `CONFINED_FILE_SYMLINK_REFUSED` | `confined_fs_core.rs` / `action_event_journal.rs` | Leaf persistence file or WAL target is a symlink (`ELOOP`). | Replace symlink with a clean regular file (`0o600`). |
| `CONFINED_NOT_REGULAR_FILE` | `confined_fs_core.rs` | Leaf descriptor opened with `O_NONBLOCK` failed `fstat(fd) == S_IFREG` (FIFO, socket, device, or directory). | Remove non-regular file at the target persistence path. |
| `CONFINED_INVALID_FILE_TARGET` | `confined_fs_core.rs` | Regular-file target path ended with POSIX `/` or `/.`, or contained `..` traversal segments. | Pass a canonical relative file name without trailing `/` or `/.`. |
| `OAUTH_SYMLINK_REFUSED` | `codex_oauth.rs` / `xai_oauth.rs` | OAuth credential vault or parent directory failed confined `openat` verification. | Remove symlinked OAuth store and re-authenticate cleanly. |
| `RUNTIME_FILE_INVALID_DEST` | `workspace_state_dir.rs` | Shared runtime persistence helper rejected an unsafe or symlinked destination path. | Use a confined path under the workspace runtime state root. |
| `SSRF_IMDS_IP_LITERAL_BLOCKED` | `ssrf_http.rs` | Outbound URL targeted a raw cloud-metadata IP literal (`169.254.169.254`, `169.254.170.2`, `100.100.100.200`, `fd00:ec2::254`) under `BlockCloudImdsOnly` mode. | Configure a legitimate provider or LAN endpoint; IMDS literals are always blocked. |
