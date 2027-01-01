<!-- [LAYER: UI] -->
# Documentation Guide

<p align="center">
  <a href="README.md">Docs Hub</a> ·
  <a href="adr/README.md">ADRs</a> ·
  <a href="playbooks/README.md">Playbooks</a> ·
  <a href="wiki/README.md">Wiki</a> ·
  <a href="postmortems/README.md">Postmortems</a> ·
  <a href="kb/README.md">Knowledge Base</a> ·
  <a href="MAINTAINER.md">Maintainer Guide</a>
</p>

Complete map of the **HEAV3NS-MICRO** public documentation system, combining the **Diátaxis framework** (Tutorials, How-To Playbooks, Reference, Explanation/Wiki) with **Institutional Engineering Memory** (MADR Architecture Decision Records, Blameless Postmortems, and a 3-Tier Knowledge Base), verified continuously by `npm run docs:check` ([ADR-0009](adr/0009-diataxis-documentation-and-knowledge-governance.md)).

---

## Principles

1. **1-to-1 with Public Capabilities** — Architecture, ADR, Playbook, Postmortem, Wiki, KB, and API pages reflect live public interfaces across `src/`, `crates/`, `bin/`, and `native/`.
2. **Every Markdown File Is Joyzoned** — Every `.md` file begins with a valid `<!-- [LAYER: <ZONE>] -->` header tag within the first 10 KB and passes `node bin/meow-joy.mjs check . --rot --theme zenith`.
3. **Diátaxis + Institutional Memory Separation** — High-level architecture, foundational ADRs, troubleshooting playbooks, engineering wiki, postmortems, knowledge base, papers, and CLI/API references live in `docs/`.
4. **Automated Link, Taxonomy & Exposure Verification** — `node bin/docs-check.mjs`, `node bin/meow-joy.mjs docs-check .`, and `node bin/verify-public-surface.mjs` verify required docs, hub indexes, mandatory sections, relative links, and zero internal leaks.

---

## Documentation Map

### 1. Navigation & Governance (`docs/`)

| Doc | Purpose |
| :--- | :--- |
| [README.md](README.md) | Central documentation hub, Diátaxis map, audience reading paths, and Mermaid diagram |
| [DOCS_GUIDE.md](DOCS_GUIDE.md) | Documentation principles and complete directory index |
| [AGENT_STACK.md](AGENT_STACK.md) | Sovereign pillars, architectural surfaces, and native tool inventory |
| [PORTABLE_TRINITY.md](PORTABLE_TRINITY.md) | Core runtime primitives: Arena Allocator, Staged VFS Store, and Wave Scheduler |
| [PROJECT_MAP.md](PROJECT_MAP.md) | 5-Zone directory and subsystem map of the repository |
| [CODE_TO_DOC_MAP.md](CODE_TO_DOC_MAP.md) | Source area to documentation page lookup table |
| [CONSTITUTION.md](CONSTITUTION.md) | Immutable laws of the HEAV3NS-MICRO substrate |
| [CODEBASE_STANDARDS.md](CODEBASE_STANDARDS.md) | Repository layout, zone discipline, and coding rules |
| [MAINTAINER.md](MAINTAINER.md) | Update checklist and automated verification guardrails |
| [GETTING_STARTED.md](GETTING_STARTED.md) | 10-minute tutorial: build, flight tests, native tests, and interactive turns |
| [GLOSSARY.md](GLOSSARY.md) | Definitions of core framework terms and runtime primitives |
| [CI_INTEGRATION.md](CI_INTEGRATION.md) | GitHub Actions, Git hooks, and pre-commit verification |
| [PROPAGATION.md](PROPAGATION.md) | Adoption guide, embedding patterns, and integration recipes |
| [OPERATIONS.md](OPERATIONS.md) | Operator runbook: CLI modes, stdio protocol, slash commands, and escalation |
| [SECURITY_BEST_PRACTICES.md](SECURITY_BEST_PRACTICES.md) | Security model, sandboxing, confinement, SSRF defense, and secret redaction |
| [RELEASING.md](RELEASING.md) | Versioning rules, changelog hygiene, and release procedure |

### 2. Foundational Architecture Decision Records (`docs/adr/`)

