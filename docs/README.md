<!-- [LAYER: UI] -->
# HEAV3NS-MICRO Documentation — The Sovereign Intelligence Architecture

Public open-source documentation for **HEAV3NS-MICRO** (`v1.1.52` · native `MEOWACC.app` · standalone **`410.1 KB` `heav3ns-edge`**), the Rust runtime of **[`HEAV3NS — The Sovereign Intelligence Architecture`](../doc.md)** (`HEAV3NS-MICRO`, `SPIDER`, `REWIND`, `BROCCOLI`, `SYNTHETIC SWARM`, `COMPUTER USE`, `THE HARNESS`), structured under the **MEOW-JOY** 5-Zone Joyzoning architecture (`PLUMBING`, `DOMAIN`, `INFRASTRUCTURE`, `CORE`, `UI`). Organized using the **Diátaxis + Institutional Memory** architecture ([ADR-0009](adr/0009-diataxis-documentation-and-knowledge-governance.md)).

<p align="center">
  <a href="../doc.md">Sovereign Charter (doc.md)</a> ·
  <a href="GETTING_STARTED.md">Getting Started</a> ·
  <a href="papers/ascendant-intelligence.md">Ascendant Intelligence</a> ·
  <a href="wiki/README.md">Wiki</a> ·
  <a href="adr/README.md">ADRs</a> ·
  <a href="playbooks/README.md">Playbooks</a> ·
  <a href="postmortems/README.md">Postmortems</a> ·
  <a href="kb/README.md">Knowledge Base</a> ·
  <a href="api/README.md">API &amp; CLI</a> ·
  <a href="papers/companion-brief.md">Papers</a> ·
  <a href="../README.md">Repository README</a>
</p>

---

## Table of contents

