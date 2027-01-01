#!/usr/bin/env node
/** [LAYER: UI] */
// HEAV3NS-MICRO Portable Native MEOW-JOY CLI Bridge:
// Resolves in deterministic priority order:
//   1. MEOW_JOY_BIN environment override
//   2. Local vendored release binary (`crates/meow-joy/target/release/meow-joy`)
//   3. `meow-joy` on PATH
//   4. Fallback: builds/runs directly from vendored `crates/meow-joy/Cargo.toml`

import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2);

function resolveMeowJoyBin() {
  const envBin = (process.env.MEOW_JOY_BIN || "").trim();
  if (envBin && fs.existsSync(envBin)) return envBin;

  const localRelease = path.join(root, "crates", "meow-joy", "target", "release", "meow-joy");
  if (fs.existsSync(localRelease)) return localRelease;

  const which = spawnSync("which", ["meow-joy"], { encoding: "utf8" });
  if (which.status === 0 && which.stdout.trim()) {
    return which.stdout.trim();
  }
  return null;
}

const bin = resolveMeowJoyBin();
let res;
if (bin) {
  res = spawnSync(bin, args, { stdio: "inherit", cwd: root });
} else {
  const manifest = path.join(root, "crates", "meow-joy", "Cargo.toml");
  res = spawnSync("cargo", ["run", "--release", "--manifest-path", manifest, "--", ...args], {
    stdio: "inherit",
    cwd: root,
  });
}

if (res.error) {
  console.error(`[meow-joy] Execution failed: ${res.error.message}`);
  process.exit(1);
}
process.exit(res.status ?? 1);
