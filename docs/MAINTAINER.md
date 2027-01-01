<!-- [LAYER: UI] -->
# Maintainer Guide

<p align="center">
  <a href="README.md">Docs Hub</a> ·
  <a href="DOCS_GUIDE.md">Docs Guide</a> ·
  <a href="CI_INTEGRATION.md">CI Integration</a> ·
  <a href="RELEASING.md">Releasing</a> ·
  <a href="CODEBASE_STANDARDS.md">Standards</a>
</p>

Guidelines, automated guardrails, and quality checklists for maintainers of **HEAV3NS-MICRO**.

---

## 1. Quality Gates & Enforcement Commands

Before merging any pull request or cutting a release, maintainers must verify that the full verification gauntlet and native Swift suite exit with code `0`:

```bash
# Gate 1: Unified multi-crate verification gauntlet (4-crate Clippy -D warnings,
#         Rust lib & security/REAP integration tests, telemetry, meow-joy,
#         heav3ns-edge <= 512 KB + wasm32, Doctor, Trust, Docs, Public Surface, Auto-Roll)
node bin/verify.mjs

# Gate 2: Strict fixed-floor architecture & proof gate matrix
node bin/auto-roll.mjs --strict

# Gate 3: Sustained 16-thread composite release soak (0 failures)
node bin/soak-bench.mjs --secs 3 --concurrency 16

# Gate 4: Native macOS AppKit suite (macOS 14+)
swift test --package-path native

# Gate 5: Portable MEOW-JOY, Docs & Public Surface checks
node bin/meow-joy.mjs check . --rot --theme zenith
node bin/meow-joy.mjs trust zenith-review .
node bin/meow-joy.mjs doctor .
node bin/docs-check.mjs
node bin/verify-public-surface.mjs
```

---

## 2. Maintaining Documentation Integrity

HEAV3NS-MICRO enforces Diátaxis documentation standards and institutional memory practices ([ADR-0009](adr/0009-diataxis-documentation-and-knowledge-governance.md)):

### Adding a New Source Module
When adding a new file under `src/`:
1. Place it in the appropriate zone directory (`src/plumbing/`, `src/domain/`, `src/infrastructure/`, `src/core/`, or `src/ui/`).
2. Put `// [LAYER: <ZONE>]` on line 1.
3. Keep the file under 800 lines (`SPI-203`).
4. Update [`docs/PROJECT_MAP.md`](PROJECT_MAP.md) and [`docs/CODE_TO_DOC_MAP.md`](CODE_TO_DOC_MAP.md).

### Recording Public Architectural Decisions
When altering public runtime contracts, wire protocols, or zone boundaries:
1. Create a new ADR in `docs/adr/` using [`docs/adr/0000-adr-template.md`](adr/0000-adr-template.md).
2. Ensure mandatory sections are present (`## Status`, `## Context`, `## Decision`, `## Consequences`, `## Verification`).
3. Add the ADR to [`docs/adr/README.md`](adr/README.md).

### Recording Public Reliability Lessons
When a user-facing reliability edge case is resolved:
1. File a blameless postmortem in `docs/postmortems/` using [`docs/postmortems/0000-postmortem-template.md`](postmortems/0000-postmortem-template.md).
2. Add a deterministic regression test.
3. Add or update the corresponding symptom entry in [`docs/kb/symptom-diagnosis-matrix.md`](kb/symptom-diagnosis-matrix.md).

---

## 3. Automated Guardrail Checks

- `node bin/docs-check.mjs` & `node bin/meow-joy.mjs docs-check .` validate required public documents, 100% `[LAYER: <ZONE>]` tags, Diátaxis hub indexing, mandatory taxonomy sections, and relative Markdown link resolution.
- `node bin/verify-public-surface.mjs` validates that zero internal documents, local machine paths, or gitignored artifacts enter the tracked Git tree.

---

## 4. Pre-Release Checklist

- [ ] `node bin/verify.mjs` passes all multi-crate verification gates (`0` Clippy warnings, all Rust lib, integration, edge, telemetry, and `meow-joy` suites green).
- [ ] `node bin/auto-roll.mjs --strict` reports **`16/16 CONVERGED`** (`0` `unbounded_state`, `0` `boundary_violations`, `0` oversized `src/` files, `0` production `src/ui/ -> infrastructure` edges).
- [ ] `swift test --package-path native` passes on macOS (`0` failures).
- [ ] `node bin/meow-joy.mjs doctor .` and `node bin/meow-joy.mjs trust scan . --mode full-audit --fail-on high` pass with `0` High/Critical findings.
- [ ] `node bin/docs-check.mjs`, `node bin/meow-joy.mjs docs-check .`, and `node bin/verify-public-surface.mjs` exit `0` with `0` broken links and `0` public-surface leaks.
- [ ] Version numbers in `Cargo.toml`, `package.json`, and documentation hubs match, and `CHANGELOG.md` / `ROADMAP.md` are synced.
