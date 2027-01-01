#!/usr/bin/env node
/** [LAYER: UI] */
/**
 * Fail-closed Public Open-Source Release Publisher (`node bin/publish-public.mjs`).
 *
 * Keeps internal development history safely on private `origin` while publishing a
 * 100% verified, zero-leak tree (and scrubbed or squashed history) to the public
 * open-source remote (`meowacc` -> `CardSorting/meowacc-code`).
 *
 * Modes:
 *   --mode scrub-history   Clone into an isolated temp mirror, run `git-filter-repo`
 *                          to strip all internal docs/skills/evidence/media across ALL
 *                          commits and release tags (preserving GitHub Releases), verify
 *                          the scrubbed HEAD, and optionally force-push to public remote.
 *   --mode squash-release  Create a single clean release commit on `public-main` (use
 *                          `--orphan` for a 1-commit genesis reset, or append cleanly on
 *                          top of `meowacc/main` for ongoing releases), verify, and push.
 *
 * Safety defaults:
 *   - Runs in `--dry-run` unless `--push` is explicitly passed.
 *   - Requires `--confirm-reset-public-history` for any force-push (`scrub-history` or `--orphan`).
 *   - Never modifies or deletes `.internal/` or local gitignored developer files.
 */

import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

const SCRUB_EXACT_PATHS = [
  ".internal",
  ".agents",
  ".claude",
  ".cursor",
  ".clinerules",
  ".gemini",
  ".windsurf",
  ".vscode",
  ".mcp.json",
  ".joy",
  ".ruby-lsp",
  "CLAUDE.md",
  "GEMINI.md",
  "native/.impeccable",
  "souls",
  "skills/adversarial-auditor",
  "skills/computer-use-operator",
  "skills/performance-auditor",
  "acp.md",
  "arbiter.md",
  "use-1.md",
  "use-2.md",
  "evidence",
  "reap-case-study",
  "public-relations",
  "media",
  "crates/meow-joy/docs",
  "crates/meow-joy/PRESSURE-COOKER.MD",
  "spec/meow96-parity.matrix.json",
  "spec/internal-gates.matrix.json",
  "docs/HARNESS_BENCHMARK_AGENT_HANDOFF.md",
  "docs/PRESSURE_COOKER_DOSSIER.md",
  "docs/PARITY_AND_ZENITH_PASSES.md",
  "docs/PRODUCT_POSITIONING_AND_MONETIZATION.md",
  "docs/MEOWACC_COMPANION_DESIGN.md",
  "docs/zenith-sovereign-passes",
  "docs/zenith-capability-isolation",
  "docs/sovereign-telemetry",
  "docs/reap-constrained-edge",
  "docs/cua-orchestrator-handoff",
  "docs/cua-session-vod-handoff",
  "docs/work-coordination-handoff",
  "docs/session-context-bridge-handoff",
  "docs/edge-roundtrip-reduction",
  "docs/harness-evolution-v110",
  "docs/papers/empirical-benchmarking.md",
  "docs/papers/assets",
];

const SCRUB_GLOBS = [
  "REPORT-*.md",
  "docs/*-handoff*",
  "docs/zenith-*",
  "docs/adr/001[4-9]-*.md",
  "docs/adr/00[2-9][0-9]-*.md",
  "docs/playbooks/bot-orchestration-*.md",
  "docs/playbooks/cua-*.md",
  "docs/playbooks/heav3ns-pass-*.md",
  "docs/playbooks/live-service-resilience-*.md",
  "docs/playbooks/meow96-fortress-*.md",
  "docs/playbooks/padded-room-*.md",
  "docs/playbooks/reap-constrained-edge-*.md",
  "docs/playbooks/sovereign-telemetry-*.md",
  "docs/playbooks/touchless-storage-*.md",
  "docs/postmortems/PM-00[6-9]-*.md",
  "docs/wiki/bot-studio-triangulation-*.md",
  "docs/wiki/heav3ns-pass-design-craft-*.md",
  "docs/wiki/meow96-fortress-*.md",
  "docs/papers/meow-*.md",
  "docs/visuals/meow96_fortress_*",
  "docs/visuals/heav3ns_pass_*",
  "docs/visuals/heav3ns_decoupled_4lane_ci_*",
  "**/*_HANDOFF.md",
  "**/*_HANDOFF_DOCKET.md",
  "**/*_DOSSIER.md",
  "**/PRESSURE-COOKER*",
  "**/PRESSURE_COOKER*",
];

