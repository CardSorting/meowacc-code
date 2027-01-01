<!-- [LAYER: UI] -->
# Command-Line & Stdio Interface Reference

<p align="center">
  <a href="README.md">API Hub</a> ·
  <a href="public-api.md">Public API</a> ·
  <a href="errors.md">Errors</a> ·
  <a href="../OPERATIONS.md">Operations</a> ·
  <a href="../architecture/current.md">Architecture</a>
</p>

Complete normative reference for command-line arguments, environment variables, slash commands, and the bidirectional Stdio JSON-RPC protocol (`v: 1`) powering the CLI and AppKit native desktop client (`native/`).

---

## 1. CLI Usage & Flags

```text
USAGE:
  heav3ns-micro [OPTIONS] [PROMPT]
```

### Execution Modes & Subcommands

| Flag / Subcommand | Long Flag / Form | Description |
| :--- | :--- | :--- |
| *(none)* | *(default)* | Starts an interactive pair-programming REPL session in the terminal. |
| `context` | `context [--json]` | Displays the visual Context & Prompt Inspector HUD (or JSON telemetry). |
| `preview-request` | `preview-request [--json]` | Emits the outbound `RequestManifest` (`heav3ns.request_manifest/v1`) byte breakdown & KV-cache pin status without calling a provider. |
| `providers` | `providers [--json]` | Audits all 65+ sovereign provider routes, wire dialects, and active credential slots. |
| `models` | `models [--refresh]` | Lists or force-refreshes the live auto-updating model pricing & context-window catalog (`~/.heav3ns/pricing_catalog.json`). |
| `receipts` | `receipts [--last] [--json]` | Lists auditable `TurnReceipt` (`heav3ns.receipt/v1`) records from `.heav3ns/receipts.jsonl` including `orchestration` stage-timing (`llmRounds`, `llmWaitMs`, `toolExecMs`, `casMs`, `parallelToolRounds`, `coalescedReads`, `retries`). |
| `tools` | `tools` | Displays built-in tools across core and deferred specialist groups. |
| `resilience-bench` | `resilience-bench [--iterations N]` | Runs the live release resilience benchmark across `EquilibriumController`, `StripedSessionBus`, `ActionSequenceGuard`, `ActionBudgetGuard`, `DecisionLivenessGuard`, `ObservabilityHub`, and IEEE CRC32 Group-Commit WAL. |
| `queue-bench` | `queue-bench [--iterations N] [--disk]` | Runs the 4-heap `BroccoliJobQueue` throughput, latency (`p50/p95/p99`), priority, and fencing benchmark in `in-memory` or `--disk` durability mode. |
| *(none)* | `--headless-probe [--resource-profile <P>]` | Runs a sub-millisecond synchronous offline health probe (`preTokioSync: true`) reporting `RuntimeCapabilitiesManifest`, active `ResourceBudgetLimits`, and runtime self-checks. |
| `heav3ns-edge` | `heav3ns-edge [--headless-probe \| --bench --iterations N \| --stdio \| --tcp ADDR \| --unix PATH]` | Companion **`410.1 KB`** `#![forbid(unsafe_code)]` micro-edge daemon interoperable byte-for-byte over `JSONL` and `HCTL` v1 with slowloris socket timeouts. |
| `bin/verify.mjs` | `node bin/verify.mjs` / `node bin/auto-roll.mjs --strict` / `node bin/soak-bench.mjs` / `node bin/meow-joy.mjs` | Portable workspace verification harness: multi-crate Clippy & test gauntlet, fixed-floor architecture gates, 16-thread stress soak, and portable `MEOW-JOY` CLI bridge. |
| `config` | `config show \| config set <K> <V>` | Displays redacted `~/.heav3ns/config.json` or updates `provider`, `model`, `endpoint`, `key`, `key.<provider>`, `endpoint.<provider>`, `reasoning`, `wire`, `profile`, or `fallbacks` (transparently resolves `"keychain:<slot>"` sentinels). |
| `doctor` | `doctor` | Runs non-mutating diagnostic audit across API keys, ChatGPT OAuth accounts, Joyzoning opt-in status, local AI gateways, and runtime SLA. |
| `init` | `init` | Interactive credential and provider onboarding wizard. |
| `demo` | `demo` | Runs offline guided tour and substrate self-test. |
| `version` | `-v` / `--version` | Prints the active `heav3ns-micro` runtime version (`v1.1.52`). |
| `-p` | `--prompt <TEXT>` | Executes a single agent turn with the given prompt and exits (`0` on success, `1` on failure, `130` on `SIGINT` cancellation). |
| *(none)* | `--flight` / `--benchmark-flight` | Runs the 5-scenario Agent Flight benchmark suite (`FT-01..FT-05`). |
| *(none)* | `--bench` | Runs substrate micro-benchmarks along with the flight suite. |
| *(none)* | `--smoke` | Executes deterministic runtime self-checks and smoke verification. |
| *(none)* | `--stdio` | Runs the headless newline-delimited JSON-RPC worker protocol over stdin/stdout. |

