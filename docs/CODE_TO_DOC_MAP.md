<!-- [LAYER: UI] -->
# Code-to-Doc Map (`HEAV3NS-MICRO`)

Use this lookup table whenever you modify code in `src/`, `crates/`, or `native/` to locate the corresponding public documentation pages to keep in sync.

## Stateless Plumbing (`src/plumbing/`)

| Source Area | Public Documentation |
| :--- | :--- |
| `src/plumbing/hash_and_math.rs`, `text_tokens.rs`, `crc32.rs` | [`docs/architecture/current.md`](architecture/current.md) · [`docs/PROJECT_MAP.md`](PROJECT_MAP.md) · [`docs/wiki/metrics-and-memory-encyclopedia.md`](wiki/metrics-and-memory-encyclopedia.md) |
| `src/plumbing/oauth_pkce.rs`, `schema_and_sse.rs` | [`docs/architecture/current.md`](architecture/current.md) · [`docs/adr/0010-native-desktop-integration-and-rpc-protocol.md`](adr/0010-native-desktop-integration-and-rpc-protocol.md) |
| `src/plumbing/json_repair.rs`, `fuzzy_patch.rs` | [`docs/papers/whitepaper.md`](papers/whitepaper.md) · [`docs/adr/0003-self-healing-tool-call-parser.md`](adr/0003-self-healing-tool-call-parser.md) |
| `src/plumbing/secret_redactor.rs`, `seatbelt_profile.rs`, `shell_guard.rs`, `egress_guard.rs` | [`SECURITY.md`](../SECURITY.md) · [`docs/SECURITY_BEST_PRACTICES.md`](SECURITY_BEST_PRACTICES.md) · [`docs/adr/0008-secret-redaction-and-security-policy.md`](adr/0008-secret-redaction-and-security-policy.md) · [`docs/adr/0013-shell-command-defenses-and-pipeline-sanitization.md`](adr/0013-shell-command-defenses-and-pipeline-sanitization.md) |
| `src/plumbing/vision_and_dom.rs`, `spatial_geometry.rs`, `environmental_diff.rs`, `display_telemetry.rs` | [`doc.md`](../doc.md) (`SPIDER`) · [`docs/papers/ascendant-intelligence.md`](papers/ascendant-intelligence.md) · [`docs/adr/0011-sovereign-intelligence-and-spatial-computer-use.md`](adr/0011-sovereign-intelligence-and-spatial-computer-use.md) |
| `src/plumbing/striped_sync.rs`, `streaming_crypto.rs`, `io_loop_guard.rs`, `latency_window.rs`, `wire_cursor.rs` | [`docs/api/public-api.md`](api/public-api.md) · [`docs/CODEBASE_STANDARDS.md`](CODEBASE_STANDARDS.md) · [`docs/SECURITY_BEST_PRACTICES.md`](SECURITY_BEST_PRACTICES.md) |

## Domain & Contracts (`src/domain/`)

| Source Area | Public Documentation |
| :--- | :--- |
| `src/domain/interfaces/*.rs` | [`docs/CONSTITUTION.md`](CONSTITUTION.md) · [`docs/adr/0007-contractual-sovereignty-and-i-interfaces.md`](adr/0007-contractual-sovereignty-and-i-interfaces.md) · [`docs/api/public-api.md`](api/public-api.md) |
| `src/domain/types/*.rs` (`posture_types`, `provider_registry`, `model_catalog`, `resource_profile`, etc.) | [`docs/PROJECT_MAP.md`](PROJECT_MAP.md) · [`docs/GLOSSARY.md`](GLOSSARY.md) · [`docs/api/public-api.md`](api/public-api.md) |
| `src/domain/prompt_spec.rs`, `prefix_and_manifest.rs`, `pricing_and_taxonomy.rs`, `turn_receipt.rs` | [`docs/adr/0012-lean-system-prompt-and-kv-cache-prefix-determinism.md`](adr/0012-lean-system-prompt-and-kv-cache-prefix-determinism.md) · [`docs/architecture/current.md`](architecture/current.md) |
| `src/domain/arena.rs`, `compaction.rs` | [`doc.md`](../doc.md) (`REWIND`) · [`docs/adr/0002-arena-allocator-and-o1-tick-rewind.md`](adr/0002-arena-allocator-and-o1-tick-rewind.md) · [`docs/wiki/rust-substrate-architecture.md`](wiki/rust-substrate-architecture.md) |
| `src/domain/memory.rs`, `skill_tree.rs` | [`doc.md`](../doc.md) (`BROCCOLI`) · [`docs/kb/knowledge-handling-architecture.md`](kb/knowledge-handling-architecture.md) |
| `src/domain/swarm.rs`, `tool_parser.rs` | [`doc.md`](../doc.md) (`SYNTHETIC SWARM`) · [`docs/adr/0003-self-healing-tool-call-parser.md`](adr/0003-self-healing-tool-call-parser.md) · [`docs/papers/ascendant-intelligence.md`](papers/ascendant-intelligence.md) |
| `src/domain/computer_use.rs`, `spatial_action.rs`, `spatial_mediator.rs` | [`doc.md`](../doc.md) (`COMPUTER USE`) · [`docs/papers/whitepaper.md`](papers/whitepaper.md) · [`docs/adr/0011-sovereign-intelligence-and-spatial-computer-use.md`](adr/0011-sovereign-intelligence-and-spatial-computer-use.md) |

## Infrastructure Adapters (`src/infrastructure/`)