function parseArgs(argv) {
  const opts = {
    mode: "squash-release",
    remote: "meowacc",
    branch: "main",
    push: false,
    orphan: false,
    confirmReset: false,
    message: "",
    tag: "",
  };
  for (let i = 0; i < argv.length; i += 1) {
    const a = argv[i];
    if (a === "--mode" && argv[i + 1]) {
      opts.mode = argv[++i];
    } else if (a === "--remote" && argv[i + 1]) {
      opts.remote = argv[++i];
    } else if (a === "--branch" && argv[i + 1]) {
      opts.branch = argv[++i];
    } else if (a === "--message" && argv[i + 1]) {
      opts.message = argv[++i];
    } else if (a === "--tag" && argv[i + 1]) {
      opts.tag = argv[++i];
    } else if (a === "--push") {
      opts.push = true;
    } else if (a === "--dry-run") {
      opts.push = false;
    } else if (a === "--orphan") {
      opts.orphan = true;
    } else if (a === "--confirm-reset-public-history") {
      opts.confirmReset = true;
    } else if (a === "-h" || a === "--help") {
      console.log(
        "Usage: node bin/publish-public.mjs --mode <scrub-history|squash-release> [--remote meowacc] [--branch main] [--orphan] [--tag vX.Y.Z] [--message 'msg'] [--dry-run | --push [--confirm-reset-public-history]]"
      );
      process.exit(0);
    }
  }
  return opts;
}

function run(cmd, args, cwd = root, extraEnv = {}, capture = false) {
  const res = spawnSync(cmd, args, {
    cwd,
    encoding: "utf8",
    stdio: capture ? "pipe" : "inherit",
    maxBuffer: 50 * 1024 * 1024,
    env: { ...process.env, ...extraEnv },
  });
  if (res.status !== 0) {
    if (capture && res.stderr) process.stderr.write(res.stderr);
    throw new Error(`Command failed (${res.status}): ${cmd} ${args.join(" ")}`);
  }
  return res.stdout || "";
}

function runPreflightGates() {
  console.log("==> [1/4] Running fail-closed public surface & docs preflight gates...");
  run(process.execPath, ["bin/verify-public-surface.mjs"]);
  run(process.execPath, ["bin/docs-check.mjs"]);
  run(process.execPath, ["bin/meow-joy.mjs", "docs-check", "."]);
}

const REQUIRED_COMPILE_TIME_ASSETS = [
  "skills/galxai-documentation-sovereignty/SKILL.md",
  "crates/meow-joy/.agents/skills/visual-docs/SKILL.md",
  "crates/meow-joy/.agents/skills/pressure-cooker/SKILL.md",
];

function verifyExportedTree(exportDir) {
  console.log(`==> Verifying exported public tree in ${exportDir}...`);
  for (const rel of REQUIRED_COMPILE_TIME_ASSETS) {
    const full = path.join(exportDir, rel);
    if (!fs.existsSync(full)) {
      throw new Error(`Required compile-time include_str! asset missing from exported tree: ${rel}`);
    }
  }
  run(process.execPath, ["bin/verify-public-surface.mjs"], exportDir);
  run(process.execPath, ["bin/docs-check.mjs"], exportDir);
}

function auditMirrorHistoryForLeaks(mirrorDir) {
  const raw = run("git", ["rev-list", "--all", "--objects"], mirrorDir, {}, true);
  const leaked = [];
  const forbiddenPrefixes = [
    ".internal/",
    ".agents/",
    ".claude/",
    ".cursor/",
    ".clinerules/",
    ".gemini/",
    ".windsurf/",
    ".vscode/",
    "evidence/",
    "reap-case-study/",
    "public-relations/",
    "media/",
    "souls/",
    "native/.impeccable/",
    "crates/meow-joy/docs/",
    "docs/zenith-",
    "docs/sovereign-telemetry/",
    "docs/reap-constrained-edge/",
    "docs/cua-orchestrator-handoff/",
    "docs/cua-session-vod-handoff/",
    "docs/work-coordination-handoff/",
    "docs/session-context-bridge-handoff/",
    "docs/edge-roundtrip-reduction/",
    "docs/harness-evolution-v110/",
  ];
  const forbiddenExact = new Set([
    "CLAUDE.md",
    "GEMINI.md",
    ".mcp.json",
    "acp.md",
    "arbiter.md",
    "use-1.md",
    "use-2.md",
    "crates/meow-joy/PRESSURE-COOKER.MD",
    "spec/meow96-parity.matrix.json",
    "docs/PRESSURE_COOKER_DOSSIER.md",
    "docs/PARITY_AND_ZENITH_PASSES.md",
    "docs/HARNESS_BENCHMARK_AGENT_HANDOFF.md",
    "docs/PRODUCT_POSITIONING_AND_MONETIZATION.md",
    "docs/MEOWACC_COMPANION_DESIGN.md",
  ]);
  for (const line of raw.split("\n")) {
    const idx = line.indexOf(" ");
    if (idx === -1) continue;
    const objPath = line.slice(idx + 1).trim();
    if (!objPath) continue;
    if (
      forbiddenExact.has(objPath) ||
      forbiddenPrefixes.some((p) => objPath.startsWith(p)) ||
      /^REPORT-.*\.md$/.test(objPath)
    ) {
      leaked.push(objPath);
      if (leaked.length >= 20) break;
    }
  }
  if (leaked.length > 0) {
    throw new Error(`Scrubbed history still contains forbidden object paths: ${leaked.join(", ")}`);
  }
}

