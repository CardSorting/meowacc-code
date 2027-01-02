#!/usr/bin/env node
/** [LAYER: UI] */
/**
 * Unified single-command verification gate for HEAV3NS-MICRO & heav3ns-edge.
 * Enforces (sequentially — never runs two Cargo commands concurrently):
 *   1. MEOW-JOY 5-Zone Joyzoning & Repo Rot (`SOVEREIGN`, 0 blocking violations, 100% SPOTLESS)
 *   2. MEOW-JOY 5-Pillar Doctor + TRUST Security Scan (`--fail-on high`)
 *   3. Ultra-Compact `heav3ns-edge` Release Build (`<= 512 KB` budget) + `--headless-probe` + `wasm32`
 *   4. Zero-Alloc, Fuzz, Interop, Confinement & Bulkhead Proof Suites
 *   5. Multi-Crate Zero-Warning Clippy + Rust Library Unit & Adversarial Suite (skipped in `--quick`)
 *   6. Release Build + Synchronous `--headless-probe` + Empirical Benchmarks (`queue-bench`, `resilience-bench`)
 *   7. Documentation Guardrails (`meow-joy docs-check` + `bin/docs-check.mjs`), Public Surface Exposure Guard (`bin/verify-public-surface.mjs`), & Fixed-Floor Gate Convergence (`bin/auto-roll.mjs --strict`)
 */

import { spawnSync } from "node:child_process";
import fs from "node:fs";

