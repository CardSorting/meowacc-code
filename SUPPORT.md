<!-- [LAYER: UI] -->
# Support

For operational questions, architecture diagnostics, or troubleshooting:

1. Run the built-in runtime diagnostics (zero API keys required):
   ```bash
   cargo run --release -- --smoke
   cargo run --release -- --flight
   ```
2. Run the portable workspace doctor and documentation checks:
   ```bash
   node bin/meow-joy.mjs doctor .
   node bin/docs-check.mjs
   ```
3. Consult [`AGENTS.md`](AGENTS.md), [`docs/README.md`](docs/README.md), [`docs/GETTING_STARTED.md`](docs/GETTING_STARTED.md), and [`docs/kb/README.md`](docs/kb/README.md).
