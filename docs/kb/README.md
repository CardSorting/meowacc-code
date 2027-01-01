<!-- [LAYER: UI] -->
# Knowledge Base & Knowledge-Based Handling Hub

<p align="center">
  <a href="../README.md">Docs Hub</a> ·
  <a href="../adr/README.md">ADRs</a> ·
  <a href="../playbooks/README.md">Playbooks</a> ·
  <a href="../wiki/README.md">Wiki</a> ·
  <a href="../postmortems/README.md">Postmortems</a> ·
  <a href="../api/errors.md">Error Catalog</a> ·
  <a href="../GLOSSARY.md">Glossary</a>
</p>

Welcome to the **HEAV3NS-MICRO Knowledge Base (`docs/kb/`)**—the central hub for **Knowledge-Based Handling**, symptom-first troubleshooting, diagnostic code lookups, and technical FAQs.

In **HEAV3NS-MICRO**, knowledge operates as a **3-Tier Knowledge Lifecycle** connecting ephemeral session memory (arena scratchpad and VFS overlays), durable workspace heuristics (session memories and skills), and verified documentation (`docs/kb/`, `docs/adr/`, `docs/playbooks/`, `docs/postmortems/`).

---

## 3-Tier Knowledge Lifecycle

```mermaid
flowchart LR
  subgraph T1 ["Tier 1: Session Memory (Ephemeral / Arena)"]
    AR["Arena Allocator (16-MiB slab, O(1) rewind)"]
    VFS["SessionVfs (Staged in-memory overlays)"]
  end

  subgraph T2 ["Tier 2: Workspace Heuristics (Durable Facts & Skills)"]
    MEM["AgentMemoryStore (key-value semantic facts)"]
    SKILLS["SkillsIngestor (Discovered workspace SKILL.md)"]
  end

  subgraph T3 ["Tier 3: Institutional Knowledge (Git-Versioned & Verified)"]
    KB["docs/kb/ (Symptom Matrix & FAQ)"]
    PB["docs/playbooks/ (PB-01..06 Runbooks)"]
    ADR["docs/adr/ (ADR-0001..0013)"]
    PM["docs/postmortems/ (PM-001..005)"]
  end

  T1 -->|"Turn compaction & memory store"| T2
  T2 -->|"Recurring pattern / incident ratified"| T3
  T3 -->|"Briefs agents via AGENTS.md & SOUL.md"| T1
```

---

## Knowledge Base Index

| Article | Description | Primary Audience |
| :--- | :--- | :--- |
| **[Knowledge-Based Handling Architecture](knowledge-handling-architecture.md)** | Specification of the 3-Tier Knowledge System in HEAV3NS-MICRO: session memory, semantic facts, and institutional documentation. | Engineers, architects, & coding agents |
| **[Symptom & Diagnostic Code Resolution Matrix](symptom-diagnosis-matrix.md)** | Instant Symptom → Root Cause → Fix Command → Playbook/ADR lookup table covering common error variants and failure modes. | On-call operators, CI owners, & developers |
| **[Deep Technical FAQ & Edge Cases](faq-and-edge-cases.md)** | Answers to complex edge cases: large files, token budgeting, VFS baseline reconciliation, and custom tool additions. | Adopters, systems engineers, & reviewers |

---

## Quick Symptom Router (Top 10 Most Common Issues)

| What you see | Immediate command | Deep dive |
| :--- | :--- | :--- |
| `SPI-206` Domain I/O or layer leak | `node bin/meow-joy.mjs check . --rot --theme zenith` | [Playbook PB-01](../playbooks/architectural-violation-remediation.md) |
| `SPI-201` Circular dependency in Rust code | `node bin/meow-joy.mjs check . --rot --theme zenith` | [Playbook PB-01](../playbooks/architectural-violation-remediation.md) |
| `SPI-208` Missing `[LAYER]` header | Add `// [LAYER: <ZONE>]` on line 1 | [Playbook PB-01](../playbooks/architectural-violation-remediation.md) |
| `ArenaOom` memory exhaustion | Run `/compact` in session | [Playbook PB-02](../playbooks/arena-exhaustion-and-oom-triage.md) |
| Flight test scenario assertion fails | `cargo run -- --flight` | [Playbook PB-03](../playbooks/flight-test-failures-and-parser-desync.md) |
| JSON bracket mismatch or parse failure | `cargo test test_self_healing_parser_and_streaming_dedup` | [Playbook PB-03](../playbooks/flight-test-failures-and-parser-desync.md) |
| `VfsBaselineMismatch` on `/commit` | Re-read target file with `view_file` | [Playbook PB-04](../playbooks/vfs-commit-conflict-and-journal-rollback.md) |
| Rollback an unwanted committed file change | Run `/rewind` or `/undo` | [Playbook PB-04](../playbooks/vfs-commit-conflict-and-journal-rollback.md) |
| `SensitivePathBlocked` error | Confine file paths to `workspace_root` | [Playbook PB-05](../playbooks/secret-leakage-and-security-interdiction.md) |
| Unredacted credential detected | Check `src/plumbing/secret_redactor.rs` | [Playbook PB-05](../playbooks/secret-leakage-and-security-interdiction.md) |
| `CONFINED_*` / `OAUTH_SYMLINK_REFUSED` / `SSRF_IMDS_IP_LITERAL_BLOCKED` | Inspect workspace symlinks and endpoint policy | [Security Best Practices](../SECURITY_BEST_PRACTICES.md) |
| `verify.mjs` or `auto-roll.mjs --strict` gate failure | `node bin/auto-roll.mjs --strict && node bin/meow-joy.mjs doctor .` | [CI Integration](../CI_INTEGRATION.md) |
