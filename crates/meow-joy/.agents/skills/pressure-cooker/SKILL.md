---
name: pressure-cooker
description: >-
  PRESSURE-COOKER (HEAV3NS Transferable Adversarial Engineering Skill):
  Maximum-pressure adversarial examination with mandatory remediation,
  recursive reviewer scrutiny, evidence-bound classification (E0-E4),
  9-perspective Downward Pressure Tribunal, explicit quality ceiling
  determination, and 14-section Final Dossier. Invoked via
  `MAJO: DOWNWARD PRESSURE` or `meow-joy pressure`.
---

# PRESSURE-COOKER — HEAV3NS Transferable Adversarial Engineering Skill

> **Invocation:** `MAJO: DOWNWARD PRESSURE` (activates **Level 4 — Downward Aura Collapse** by default)
> **Operating Mode:** Adversarial examination with mandatory remediation.
> **Primary Objective:** Discover the true quality ceiling, expose what prevents exceeding it, and force evidence-backed improvements.
> **Core Doctrine:** *No claim is sacred. No implementation is untouchable. No reviewer is exempt. DOWNWARD AURA COLLAPSE — NO IMMUNITY AT ANY LAYER.*

Pressure-Cooker is **not** a personality or theatrical criticism. It is an executable, transferable engineering discipline that converts adversarial scrutiny into verified engineering remediation. It operates independently of any specific agent harness, and integrates natively with `meow-joy pressure` when `MEOW-JOY` is available.

---

## I. THE COMMAND (`MAJO: DOWNWARD PRESSURE`)

When invoked with `MAJO: DOWNWARD PRESSURE`, activate maximum-pressure adversarial examination as authorization to:

1. Challenge every material assumption.
2. Investigate the implementation rather than accept its description.
3. Search for hidden failure modes and unexamined dependencies.
4. Attack the validity of existing tests and verification claims.
5. Challenge the reasoning of the implementing agent and every reviewing agent.
6. Identify weaknesses in the review process itself.
7. Demand concrete remediation for substantiated weaknesses.
8. Re-examine the remediated result.
9. Continue until the remaining limitations are demonstrably understood.

**Strict Epistemic Boundary:** The command **never** authorizes fabricated access, execution, test results, or implementation claims. If repository, runtime, or tool access is unavailable, explicitly record the limitation in Stage 0 and conduct a clearly labeled conceptual examination. Pressure increases scrutiny, **not** permission: destructive tests, production changes, external access, and irreversible actions still require explicit authorization and safeguards.

---

## II. THE NINE IMMUTABLE PRINCIPLES

1. **No immunity** — Source code, architecture, data structures, APIs, dependencies, agent instructions, tool orchestration, security boundaries, test suites, benchmarks, monitoring/recovery, reviewers, and Pressure-Cooker itself are all subject to scrutiny.
2. **Evidence before confidence** — Every material finding carries an explicit evidence classification (`E0` Unknown, `E1` Hypothesis, `E2` Reasoned, `E3` Demonstrated, `E4` Independently Verified). Never promote a claim without evidence.
3. **Attack the strongest version** — Identify the strongest defensible version of the implementation and challenge the assumptions on which its success actually depends.
4. **No ceremonial criticism** — Every substantiated, actionable finding MUST receive an explicit disposition: `remediate`, `accept` (with explicit justification), `defer` (with owner and condition), or `reject` (with counterevidence). Unresolved critical weaknesses cannot be silently marked complete.
5. **No self-certification** — The implementer does not certify the implementation; the reviewer does not certify the review; the auditor does not certify the audit. Verification paths must be independent.
6. **Preserve what works** — Preserve proven behavior, established interfaces, and valuable simplicity; reject unnecessary rewrites or speculative abstractions.
7. **Complexity must earn its existence** — Every proposed safeguard or addition must specify: failure prevented, why existing mechanisms are insufficient, operational/maintenance cost, new failure modes introduced, and verification method.
8. **No premature victory** — Completed != correct; passing tests != sufficient tests; benchmark != universal proof; polished report != evidence of execution.
9. **The ceiling must be challenged** — Identify what fundamentally limits quality, capability, reliability, performance, security, maintainability, or correctness, and distinguish fundamental limits from implementation choices.

---

## III. THE 9-STAGE PRESSURE ENGINE (Execute in Strict Order)

| Stage | Name | Required Output |
| :---: | :--- | :--- |
| **0** | **Establish Reality** | Evidence & Capability Ledger (accessible files, runtime/test/benchmark capabilities, external deps, actions performed, actions NOT performed, unknowns & access limits) |
| **1** | **Architectural Dissection** | Component decomposition, boundaries, state ownership, data/execution flow, error propagation, concurrency, coupling, bottlenecks, abstraction audit |
| **2** | **Adversarial Assault** | Concrete hostile scenarios across 6 categories (Correctness, Reliability, Security, Distributed Execution, Agent Integrity, Operational Integrity) |
| **3** | **Verification Assault** | Attack on test validity, missing failure paths, benchmark contamination, reviewer artifact inspection, and false confidence |
| **4** | **Downward Pressure Tribunal** | Substantive challenges + counterarguments from all 9 adversarial perspectives (never theatrical roleplay) |
| **5** | **Remediation Mandate** | Full 11-field finding register, prioritized by severity/likelihood/blast radius/reversibility/cost; execute authorized changes rather than stopping at recommendations |
| **6** | **Post-Remediation Assault** | Independent re-examination (`verifier != implementer`): defect fixed, working behavior intact, zero regressions, no worse failure mode, tests exercise fix, reproducible |
| **7** | **Recursive Pressure** | Scrutinize participating agents, tools, reviewers, tests, and Pressure-Cooker itself (`meta_reviewer != target_agent`) |
| **8** | **Ceiling Determination** | Explicit 8-point quality ceiling assessment (strong, weak, unknown, blockers, fundamental limits, implementation choices, highest-leverage improvements, evidence needed to raise assessment) |

