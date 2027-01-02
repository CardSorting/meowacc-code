<!-- [LAYER: UI] -->
# Changelog

All notable public releases and user-facing improvements to **HEAV3NS-MICRO** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [1.1.55] - 2027-01-02

### Security, Hardening & Multi-Agent Containment
- **Embedded `heav3ns-shield v0.2.0` Epistemic & Orchestration Guard**: Added standalone `#![forbid(unsafe_code)]`, 5-Zone Joyzoned `crates/heav3ns-shield` crate with zero-bloat `--no-default-features` runtime embedding (`0 MB` binary size overhead) and a 33-rule semantic AST scanner (`100/100 A+ SOVEREIGN`).
- **Epistemic Context Fencing & Provenance Grounding**: Wrapped shared blackboard deltas, project bridge deltas, session settlements, upstream swarm summaries, and hydrated assistant history in XML-escaped `<epistemic_context>` trust fences; detached workspace blackboard tools from `ProjectScoped` specialists; stopped `Provisional` work and zero-artifact turns from forging `ReceiptVerified` completion; added additive `provenance_tier` (`EpistemicState`) and Trojan Unicode sanitization across docs grounding and contract screening.
- **Unified Delegation Governance & Durable Silent-Loop Containment**: Routed MCP, JSON-RPC, executive, and looping delegation entrypoints through centralized `OrchestrationGovernor` admission (`admit_delegated_job`) with strict write scopes, dynamic bot prompt/posture screening, and bounded interactive turn permits; added cross-session durable loop containment (`ShieldOperatingMode::ObservationOnly` default), BLAKE3 tamper seals, non-destructive blackboard contract TTL/quarantine, and independent reviewer enforcement for architectural decisions and verified patterns.
- **macOS Native App**: Bundled `heav3ns-micro v1.1.55` inside Developer-ID-signed `MEOWACC.app v16.5.54` (build `1704`).

---

## [1.1.54] - 2027-01-01

### Added & Improved
- **Per-Turn Token & KV-Cache Efficiency**: Stripped runtime context envelopes before adaptive reasoning classification, tightened structured tool error detection, stabilized Turn-1→Turn-2 KV-cache prefixes, compacted native/specialist tool schemas (Turn-1 baseline `2,332` input tokens), added 300-line default `view_file` pagination with unchanged re-read elision, and added compact wire projection for directory/search/batch tool outputs.
- **Unified Computer-Use Reconciliation & Multi-Session Safety**: Unified cross-tool action signatures with post-action revision binding (`R` and `R+1`), centralized outcome classification so no-op and precondition blocks remain cleanly retryable, added fail-fast ownership and per-step deduplication for browser batches, and added mid-turn cross-session context delta injection with pre-wave claim fencing.
- **Zero-Allocation Hot Paths & Faster Builds**: Added streaming zero-allocation prefix hashing, in-place screenshot/snapshot folding, copy-on-write multi-dialect transcript normalization, single-pass native client RPC loops, parallel ThinLTO release compilation, and incremental-cache-preserving verification (`23/23` gates, `741` Rust lib tests, `462` Swift tests).
- **macOS Native App**: Bundled `heav3ns-micro v1.1.54` inside Developer-ID-signed `MEOWACC.app v16.5.53` (build `1703`).

---

## [1.1.53] - 2027-01-01

### Hardening & Release Engineering
- **Public Exposure Firewall & Sovereign Publisher**: Added fail-closed public surface verification (`bin/verify-public-surface.mjs`), pre-push public-remote protection (`.githooks/pre-push`), and deterministic release publishing (`bin/publish-public.mjs`) enforcing zero personal paths or internal operational leaks across source, config, and documentation.
- **Portable Native Test Hygiene**: Replaced hardcoded local workspace test path in `src/infrastructure/macos_ax_native.rs` with `std::env::temp_dir()` for clean cross-machine test portability.
- **macOS Native App**: Bundled `heav3ns-micro v1.1.53` inside Developer-ID-signed `MEOWACC.app v16.5.52` (build `1702`).

---

## [1.1.52] - 2027-01-01

### Added & Improved
- **Global Prompt KV-Cache Reuse**: Isolated workspace context into Turn 1 user payloads so static system prompt prefixes remain byte-identical across workspaces and sessions.
- **Reasoning Truncation Recovery & Compact Tool Schemas**: Added automatic recovery for truncated reasoning turns and tightened native tool JSON schemas to reduce per-turn token overhead.
- **Public Documentation Hardening**: Introduced a strict public documentation exposure guard (`bin/verify-public-surface.mjs`), clean fixed-floor public verification specs (`spec/public-gates.matrix.json`), and hardened `.gitignore` rules keeping internal research and operational handoffs separated from the open-source tree.

