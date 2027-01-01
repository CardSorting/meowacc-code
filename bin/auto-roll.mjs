#!/usr/bin/env node
/** [LAYER: UI] */
// HEAV3NS-MICRO Auto-Rolling Fixed-Floor Architecture & Proof Gate Engine.
// Evaluates spec/public-gates.matrix.json by default (or .internal/spec/internal-gates.matrix.json
// when invoked with --internal inside the internal workspace), enforcing architectural,
// security, and Repo Rot fixed floors.

import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const publicMatrixPath = path.join(root, "spec", "public-gates.matrix.json");
const internalMatrixPath = path.join(root, ".internal", "spec", "internal-gates.matrix.json");
const stateDir = path.join(root, ".joy-state");
const ledgerPath = path.join(stateDir, "auto-roll-ledger.json");

function runCmd(cmd, cmdArgs) {
  const res = spawnSync(cmd, cmdArgs, { cwd: root, encoding: "utf8", maxBuffer: 20 * 1024 * 1024 });
  return {
    status: res.status ?? 1,
    stdout: res.stdout || "",
    stderr: res.stderr || "",
  };
}

function scanSrcFileLines(maxLines) {
  const srcRoot = path.join(root, "src");
  let maxObserved = 0;
  let oversized = 0;
  const walk = (dir) => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) walk(full);
      else if (entry.isFile() && entry.name.endsWith(".rs")) {
        const raw = fs.readFileSync(full, "utf8").replace(/\r?\n$/, "");
        const lines = raw.length === 0 ? 0 : raw.split("\n").length;
        if (lines > maxObserved) maxObserved = lines;
        if (lines > maxLines) oversized += 1;
      }
    }
  };
  if (fs.existsSync(srcRoot)) walk(srcRoot);
  return { max_src_lines: maxObserved, oversized_src_files: oversized };
}

function parseArchMetrics(maxSrcLines) {
  const txt = runCmd(process.execPath, ["bin/meow-joy.mjs", "arch", "baseline", "."]).stdout;
  const num = (re) => {
    const m = re.exec(txt);
    return m ? Number(m[1]) : -1;
  };
  const sizeStats = scanSrcFileLines(maxSrcLines);
  return {
    outliers: num(/outliers=(\d+)/),
    unbounded_state: num(/unbounded_state=(\d+)/),
    boundary_violations: num(/boundary_violations=(\d+)/),
    files: num(/Workspace:\s+(\d+)\s+files/),
    merkle: (/Merkle:\s+([a-f0-9]+)/.exec(txt) || [])[1] || "",
    ...sizeStats,
  };
}

function parseDoctorMetrics() {
  const res = runCmd(process.execPath, ["bin/meow-joy.mjs", "doctor", ".", "--json"]);
  if (res.status === 0 || res.stdout.trim().startsWith("{")) {
    try {
      const d = JSON.parse(res.stdout);
      const arch = (d.pillars || []).find((p) => p.id === "arch-rot");
      const rotMatch = /Rot\s+([0-9.]+)%/.exec(arch?.summary || "");
      return {
        verdict: d.verdict || "UNKNOWN",
        passCount: Number(d.passCount ?? 0),
        failCount: Number(d.failCount ?? 0),
        rotPct: rotMatch ? Number(rotMatch[1]) : 0,
      };
    } catch {
      // Fallback below
    }
  }
  return { verdict: "ERROR", passCount: 0, failCount: 5, rotPct: 0 };
}

function parseTrustMetrics() {
  const res = runCmd(process.execPath, [
    "bin/meow-joy.mjs",
    "trust",
    "scan",
    ".",
    "--mode",
    "full-audit",
    "--fail-on",
    "high",
    "--json",
  ]);
  try {
    const t = JSON.parse(res.stdout);
    const findings = Array.isArray(t.findings) ? t.findings : [];
    const blocking = findings.filter((f) => {
      const s = String(f.severity || "").toLowerCase();
      return s === "critical" || s === "high";
    }).length;
    return { blocking, total: findings.length, status: t.status || "UNKNOWN", exitOk: res.status === 0 };
  } catch {
    return { blocking: -1, total: -1, status: "PARSE_ERROR", exitOk: false };
  }
}

