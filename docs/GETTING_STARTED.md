<!-- [LAYER: UI] -->
# Getting Started with HEAV3NS-MICRO

<p align="center">
  <a href="README.md">Docs Hub</a> ·
  <a href="AGENT_STACK.md">Agent Stack</a> ·
  <a href="OPERATIONS.md">Operations</a> ·
  <a href="api/cli.md">CLI Reference</a> ·
  <a href="../README.md">Repository README</a> ·
  <a href="../native/PRODUCT.md">Native Product Spec</a>
</p>

Get up and running with **HEAV3NS-MICRO** in under 10 minutes. This tutorial guides you from compiling the Rust binary to running the 5-scenario Agent Flight suite, launching the AppKit native desktop client, and executing interactive turns.

---

## Prerequisites

- **Rust toolchain**: `rustc` and `cargo` (Rust `1.75` or newer, 2021 edition)
- **Apple Swift toolchain**: Swift `5.9` or newer with macOS 14+ SDK (optional, for `native/`)
- **Node.js**: `node` (v18 or newer, for running portable verification scripts)
- **Git**: For version control and workspace tracking

---

## 1. Clone & Build

Clone the repository and build the release binary:

```bash
git clone https://github.com/CardSorting/HEAV3NS-MICRO.git
cd HEAV3NS-MICRO

# Build the Rust substrate binary
cargo build --release
```

The resulting binary will be placed at `./target/release/heav3ns-micro`.

---

## 2. Run the Verification Smoke Test

Ensure your environment and substrate primitives are operating cleanly:

```bash
cargo test --lib --quiet
./target/release/heav3ns-micro --headless-probe --resource-profile micro-edge
cargo run -- --smoke
```

Expected host library test summary (`v1.1.52`):
```text
test result: ok. 724 passed; 0 failed; 5 ignored; 0 measured; 0 filtered out
```

---

## 3. Run the Agent Flight Test Suite

Verify end-to-end agent capabilities against the deterministic offline provider (zero API keys required):

```bash
cargo run -- --flight
```

The flight test exercises:
1. **FT-01**: Multi-step file discovery and AST inspection
2. **FT-02**: Staged VFS overlay modification and atomic commit
3. **FT-03**: Self-healing streaming JSON repair and deduplication
4. **FT-04**: Concurrent tool wave scheduling and read/write barriers
5. **FT-05**: Credential redaction and sensitive path interdiction

All 19 assertion points across the 5 scenarios must report `PASS (100%)`.

---

## 4. Run the Native macOS AppKit Test Suite

Verify the native desktop application and its bidirectional JSON-RPC integration (macOS 14+):

```bash
swift test --package-path native
```

Expected output:
```text
Test Suite 'All tests' passed at ...
	 Executed 462 tests, with 6 tests skipped and 0 failures (0 unexpected)
```

---

## 5. Run an Interactive Agent Session

Launch an interactive prompt session:

```bash
cargo run -- -p "Inspect the src/domain directory and list all public traits"
```

Or start the interactive REPL:

```bash
cargo run
```

Inside the REPL, explore the built-in slash commands:
- `/help`: Show command documentation
- `/mode` or `/posture`: Cycle through the 5 execution postures (`Ask -> AcceptEdits -> Plan -> AutoReview -> FullAccess`)
- `/preview-request`: Inspect exact canonical byte sum and outbound request manifest
- `/receipts`: Inspect auditable verification receipts (`heav3ns.receipt/v1`) from recent turns
- `/models`: View live frontier model catalog and pricing (`cargo run -- models --refresh`)
- `/status`: Display session token count, arena memory usage, and authority level
- `/context`: Visual 20-cell token budget HUD and tool routing breakdown
- `/prompt`: Inspect deterministic KV-cached static prefix or profile outputs
- `/tools`: Display active core vs. on-demand specialist tools and token savings
- `/vfs`: List staged virtual file system overlays
- `/undo`: Safe, non-Git post-turn undo backed by pure-Rust SHA-256 CAS
- `/diff`: Renders non-destructive diff against pre-turn CAS snapshot
- `/commit`: Commit staged VFS overlays to disk
- `/rewind`: Roll back the last recorded file transaction
- `/compact`: Trigger explicit session memory compaction
- `/doctor`: Perform runtime self-check, prompt hygiene, and diagnostic inspection

---

## 6. Verify Architectural Sovereignty & Fixed-Floor Gates

Run the portable workspace verification and Joyzoning compliance gates from the repository root:

```bash
# Full multi-crate verification gauntlet
node bin/verify.mjs

# Strict fixed-floor architecture gates
node bin/auto-roll.mjs --strict

# Portable Joyzoning, Doctor, Docs & Public Surface audits
node bin/meow-joy.mjs check . --rot --theme zenith
node bin/meow-joy.mjs doctor .
node bin/docs-check.mjs
node bin/verify-public-surface.mjs
```

---

## Next Steps

- Explore the [Architecture Current Spec](architecture/current.md) to understand dual-layer topology.
- Read [Security Best Practices](SECURITY_BEST_PRACTICES.md) for confinement, sandboxing, and transport guarantees.
- Read [ADR-0010](adr/0010-native-desktop-integration-and-rpc-protocol.md) for desktop JSON-RPC integration details.
- Review [Operational Playbooks](playbooks/README.md) for incident runbooks and triage procedures.
