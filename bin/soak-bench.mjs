#!/usr/bin/env node
/** [LAYER: UI] */
// Sustained release concurrency & resilience soak harness for HEAV3NS-MICRO.
// Usage: node bin/soak-bench.mjs [--secs 10] [--concurrency 16]

import { spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

function parseArgs(argv) {
  let secs = "5";
  let concurrency = "16";
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === "--secs" && argv[i + 1]) {
      secs = argv[i + 1];
      i += 1;
    } else if (argv[i] === "--concurrency" && argv[i + 1]) {
      concurrency = argv[i + 1];
      i += 1;
    }
  }
  return { secs, concurrency };
}

function main() {
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
  const { secs, concurrency } = parseArgs(process.argv.slice(2));

  console.log(
    `==> [HEAV3NS-MICRO] Running release concurrency & resilience soak (${secs}s, concurrency=${concurrency})`
  );
  const res = spawnSync(
    "cargo",
    [
      "test",
      "--release",
      "--test",
      "meow96_fortress_parity_suite",
      "test_sustained_resilience_soak_benchmark",
      "--",
      "--ignored",
      "--nocapture",
    ],
    {
      cwd: root,
      stdio: "inherit",
      env: {
        ...process.env,
        HEAV3NS_SOAK_SECS: secs,
        HEAV3NS_SOAK_CONCURRENCY: concurrency,
      },
    }
  );
  process.exit(res.status ?? 1);
}

main();