### Configuration Options

| Flag | Parameter | Default | Description |
| :--- | :--- | :--- | :--- |
| `-m` | `--model <NAME>` | `gpt-6-luna` | Target LLM model name passed to provider requests. |
| *(none)* | `--provider <NAME>` | `openai` | Any of 65+ providers (`openai`, `openai-codex`, `anthropic`, `gemini`, `deepseek`, `xai`, `openrouter`, `ollama`, etc.). |
| *(none)* | `--reasoning <LEVEL>` | *(provider default)* | Reasoning effort dial (`low`, `medium`, `high`, `xhigh`, `off`). |
| *(none)* | `--wire <DIALECT>` | *(auto)* | Explicit wire override (`chat_completions`, `openai_responses`, `anthropic_messages`, `google_gemini`). |
| *(none)* | `--profile <ID>` | `joyzoning-architect` | Agent profile (`joyzoning-architect`, `strict-ci`, `fast-patch`, `research-readonly`, or validated workspace custom profile). |
| *(none)* | `--endpoint <URL>` | *(official default)* | Custom API endpoint URL for self-hosted or proxy models. |
| *(none)* | `--cwd <DIR>` | `.` | Sets the active workspace root directory. |
| *(none)* | `--last` | `false` | Limits `receipts` output to the latest turn receipt (combinable with `--json`). |
| *(none)* | `--json` | `false` | Emits machine-readable JSON output for `context`, `preview-request`, `providers`, `receipts`, `flight`, and `bench`. |
| *(none)* | `--desktop-worker` | `false` | Enables full desktop IDE RPC dispatch mode for `native/`. |
| *(none)* | `--desktop-account <ACC>` | *(none)* | Configures specific authenticated account context for desktop worker. |
| *(none)* | `--format <FMT>` | `text` | Flight output format: `text` or `json`. |
| `-o` | `--output <PATH>` | *(none)* | Writes the JSON flight benchmark report to a file. |
| *(none)* | `--resource-profile <PROFILE>` | Selects deterministic memory, slab, WAL, and frame budgets: `desktop` (`512 MiB` / `16 MiB` arena), `constrained` (`128 MiB` / `1 MiB` arena), or `micro-edge` (`48 MiB` / `256 KiB` arena). |
| *(none)* | `--local-only` / `--air-gap` | `false` | Locks all 6 outbound HTTP modules (`http_provider`, `pricing_updater`, `telemetry_shipper`, `codex_oauth_http`, `meowacc_auth`, `meowacc_chess`) strictly to loopback endpoints. |
| `-h` | `--help` | *(none)* | Displays usage instructions and exits. |

---

## 2. Environment Variables