function runScrubHistory(opts) {
  const which = spawnSync("which", ["git-filter-repo"], { encoding: "utf8" });
  if (which.status !== 0 || !which.stdout.trim()) {
    throw new Error("git-filter-repo is required for --mode scrub-history (install: brew install git-filter-repo)");
  }
  const filterRepoBin = which.stdout.trim();

  const dirty = run("git", ["status", "--porcelain"], root, {}, true).trim();
  if (dirty) {
    throw new Error("Working tree has uncommitted changes. Commit your clean public state on 'main' first before running --mode scrub-history.");
  }

  const remoteUrl = run("git", ["remote", "get-url", opts.remote], root, {}, true).trim();
  const tmpBase = fs.mkdtempSync(path.join(os.tmpdir(), "heav3ns-public-scrub-"));
  const mirrorDir = path.join(tmpBase, "repo");
  const verifyDir = path.join(tmpBase, "verify-checkout");

  try {
    console.log(`==> [2/4] Cloning isolated mirror into ${mirrorDir} (local repo & .internal/ untouched)...`);
    run("git", ["clone", "--no-hardlinks", root, mirrorDir]);
    // Bring over all local tags so GitHub Releases remain attached to scrubbed tags
    run("git", ["fetch", "--tags", root], mirrorDir);

    const beforeSize = run("git", ["count-objects", "-vH"], mirrorDir, {}, true);
    const pathsFile = path.join(tmpBase, "scrub-paths.txt");
    const lines = [
      ...SCRUB_EXACT_PATHS,
      ...SCRUB_GLOBS.map((g) => `glob:${g}`),
    ];
    fs.writeFileSync(pathsFile, `${lines.join("\n")}\n`, "utf8");

    console.log("==> [3/4] Running git-filter-repo --invert-paths across all commits & tags...");
    run(filterRepoBin, ["--force", "--invert-paths", "--paths-from-file", pathsFile], mirrorDir);
    run("git", ["gc", "--prune=now", "--aggressive"], mirrorDir);

    const afterSize = run("git", ["count-objects", "-vH"], mirrorDir, {}, true);
    const scrubbedCommits = run("git", ["rev-list", "--count", "HEAD"], mirrorDir, {}, true).trim();
    const scrubbedTags = run("git", ["tag", "-l"], mirrorDir, {}, true).trim().split("\n").filter(Boolean).length;

    // Export scrubbed HEAD into clean verification dir and run public surface + docs-check
    fs.mkdirSync(verifyDir, { recursive: true });
    const tarProc = spawnSync("sh", ["-c", `git archive HEAD | tar -x -C "${verifyDir}"`], {
      cwd: mirrorDir,
      stdio: "inherit",
    });
    if (tarProc.status !== 0) throw new Error("Failed to export scrubbed HEAD for verification");
    verifyExportedTree(verifyDir);
    auditMirrorHistoryForLeaks(mirrorDir);

    console.log("\n=== SCRUBBED PUBLIC MIRROR SUMMARY ===");
    console.log(`Target remote : ${opts.remote} (${remoteUrl})`);
    console.log(`Commits       : ${scrubbedCommits} | Tags preserved: ${scrubbedTags}`);
    const extractPack = (s) => (/size-pack:\s*(.+)/.exec(s) || [])[1] || "unknown";
    console.log(`Pack size     : ${extractPack(beforeSize)} -> ${extractPack(afterSize)}`);

    if (!opts.push) {
      console.log("\n[DRY-RUN COMPLETE] Zero remote changes made.");
      console.log(
        `To force-push scrubbed history & tags to ${opts.remote}, re-run with:\n  node bin/publish-public.mjs --mode scrub-history --remote ${opts.remote} --push --confirm-reset-public-history`
      );
      return;
    }

    if (!opts.confirmReset) {
      throw new Error("Refusing to force-push rewritten history without --confirm-reset-public-history");
    }

    console.log(`==> [4/4] Force-pushing scrubbed main & tags to ${opts.remote} (${remoteUrl})...`);
    run("git", ["remote", "add", "public-target", remoteUrl], mirrorDir);
    run("git", ["push", "--force", "public-target", `HEAD:refs/heads/${opts.branch}`], mirrorDir, {
      HEAV3NS_ALLOW_PUBLIC_PUSH: "1",
    });
    run("git", ["push", "--force", "--tags", "public-target"], mirrorDir, {
      HEAV3NS_ALLOW_PUBLIC_PUSH: "1",
    });
    console.log(`[PUBLISHED] Clean scrubbed history & ${scrubbedTags} tags pushed to ${opts.remote}.`);
  } finally {
    fs.rmSync(tmpBase, { recursive: true, force: true });
  }
}