- [At a glance](#at-a-glance)
- [The Seven Sovereign Pillars](#the-seven-sovereign-pillars)
- [Documentation architecture (Diátaxis + Institutional Memory)](#documentation-architecture-diátaxis--institutional-memory)
- [How HEAV3NS-MICRO differs](#how-heav3ns-micro-differs)
- [Project configuration](#project-configuration)
- [Start here](#start-here)
- [Reading paths by audience](#reading-paths-by-audience)
- [ADRs, Playbooks, Wiki, Postmortems, & Knowledge Base](#adrs-playbooks-wiki-postmortems--knowledge-base)
- [Where to document what](#where-to-document-what)
- [Release & policy](#release--policy)
- [Local development](#local-development)
- [Principles](#principles)

---

## At a glance

![What You Actually Feel — Verified Speed and Safety on Your Own Hardware](visuals/heav3ns_verified_speed_safety_v2.0.0.jpg)

*Reproducible open-source verification figures (`v1.1.52`) across the Rust runtime, standalone `410.1 KB` `heav3ns-edge`, native macOS Swift/AppKit client, and zero-key offline benchmarks.*

| Metric | Value | Source |
| :--- | :--- | :--- |
| Crate version | **1.1.52** (`2021` edition · `full` · `headless-edge` · standalone `heav3ns-edge` **`410.1 KB` / `wasm32`** · headless probe **`< 0.5 ms`**) | [`Cargo.toml`](../Cargo.toml) · [`crates/heav3ns-edge/Cargo.toml`](../crates/heav3ns-edge/Cargo.toml) |
| Sovereign Intelligence Pillars | **7** (`HEAV3NS-MICRO`, `SPIDER`, `REWIND`, `BROCCOLI`, `SYNTHETIC SWARM`, `COMPUTER USE`, `THE HARNESS`) | [`doc.md`](../doc.md) · [`papers/ascendant-intelligence.md`](papers/ascendant-intelligence.md) |
| Canonical architectural zones | **5** (`PLUMBING`, `DOMAIN`, `INFRASTRUCTURE`, `CORE`, `UI`) | [`stability.config.json`](../stability.config.json) |
| Architectural conformance | **`0` files > 800 lines** · **`0` Joyzoning violations** · **`0` production `src/ui/ -> infrastructure` edges** · **`100.0%` Repo Rot Index** | [`docs/PROJECT_MAP.md`](PROJECT_MAP.md) · `node bin/meow-joy.mjs check . --rot --theme zenith` |
| Formal `I<Name>` port traits | **50+** pure DIP port traits across `src/domain/interfaces/` | [`src/domain/interfaces/mod.rs`](../src/domain/interfaces/mod.rs) |
| Built-in agent & MCP tools | **37** native tools · **29** annotated MCP tools | [`src/core/tool_specs.rs`](../src/core/tool_specs.rs) · [`src/ui/mcp_tools.rs`](../src/ui/mcp_tools.rs) |
| Security & confinement perimeter | Kernel-confined filesystem persistence · connect-time SSRF & cloud-IMDS protection · zero-redirect HTTP · macOS Seatbelt sandbox · deterministic secret redaction | [`docs/SECURITY_BEST_PRACTICES.md`](SECURITY_BEST_PRACTICES.md) · [`SECURITY.md`](../SECURITY.md) |
| Durable storage & scheduling | Lazy **16 MiB** `ArenaAllocator` · SHA-256 `WorkspaceSnapshotCas` · CRC32 WAL · 4-heap `BroccoliJobQueue` · two-phase `SessionVfs` | [`docs/PORTABLE_TRINITY.md`](PORTABLE_TRINITY.md) · [`docs/architecture/current.md`](architecture/current.md) |
| Verification suites | **`724`** Rust lib tests · integration & fuzz suites · **`52`** telemetry tests · **`35`** `meow-joy` tests · **`462`** executed native Swift tests · **`0` Clippy warnings** | `node bin/verify.mjs` · `swift test --package-path native` |
| Public Diátaxis catalog | **13** foundational ADRs (`ADR-0001..0013`) · **6** operational playbooks · **5** postmortems · **4** wiki chapters · **3** KB articles · **4** papers | [`docs/DOCS_GUIDE.md`](DOCS_GUIDE.md) |

---

## The Seven Sovereign Pillars

| Pillar | Role | Primary Docs & Papers |
| :--- | :--- | :--- |
| **`HEAV3NS-MICRO`** | Distilled intelligence runtime, KV-cache prefix stability, frontier model catalog, and self-healing tool-call parser | [Whitepaper](papers/whitepaper.md) · [ADR-0003](adr/0003-self-healing-tool-call-parser.md) · [ADR-0012](adr/0012-lean-system-prompt-and-kv-cache-prefix-determinism.md) |
| **`SPIDER`** | Structural perception of UI regions/affordances and static AST dependency graphs | [Ascendant Intelligence](papers/ascendant-intelligence.md) · [ADR-0011](adr/0011-sovereign-intelligence-and-spatial-computer-use.md) |
| **`REWIND`** | Temporal continuity across Arena ($O(1)$), SHA-256 `WorkspaceSnapshotCas` (`/undo` / `/restore`), VFS baselines, TransactionJournal, and display snapshots | [Portable Trinity](PORTABLE_TRINITY.md) · [ADR-0002](adr/0002-arena-allocator-and-o1-tick-rewind.md) · [ADR-0004](adr/0004-two-phase-vfs-staging-and-transaction-journal.md) |
| **`BROCCOLI`** | Durable behavioral knowledge store, confidence calibration, TF-IDF memory, priority job queue, and skill DAG | [Knowledge Handling](kb/knowledge-handling-architecture.md) · [ADR-0011](adr/0011-sovereign-intelligence-and-spatial-computer-use.md) |
| **`SYNTHETIC SWARM`** | Multi-specialist consultation, conflict resolution, and isolated parallel execution lanes | [Ascendant Intelligence](papers/ascendant-intelligence.md) · [Agent Stack](AGENT_STACK.md) · [ADR-0012](adr/0012-lean-system-prompt-and-kv-cache-prefix-determinism.md) |
| **`COMPUTER USE`** | Closed-loop embodied agency, spatial grounding & postcondition verification, native macOS accessibility sight, and instant Human Override | [Ascendant Intelligence](papers/ascendant-intelligence.md) · [Whitepaper](papers/whitepaper.md) · [ADR-0011](adr/0011-sovereign-intelligence-and-spatial-computer-use.md) |
| **`THE HARNESS`** | 5-Zone Joyzoning substrate, 5-stop `ExecutionPosture`, macOS Seatbelt sandbox, `TurnReceipt`, native & MCP tools, multiplexed stdio RPC worker, and AppKit `HEAV3NS-CODE` IDE | [Architecture (Current)](architecture/current.md) · [ADR-0005](adr/0005-dag-wave-scheduler-concurrency.md) · [ADR-0010](adr/0010-native-desktop-integration-and-rpc-protocol.md) · [ADR-0013](adr/0013-shell-command-defenses-and-pipeline-sanitization.md) |

---

## Documentation architecture (Diátaxis + Institutional Memory)

| Quadrant / Pillar | Purpose | Entry Hub |
| :--- | :--- | :--- |
| **1. Tutorials (Learning)** | Hands-on 10-minute onboarding from clone to running flight tests, posture inspection, and REPL turns | [Getting Started](GETTING_STARTED.md) |
| **2. Playbooks (Task / Incident)** | Step-by-step incident triage (`PB-01..06`) & runtime recovery runbooks | [Playbooks Hub](playbooks/README.md) · [Operations Runbook](OPERATIONS.md) |
| **3. Reference (Information)** | Pure `I<Name>` traits, CLI flags, tool specifications, multiplexed RPC methods, and typed error catalogs | [API & CLI Hub](api/README.md) · [Public API](api/public-api.md) |
| **4. Wiki & Papers (Explanation)** | Foundational charter, mental models, Rust memory layout, execution wavefront geometry, and whitepapers | [Engineering Wiki](wiki/README.md) · [Papers Hub](papers/README.md) |
| **5. ADRs (Decision Provenance)** | Foundational MADR records (`ADR-0001..0013`) explaining key open-source architectural decisions | [ADR Registry](adr/README.md) |
| **6. Postmortems (Reliability Memory)** | Blameless SRE postmortems (`PM-001..005`) linking failure modes to code guards & regression tests | [Postmortems Hub](postmortems/README.md) |
| **7. Knowledge Base (Symptom & Heuristic Memory)** | Symptom-to-fix matrix, technical FAQ, & 3-tier runtime knowledge handling | [Knowledge Base Hub](kb/README.md) |

---

## How HEAV3NS-MICRO differs

| Typical agent runtime | HEAV3NS-MICRO (`HEAV3NS` Sovereign Architecture) |
| :--- | :--- |
| Solitary model wrapper with no structural or spatial grounding | **7-Pillar Computational Architecture** (`HEAV3NS-MICRO`, `SPIDER`, `REWIND`, `BROCCOLI`, `SYNTHETIC SWARM`, `COMPUTER USE`, `THE HARNESS`) |
| Blind `(x, y)` UI clicks that hit modals, disabled buttons, or off-screen elements | **Grounded Embodied Agency** with pre-action verification, occlusion detection, automatic pre-scroll, post-action checks, and instant Human Override ([ADR-0011](adr/0011-sovereign-intelligence-and-spatial-computer-use.md)) |
| Schema-mutating "plan modes" that invalidate prompt KV caches every toggle | **5-Stop Runtime Posture Gate (`Ask`, `AcceptEdits`, `Plan`, `AutoReview`, `FullAccess`)** preserving static prefix identity ([ADR-0012](adr/0012-lean-system-prompt-and-kv-cache-prefix-determinism.md)) |
| Unverified filesystem mutations, Git-only diffs, and clobbered edits | **Pure-Rust SHA-256 `WorkspaceSnapshotCas`** (`WouldBlock`-safe `/undo`, non-Git `/diff`), `FileReadTracker` staleness guards, two-phase `SessionVfs`, and `TurnReceipt` verification ([ADR-0004](adr/0004-two-phase-vfs-staging-and-transaction-journal.md)) |
| Sequential or unbounded tool schemas bloating every turn | **37 Native Tools & DAG Wave Scheduler** running read waves in parallel behind fenced write barriers ([ADR-0005](adr/0005-dag-wave-scheduler-concurrency.md)) |
| Unsandboxed shell commands, pipe deadlocks, and `.env` leakage | **Parameterized macOS Seatbelt SBPL (`sandbox-exec`)**, concurrent stdout/stderr pipe drain, SSRF/IMDS protection, and dual-scope credential guards ([ADR-0008](adr/0008-secret-redaction-and-security-policy.md), [ADR-0013](adr/0013-shell-command-defenses-and-pipeline-sanitization.md)) |

```mermaid
flowchart TB
  subgraph docs ["docs/ — Charter, Papers, Wiki, ADRs, Playbooks, Postmortems, KB & API"]
    CHARTER["doc.md (Sovereign Charter) & ROADMAP.md"]
    README["docs/README.md (Central Hub)"]
    PAP["papers/ (Charter, Companion Brief, Philosophy, Whitepaper)"]
    WIKI["wiki/ (Mental Models, Substrate, Wavefront, Metrics)"]
    MEM["adr/ (0001..0013) · playbooks/ (PB-01..06) · postmortems/ (PM-001..005) · kb/"]
    STACK["AGENT_STACK.md & PORTABLE_TRINITY.md"]
    MAP["PROJECT_MAP.md & CODE_TO_DOC_MAP.md"]
    API["api/ (Public API · CLI & Stdio RPC · Errors)"]
  end
  subgraph code ["src/, crates/ & native/ — 5-Zone Sovereign Architecture"]
    DOM["src/domain/ (50+ I* Ports · posture · arena · spatial_mediator · resource_profile)"]
    CORE["src/core/ (engine · wave scheduler · capability_adapter · CUA orchestrator)"]
    INFRA["src/infrastructure/ (confined FS · SSRF HTTP · WAL · job queue · workspace_cas)"]
    PLUMB["src/plumbing/ (parsers · crypto · sync · safety · seatbelt · a11y)"]
    UI["src/ui/, crates/heav3ns-edge & native/ (CLI · stdio · MCP · Native Mac App)"]
  end
  CHARTER --> README
  README --> PAP
  README --> WIKI
  README --> MEM
  README --> STACK
  README --> API
  MAP -.->|1-to-1 lookup| code
```

---

## Project configuration

- **Language & Edition**: Rust 2021 edition (`Cargo.toml`) + Swift 5.9 / AppKit (`native/Package.swift`)
- **Joyzoning Configuration**: [`stability.config.json`](../stability.config.json) enforcing `strict` theme across 5 canonical zones
- **Agent Operating Rules**: [`AGENTS.md`](../AGENTS.md), [`SOUL.md`](../SOUL.md), and [`doc.md`](../doc.md) (plus optional fail-closed `.heav3ns/constitution.json`)
- **Documentation & Exposure Verification**: `node bin/docs-check.mjs` and `node bin/verify-public-surface.mjs`

---

## Start here

1. **Exploring the Sovereign Vision?** Read [`doc.md`](../doc.md), [The Ascendant Computational Intelligence](papers/ascendant-intelligence.md), and [`ROADMAP.md`](../ROADMAP.md).
2. **New to HEAV3NS-MICRO?** Follow the [Getting Started Tutorial](GETTING_STARTED.md).
3. **Facing a runtime incident or CI block?** Jump to the [Playbooks Hub](playbooks/README.md) or look up symptoms in the [Knowledge Base](kb/symptom-diagnosis-matrix.md).
4. **Exploring the architecture?** Read [System Architecture (Current)](architecture/current.md), [Agent Stack](AGENT_STACK.md), and [Substrate Primitives](PORTABLE_TRINITY.md).
5. **Authoring code changes?** Review [Codebase Standards](CODEBASE_STANDARDS.md) and the [Sovereign Constitution](CONSTITUTION.md).

---

## Reading paths by audience

| Audience | Recommended path | Time |
| :--- | :--- | :---: |
| **Coding agent (immediate task)** | [`AGENTS.md`](../AGENTS.md) → [`SOUL.md`](../SOUL.md) → [Symptom Matrix](kb/symptom-diagnosis-matrix.md) → [Playbook PB-01](playbooks/architectural-violation-remediation.md) | ~5 min |
| **New adopter (evaluator)** | [`doc.md`](../doc.md) → [Companion brief](papers/companion-brief.md) → [ADR Registry](adr/README.md) → [Getting Started](GETTING_STARTED.md) | ~10 min |
| **On-call operator / SRE** | [Operations Runbook](OPERATIONS.md) → [Operational Playbooks](playbooks/README.md) → [Blameless Postmortems](postmortems/README.md) | ~15 min |
| **Architect / theorist** | [Ascendant Intelligence](papers/ascendant-intelligence.md) → [Philosophy](papers/philosophy.md) → [Whitepaper](papers/whitepaper.md) | ~30 min |
| **Substrate / runtime integrator** | [Agent stack](AGENT_STACK.md) → [Knowledge-Based Handling](kb/knowledge-handling-architecture.md) → [Substrate Primitives](PORTABLE_TRINITY.md) | ~20 min |
| **Doc / core contributor** | [Maintainer Guide](MAINTAINER.md) → [Docs Guide](DOCS_GUIDE.md) → [Code-to-Doc Map](CODE_TO_DOC_MAP.md) | ~10 min |

---

## ADRs, Playbooks, Wiki, Postmortems, & Knowledge Base

- **[ADRs (`docs/adr/`)](adr/README.md)**: Foundational architectural decisions (`ADR-0001..0013`) recorded in MADR format with verification commands.
- **[Playbooks (`docs/playbooks/`)](playbooks/README.md)**: Core diagnostic runbooks (`PB-01..06`) with triage cards, Mermaid trees, and mitigation steps.
- **[Wiki (`docs/wiki/`)](wiki/README.md)**: Conceptual mental models, execution wave geometry, CAS/Arena memory layouts, and metrics.
- **[Postmortems (`docs/postmortems/`)](postmortems/README.md)**: Blameless retrospectives (`PM-001..005`) tracing failures to code guards, regression tests, and ADRs.
- **[Knowledge Base (`docs/kb/`)](kb/README.md)**: 3-tier knowledge handling, symptom resolution matrix, and technical FAQs.

---

## Where to document what

- **New Public Architectural Decision**: Create an ADR in [`docs/adr/`](adr/README.md) using [`0000-adr-template.md`](adr/0000-adr-template.md).
- **Public Reliability Lesson**: File a postmortem in [`docs/postmortems/`](postmortems/README.md) and link it in [`docs/kb/symptom-diagnosis-matrix.md`](kb/symptom-diagnosis-matrix.md).
- **User / Contributor Troubleshooting Procedure**: Add a playbook in [`docs/playbooks/`](playbooks/README.md).
- **Conceptual Explanation**: Add a chapter in [`docs/wiki/`](wiki/README.md) or paper in [`docs/papers/`](papers/README.md).

---

## Release & policy

- **[Maintainer Guide](MAINTAINER.md)**: CI verification commands, pre-release checklists, and automated guardrail audits.
- **[Release Process](RELEASING.md)**: Semantic versioning, changelog maintenance, and crate release instructions.
- **[CI Integration](CI_INTEGRATION.md)**: Automated GitHub Actions pipelines and local Git hook enforcement.
- **[Security Policy](SECURITY_BEST_PRACTICES.md)**: Vulnerability disclosure, macOS Seatbelt SBPL sandbox policies, transport isolation, and secret redactor guarantees.

---

## Local development

```bash
# 1. Full multi-crate verification suite (Clippy -D warnings, Rust tests, edge 410 KB, wasm32, Doctor, Trust, Docs, Public Surface)
node bin/verify.mjs

# 2. Strict fixed-floor architecture gates & 16-thread composite stress soak
node bin/auto-roll.mjs --strict
node bin/soak-bench.mjs --secs 3 --concurrency 16

# 3. Targeted Rust library & sub-crate test suites
cargo test --lib --quiet
cargo test --manifest-path crates/heav3ns-edge/Cargo.toml --quiet
cargo test --manifest-path crates/heav3ns-telemetry/Cargo.toml --quiet
cargo test --manifest-path crates/meow-joy/Cargo.toml --quiet

# 4. Release benchmarks & synchronous headless probe (< 0.5 ms)
./target/release/heav3ns-micro --headless-probe --resource-profile micro-edge
./target/release/heav3ns-micro resilience-bench --iterations 2000
./target/release/heav3ns-micro queue-bench --iterations 5000

# 5. Native macOS AppKit suite (macOS 14+)
swift test --package-path native

# 6. Portable Joyzoning, Doctor, Docs & Public Exposure guardrails
node bin/meow-joy.mjs check . --rot --theme zenith
node bin/meow-joy.mjs doctor .
node bin/docs-check.mjs
node bin/verify-public-surface.mjs
```

---

## Principles

1. **Sovereignty & Fixed-Floor Architecture**: Clear 5-Zone layer boundaries (`0` violations, `0` production `src/ui/ -> infrastructure` edges, `50+` `I<Name>` DIP ports, `0` files > 800 lines) enforced mechanically via `spec/public-gates.matrix.json` and `bin/auto-roll.mjs --strict`.
2. **Kernel Confinement & Connect-Time Transport Defense**: Non-following workspace/state file operations paired with connect-time SSRF/IMDS protection, zero-redirect HTTP clients, and bounded streaming reads.
3. **Deterministic Memory, Prefix Stability & Reversibility**: Contiguous 16-MiB lazy arena allocation ($O(1)$ rewind), pure-Rust SHA-256 `WorkspaceSnapshotCas` (`WouldBlock`-safe `/undo`), baseline-verified two-phase VFS staging, and KV-cache-stable prompt prefixes.
4. **Grounded Embodied Agency & Honest Verification**: Pre-action spatial grounding, post-action outcome verification, instant Human Override, and structured `TurnReceipt` reporting.
5. **Reproducible Local Proof**: Every test suite, flight scenario, and benchmark runs locally with zero external API keys.