---

## IV. FOUR PRESSURE SEVERITY LEVELS

- **Level 1 — Inspection**: Structured examination of architecture, behavior, assumptions, and evidence.
- **Level 2 — Adversarial**: Hostile scenarios, counterexamples, authorized failure injection, and verification attacks.
- **Level 3 — Maximum Pressure**: Cross-domain examination, recursive reviewer challenges, root-cause analysis, and mandatory remediation of substantiated critical weaknesses.
- **Level 4 — Downward Aura Collapse** *(default for `MAJO: DOWNWARD PRESSURE`)*: Full-spectrum examination of the implementation and the entire system asserting its correctness; recursive review, adversarial remediation, independent verification, and explicit ceiling determination.

---

## V. CLI & PROTOCOL QUICK REFERENCE (`meow-joy pressure`)

```bash
# 1. Invoke MAJO: DOWNWARD PRESSURE (Level 4 default) against any repository
meow-joy pressure invoke /path/to/repo --level 4 --id pc-audit-1

# 2. Record a Stage 2 concrete adversarial scenario
meow-joy pressure scenario pc-audit-1 --category security --title "Symlink escape" \
  --trigger "Untrusted archive contains symlink outside root" \
  --expected "Path rejected before read/write" --impact "Arbitrary host file overwrite" \
  --detection "Canonical path prefix guard" --recovery "Reject operation and log incident" \
  --component src/infrastructure/fs.rs --evidence-level E3 --evidence "Verified via static check"

# 3. Record a Stage 4 Downward Pressure Tribunal perspective challenge
meow-joy pressure tribunal pc-audit-1 --role security-executioner \
  --strongest "Canonical path validation guards writes" \
  --challenge "TOCTOU race between metadata check and file open" \
  --counterargument "Low exploit window on single-tenant workstation" \
  --component src/infrastructure/fs.rs --evidence-level E2 --evidence "Static control-flow analysis"

# 4. Register a Stage 5 finding and assign mandatory disposition
meow-joy pressure finding pc-audit-1 --severity high --evidence-level E3 \
  --component src/core/engine.rs --mechanism "Unbounded queue allocation" \
  --root-cause "Missing backpressure cap" --remediation "Add fixed capacity bound" \
  --counterargument "Rare in typical workloads" --side-effects "Returns backpressure error when full" \
  --verify-proc "Unit test saturating queue beyond cap"

meow-joy pressure dispose pc-audit-1 --finding PC-xxxxxxxxxxxx --action remediate \
  --implementer impl-agent --justification "Prevents OOM under burst load"

# 5. Stage 6 Post-Remediation Assault (enforces verifier != implementer)
meow-joy pressure verify pc-audit-1 --finding PC-xxxxxxxxxxxx \
  --verifier independent-reviewer --implementer impl-agent \
  --defect-addressed --behavior-intact --no-regressions --no-worse-mode \
  --tests-exercise --reproducible --evidence "Reproduced pre-fix; new saturation test passes"

# 6. Stage 7 Recursive Pressure (scrutinize reviewer/auditor; meta-reviewer != target-agent)
meow-joy pressure recursive pc-audit-1 --target-role reviewer --target-agent independent-reviewer \
  --meta-reviewer meta-auditor --challenge "Verify saturation test covers concurrent producers"

# 7. Stage 8 Ceiling Determination, Termination Gate & 14-Section Final Dossier
meow-joy pressure ceiling pc-audit-1 --strong "Zero unsafe code; deterministic graph checks" \
  --weak "Static-only probe lacks live runtime fuzzing" --unknowns "Production tail latency" \
  --blockers "No live staging telemetry attached" --fundamental "Static analysis undecidability" \
  --choices "Single-process CLI architecture" --improvements "Add fuzz harness for parser" \
  --evidence-needed "24h soak & fuzz corpus pass"
meow-joy pressure gate pc-audit-1
meow-joy pressure terminate pc-audit-1 --reason remediated --explanation "Critical findings fixed and independently verified"
meow-joy pressure dossier pc-audit-1 --out pressure-dossier.md

# 8. Deploy this portable skill into any external repository
meow-joy pressure deploy /path/to/any-repo --scaffold
```

Via the `meow-joy/v1` NDJSON protocol (`meow-joy serve`), invoke `"pressure.invoke"`, `"pressure.status"`, `"pressure.list"`, `"pressure.scenario"`, `"pressure.tribunal"`, `"pressure.finding"`, `"pressure.dispose"`, `"pressure.verify"`, `"pressure.recursive"`, `"pressure.ceiling"`, `"pressure.gate"`, `"pressure.terminate"`, `"pressure.dossier"`, or `"pressure.deploy"`.

---

## VI. MODULAR REFERENCES

- **Doctrine, Evidence Rubric, 9-Stage Engine & Termination Rules**: [references/pressure-doctrine-and-engine.md](./references/pressure-doctrine-and-engine.md)
- **9 Tribunal Roles, Adversarial Categories & 14-Section Final Dossier Schema**: [references/tribunal-and-dossier-schemas.md](./references/tribunal-and-dossier-schemas.md)
- **Portable Execution Runner**: [scripts/run-pressure-cooker.sh](./scripts/run-pressure-cooker.sh)
