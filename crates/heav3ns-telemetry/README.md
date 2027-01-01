<!-- [LAYER: UI] -->
# `heav3ns-telemetry`

Standalone 5-Zone Rust crate providing **opt-in, fail-closed (`Off` by default) local telemetry**, **agent harness diagnostics**, and **privacy-screened local storage** for `HEAV3NS-MICRO`.

## Architecture (5-Zone Joyzoning)

| Zone | Path | Responsibility |
| :--- | :--- | :--- |
| `PLUMBING` | `src/plumbing/` | Stateless PII/secret scrubbing, HMAC-SHA256 epoch pseudonymization, differential-privacy accounting math, bounded buffer pools, and I/O cycle guards |
| `DOMAIN` | `src/domain/` | Pure 0%-I/O privacy tier contracts, consent grants, audit chain models, storage retention policies, and formal `I<Name>` port traits |
| `CORE` | `src/core/` | Multi-layer privacy scrubbing, fail-closed egress firewall, two-phase verify-then-commit ingestion pipeline, and `TelemetryFactory` orchestration |
| `INFRASTRUCTURE` | `src/infrastructure/` | Bounded off-thread batched vault writer, O(1)-RAM streaming retention sweeper, symlink-safe local vault storage, and human-in-the-loop export gate |
| `UI` | `src/ui/` | Operator privacy and diagnostic status presenter |

## Privacy Posture

- **Default (`Off` / `AirGapSilent`)**: Zero capture, zero disk writes, zero network egress.
- **Local Diagnostics (`LocalOnly` / `StrictStructural` / `HarnessEngineering`)**: Opt-in local diagnostics with deterministic secret/PII scrubbing, epoch-rotated pseudonyms, and fail-closed budget enforcement.
- **Verification**: `cargo test --manifest-path crates/heav3ns-telemetry/Cargo.toml --quiet`