| Doc | Purpose |
| :--- | :--- |
| [adr/README.md](adr/README.md) | ADR index, decision dependency graph, and MADR lifecycle rules |
| [adr/0000-adr-template.md](adr/0000-adr-template.md) | Canonical MADR template with mandatory `## Verification` section |
| [adr/0001-five-canonical-zones-and-geographic-alignment.md](adr/0001-five-canonical-zones-and-geographic-alignment.md) | 5 Canonical Zones & Principle of Geographic Alignment (PGA) |
| [adr/0002-arena-allocator-and-o1-tick-rewind.md](adr/0002-arena-allocator-and-o1-tick-rewind.md) | Contiguous memory arena slab and $O(1)$ tick unwinding |
| [adr/0003-self-healing-tool-call-parser.md](adr/0003-self-healing-tool-call-parser.md) | Resilient streaming JSON repair and deduplication engine |
| [adr/0004-two-phase-vfs-staging-and-transaction-journal.md](adr/0004-two-phase-vfs-staging-and-transaction-journal.md) | Disk baseline verification and atomic rollback journaling |
| [adr/0005-dag-wave-scheduler-concurrency.md](adr/0005-dag-wave-scheduler-concurrency.md) | Topological wave scheduling for concurrent read/write tool execution |
| [adr/0006-stdio-jsonl-and-flight-test-harness.md](adr/0006-stdio-jsonl-and-flight-test-harness.md) | Headless stdio JSONL worker protocol and 5-scenario Agent Flight suite |
| [adr/0007-contractual-sovereignty-and-i-interfaces.md](adr/0007-contractual-sovereignty-and-i-interfaces.md) | Formal `I<Name>` Rust traits decoupling core orchestration from infrastructure |
| [adr/0008-secret-redaction-and-security-policy.md](adr/0008-secret-redaction-and-security-policy.md) | Deterministic secret redaction and sensitive path interdiction |
| [adr/0009-diataxis-documentation-and-knowledge-governance.md](adr/0009-diataxis-documentation-and-knowledge-governance.md) | Diátaxis + Institutional Memory Documentation Architecture & Automated Guardrails |
| [adr/0010-native-desktop-integration-and-rpc-protocol.md](adr/0010-native-desktop-integration-and-rpc-protocol.md) | Native Desktop AppKit Integration and Stdio JSON-RPC Protocol |
| [adr/0011-sovereign-intelligence-and-spatial-computer-use.md](adr/0011-sovereign-intelligence-and-spatial-computer-use.md) | Sovereign Intelligence Architecture, Spatial Action Mediation & Closed-Loop Computer Use |
| [adr/0012-lean-system-prompt-and-kv-cache-prefix-determinism.md](adr/0012-lean-system-prompt-and-kv-cache-prefix-determinism.md) | Lean System Prompt Specification, KV-Cache Prefix Determinism & Tool Routing |
| [adr/0013-shell-command-defenses-and-pipeline-sanitization.md](adr/0013-shell-command-defenses-and-pipeline-sanitization.md) | Shell Command Guard & Pipeline Sanitization |

### 3. Operational Playbooks (`docs/playbooks/`)

| Doc | Purpose |
| :--- | :--- |
| [playbooks/README.md](playbooks/README.md) | Playbook index, severity matrix, and 10-second triage router |
| [playbooks/architectural-violation-remediation.md](playbooks/architectural-violation-remediation.md) | `PB-01`: Remediating `SPI-201..209` and Joyzoning header/layer violations |
| [playbooks/arena-exhaustion-and-oom-triage.md](playbooks/arena-exhaustion-and-oom-triage.md) | `PB-02`: Diagnosing arena exhaustion, slab profiles, and tick unwinding |
| [playbooks/flight-test-failures-and-parser-desync.md](playbooks/flight-test-failures-and-parser-desync.md) | `PB-03`: Triage for Flight Test regression (`FT-01..05`) and streaming parser desync |
| [playbooks/vfs-commit-conflict-and-journal-rollback.md](playbooks/vfs-commit-conflict-and-journal-rollback.md) | `PB-04`: Resolving VFS disk baseline mismatch and executing atomic rollbacks |
| [playbooks/secret-leakage-and-security-interdiction.md](playbooks/secret-leakage-and-security-interdiction.md) | `PB-05`: Incident response for credentials, API tokens, and blocked tool calls |
| [playbooks/desktop-ipc-and-unconfirmed-submission-recovery.md](playbooks/desktop-ipc-and-unconfirmed-submission-recovery.md) | `PB-06`: Desktop JSON-RPC disconnect and unconfirmed submission recovery |

