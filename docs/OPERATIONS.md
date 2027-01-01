<!-- [LAYER: UI] -->
# Operations Runbook

<p align="center">
  <a href="README.md">Docs Hub</a> ·
  <a href="playbooks/README.md">Playbooks Hub</a> ·
  <a href="api/cli.md">CLI Reference</a> ·
  <a href="SECURITY_BEST_PRACTICES.md">Security</a> ·
  <a href="MAINTAINER.md">Maintainer Guide</a> ·
  <a href="architecture/current.md">Architecture</a>
</p>

Operational guidelines, execution modes, runtime controls, interactive commands, and incident escalation for **HEAV3NS-MICRO** and the AppKit Native Desktop client (`native/`).

---

## 1. Operating Modes

HEAV3NS-MICRO provides six primary execution modes:

```mermaid
flowchart TD
  ENTRY["heav3ns-micro binary"] --> MODE{"Invocation Flag"}
  MODE -->|"--flight"| FLIGHT["Agent Flight Suite (5-scenario benchmark)"]
  MODE -->|"--bench"| BENCH["Substrate Micro-benchmarks + Flight"]
  MODE -->|"--smoke"| SMOKE["Deterministic Self-Check"]
  MODE -->|"--stdio"| STDIO["Headless JSON-RPC Stdio Worker"]
  MODE -->|"--desktop-worker"| DESKTOP["AppKit Native Desktop IPC Host"]
  MODE -->|"--headless-probe"| PROBE["Sub-Millisecond Offline Capabilities Probe"]
  MODE -->|"-p / interactive"| REPL["CLI Turn & Interactive REPL"]
```

### CLI Command Matrix

| Mode | Command | Use Case | Exit Codes |
| :--- | :--- | :--- | :--- |
| **Model Catalog** | `heav3ns-micro models [--refresh]` | Live frontier model rates, context windows, and providers | `0`: done |
| **Receipts** | `heav3ns-micro receipts [--last]` | Inspect structured verification receipts (`heav3ns.receipt/v1`) | `0`: done |
| **Request Preview** | `heav3ns-micro preview-request [--json]` | Inspect canonical byte sum and wire request payload before sending | `0`: done |
| **Context HUD** | `heav3ns-micro context [--json]` | Token budget, KV-prefix, and tool routing inspection | `0`: done |
| **Diagnostic Doctor** | `heav3ns-micro doctor` | Substrate health, credentials, and prompt audit | `0`: pass, `1`: action needed |
| **Flight Benchmark** | `heav3ns-micro --flight` | CI/CD gate and post-build verification (zero API keys) | `0`: all pass, `1`: failure |
| **Smoke Check** | `heav3ns-micro --smoke` | Fast runtime environment sanity test | `0`: pass, `1`: error |
| **Micro-benchmarks** | `heav3ns-micro --bench` | Arena allocation & parsing throughput analysis | `0`: done |
| **Stdio Worker** | `heav3ns-micro --stdio` | Coprocessor for terminal agents, VS Code, and IDEs | Continuous loop |
| **Desktop Worker** | `heav3ns-micro --stdio --desktop-worker` | Native AppKit Desktop IDE communication host | Continuous loop |
| **MCP Server** | `heav3ns-micro mcp` | Model Context Protocol JSON-RPC 2.0 server (`29` annotated tools) | Continuous loop |
| **Direct Turn** | `heav3ns-micro -p "<PROMPT>"` | Single headless turn execution | `0`: turn complete, `1`: error |
| **Headless Probe** | `heav3ns-micro --headless-probe --resource-profile micro-edge` | Sub-millisecond synchronous offline capabilities manifest & self-checks | `0`: pass, `1`: error |
| **Micro-Edge Daemon** | `heav3ns-edge --headless-probe \| --bench --iterations 10000` | Standalone **`410.1 KB`** edge control daemon (`wasm32` clean) | `0`: pass, `1`: error |
| **Interactive REPL** | `heav3ns-micro` | Terminal pair-programming and exploration | `0`: clean exit |

### Telemetry & Privacy Environment Controls

Local telemetry (`crates/heav3ns-telemetry/`) defaults strictly to fail-closed **`Off`**:

| Environment Variable | Accepted Values | Operational Effect |
| :--- | :--- | :--- |
| `HEAV3NS_TELEMETRY_PROFILE` | `off` (default), `local_only`, `harness_metrics` | Selects privacy posture; unrecognized values fail closed to `off`. |
| `HEAV3NS_TELEMETRY_VAULT_DIR` | Local directory path (non-symlink) | Overrides local diagnostic vault directory (defaults inside `.heav3ns/telemetry/`). |
| `HEAV3NS_TELEMETRY_CONSTRAINED` | `1` / `true` | Activates low-memory bounded storage profile. |

### Chrome CDP Broker & Safety Controls

Browser automation supports an optional local **Persistent CDP Broker** (`heav3ns-micro cdp-broker`, owner-only `0600` Unix Domain Socket + peer UID check) alongside fail-closed lock controls:

| Control / Environment Variable | Accepted Values | Operational Effect |
| :--- | :--- | :--- |
| `heav3ns-micro cdp-broker --connect` | CLI subcommand | Starts local broker and attaches cleanly across sessions. |
| `heav3ns-micro cdp-broker --status \| --lock \| --unlock \| --stop` | CLI subcommands | Inspects status, engages/clears durable `ManualHardLock`, or stops the broker. |
| `HEAV3NS_CDP_BROKER` | `0` / `false` / `off` (default: enabled) | Disables cross-process socket multiplexing and falls back to in-process connection. |
| `HEAV3NS_CDP_HARD_LOCK` | `1` / `true` / `on` | Blocks all CDP dials in-process and routes strictly to native accessibility fallback. |
| `HEAV3NS_CDP_MAX_MANAGED_TABS` | `2`–`24` (default: `8`) | Caps automation-created browser tabs (never closes user-opened tabs). |

