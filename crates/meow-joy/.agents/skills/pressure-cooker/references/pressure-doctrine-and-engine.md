# PRESSURE-COOKER — Doctrine, Evidence Rubric, 9-Stage Engine & Termination Gate

## Evidence Classification Rubric (`E0`–`E4`)

Every material finding, scenario, tribunal challenge, and verification claim MUST carry one of the five evidence levels below. Silent promotion to a higher level without matching evidence is strictly forbidden.

| Level | Label | Meaning | Allowed Basis |
| :---: | :--- | :--- | :--- |
| **E0** | **Unknown** | No supporting evidence | Uninspected code, inaccessible runtime, missing telemetry |
| **E1** | **Hypothesis** | Plausible, not established | Threat hypothesis or unconfirmed suspicion |
| **E2** | **Reasoned** | Logically supported analysis | Control-flow/architecture reasoning, design-level proof |
| **E3** | **Demonstrated** | Observed through execution or direct inspection | Direct file read, static scanner hit, executed command/test |
| **E4** | **Independently Verified** | Reproduced or confirmed through an independent verification path | Independent verifier (`verifier != implementer`) reproducing and validating post-remediation |

---

## Mandatory Finding Dispositions (Principle 4 — No Ceremonial Criticism)

Every substantiated, actionable finding MUST receive one of four explicit dispositions:

1. **`remediate`** — Implement authorized root-cause fix and submit to Stage 6 Post-Remediation Assault.
2. **`accept`** — Accept residual risk with **explicit written justification** (cannot be blank).
3. **`defer`** — Defer remediation with both a **named owner** AND an **explicit reassessment/trigger condition**.
4. **`reject`** — Reject finding with **concrete counterevidence** demonstrating why it is invalid or inapplicable.

Unresolved `critical` findings **block** clean termination unless explicitly disclosed with a documented authorization/access limitation and explicit residual risk entry.

---

## Complexity Must Earn Its Existence (Principle 7)

Whenever a remediation introduces a new safeguard, abstraction, or architectural layer, record all five fields:

1. **Failure prevented** — Exact defect or failure mode blocked.
2. **Why existing mechanisms are insufficient** — Concrete gap in current controls.
3. **Operational & maintenance cost** — Runtime overhead, cognitive load, config/migration burden.
4. **New failure modes created** — What can now break because this safeguard exists.
5. **Verification method** — How effectiveness will be demonstrated (`E3`/`E4`).

---

## Stage-by-Stage Execution Checklist

### Stage 0 — Establish Reality
- Record accessible source files/components, available runtime/execution capabilities, test infrastructure, benchmark data, and external dependencies.
- Record **actual actions performed**, **actions NOT performed**, and **unknowns / access limitations**.
- Never pretend to inspect inaccessible files or run unavailable tests.

### Stage 1 — Architectural Dissection
- Decompose responsibilities, boundaries, dependency relationships, state ownership, data flow, execution flow, error propagation, concurrency, configuration, external interfaces, and recovery mechanisms.
- Identify unnecessary coupling, hidden assumptions, accidental complexity, duplicated responsibility, and bottlenecks.
- Challenge whether each abstraction earns its existence.

### Stage 2 — Adversarial Assault
Generate concrete scenarios (never generic warnings) across all applicable categories:
- **Correctness**: incorrect outputs, boundary conditions, state corruption, data inconsistencies, ordering errors, silent failure.
- **Reliability**: partial failure, process interruption, retry storms, duplicate execution, deadlocks, resource exhaustion, recovery failure.
- **Security**: malicious input, privilege escalation, unauthorized operations, secret exposure, data exfiltration, dependency compromise, isolation failures.
- **Distributed execution**: network partitions, timeouts, concurrent writes, stale state, idempotency, inconsistent observations.
- **Agent integrity**: unsupported claims, tool-use misrepresentation, prompt injection, instruction conflicts, false completion, fabricated test results, reviewer conformity, shared blind spots.
- **Operational integrity**: configuration drift, deployment failure, offline dependency assumptions, audit gaps, monitoring blind spots, unrecoverable migrations.

### Stage 3 — Verification Assault
Challenge the verification system itself:
- Do tests exercise claimed behavior? Can tests pass while the implementation is wrong?
- Are critical failure paths missing? Are benchmarks reproducible or contaminated?
- Is the test environment representative? Are independent checks genuinely independent?
- Can the implementer manipulate/selectively report results? Does the reviewer inspect artifacts or merely trust summaries?

### Stage 4 — Downward Pressure Tribunal
Apply all 9 perspectives (see `tribunal-and-dossier-schemas.md`) with concrete technical challenges and strongest counterarguments.

### Stage 5 — Remediation Mandate
- Prioritize by severity, likelihood, blast radius, reversibility, and remediation cost.
- Execute authorized changes where implementation access exists; otherwise write an explicit unimplemented specification.

### Stage 6 — Post-Remediation Assault (No Self-Certification)
Verify independently (`verifier != implementer`):
1. Original defect is addressed.
2. Previously working behavior remains intact.
3. No new regressions appeared.
4. Remediation did not create a worse failure mode.
5. Tests genuinely exercise the corrected behavior.
6. Results are reproducible.
7. Evidence supports the completion claim (`E3`/`E4`).

### Stage 7 — Recursive Pressure
Scrutinize the participating agents, reviewers, auditors, tools, tests, and Pressure-Cooker itself (`meta_reviewer != target_agent`):
- Did the auditor miss something? Did reviewers share assumptions?
- Did a tool fail silently? Did a report overstate evidence?
- Did remediation add unjustified complexity? Did verification overlook its own limitations?

### Stage 8 — Ceiling Determination
Document all 8 elements honestly (never claim perfection or an absolute maximum):
1. Demonstrably strong.
2. Remains weak.
3. Unknown.
4. Prevents further improvement.
5. Fundamental limitations.
6. Implementation choice limitations.
7. Highest-leverage improvements.
8. Evidence that would justify raising the quality assessment.

---

## Seven Termination Conditions (Section VI)

Pressure-Cooker may conclude **only** when all 7 conditions are satisfied:

1. Examination scope is documented (Stage 0 complete).
2. Critical findings are remediated & verified OR explicitly disclosed as unresolved with justification/limits.
3. All remediation completion claims have appropriate supporting evidence (`E3`/`E4`).
4. Regression risks have been examined (Stage 6 completed for remediations).
5. Verification weaknesses have been addressed or explicitly disclosed (Stage 3 complete).
6. Remaining limitations are explicitly documented (Stage 8 complete).
7. Quality ceiling is justified rather than asserted (Stage 8 complete).

Stop cleanly—never manufacture an endless review loop—and record the exact stopping reason:
- `critical_remediated_and_verified`
- `diminishing_returns`
- `evidence_exhausted`
- `authorization_or_access_limit`