function scanUiInfraImports() {
  const uiRoot = path.join(root, "src", "ui");
  const offenders = [];
  const infraRe = /\bcrate::(?:\{[^}]*)?infrastructure\b/;
  const walk = (dir) => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) walk(full);
      else if (entry.isFile() && entry.name.endsWith(".rs") && !entry.name.endsWith("_tests.rs")) {
        const lines = fs.readFileSync(full, "utf8").split("\n");
        let pendingCfgTest = false;
        let cfgTestDepth = 0;
        for (let i = 0; i < lines.length; i += 1) {
          const line = lines[i];
          const trimmed = line.trim();
          const opens = (line.match(/\{/g) || []).length;
          const closes = (line.match(/\}/g) || []).length;
          if (cfgTestDepth > 0) {
            cfgTestDepth = Math.max(0, cfgTestDepth + opens - closes);
            continue;
          }
          if (trimmed.startsWith("#[cfg(test)]")) {
            pendingCfgTest = true;
            if (opens > 0) {
              cfgTestDepth = Math.max(0, opens - closes);
              pendingCfgTest = false;
            }
            continue;
          }
          if (pendingCfgTest) {
            if (opens > 0) {
              cfgTestDepth = Math.max(0, opens - closes);
              pendingCfgTest = false;
            } else if (trimmed.endsWith(";")) {
              pendingCfgTest = false;
            }
            continue;
          }
          if (!trimmed.startsWith("//") && infraRe.test(line)) {
            offenders.push(`${path.relative(root, full)}:${i + 1}`);
          }
        }
      }
    }
  };
  if (fs.existsSync(uiRoot)) walk(uiRoot);
  return offenders;
}

function evaluateCapability(cap, arch, uiInfraOffenders) {
  const failures = [];
  for (const chk of cap.checks) {
    if (chk.kind === "file_contains") {
      const full = path.join(root, chk.path);
      if (!fs.existsSync(full)) {
        failures.push(`missing file ${chk.path}`);
        continue;
      }
      const text = fs.readFileSync(full, "utf8");
      if (!text.includes(chk.pattern)) {
        failures.push(`${chk.path} missing '${chk.pattern}'`);
      }
    } else if (chk.kind === "test_proof") {
      const full = path.join(root, chk.path);
      if (!fs.existsSync(full)) {
        failures.push(`missing proof file ${chk.path}`);
        continue;
      }
      const lines = fs.readFileSync(full, "utf8").split("\n");
      const fnIdx = lines.findIndex((l) => l.includes(`fn ${chk.test}(`));
      if (fnIdx < 0) {
        failures.push(`${chk.path} missing behavioral proof fn ${chk.test}()`);
      } else {
        const attrWindow = lines.slice(Math.max(0, fnIdx - 5), fnIdx).join("\n");
        if (attrWindow.includes("#[ignore")) {
          failures.push(`${chk.path} behavioral proof fn ${chk.test}() must not be #[ignore]`);
        }
      }
    } else if (chk.kind === "no_ui_infra_imports") {
      if (uiInfraOffenders.length > 0) {
        failures.push(`production src/ui/->infrastructure imports: ${uiInfraOffenders.join(", ")}`);
      }
    } else if (chk.kind === "arch_metric") {
      const actual = arch[chk.metric];
      if (actual < 0 || actual > chk.max) {
        failures.push(`arch.${chk.metric}=${actual} > max ${chk.max}`);
      }
    }
  }
  return {
    id: cap.id,
    pass: cap.pass,
    name: cap.name,
    satisfied: failures.length === 0,
    failures,
  };
}

function collectFloorFailures(floors, arch, doctor, trust, uiInfraOffenders) {
  const failures = [];
  if (typeof floors.maxUnboundedState === "number" && (arch.unbounded_state < 0 || arch.unbounded_state > floors.maxUnboundedState)) {
    failures.push(`unbounded state ${arch.unbounded_state} (allowed 0..${floors.maxUnboundedState})`);
  }
  if (typeof floors.maxBoundaryViolations === "number" && (arch.boundary_violations < 0 || arch.boundary_violations > floors.maxBoundaryViolations)) {
    failures.push(`boundary violations ${arch.boundary_violations} (allowed 0..${floors.maxBoundaryViolations})`);
  }
  if (!trust.exitOk || trust.blocking !== 0) {
    failures.push(`trust blocking high/critical findings=${trust.blocking}`);
  }
  if (doctor.passCount < floors.minDoctorPassPillars || doctor.failCount > 0) {
    failures.push(`doctor pillars ${doctor.passCount}/5 (fail=${doctor.failCount})`);
  }
  if (doctor.rotPct < floors.minRotIndexPct) {
    failures.push(`rot index ${doctor.rotPct}% < ${floors.minRotIndexPct}%`);
  }
  if (floors.maxSrcFileLines && arch.oversized_src_files > 0) {
    failures.push(`oversized src files ${arch.oversized_src_files} (max ${arch.max_src_lines} > ${floors.maxSrcFileLines})`);
  }
  if (typeof floors.maxUiInfraImports === "number" && uiInfraOffenders.length > floors.maxUiInfraImports) {
    failures.push(`prod src/ui/->infrastructure imports=${uiInfraOffenders.length} > ${floors.maxUiInfraImports}`);
  }
  return failures;
}