| Variable | Description | Default |
| :--- | :--- | :--- |
| `OPENAI_API_KEY` | Authentication bearer token for OpenAI provider calls. | *(none)* |
| `ANTHROPIC_API_KEY` | Authentication token for Anthropic Claude provider calls. | *(none)* |
| `GEMINI_API_KEY` | Authentication token for Google Gemini provider calls. | *(none)* |
| `DEEPSEEK_API_KEY` | Authentication token for DeepSeek provider calls. | *(none)* |
| `OPENROUTER_API_KEY` | Authentication token for OpenRouter provider calls. | *(none)* |
| `XAI_API_KEY` | Authentication token for xAI Grok provider calls. | *(none)* |
| `GROQ_API_KEY` | Authentication token for Groq provider calls. | *(none)* |
| `HEAV3NS_PRICING_TTL_SECS` | TTL duration in seconds for `~/.heav3ns/pricing_catalog.json` cache before auto-refreshing. | `43200` (12h) |
| `HEAV3NS_OFFLINE_PRICING` | Set to `1` to disable all background network fetches to OpenRouter `/models`. | *(none)* |
| `HEAV3NS_MODEL_CATALOG_URL` | Custom endpoint URL override for fetching remote model metadata. | `https://openrouter.ai/api/v1/models` |
| `HEAV3NS_ARENA_CAPACITY_BYTES` | Override default lazy arena capacity cap in bytes (`16 MiB` Desktop / `1 MiB` Constrained / `256 KiB` MicroEdge). | Profile default |
| `HEAV3NS_RESOURCE_PROFILE` | Selects `desktop`, `constrained`, or `micro-edge` resource profile (also forwarded by macOS `EngineManager.swift` as `--resource-profile`). | Feature default |
| `HEAV3NS_AUTHORITY` | Override execution authority (`ReadOnly`, `WorkspaceWrite`, etc.). | `WorkspaceWrite` |

---

## 3. Interactive Slash Commands (REPL Mode)

When running in interactive REPL mode, commands starting with `/` execute deterministic control routines without LLM inference:

| Command | Arguments | Description |
| :--- | :--- | :--- |
| `/help` | *(none)* | Displays available commands and runtime shortcuts. |
| `/stats` | *(none)* | Prints current session state, transcript length, context budget, and arena memory usage. |
| `/context` | `[json]` | Displays the visual 20-cell token bar HUD, KV-cache prefix fingerprint, and tool routing. |
| `/prompt` | `[prefix\|compact\|specialist\|side\|json]` | Inspects deterministic static prompt prefix, full prompt, or profile outputs. |
| `/tools` | *(none)* | Displays active core vs. on-demand specialist tools, unlocked tools, and token savings. |
| `/compact` | *(none)* | Triggers deterministic rolling transcript compaction. |
| `/clear` | *(none)* | Clears active conversation, resets arena to offset 0, and rotates `prompt_cache_key`. |
| `/memory` | `[QUERY]` | Lists or searches entries in the persistent `MemoryStore`. |
| `/vfs` | *(none)* | Inspects staged virtual file system modifications. |
| `/commit` / `/discard` | *(none)* | Atomically commits or discards staged VFS edits. |
| `/resilience` | *(none)* | Displays live `EquilibriumController`, `RuntimeLifecycleGate`, `ActionBudgetGuard`, CRC32 WAL, `SovereignDrManager`, `StripedSessionBus`, and `BroccoliJobQueue` telemetry. |
| `/skills` | *(none)* | Lists available workspace skills and the Skill Tree DAG. |
| `/rewind` | `[snap-N\|N]` | Performs $O(1)$ session + CAS workspace rewind to snapshot `#N` (pruning post-rewind receipts) or truncates last `N` messages. |
| `/doctor` | *(none)* | Audits Computer Use SLA, CAS snapshot count, prefix pin status, and Skill DAG integrity. |
| `/computer` | `[ACTION]` | Captures or inspects Set-of-Marks Virtual Display state (`capture`, `observe`, `interpret`, `patterns`, `consult`, `orchestrate`). |
| `/browser` | `[URL]` | Navigates or snapshots the zero-trust Set-of-Marks DOM tree. |
| `/vision` | `[PATH]` | Inspects image metadata or generates synthetic test SVG assets. |
| `/forge` | `<PROMPT>` | Synthesizes a new custom skill into the Skill Tree DAG. |
| `/soul` | *(none)* | Inspects active `SoulProfile` axioms and competency scores. |
| `/mode` / `/posture` | `[ask\|accept-edits\|plan\|auto-review\|full-access\|next]` | Inspects or steps the 5-stop `ExecutionPosture` dial without mutating KV-cached tool schemas. |
| `/profile` / `/profiles` | `[ID\|list]` | Inspects or switches active Agent Profile and Joyzoning CI gate policy. |
| `/ci` / `/joy` | *(none)* | Runs the active profile's HEAV3NS-JOY CI gate on demand. |
| `/provider` / `/providers` | `[ID\|list]` | Inspects or switches across 65+ sovereign providers and wire dialects. |
| `/reasoning` / `/effort` | `[low\|medium\|high\|xhigh\|off]` | Inspects or updates reasoning effort level. |
| `/undo` | `[--force]` | Undoes the last turn's file edits via `WorkspaceSnapshotCas` (`WouldBlock`-protected against post-turn manual edits) and persists updated `receipts.jsonl`. |
| `/restore` | `[SNAPSHOT_ID]` | Lists CAS snapshots or restores workspace files from a content-addressed CAS snapshot. |
| `/diff` | *(none)* | Renders positional LCS unified diffs across staged VFS, latest CAS turn, or session journal. |
| `/receipts` | `[last] [json]` | Displays recent or latest `TurnReceipt` (`heav3ns.receipt/v1`) summaries or JSON, honest billing, and claim ceilings. |
| `/preview-request` | `[json]` | Inspects exact canonical outbound wire byte breakdown (`heav3ns.request_manifest/v1`). |
| `/model` | `[NAME\|auto]` | Switches model (declaring an authorized KV-cache repin) or probes local Ollama via `/model auto`. |
| `/legion` / `/swarm` | `[TASK]` | Classifies task into a 7-specialist topological swarm formation. |