function runSquashRelease(opts) {
  const dirty = run("git", ["status", "--porcelain"], root, {}, true).trim();
  if (dirty) {
    throw new Error("Working tree has uncommitted changes. Commit your clean state on 'main' first.");
  }

  const remoteUrl = run("git", ["remote", "get-url", opts.remote], root, {}, true).trim();
  const pkg = JSON.parse(fs.readFileSync(path.join(root, "package.json"), "utf8"));
  const commitMsg = opts.message || `release: HEAV3NS-MICRO v${pkg.version} (public open-source release)`;
  const headTree = run("git", ["rev-parse", "HEAD^{tree}"], root, {}, true).trim();

  const tmpBase = fs.mkdtempSync(path.join(os.tmpdir(), "heav3ns-public-squash-"));
  const verifyDir = path.join(tmpBase, "verify-checkout");
  try {
    console.log("==> [2/4] Verifying exported HEAD tree in isolated directory...");
    fs.mkdirSync(verifyDir, { recursive: true });
    const tarProc = spawnSync("sh", ["-c", `git archive HEAD | tar -x -C "${verifyDir}"`], {
      cwd: root,
      stdio: "inherit",
    });
    if (tarProc.status !== 0) throw new Error("Failed to export HEAD tree");
    verifyExportedTree(verifyDir);

    console.log(`==> [3/4] Synthesizing clean ${opts.orphan ? "orphan genesis" : "linear"} public commit on refs/heads/public-main...`);
    const commitArgs = ["commit-tree", headTree, "-m", commitMsg];
    if (!opts.orphan) {
      const parentCheck = spawnSync("git", ["rev-parse", "--verify", `${opts.remote}/${opts.branch}`], {
        cwd: root,
        encoding: "utf8",
      });
      if (parentCheck.status === 0 && parentCheck.stdout.trim()) {
        commitArgs.push("-p", parentCheck.stdout.trim());
      }
    }
    const newCommit = run("git", commitArgs, root, {}, true).trim();
    run("git", ["update-ref", "refs/heads/public-main", newCommit]);

    console.log(`Prepared clean public commit: ${newCommit.slice(0, 12)} (branch: public-main -> ${opts.remote}/${opts.branch})`);
    if (!opts.push) {
      console.log("\n[DRY-RUN COMPLETE] Zero remote changes made.");
      return;
    }
    if (opts.orphan && !opts.confirmReset) {
      throw new Error("Refusing to force-push --orphan reset without --confirm-reset-public-history");
    }

    console.log(`==> [4/4] Pushing public-main to ${opts.remote} (${remoteUrl})...`);
    const pushArgs = ["push"];
    if (opts.orphan) pushArgs.push("--force");
    pushArgs.push(opts.remote, `refs/heads/public-main:refs/heads/${opts.branch}`);
    run("git", pushArgs, root, { HEAV3NS_ALLOW_PUBLIC_PUSH: "1" });
    if (opts.tag) {
      run("git", ["tag", "-f", opts.tag, newCommit], root);
      run("git", ["push", "--force", opts.remote, `refs/tags/${opts.tag}`], root, {
        HEAV3NS_ALLOW_PUBLIC_PUSH: "1",
      });
    }
    console.log(`[PUBLISHED] Clean public commit ${newCommit.slice(0, 12)} pushed to ${opts.remote}/${opts.branch}.`);
  } finally {
    fs.rmSync(tmpBase, { recursive: true, force: true });
  }
}

function main() {
  const opts = parseArgs(process.argv.slice(2));
  runPreflightGates();
  if (opts.mode === "scrub-history") {
    runScrubHistory(opts);
  } else if (opts.mode === "squash-release") {
    runSquashRelease(opts);
  } else {
    throw new Error(`Unknown --mode '${opts.mode}' (expected 'scrub-history' or 'squash-release')`);
  }
}

try {
  main();
} catch (err) {
  console.error(`[publish-public] FAILED: ${err.message}`);
  process.exit(1);
}
