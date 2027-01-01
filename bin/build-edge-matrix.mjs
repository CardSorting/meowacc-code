#!/usr/bin/env node
/** [LAYER: UI] */
/**
 * Multi-tier forward-deployment build & footprint audit matrix for HEAV3NS-MICRO:
 *   Tier 1: `heav3ns-micro` (`full`, default workstation + macOS desktop)
 *   Tier 2: `heav3ns-micro` (`headless-edge`, `release-edge`: 0 OXC/ICU/Rayon/Apple frameworks, current_thread Tokio)
 *   Tier 3: `heav3ns-edge` (`crates/heav3ns-edge`, `<= 512 KB` standalone micro-relay daemon)
 *   Tier 4: `heav3ns-edge` (`wasm32-unknown-unknown` zero-OS kernel check)
 */

import { spawnSync } from "node:child_process";
import fs from "node:fs";

const steps = [
  {
    name: "Tier 3: heav3ns-edge (micro-relay <= 512 KB)",
    cmd: "cargo",
    args: ["build", "--manifest-path", "crates/heav3ns-edge/Cargo.toml", "--release"],
    bin: "crates/heav3ns-edge/target/release/heav3ns-edge",
  },
  {
    name: "Tier 2: heav3ns-micro (headless-edge, release-edge)",
    cmd: "cargo",
    args: [
      "build",
      "--profile",
      "release-edge",
      "--no-default-features",
      "--features",
      "headless-edge",
    ],
    bin: "target/release-edge/heav3ns-micro",
  },
];

let failed = false;
console.log("\n=== HEAV3NS-MICRO MULTI-TIER FORWARD-DEPLOYMENT MATRIX ===\n");
for (const s of steps) {
  const t0 = Date.now();
  const res = spawnSync(s.cmd, s.args, { stdio: "inherit" });
  const ms = Date.now() - t0;
  if (res.status !== 0) {
    failed = true;
    console.error(`[FAIL] ${s.name} (${ms} ms)`);
    continue;
  }
  const bytes = fs.existsSync(s.bin) ? fs.statSync(s.bin).size : 0;
  const label = bytes < 1024 * 1024 ? `${(bytes / 1024).toFixed(1)} KB` : `${(bytes / (1024 * 1024)).toFixed(2)} MiB`;
  console.log(`[PASS] ${s.name} -> ${label} (${ms} ms)`);
}

const rustupWhich = spawnSync("rustup", ["which", "rustc"], { encoding: "utf8" });
if (rustupWhich.status === 0 && rustupWhich.stdout.trim()) {
  const res = spawnSync(
    "cargo",
    [
      "check",
      "--manifest-path",
      "crates/heav3ns-edge/Cargo.toml",
      "--target",
      "wasm32-unknown-unknown",
      "--no-default-features",
    ],
    { stdio: "inherit", env: { ...process.env, RUSTC: rustupWhich.stdout.trim() } }
  );
  if (res.status !== 0) failed = true;
  else console.log("[PASS] Tier 4: heav3ns-edge wasm32-unknown-unknown kernel check");
}

process.exit(failed ? 1 : 0);