---

## 4. Stdio JSON-RPC Protocol Specification (`v: 1`)

When spawned with `--stdio` (and optionally `--desktop-worker`), `heav3ns-micro` acts as a deterministic JSON-RPC 2.0 host communicating over standard I/O. 

### Protocol Invariants
1. **Single-Line Framing**: Every message is serialized as a single JSON object terminated by `\n`.
2. **Version Tagging**: Every outbound frame emitted by `heav3ns-micro` includes `"v": 1` as verified by `ControlFrameReader.swift`.
3. **Stderr Isolation**: Diagnostic logs, traces, and panics are routed exclusively to `stderr` to prevent frame desynchronization on `stdout`.

### Startup & Connection Handshake

Immediately upon launching, the worker outputs a ready frame:
```json
{"v": 1, "type": "ready", "runtime": "heav3ns-micro", "version": "1.1.0", "timestamp": 1765400000000}
```

The host client then performs a `hello` handshake (or `initialize` alias) to negotiate capabilities and active runtime state:

#### Request (`hello`)
```json
{
  "v": 1,
  "kind": "request",
  "id": "hello-1",
  "method": "hello",
  "params": {
    "client": "heav3ns-cli",
    "version": "1.1.0"
  }
}
```

#### Response (`initialize`)
```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "result": {
    "protocolVersion": "1.0",
    "capabilities": [
      "conversations",
      "spider-check-v1",
      "runtime-state-v1",
      "task-continuation-v1",
      "project-repair-v1",
      "checkpoints-v1",
      "prompt-inspect-v1",
      "run-details",
      "queue-edit",
      "queue-remove"
    ],
    "workspace": "ws-1731099600",
    "session": "session-default"
  }
}
```

---

## 5. Desktop RPC Method Catalog