---

## [1.1.51] - 2026-12-31

### Security & Hardening
- **Kernel-Enforced Workspace Path Confinement**: Adopted root-to-leaf non-following file descriptor traversal and atomic `0o600` persistence for state, journals, and disaster-recovery snapshots, defending against intermediate-parent symlink escapes.
- **Connect-Time SSRF & Cloud-IMDS Protection**: Added connect-time DNS pinning, fail-closed zero-redirect HTTP clients (`Policy::none()`, `.no_proxy()`), and chunk-bounded streaming response reads across outbound network adapters.
- **Concurrency, Bulkheads & Zero-Alloc Primitives**: Hardened striped lock ordering, O(1)-memory rate limiting, adaptive concurrency bulkheads with async cancellation safety, and bounded I/O maintenance guards.
- **Sub-Millisecond Headless Health Probes**: Added synchronous pre-runtime `--headless-probe` execution (`< 0.5 ms`) and unified 4-crate zero-warning verification (`node bin/verify.mjs` + `node bin/soak-bench.mjs`).

---

## [1.1.45] - 2026-12-29

### Added
- **Constrained-Edge Deployment Tiers**: Shipped `headless-edge` feature profile and standalone `#![forbid(unsafe_code)]` `crates/heav3ns-edge` micro-daemon (`410.1 KB`, `wasm32-unknown-unknown` clean, non-root `FROM scratch` container).
- **Typed Accessibility Parsing & Low-Memory Native Streaming**: Reduced memory allocation overhead across Chrome accessibility tree parsing and native macOS frame reading (`ControlFrameReader.swift`).

---

## [1.1.30] - 2026-12-24

### Added
- **Native macOS Accessibility CUA & Human Override**: Delivered sub-20ms native accessibility observation, outcome verification, cross-process desktop arbitration, live overlay presence indicators, and instant Human Override pause.
- **Dynamic Provider Failover & Context Budgeting**: Added mid-turn provider failover across metered APIs, existing subscriptions, and local models alongside automatic context budgeting.
- **29 Native MCP Tools**: Exposed workspace, inspection, safety, and automation workflows over standard Model Context Protocol JSON-RPC 2.0 streams (`heav3ns-micro mcp`).

---

## [1.1.15] - 2026-12-18

### Added
- **Direct Chat & Contained Multi-Agent Projects**: Added clean two-plane workspace storage separating internal runtime state from user-facing project deliverables, paired with bounded interactive turn queues and native macOS project navigation.
- **Padded-Room Sandbox Isolation & OS Secret Vault**: Hardened sandboxed execution, OS keychain credential integration, and deterministic PII/secret scrubbing.

---

## [1.1.0] - 2026-12-12

### Added
- **Durable Priority Queue & Live Service Resilience**: Introduced the 4-heap priority `BroccoliJobQueue`, IEEE CRC32 write-ahead action journal, disaster-recovery snapshots, and striped session event bus.
- **Capability Lane Isolation & Roundtrip Reduction**: Separated read/write/compute lanes to eliminate head-of-line blocking and added ETag/freshness caching for warm workspace queries.

---

## [1.0.0] - 2026-11-25

### Added
- **5-Stop `ExecutionPosture` & SHA-256 `WorkspaceSnapshotCas`**: Added `Plan` / `Ask` / `AcceptEdits` / `AutoReview` / `FullAccess` posture switching (`Shift+Tab`), non-Git `/diff`, `WouldBlock`-safe `/undo`, and structured `TurnReceipt` verification.
- **65+ Provider Multi-Dialect Support**: Unified OpenAI Chat, OpenAI Responses, Anthropic Messages, Google Gemini, local Ollama/vLLM, and pure-Rust OAuth PKCE authentication at 0% token markup.
- **Native macOS Swift/AppKit Client (`native/`)**: Shipped the zero-Electron AppKit desktop cockpit communicating with `heav3ns-micro` over multiplexed `"v": 1` stdio JSON-RPC.

---

## [0.1.0] - 2026-11-08

### Added
- **Initial Open-Source Release of `HEAV3NS-MICRO`**: Pure-Rust 5-Zone Joyzoning runtime (`PLUMBING`, `DOMAIN`, `INFRASTRUCTURE`, `CORE`, `UI`), 16-MiB `ArenaAllocator` with $O(1)$ rewind, self-healing streaming tool-call parser, two-phase `SessionVfs` with disk-baseline parity, DAG wavefront tool scheduler, macOS Seatbelt sandboxing, and offline `FT-01..FT-05` Flight Test suite.
