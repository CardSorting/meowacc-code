<!-- [LAYER: UI] -->
# Contributing to HEAV3NS-MICRO

Thank you for contributing to **HEAV3NS-MICRO**. Every change must preserve **5-Zone Joyzoning Conformance** and pass the Rust test, offline Flight Test, and documentation verification suites.

## Architectural Rules

1. **Read [`AGENTS.md`](AGENTS.md) and [`SOUL.md`](SOUL.md) first.**
2. **Zone Header Tags**: Every `.rs` and `.swift` file starts with `// [LAYER: <ZONE>]` at line 1; every `.md` file starts with `<!-- [LAYER: <ZONE>] -->` at line 1.
3. **Module Size Cap**: Keep every file in Tier 1 Optimal (`< 800` lines). Keep `src/domain/` files focused (`<= 3` structs per file, `0%` I/O).
4. **Contractual Sovereignty**: Any new adapter in `src/infrastructure/` consumed by `src/core/` must implement a formal `I<Name>` trait declared in `src/domain/interfaces/`.

## Verification Before Submitting

```bash
cargo test --lib --quiet
cargo run --release -- --flight
cargo run --release -- --smoke
node bin/meow-joy.mjs check . --rot --theme zenith
node bin/docs-check.mjs
node bin/verify-public-surface.mjs
```