### Context & Prompt Telemetry (`context.inspect` & `prompt.inspect`)
Inspects active token budgets, KV-cache prefix fingerprint, dynamic workspace facts, and tool routing breakdowns.
- **Request**: `{"jsonrpc": "2.0", "id": 2, "method": "context.inspect", "params": {}}`
- **Result**: `{"profile": "standard", "modelName": "gpt-5.6-terra", "modelFamily": "openai_reasoning", "cachePrefixHash": "c88ab3c9", "activeTools": 15, "totalTools": 29, "governanceSources": ["SOUL.md"]}`
- **Request**: `{"jsonrpc": "2.0", "id": 3, "method": "prompt.inspect", "params": {"view": "prefix"}}`
- **Result**: `{"view": "prefix", "content": "..."}`

### Snapshot & Synchronization (`snapshot`)
Requests complete snapshot of workspace state, active runs, and transcript history.
- **Request**: `{"jsonrpc": "2.0", "id": 2, "method": "snapshot", "params": {}}`
- **Result**:
  ```json
  {
    "workspace": "ws-1731099600",
    "session": "session-default",
    "runtime": "heav3ns-micro-0.1.0",
    "seq": 4,
    "runs": [
      {
        "id": "run-001",
        "state": "completed",
        "text": "Refactor memory store",
        "createdAt": 1731099600000,
        "activities": []
      }
    ]
  }
  ```

### File Operations (`files.*`)
- **`files.list`**: Returns recursive directory structure with file sizes and modification timestamps.
- **`files.read`**: Reads UTF-8 source code with pagination parameters (`offset`, `limit`).
- **`files.readBinary`**: Reads binary documents (PDF, PNG, CSV) returning Base64 chunks:
  ```json
  {
    "path": "docs/architecture.pdf",
    "encoding": "base64",
    "chunkIndex": 0,
    "totalChunks": 1,
    "data": "JVBERi0xLjQKJeLjz9MKMSAwIG9ia..."
  }
  ```

### Git & Working Tree Diffs (`changes.read`)
Returns unified diff representations of file modifications:
- **Params**: `{"path": "src/core/engine.rs", "staged": false}`
- **Result**: `{"path": "src/core/engine.rs", "diff": "--- a/src/core/engine.rs\n+++ b/src/core/engine.rs\n@@ -10,3 +10,4 @@\n..."}`

### Spider Static Checks (`spider.check`)
Runs local static syntax checks, import resolution, and circular dependency checks:
- **Params**: `{"scope": "all"}`
- **Result**:
  ```json
  {
    "status": "passed",
    "entropyScore": 0.0031,
    "findings": [],
    "files": ["src/lib.rs", "src/core/engine.rs"]
  }
  ```

### Long-Term Memory Store (`memory.*`)
- **`memory.list`**: Returns all persistent key-value facts for the workspace.
- **`memory.save`**: Upserts a key-value memory entry with timestamp.
- **`memory.remove`**: Deletes a memory entry by key.

### Task Execution & Lifecycle (`task.*`)
- **`task.submit`**: Submits a prompt for autonomous agent execution.
- **`task.stop`**: Initiates immediate, safe cooperative cancellation of active work.
- **`task.lookup`**: Queries unconfirmed submission status by UUID to safely prevent replays.

### Swarm Orchestration (`swarm.*`)
- **`swarm.plan`**: Generates a dependency-ordered multi-specialist formation graph.
- **`swarm.next`**: Claims the next actionable specialist assignment.
- **`swarm.report`**: Submits specialist completion evidence and marks downstream tasks ready.