| Source Area | Public Documentation |
| :--- | :--- |
| `src/infrastructure/http_provider.rs`, `ssrf_http.rs`, `wire_dialects.rs`, `codex_oauth.rs`, `pricing_updater.rs` | [`docs/architecture/current.md`](architecture/current.md) · [`docs/SECURITY_BEST_PRACTICES.md`](SECURITY_BEST_PRACTICES.md) · [`docs/adr/0010-native-desktop-integration-and-rpc-protocol.md`](adr/0010-native-desktop-integration-and-rpc-protocol.md) |
| `src/infrastructure/confined_fs_core.rs`, `confined_fs_openat.rs`, `storage_dr.rs`, `secret_vault.rs` | [`docs/SECURITY_BEST_PRACTICES.md`](SECURITY_BEST_PRACTICES.md) · [`docs/CONSTITUTION.md`](CONSTITUTION.md) · [`SECURITY.md`](../SECURITY.md) |
| `src/infrastructure/vfs_store.rs`, `workspace_cas*.rs`, `transaction_journal.rs` | [`doc.md`](../doc.md) (`REWIND`) · [`docs/adr/0004-two-phase-vfs-staging-and-transaction-journal.md`](adr/0004-two-phase-vfs-staging-and-transaction-journal.md) · [`docs/playbooks/vfs-commit-conflict-and-journal-rollback.md`](playbooks/vfs-commit-conflict-and-journal-rollback.md) |
| `src/infrastructure/action_event_journal*.rs`, `broccoli_queue*.rs`, `behavioral_store.rs` | [`docs/PORTABLE_TRINITY.md`](PORTABLE_TRINITY.md) · [`docs/OPERATIONS.md`](OPERATIONS.md) |
| `src/infrastructure/shell_runner.rs`, `project_runner.rs`, `fs_tools.rs`, `search_tools.rs`, `scripted_provider.rs` | [`SECURITY.md`](../SECURITY.md) · [`docs/adr/0006-stdio-jsonl-and-flight-test-harness.md`](adr/0006-stdio-jsonl-and-flight-test-harness.md) · [`VALIDATION_REPORT.md`](../VALIDATION_REPORT.md) |

## Core Orchestration (`src/core/`)

| Source Area | Public Documentation |
| :--- | :--- |
| `src/core/engine.rs`, `turn_orchestrator.rs`, `batch_executor.rs`, `slash_and_swarm.rs`, `session_store.rs` | [`docs/architecture/current.md`](architecture/current.md) · [`docs/AGENT_STACK.md`](AGENT_STACK.md) |
| `src/core/tool_registry.rs`, `tool_specs.rs`, `tool_governor.rs`, `meow_scheduler.rs` | [`docs/wiki/tool-system-and-execution-wavefront.md`](wiki/tool-system-and-execution-wavefront.md) · [`docs/adr/0005-dag-wave-scheduler-concurrency.md`](adr/0005-dag-wave-scheduler-concurrency.md) |
| `src/core/computer_use_orchestrator.rs`, `spatial_engine.rs`, `cua_*` | [`docs/adr/0011-sovereign-intelligence-and-spatial-computer-use.md`](adr/0011-sovereign-intelligence-and-spatial-computer-use.md) · [`docs/papers/ascendant-intelligence.md`](papers/ascendant-intelligence.md) |
| `src/core/capability_adapter/`, `action_budget_guard.rs`, `equilibrium_controller.rs`, `lifecycle_gate.rs` | [`docs/OPERATIONS.md`](OPERATIONS.md) · [`docs/SECURITY_BEST_PRACTICES.md`](SECURITY_BEST_PRACTICES.md) |
| `src/core/flight_runner.rs`, `benchmark_runner.rs`, `*_tests.rs` | [`VALIDATION_REPORT.md`](../VALIDATION_REPORT.md) · [`docs/CI_INTEGRATION.md`](CI_INTEGRATION.md) |

## UI, IPC Protocols, Edge & Native macOS Client (`src/ui/`, `crates/`, `native/`)

| Source Area | Public Documentation |
| :--- | :--- |
| `src/main.rs`, `src/lib.rs`, `src/ui/cli_*.rs`, `src/ui/headless_probe.rs` | [`README.md`](../README.md) · [`docs/api/cli.md`](api/cli.md) · [`docs/GETTING_STARTED.md`](GETTING_STARTED.md) |
| `src/ui/stdio_worker*.rs`, `src/ui/rpc_*.rs`, `src/ui/mcp_tools*.rs` | [`docs/adr/0010-native-desktop-integration-and-rpc-protocol.md`](adr/0010-native-desktop-integration-and-rpc-protocol.md) · [`docs/api/cli.md`](api/cli.md) · [`docs/api/errors.md`](api/errors.md) |
| `crates/heav3ns-edge/`, `crates/heav3ns-telemetry/`, `crates/meow-joy/` | [`docs/PROJECT_MAP.md`](PROJECT_MAP.md) · [`crates/heav3ns-telemetry/README.md`](../crates/heav3ns-telemetry/README.md) · [`crates/meow-joy/README.md`](../crates/meow-joy/README.md) |
| `native/Sources/Heav3nsCode/*.swift` | [`native/PRODUCT.md`](../native/PRODUCT.md) · [`native/DESIGN.md`](../native/DESIGN.md) · [`native/ROADMAP.md`](../native/ROADMAP.md) · [`docs/playbooks/desktop-ipc-and-unconfirmed-submission-recovery.md`](playbooks/desktop-ipc-and-unconfirmed-submission-recovery.md) |
| `spec/public-gates.matrix.json`, `bin/*.mjs` | [`docs/CI_INTEGRATION.md`](CI_INTEGRATION.md) · [`docs/MAINTAINER.md`](MAINTAINER.md) · [`docs/CODEBASE_STANDARDS.md`](CODEBASE_STANDARDS.md) |