### Constrained-Edge Deployment Controls

For low-RAM containers, SBCs, and air-gapped hosts, `HEAV3NS-MICRO` supports three build profiles (`full`, `headless-edge`, and standalone `heav3ns-edge`) plus deterministic runtime profiles (`desktop` / `constrained` / `micro-edge`):

- **Offline Health Probe (`< 0.5 ms`, zero outbound traffic)**: `./target/release/heav3ns-micro --headless-probe --resource-profile constrained`
- **Static Non-Root Container**: `docker build -f packaging/docker/Dockerfile.micro -t heav3ns-edge:micro .`
- **Multi-Tier Binary Matrix**: `node bin/build-edge-matrix.mjs`

---

## 2. Desktop Worker Operations (`--desktop-worker`)

When spawned by the native AppKit client (`native/Sources/Heav3nsCode/RuntimeClient.swift`), `heav3ns-micro` operates under these production contracts:

1. **Protocol Framing (`v: 1`)**: Every outbound message on `stdout` is wrapped in single-line JSON with `"v": 1`.
2. **Diagnostic Stderr Stream**: Diagnostics and trace logs write exclusively to `stderr` to preserve stdout frame integrity.
3. **Session Token Routing**: `--desktop-account <ACCOUNT>` selects the authenticated provider credentials configured by the user.
4. **Multiplexed Async Task Execution**: Turns execute concurrently so control RPCs (`posture.set`, `approval.resolve`, `turn.undo`, `task.stop`, `models.refresh`) remain immediately responsive during streaming.

### Core Desktop RPC Method Groups
- `initialize` / `snapshot`: Capability negotiation and workspace state synchronization.
- `posture.get` / `posture.set` / `posture.step`: 5-stop execution posture controls (`Shift+Tab`).
- `approval.resolve`: Interactive tool permission resolution (`once`, `allow_session`, `deny`).
- `turn.undo` / `receipts.list` / `request.preview`: Non-Git SHA-256 CAS undo, structured receipts, and request byte manifests.
- `models.discover` / `models.refresh`: Frontier model catalog discovery and refresh.
- `files.list` / `files.read` / `files.readBinary` / `changes.read` / `spider.check`: Safe workspace exploration, diffs, and static checks.
- `context.inspect` / `prompt.inspect` / `memory.*`: Token budget inspection and persistent memory management.
- `task.submit` / `task.stop` / `task.lookup` / `checkpoint.*`: Cooperative cancellation, interrupted-submission lookup, and checkpoint restore.

---

## 3. Interactive Slash Commands

| Command | Action | Substrate Primitive Invoked |
| :--- | :--- | :--- |
| `/help` | Print command usage and active configuration | CLI Presenter |
| `/status` | Display token count, memory arena usage, and posture level | `AgentEngine::config_snapshot` |
| `/context` | Display visual 20-cell token budget HUD and tool routing breakdown | `AgentEngine::render_context_hud` |
| `/prompt` | Inspect deterministic static prompt prefix or profile output | `AgentEngine::render_prompt_inspector` |
| `/tools` | Inspect active core tools vs on-demand specialist tools | `AgentEngine::render_tools_status` |
| `/compact` | Perform explicit session memory compaction | `SessionCompactor::compact` |
| `/clear` | Reset active session turns and rewind scratch arena | `ArenaAllocator::rewind_to_checkpoint` |
| `/memory` | Inspect stored semantic memories and key-value facts | `MemoryStore::list_memories` |
| `/vfs` | List currently staged Virtual File System overlays | `SessionVfs::export_staged_overlays` |
| `/commit` | Atomically commit staged VFS overlays to disk | `SessionVfs::commit_staged` |
| `/skills` | Display discovered workspace skill manifests | `SkillsIngestor::discover_manifests` |
| `/rewind` | Roll back the most recent committed file transaction | `TransactionJournal::rollback_last_mutation` |
| `/doctor` | Run runtime diagnostic self-check | Substrate health checker |
| `/resilience` | Display live Equilibrium, Lifecycle, ActionBudget, WAL, DR, & Queue telemetry | `AgentEngine::resilience_overview_json` |

---

## 4. Incident Management & Escalation

| Severity | Incident Type | Governing Playbook | Escalation Path |
| :--- | :--- | :--- | :--- |
| **SEV-1** | Arena OOM or heap exhaustion | [`PB-02`](playbooks/arena-exhaustion-and-oom-triage.md) | Runtime Core Team |
| **SEV-1** | Secret detected in event stream or blocked tool access | [`PB-05`](playbooks/secret-leakage-and-security-interdiction.md) | Security Lead |
| **SEV-2** | Joyzoning architectural violation (`SPI-201..209`) | [`PB-01`](playbooks/architectural-violation-remediation.md) | Architect on-call |
| **SEV-2** | Desktop IPC disconnect or unconfirmed submission | [`PB-06`](playbooks/desktop-ipc-and-unconfirmed-submission-recovery.md) | Desktop Integration Team |
| **SEV-2** | VFS baseline mismatch or commit conflict | [`PB-04`](playbooks/vfs-commit-conflict-and-journal-rollback.md) | Storage Team |
| **SEV-2** | Flight test regression or parser desync | [`PB-03`](playbooks/flight-test-failures-and-parser-desync.md) | Parser Team |