function appendPassLedger(entryBase) {
  fs.mkdirSync(stateDir, { recursive: true });
  let ledger = { passes: [] };
  if (fs.existsSync(ledgerPath)) {
    try {
      ledger = JSON.parse(fs.readFileSync(ledgerPath, "utf8"));
    } catch {
      ledger = { passes: [] };
    }
  }
  const entry = { passNumber: ledger.passes.length + 1, ...entryBase };
  ledger.passes.push(entry);
  if (ledger.passes.length > 64) {
    ledger.passes = ledger.passes.slice(-64);
  }
  fs.writeFileSync(ledgerPath, JSON.stringify(ledger, null, 2));
  return entry;
}

function renderPassOutput(entry, evaluated, jsonMode) {
  if (jsonMode) {
    console.log(JSON.stringify({ entry, capabilities: evaluated }, null, 2));
    return;
  }
  const { arch, doctor, trust, floorFailures } = entry;
  console.log(`\n=== HEAV3NS-MICRO FIXED-FLOOR ARCHITECTURE GATE PASS #${entry.passNumber} ===`);
  console.log(
    `Gates: ${entry.parityPct}% (${entry.satisfiedCount}/${entry.totalCapabilities}) | Unbounded: ${arch.unbounded_state} | Cycles: ${arch.boundary_violations} | Oversized src/: ${arch.oversized_src_files} | Trust High/Crit: ${trust.blocking} | Doctor: ${doctor.passCount}/5 (${doctor.verdict}) | Rot: ${doctor.rotPct}%`
  );
  for (const cap of evaluated) {
    const tag = cap.satisfied ? "[PASS]" : "[OPEN]";
    const detail = cap.satisfied ? "" : ` -> ${cap.failures.join("; ")}`;
    console.log(`  ${tag} ${cap.id} (Pass ${cap.pass}) ${cap.name}${detail}`);
  }
  if (floorFailures.length > 0) {
    console.log(`Floor Deficits: ${floorFailures.join(" | ")}`);
  }
  console.log(`Verdict: ${entry.converged ? "CONVERGED" : "ROLL_NEXT_PASS"}`);
}

function main() {
  const args = new Set(process.argv.slice(2));
  const strictMode = args.has("--strict");
  const internalMode = args.has("--internal");
  const recordMode = strictMode || args.has("--record");
  const runVerify = args.has("--verify");
  const runProofs = args.has("--run-proofs");
  const jsonMode = args.has("--json");

  const matrixPath = internalMode && fs.existsSync(internalMatrixPath)
    ? internalMatrixPath
    : publicMatrixPath;
  const matrix = JSON.parse(fs.readFileSync(matrixPath, "utf8"));
  const arch = parseArchMetrics(matrix.fixedFloors.maxSrcFileLines || 800);
  const doctor = parseDoctorMetrics();
  const trust = parseTrustMetrics();
  const uiInfraOffenders = scanUiInfraImports();
  const evaluated = matrix.capabilities.map((cap) => evaluateCapability(cap, arch, uiInfraOffenders));
  const satisfiedCount = evaluated.filter((c) => c.satisfied).length;
  const parityPct = Math.round((satisfiedCount / evaluated.length) * 1000) / 10;

  const floorFailures = collectFloorFailures(matrix.fixedFloors, arch, doctor, trust, uiInfraOffenders);
  let verifyPassed = null;
  if (runProofs) {
    const p = spawnSync("cargo", [
      "test",
      "--test", "meow96_fortress_parity_suite",
      "--test", "meow96_confinement_and_bulkhead_suite",
      "--quiet",
    ], { cwd: root, stdio: "inherit" });
    if (p.status !== 0) floorFailures.push("cargo behavioral proof suites failed");
  }
  if (runVerify) {
    const v = spawnSync(process.execPath, ["bin/verify.mjs"], { cwd: root, stdio: "inherit" });
    verifyPassed = v.status === 0;
    if (!verifyPassed) floorFailures.push("node bin/verify.mjs failed");
  }

  const converged =
    satisfiedCount === evaluated.length &&
    floorFailures.length === 0 &&
    verifyPassed !== false;

  const entryBase = {
    timestamp: new Date().toISOString(),
    parityPct,
    satisfiedCount,
    totalCapabilities: evaluated.length,
    arch,
    doctor,
    trust,
    verifyPassed,
    floorFailures,
    converged,
    pendingCapabilities: evaluated.filter((c) => !c.satisfied).map((c) => c.id),
  };
  const entry = recordMode
    ? appendPassLedger(entryBase)
    : { passNumber: 0, ...entryBase };
  renderPassOutput(entry, evaluated, jsonMode);

  if (strictMode && !converged) {
    process.exit(1);
  }
}

main();
