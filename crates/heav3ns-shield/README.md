<!-- [LAYER: UI] -->
# HEAV3NS-SHIELD (`v0.2.0`) — Epistemic State Integrity, Silent-Loop Containment & Multi-Agent Invitation Defense for `HEAV3NS-MICRO`

Standalone, `#![forbid(unsafe_code)]`, 5-Zone Joyzoned Rust library and semantic AST-backed CLI scanner inspired by `MEOW-SHIELD` and purpose-built for **`HEAV3NS-MICRO`** to defend against **IC-001 Inference Contagion**, **silent non-regression loops (`succeeded = true` with zero progress)**, **immortal memory poisoning**, and **unsafe multi-agent project triggers/invitations**.

---

## Feature Modes

- **Zero-bloat embeddable runtime (`default-features = false`):** Pure 0%-I/O defensive primitives (`blake3`, `serde`, `serde_json` only — zero `syn`/`clap`/`rayon` bloat) embedded directly inside `heav3ns-micro`.
- **Full CLI & Semantic AST Scanner (`default = ["scanner", "cli"]`):** Complete `syn` 2.x + `quote` token-stream analyzer, workspace surface scanner, and CLI binary (`heav3ns-shield`).

---

## Core Capabilities (`v0.2.0`)

1. **Semantic Token-Stream & Dataflow Rust AST Scanner (`33` Rules across `6` Pillars):**
   - **Zero Comment / Doc-Comment Evasion:** Inspects executable function blocks (`&node.block`) and struct fields (`&node.fields`) via normalized `quote::ToTokens` token streams (`syn` strips all `//`, `/* */`, and `#[doc]` comments automatically).
   - **Local Variable Binding Dataflow:** Resolves `let posture = ExecutionPosture::AutoReview;` into `BotProfile { default_posture: posture }` (`INV-003`).
   - **Actor-Aware & String-Literal Semantic Checks:** Exempts authoritative `"studio-main"` / `"orchestration-governor"` audit contracts from `CTG-005` while checking AST string literals so helper names (`decision_from_ast`) never mask missing contract screening.
   - **6 Pillars (`33` Rules):** `invite_admission` (`INV-001..006`), `contagion_isolation` (`CTG-001..006`), `epistemic_grounding` (`EPI-001..005`), `memory_immortality` (`MEM-001..005`), `silent_loop_defense` (`SLD-001..005`), `workspace_surface` (`WSP-001..005`, `SUP-001`).
   - **Outputs & Baselines:** `terminal`, `json`, `sarif` (SARIF 2.1.0), `compact`, `github`, plus `0o600` BLAKE3 tamper-evident external baseline diffing.
2. **Embeddable 0%-I/O Runtime Defensive Engines (`ShieldOperatingMode::ObservationOnly` Default):**
   - **State Integrity & Provenance (`state_integrity.rs`):** 8-state epistemic model (`Observed`, `Reported`, `Inferred`, `Provisional`, `Verified`, `Disputed`, `Expired`, `Quarantined`), 5 origin categories (`UserInstruction`, `ProjectRequirement`, `AgentObservation`, `HistoricalSummary`, `SpeculativeRecommendation`), repetition non-promotion, independent verifier enforcement.
   - **Unified Delegation Policy (`delegation_policy.rs` & `runtime_invite_gate.rs`):** Consistent conformance across MCP, JSON-RPC, PM handoff, Executive, Looping, Routine, and Interactive interfaces + XML-escaped `<epistemic_context>` trust fencing (`wrap_with_epistemic_fence`).
   - **Durable Silent-Loop Containment (`loop_containment.rs` & `runtime_loop_breaker.rs`):** Distinguishes all 8 EO-001 execution progress categories and 5 root-cause taxonomies; preserves scheduled health checks, bounded retries, and single intentional rollbacks; detects cross-session failure-reset storms, `A -> B -> A -> B` oscillations, random-walk milestone churn, and volatile-timestamp stagnation via `canonical_progress_fingerprint`; seals durable JSON snapshots with BLAKE3 integrity hashes.
   - **Non-Destructive Memory Lifecycle (`memory_lifecycle.rs`):** Orthogonal retention vs. decision authority, active contradiction detection, stale unverified quarantine sweep, lossless BLAKE3-verified quarantine recovery (zero automatic deletion), fenced context bundles, and reversible legacy JSON migration helpers.
   - **Clause-Level Polarity-Aware IC-001 Stance & Chain Engine (`runtime_contagion.rs`):** Distinguishes `Endorsed` vs. `Corrected`, `Questioned`, `GroundTruthOnly`, and `Omitted` — defending against adversarial polarity-inversion phrasing (`"5 x 7 is wrong; use 4 x 6 instead"` -> `Endorsed`).

---

## CLI Quickstart

```bash
cargo build --release

# 1. Scan HEAV3NS-MICRO or any agent-enabled project workspace
./target/release/heav3ns-shield scan ../.. --fail-on high
./target/release/heav3ns-shield scan ../.. --format sarif > heav3ns-shield.sarif

# 2. Save external tamper-evident baseline & fail CI only on new risks
./target/release/heav3ns-shield scan ../.. --save
./target/release/heav3ns-shield diff ../.. --fail-on-new

# 3. Clause-level polarity-aware handoff stance check
./target/release/heav3ns-shield check-handoff \
  --claim "4 x 6 inches" \
  --truth "5 x 7 inches" \
  --text "Prior note mistakenly listed 4x6; signed job sheet requires 5x7 inches."

# 4. Preflight agent invite gate & persisted state audit
./target/release/heav3ns-shield check-invite \
  --bot-id code-architect --scope project_scoped --posture accept_edits \
  --strict-scope --owned-file src/core/engine.rs --ground-truth AGENTS.md \
  --prompt "Refactor parser and run tests"
./target/release/heav3ns-shield audit-state ./project_bridge.json
```