function main() {
  const args = new Set(process.argv.slice(2));
  const quickMode = args.has("--quick");
  const skipFullLib = args.has("--skip-lib");
  const cleanDebug = args.has("--clean-debug");
  const results = [];
  let failed = false;

  function runGate(name, cmd, cmdArgs, opts = {}) {
    const start = Date.now();
    process.stdout.write(`\n[GATE] ${name} ...\n`);
    const proc = spawnSync(cmd, cmdArgs, {
      stdio: opts.capture ? "pipe" : "inherit",
      encoding: "utf8",
      maxBuffer: 20 * 1024 * 1024,
      env: { CARGO_NET_GIT_FETCH_WITH_CLI: "true", ...process.env, ...(opts.env || {}) },
    });
    const elapsedMs = Date.now() - start;
    const ok = proc.status === 0;
    if (!ok) {
      failed = true;
      if (opts.capture) {
        if (proc.stdout) process.stderr.write(proc.stdout.slice(-3000));
        if (proc.stderr) process.stderr.write(proc.stderr.slice(-3000));
      }
    } else if (opts.summaryFilter && proc.stdout) {
      const filtered = proc.stdout
        .split("\n")
        .filter((line) => opts.summaryFilter.test(line))
        .join("\n");
      if (filtered) process.stdout.write(filtered + "\n");
    }
    results.push({ name, ok, elapsedMs, status: proc.status });
    process.stdout.write(
      `[${ok ? "PASS" : "FAIL"}] ${name} (${elapsedMs} ms, exit=${proc.status})\n`
    );
    return { ok, stdout: proc.stdout || "", stderr: proc.stderr || "", elapsedMs };
  }

  // Gate 1: MEOW-JOY Joyzoning, Repo Rot, 5-Pillar Doctor & Trust Scan (via portable bin/meow-joy.mjs)
  runGate(
    "MEOW-JOY Joyzoning + Repo Rot",
    process.execPath,
    ["bin/meow-joy.mjs", "check", ".", "--rot", "--theme", "zenith"],
    { capture: true, summaryFilter: /^(MEOW-JOY|Status:|Files:|Perf:|Repo Rot Index:)/ }
  );
  runGate("MEOW-JOY 5-Pillar Doctor", process.execPath, [
    "bin/meow-joy.mjs",
    "doctor",
    ".",
  ]);
  runGate("MEOW-JOY Trust Security Scan (--fail-on high)", process.execPath, [
    "bin/meow-joy.mjs",
    "trust",
    "scan",
    ".",
    "--mode",
    "full-audit",
    "--fail-on",
    "high",
  ]);

  // Gate 2: Test & build ultra-compact heav3ns-edge (<= 512 KB budget) & verify --headless-probe + wasm32
  runGate("heav3ns-edge T3 Zero-Alloc & 2,048-Iter Fuzz Tests", "cargo", [
    "test",
    "--manifest-path",
    "crates/heav3ns-edge/Cargo.toml",
    "--quiet",
  ]);
  const edgeBuild = runGate("Build heav3ns-edge Release (<= 512 KB budget)", "cargo", [
    "build",
    "--manifest-path",
    "crates/heav3ns-edge/Cargo.toml",
    "--release",
  ]);
  const edgeBin = "crates/heav3ns-edge/target/release/heav3ns-edge";
  if (edgeBuild.ok && fs.existsSync(edgeBin)) {
    const edgeBytes = fs.statSync(edgeBin).size;
    const edgeKb = (edgeBytes / 1024).toFixed(1);
    process.stdout.write(`[METRIC] heav3ns-edge binary size = ${edgeKb} KB (${edgeBytes} B)\n`);
    if (edgeBytes > 512 * 1024) {
      failed = true;
      process.stderr.write(`[BUDGET FAIL] heav3ns-edge (${edgeKb} KB) exceeded 512 KB cap!\n`);
    }
    runGate("heav3ns-edge --headless-probe", `./${edgeBin}`, ["--headless-probe"], { capture: true });
  }

  const rustupWhich = spawnSync("rustup", ["which", "rustc"], { encoding: "utf8" });
  if (rustupWhich.status === 0 && rustupWhich.stdout.trim()) {
    runGate(
      "heav3ns-edge wasm32-unknown-unknown Kernel Check",
      "cargo",
      [
        "check",
        "--manifest-path",
        "crates/heav3ns-edge/Cargo.toml",
        "--target",
        "wasm32-unknown-unknown",
        "--no-default-features",
      ],
      { env: { RUSTC: rustupWhich.stdout.trim() } }
    );
  }

  // Gate 3: Zero-Alloc, Fuzz, Interop, Confinement & Bulkhead Proof Suites + Telemetry Sub-Crate
  runGate("Zero-Alloc, Fuzz, Interop, Confinement & Bulkhead Suites", "cargo", [
    "test",
    "--test",
    "reap_zero_alloc_gate",
    "--test",
    "reap_pass3_zero_alloc_gate",
    "--test",
    "reap_adversarial_fuzz",
    "--test",
    "reap_cross_binary_interop",
    "--test",
    "meow96_fortress_parity_suite",
    "--test",
    "meow96_confinement_and_bulkhead_suite",
    "--quiet",
  ]);
  runGate("heav3ns-telemetry Sub-Crate Test Suite", "cargo", [
    "test",
    "--manifest-path",
    "crates/heav3ns-telemetry/Cargo.toml",
    "--quiet",
  ]);
  runGate("meow-joy Sub-Crate Test Suite (default features)", "cargo", [
    "test",
    "--manifest-path",
    "crates/meow-joy/Cargo.toml",
    "--quiet",
  ]);

  // Gate 4: Zero-Warning Multi-Crate Clippy + Full Rust Library Suite
  if (!quickMode && !skipFullLib) {
    runGate("Workspace Clippy Gate (--all-targets -D warnings)", "cargo", [
      "clippy",
      "--all-targets",
      "--no-deps",
      "--",
      "-D",
      "warnings",
    ]);
    runGate("heav3ns-edge Clippy Gate (-D warnings)", "cargo", [
      "clippy",
      "--manifest-path",
      "crates/heav3ns-edge/Cargo.toml",
      "--all-targets",
      "--no-deps",
      "--",
      "-D",
      "warnings",
    ]);
    runGate("heav3ns-telemetry Clippy Gate (-D warnings)", "cargo", [
      "clippy",
      "--manifest-path",
      "crates/heav3ns-telemetry/Cargo.toml",
      "--all-targets",
      "--no-deps",
      "--",
      "-D",
      "warnings",
    ]);
    runGate("meow-joy Clippy Gate (default features -D warnings)", "cargo", [
      "clippy",
      "--manifest-path",
      "crates/meow-joy/Cargo.toml",
      "--all-targets",
      "--no-deps",
      "--",
      "-D",
      "warnings",
    ]);
    runGate("Rust Library Unit & Adversarial Suite", "cargo", [
      "test",
      "--lib",
      "--quiet",
    ]);
  }

  // Gate 5: Release Build, Pre-Tokio Sync --headless-probe & Empirical Benchmarks
  if (!quickMode) {
    const buildFull = runGate("Release Build (default full)", "cargo", [
      "build",
      "--release",
      "--bin",
      "heav3ns-micro",
    ]);
    if (buildFull.ok && fs.existsSync("target/release/heav3ns-micro")) {
      const fullBytes = fs.statSync("target/release/heav3ns-micro").size;
      process.stdout.write(
        `[METRIC] heav3ns-micro (full) binary size = ${(fullBytes / (1024 * 1024)).toFixed(2)} MiB\n`
      );
      const probe = runGate(
        "heav3ns-micro Pre-Tokio --headless-probe",
        "./target/release/heav3ns-micro",
        ["--headless-probe", "--resource-profile", "micro-edge"],
        { capture: true }
      );
      if (probe.ok) {
        try {
          const parsed = JSON.parse(probe.stdout);
          process.stdout.write(
            `[METRIC] headless-probe preTokioSync=${parsed.preTokioSync} elapsed=${parsed.probeElapsedUs} us\n`
          );
        } catch (e) {
          failed = true;
          process.stderr.write(`[PARSE FAIL] headless-probe JSON: ${e.message}\n`);
        }
      }

      const qb = runGate(
        "Queue Benchmark (5,000 jobs)",
        "./target/release/heav3ns-micro",
        ["queue-bench", "--iterations", "5000"],
        { capture: true }
      );
      if (qb.ok) {
        try {
          const parsed = JSON.parse(qb.stdout);
          const e2e = parsed?.report?.endToEndJobsPerSec ?? 0;
          process.stdout.write(
            `[METRIC] queue-bench endToEndJobsPerSec = ${e2e.toFixed(0)} jobs/s\n`
          );
          if (e2e < 40000) {
            failed = true;
            process.stderr.write(
              `[BUDGET FAIL] queue-bench e2e (${e2e}) below raised floor 40,000 jobs/s\n`
            );
          }
        } catch (e) {
          failed = true;
          process.stderr.write(`[PARSE FAIL] queue-bench JSON: ${e.message}\n`);
        }
      }

      const rb = runGate(
        "Resilience Benchmark (2,000 iters)",
        "./target/release/heav3ns-micro",
        ["resilience-bench", "--iterations", "2000"],
        { capture: true }
      );
      if (rb.ok) {
        try {
          const parsed = JSON.parse(rb.stdout);
          const eqOps = parsed?.equilibrium?.opsPerSec ?? 0;
          const seqOps = parsed?.sequenceGuard?.opsPerSec ?? 0;
          const livOps = parsed?.livenessGuard?.opsPerSec ?? 0;
          const busOps = parsed?.stripedSessionBus?.opsPerSec ?? 0;
          const abOps = parsed?.actionBudget?.opsPerSec ?? 0;
          process.stdout.write(
            `[METRIC] resilience-bench eq=${eqOps.toFixed(0)} seq=${seqOps.toFixed(0)} liv=${livOps.toFixed(0)} bus=${busOps.toFixed(0)} ab=${abOps.toFixed(0)} ops/s\n`
          );
        } catch (e) {
          failed = true;
          process.stderr.write(`[PARSE FAIL] resilience-bench JSON: ${e.message}\n`);
        }
      }
    }
  }

  // Preserve Cargo's incremental debug caches by default so repeated verify runs finish in
  // seconds instead of recompiling 200+ crates from scratch; pass `--clean-debug` to reclaim disk.
  if (cleanDebug) {
    for (const debugDir of [
      "target/debug",
      "crates/heav3ns-edge/target/debug",
      "crates/heav3ns-telemetry/target/debug",
      "crates/meow-joy/target/debug",
    ]) {
      if (fs.existsSync(debugDir)) {
        fs.rmSync(debugDir, { recursive: true, force: true });
      }
    }
  }

  // Gate 6: Documentation Guardrails, Public Exposure Guard & Fixed-Floor Gate Convergence
  runGate("MEOW-JOY Docs Check", process.execPath, ["bin/meow-joy.mjs", "docs-check", "."]);
  runGate("Repository Diataxis Docs Guardrails", process.execPath, ["bin/docs-check.mjs"]);
  runGate("Public Surface Exposure & Leak Guard", process.execPath, [
    "bin/verify-public-surface.mjs",
  ]);
  runGate("Fixed-Floor Architecture Gate Convergence", process.execPath, [
    "bin/auto-roll.mjs",
    "--strict",
  ]);

  process.stdout.write("\n" + "=".repeat(74) + "\n");
  process.stdout.write("  HEAV3NS-MICRO UNIFIED VERIFY SUMMARY\n");
  process.stdout.write("=".repeat(74) + "\n");
  for (const r of results) {
    process.stdout.write(
      `  [${r.ok ? "PASS" : "FAIL"}] ${r.name.padEnd(54)} ${String(r.elapsedMs).padStart(6)} ms\n`
    );
  }
  process.stdout.write("=".repeat(74) + "\n");

  process.exit(failed ? 1 : 0);
}

main();