### 4. Engineering Wiki (`docs/wiki/`)

| Doc | Purpose |
| :--- | :--- |
| [wiki/README.md](wiki/README.md) | Concept index, visual system map, and quick navigation |
| [wiki/mental-models.md](wiki/mental-models.md) | Core mental models: Arena Slab, Two-Phase VFS, Wavefront, and Spatial Gate |
| [wiki/rust-substrate-architecture.md](wiki/rust-substrate-architecture.md) | Deep dive into memory layout, arena pointer arithmetic, and zero-allocation parsing |
| [wiki/tool-system-and-execution-wavefront.md](wiki/tool-system-and-execution-wavefront.md) | Wave scheduler, read/write concurrency partition, and native tool architecture |
| [wiki/metrics-and-memory-encyclopedia.md](wiki/metrics-and-memory-encyclopedia.md) | Memory budgets, token estimation, structural metrics, and stability indexing |

### 5. Blameless Engineering Postmortems (`docs/postmortems/`)

| Doc | Purpose |
| :--- | :--- |
| [postmortems/README.md](postmortems/README.md) | Postmortem registry, SRE standards, and closed-loop learning pipeline |
| [postmortems/0000-postmortem-template.md](postmortems/0000-postmortem-template.md) | Canonical blameless postmortem template |
| [postmortems/PM-001-arena-allocator-oom-on-unbounded-streaming-tokens.md](postmortems/PM-001-arena-allocator-oom-on-unbounded-streaming-tokens.md) | `PM-001`: Arena exhaustion during massive token generation → dynamic compaction |
| [postmortems/PM-002-vfs-disk-baseline-mismatch-and-clobbered-writes.md](postmortems/PM-002-vfs-disk-baseline-mismatch-and-clobbered-writes.md) | `PM-002`: Concurrent external file edits causing clobbered writes → disk baseline checks |
| [postmortems/PM-003-streaming-json-parser-deadlock-on-escaped-delimiters.md](postmortems/PM-003-streaming-json-parser-deadlock-on-escaped-delimiters.md) | `PM-003`: Nested escaped quotes causing parser hang → self-healing bracket repair |
| [postmortems/PM-004-unredacted-bearer-tokens-in-tool-call-arguments.md](postmortems/PM-004-unredacted-bearer-tokens-in-tool-call-arguments.md) | `PM-004`: Sensitive API keys leaking to progress events → deterministic redactor |
| [postmortems/PM-005-wave-scheduler-circular-dependency-deadlock.md](postmortems/PM-005-wave-scheduler-circular-dependency-deadlock.md) | `PM-005`: Mutual dependency cycle between staged tool calls → cycle detection and partition |

### 6. Knowledge Base (`docs/kb/`), Architecture (`docs/architecture/`), Papers (`docs/papers/`) & API (`docs/api/`)

| Doc | Purpose |
| :--- | :--- |
| [kb/README.md](kb/README.md) · [kb/knowledge-handling-architecture.md](kb/knowledge-handling-architecture.md) · [kb/symptom-diagnosis-matrix.md](kb/symptom-diagnosis-matrix.md) · [kb/faq-and-edge-cases.md](kb/faq-and-edge-cases.md) | 3-Tier knowledge handling, symptom resolution matrix, and technical FAQ |
| [architecture/current.md](architecture/current.md) | System architecture, 5-zone topology, and execution pipelines |
| [papers/README.md](papers/README.md) · [papers/ascendant-intelligence.md](papers/ascendant-intelligence.md) · [papers/companion-brief.md](papers/companion-brief.md) · [papers/philosophy.md](papers/philosophy.md) · [papers/whitepaper.md](papers/whitepaper.md) | Foundational doctrine, executive companion brief, philosophy, and technical whitepaper |
| [api/README.md](api/README.md) · [api/public-api.md](api/public-api.md) · [api/cli.md](api/cli.md) · [api/errors.md](api/errors.md) | Public Rust API traits, CLI flags, JSON-RPC / MCP surface, and error catalog |

---

## Verification

```bash
node bin/verify.mjs --quick
node bin/docs-check.mjs
node bin/verify-public-surface.mjs
node bin/meow-joy.mjs check . --rot --theme zenith
```