### Live-Service Resilience, DR & Vault Control Plane (`30` RPCs — Class A Operator Priority)
All incoming extended RPCs pass through live `check_rpc_admission` (`EquilibriumController` + `RuntimeLifecycleGate`). Class-A operator methods (`budget.*`, `vault.*`, `dr.*`, `journal.*`, `egress.*`, `guard.*`, `lifecycle.*`, `equilibrium.*`, `liveness.*`, `resilience.*`, `shutdown`) bypass `Draining`/`Maintenance` (`-32054`) and `Saturated` shedding (`-32053`):
- **Overview & Load Shedding**: `resilience.overview`, `equilibrium.status`, `equilibrium.reset`, `liveness.status`, `liveness.reset`, `bus.stats`, `egress.status`.
- **Operational Lifecycle**: `lifecycle.status`, `lifecycle.transition` (triple-sink strict flush-before-mark across `action_journal` + `job_queue` + `meow_joy` WAL).
- **Observability & Sequence Guard**: `obs.summary`, `obs.recent`, `obs.clear`, `guard.stats`, `guard.validate`, `guard.reset`.
- **Action Budget Circuit Breaker & CRC32 WAL**: `budget.status`, `budget.check`, `budget.recordTx`, `budget.trip`, `budget.reset`, `journal.audit`, `journal.flush`, `journal.recovery`, `journal.replay`.
- **Disaster Recovery & Containment**: `dr.snapshot`, `dr.list`, `dr.scrub`, `dr.recover`, `dr.posture`, `dr.containment`.
- **OS Keychain Secret Vault (`PC-04`)**: `vault.status`, `vault.set` (zero secret echo), `vault.delete`, `vault.migrate_config` (atomically migrates plaintext `~/.heav3ns/config.json` keys to `"keychain:<provider>"`).

### Durable 4-Heap `BroccoliJobQueue` Control Plane (`27` `queue.*` RPCs)
Backed by O(1) coalescing `GLXB` v3 `.jsonb` deltas (`QueueDiskStore` with `O_EXCL` + symlink refusal + live DR raw-JSON containment fallback) and also accessible via deferred tool #35 `queue_control`:
- **Queue & Job Lifecycle**: `queue.overview` / `queue.status`, `queue.create`, `queue.add`, `queue.addBulk`, `queue.claim`, `queue.claimFair`, `queue.heartbeat`, `queue.complete`, `queue.completeBatch`, `queue.fail`, `queue.failBatch`, `queue.recoverExpired`, `queue.promoteDue`, `queue.pause`, `queue.resume`, `queue.retry`, `queue.retryFailed`, `queue.cancel`, `queue.delete`, `queue.prune`, `queue.getJob`, `queue.listJobs`.
- **Fenced Distributed Resource Locks & Self-Healing**: `queue.acquireLock`, `queue.heartbeatLock`, `queue.releaseLock`, `queue.listLocks`, `queue.audit` (`audit_and_heal()`).

### Multi-Agent Coordination, Overlay & Studio Projects Control Plane
- **Bot Roster, Chat & Task Queues (`src/ui/rpc_bots.rs`, `src/ui/rpc_orchestration.rs`)**: `bots.list`, `bots.create`, `bots.delete`, `bots.chat`, `bots.thread`, `bots.enqueueJob`, `kanban.snapshot`, `kanban.move`, `blackboard.snapshot`, `blackboard.post`, `orchestration.snapshot`, `orchestration.reconcile`, `orchestration.sweepZombies`, `orchestration.streamIntegrity`, `orchestration.replayStream`.
- **Firewall & Sandbox Governance (`src/ui/rpc_firewall.rs`, `src/ui/rpc_sandbox.rs`, `src/ui/rpc_keychain.rs`)**: `firewall.status`, `firewall.approveBypass`, `firewall.denyBypass`, `firewall.unfreezeBot`, `sandbox.status`, `keychain.*`.
- **Desktop Overlay & Live Steering (`src/ui/rpc_overlay.rs`, `src/ui/rpc_dispatch.rs`)**: `overlay.attachHost`, `overlay.detachHost`, `overlay.state`, `overlay.humanOverride`, `overlay.speedTier`, `desktop.capabilities`, `task.steer`, `cua.context`, `cua.reconcile`, `cua.finalize`.
- **Direct Chat & Contained Projects (`src/ui/rpc_direct_chat.rs`, `src/ui/rpc_projects.rs`)**: `direct.list`, `direct.create`, `direct.thread`, `direct.chat`, `direct.rename`, `direct.archive`, `projects.list`, `projects.create`, `projects.thread`, `projects.chat`, `projects.rename`, `projects.launch`, `projects.abort`, `projects.archive`, `projects.setWorkspace`, `projects.bridge`, `projects.reconcile`, `projects.sweep`.
