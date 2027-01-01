<!-- [LAYER: UI] -->
# Papers & Theoretical Foundations

<p align="center">
  <a href="../README.md">Docs Hub</a> ·
  <a href="../../doc.md">Foundational Charter (doc.md)</a> ·
  <a href="ascendant-intelligence.md">Ascendant Intelligence</a> ·
  <a href="companion-brief.md">Companion Brief</a> ·
  <a href="philosophy.md">Philosophy</a> ·
  <a href="whitepaper.md">Whitepaper</a> ·
  <a href="../wiki/README.md">Wiki</a>
</p>

This section contains the public theoretical, architectural, and philosophical foundations of **HEAV3NS — The Sovereign Intelligence Architecture** and its pure-Rust runtime **HEAV3NS-MICRO**.

---

## Papers Index

| Paper | Scope | Key Topics |
| :--- | :--- | :--- |
| **[The Ascendant Computational Intelligence](ascendant-intelligence.md)** | Foundational Doctrine & Cybernetic Theory | The Seven Sovereign Pillars (`HEAV3NS-MICRO`, `SPIDER`, `REWIND`, `BROCCOLI`, `SYNTHETIC SWARM`, `COMPUTER USE`, `THE HARNESS`), emergent intelligence formalism, and the 5 Grand Challenges. |
| **[Companion Brief](companion-brief.md)** | Executive & SRE Overview | High-level runtime capabilities, verification posture, benchmark highlights, and operational comparison. |
| **[Philosophy](philosophy.md)** | Engineering Values & Ethics | Spatial sovereignty, embodied agency beyond passive token prediction, bounded memory, and reversible execution. |
| **[Technical Whitepaper](whitepaper.md)** | Formal Substrate & Spatial Specification | Arena bump allocation, self-healing streaming parsing, two-phase VFS, spatial action mediation, closed-loop computer use, and AppKit JSON-RPC IPC. |

---

## Reading Order

1. **Visionaries & System Leaders**: Begin with [`doc.md`](../../doc.md) and **[The Ascendant Computational Intelligence](ascendant-intelligence.md)** to understand the seven cooperating pillars of the HEAV3NS architecture.
2. **New Visitors & Evaluators**: Read the **[Companion Brief](companion-brief.md)** for a concise overview of capabilities and architectural guarantees.
3. **Software Architects**: Read **[Philosophy](philosophy.md)** to understand why Joyzoning spatial sovereignty, embodied agency, and bounded memory models matter for autonomous systems.
4. **Core Substrate Engineers**: Study the **[Technical Whitepaper](whitepaper.md)** for formal models and runtime invariants.

---

## Verification

All public claims can be reproduced directly against the repository with zero API keys:

```bash
# Verify Rust test suite and offline Agent Flight benchmarks (FT-01..FT-05)
cargo test --lib --quiet
cargo run --release -- --flight

# Verify Native macOS AppKit test suite (macOS 14+)
swift test --package-path native

# Verify Joyzoning architectural sovereignty, documentation, and public exposure guardrails
node bin/meow-joy.mjs check . --rot --theme zenith
node bin/docs-check.mjs
node bin/verify-public-surface.mjs
```
