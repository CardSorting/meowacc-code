# PRESSURE-COOKER — 9 Tribunal Perspectives & 14-Section Final Dossier Schema

## The 9 Downward Pressure Tribunal Perspectives (Stage 4)

Every perspective must produce substantive technical challenges, identify the strongest version of the target, and record counterarguments—never theatrical roleplay.

| # | Role Slug | Title | Primary Attack Vector |
| :-: | :--- | :--- | :--- |
| 1 | `principal-systems-architect` | Principal Systems Architect | Accidental complexity, coupling, layer erosion, unjustified abstractions |
| 2 | `security-executioner` | Security Executioner | Trust boundaries, unauthorized behavior, injection, secret/isolation leaks |
| 3 | `distributed-systems-saboteur` | Distributed Systems Saboteur | State races, concurrency, partitions, stale state, non-idempotency, partial failure |
| 4 | `reliability-engineer` | Reliability Engineer | Crash recovery, retry storms, resource exhaustion, operational resilience |
| 5 | `performance-executioner` | Performance Executioner | Benchmark validity, contamination, hot-path contention, resource assumptions |
| 6 | `hostile-enterprise-evaluator` | Hostile Enterprise Evaluator | Unsupported operational/product claims, auditability, deployment & drift risks |
| 7 | `evidence-auditor` | Evidence Auditor | Provenance gaps, silent evidence promotion (`E1`->`E3`), unverified claims |
| 8 | `hostile-principal-investigator` | Hostile Principal Investigator | Core problem framing, hidden methodological assumptions, research validity |
| 9 | `meta-reviewer` | Meta-Reviewer | Quality, blind spots, conformity, and independence of the preceding review itself |

---

## Finding & Remediation Schema (Stage 5)

Every actionable finding MUST include:

- `finding_id`: Stable identifier (`PC-<12-hex>`)
- `severity`: `critical | high | medium | low | info`
- `evidence_level`: `E0 | E1 | E2 | E3 | E4`
- `affected_component`: File, module, subsystem, or boundary
- `failure_mechanism`: Concrete trigger and failure chain
- `root_cause`: Underlying systemic/architectural cause
- `recommended_remediation`: Minimal, durable technical change
- `strongest_counterargument`: Best technical argument against changing or prioritizing
- `potential_side_effects`: Risks, performance/UX tradeoffs, migration hazards
- `verification_procedure`: Deterministic check proving defect & validating fix
- `disposition`: `remediate | accept | defer | reject` (+ required justification/owner/condition/counterevidence)
- `completion_status`: `open | in_progress | remediated_unverified | verified_closed | accepted_residual | deferred | rejected`

---

## The 14-Section Final Dossier Template (Section V)

Every completed Pressure-Cooker examination MUST produce all 14 sections, strictly distinguishing observed/verified facts (`E3`/`E4`), reasoned conclusions (`E2`), hypotheses (`E1`), and unknowns (`E0`):

1. **Executive Verdict** — Overall qualification (`SURVIVED_UNDER_PRESSURE`, `REMEDIATED_QUALIFIED`, `CRITICAL_UNRESOLVED`, `INCOMPLETE_EXAMINATION`), pressure level, and termination explanation.
2. **Scope and Capability Ledger** — Accessible files/components, runtime/test/benchmark availability, external deps, actions performed, actions NOT performed, unknowns & access limitations.
3. **Architecture Assessment** — Component map, boundaries, state/data/control flow, bottlenecks, coupling, and abstraction justification audit.
4. **Adversarial Scenario Catalogue** — Concrete scenarios across all applicable categories with trigger, expected behavior, impact, detection, recovery, and evidence level.
5. **Evidence Ledger** — Claims strictly partitioned into `E4` Independently Verified, `E3` Demonstrated, `E2` Reasoned, `E1` Hypothesis, and `E0` Unknown.
6. **Findings and Severity Classifications** — Prioritized table & detailed records for all findings with severity, evidence level, root cause, and disposition.
7. **Contradictions and Unresolved Questions** — Explicit tensions between claims, code, tests, docs, or reviewers that remain open.
8. **Verification Integrity Assessment** — Direct evaluation of test validity, missing failure paths, benchmark integrity, and false-confidence risks.
9. **Reviewer Integrity Assessment** — Stage 7 recursive pressure outcomes, shared blind spots, tool failure checks, and meta-reviewer independence.
10. **Remediation Register** — Dispositions, owners, defer conditions, complexity justifications (Principle 7), and completion status.
11. **Post-Remediation Verification Results** — Stage 6 independent re-examination results (`verifier != implementer`), Merkle deltas, and regression status.
12. **Residual Risk Assessment** — Accepted, deferred, and unresolved risks with explicit blast radius and conditions for reassessment.
13. **Quality Ceiling Analysis** — All 8 Stage 8 ceiling elements: strong, weak, unknown, blockers, fundamental limits, implementation choices, highest-leverage improvements, and evidence needed to raise assessment.
14. **Explicit Limitations and Confidence** — Honest scope boundaries, access constraints, non-executed checks, and calibrated confidence statement.
