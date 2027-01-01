#!/usr/bin/env node
/** [LAYER: UI] */
/**
 * Zero-dependency Public Open-Source Exposure & Leak Guardrail (`node bin/verify-public-surface.mjs`).
 * Ensures that internal implementation methodologies, private dossiers, agent doctrines,
 * commercial playbooks, raw media assets, and local developer paths never enter the public
 * Git tree — while allowing the internal team to keep unmasked docs safely in gitignored
 * local paths (such as `.internal/`).
 */

import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const wantJson = process.argv.includes("--json");

const REQUIRED_GITIGNORE_RULES = [
  "/.internal/",
  "/.agents/",
  "/.claude/",
  "/.cursor/",
  "/.clinerules/",
  "/.gemini/",
  "/.windsurf/",
  "/.vscode/",
  "/.mcp.json",
  "/REPORT-*.md",
  "/evidence/",
  "/reap-case-study/",
  "/public-relations/",
  "/media/",
  "/docs/HARNESS_BENCHMARK_AGENT_HANDOFF.md",
  "/docs/PRESSURE_COOKER_DOSSIER.md",
  "/docs/PARITY_AND_ZENITH_PASSES.md",
  "/docs/PRODUCT_POSITIONING_AND_MONETIZATION.md",
  "/docs/zenith-sovereign-passes/",
  "/docs/*-handoff/",
  "**/*_HANDOFF.md",
  "**/*_DOSSIER.md",
  "**/PRESSURE-COOKER*.MD",
];

const FORBIDDEN_PUBLIC_PATH_PATTERNS = [
  /^\.internal\//,
  /^\.agents\//,
  /^\.claude\//,
  /^\.cursor\//,
  /^\.clinerules\//,
  /^\.gemini\//,
  /^\.windsurf\//,
  /^\.vscode\//,
  /^\.mcp\.json$/,
  /^\.joy\//,
  /^\.ruby-lsp\//,
  /^CLAUDE\.md$/,
  /^GEMINI\.md$/,
  /^native\/\.impeccable\//,
  /^souls\//,
  /^skills\/(adversarial-auditor|computer-use-operator|performance-auditor)\//,
  /^REPORT-.*\.md$/,
  /^(acp|arbiter|use-[0-9]+)\.md$/,
  /^evidence\//,
  /^reap-case-study\//,
  /^public-relations\//,
  /^media\//,
  /^spec\/meow96-/,
  /^crates\/meow-joy\/docs\//,
  /(^|\/)PRESSURE[-_]COOKER[^/]*\.md$/i,
  /^docs\/(HARNESS_BENCHMARK_AGENT_HANDOFF|PRESSURE_COOKER_DOSSIER|PARITY_AND_ZENITH_PASSES|PRODUCT_POSITIONING_AND_MONETIZATION|MEOWACC_COMPANION_DESIGN)\.md$/,
  /^docs\/(zenith-|sovereign-telemetry\/|reap-constrained-edge\/|cua-orchestrator-handoff\/|cua-session-vod-handoff\/|work-coordination-handoff\/|session-context-bridge-handoff\/|edge-roundtrip-reduction\/|harness-evolution-)/,
  /^docs\/.*-handoff\//,
  /^docs\/adr\/00(1[4-9]|[2-9][0-9])-.*\.md$/,
  /^docs\/postmortems\/PM-00[6-9]-.*\.md$/,
  /^docs\/wiki\/(bot-studio-triangulation|heav3ns-pass-design-craft|meow96-fortress)-.*\.md$/,
  /^docs\/papers\/(empirical-benchmarking\.md|meow-.*\.md|assets\/)/,
];

const FORBIDDEN_DOC_CONTENT_RULES = [
  { id: "LOCAL_USER_PATH", re: /\/Users\/bozoegg\b/i, hint: "Hardcoded personal filesystem path" },
  { id: "INTERNAL_SIBLING_REPO", re: /\bMEOW96\b/, hint: "Internal sibling repository reference" },
  { id: "RAW_CHAT_INTRO", re: /EGG\.\s+(I\s+APOLOGIZE|WE\s+ARE\s+NO\s+LONGER)/i, hint: "Unedited internal chat transcript" },
  { id: "INTERNAL_TRIBUNE_CMD", re: /MAJO:\s*DOWNWARD\s+PRESSURE/i, hint: "Internal adversarial methodology trigger" },
  { id: "INTERNAL_PRICING_PLAYBOOK", re: /capy\.ai\/pricing/i, hint: "Internal competitive pricing benchmark" },
  { id: "INTERNAL_PROMO_CODE", re: /\b(NATIVE20|MEOWFOUNDER|STUDIO20)\b/, hint: "Internal commercial promo code" },
  { id: "INTERNAL_DOC_REF", re: /PRESSURE_COOKER_DOSSIER|PARITY_AND_ZENITH_PASSES|HARNESS_BENCHMARK_AGENT_HANDOFF|PRODUCT_POSITIONING_AND_MONETIZATION/, hint: "Reference to internal-only strategy document" },
  { id: "IGNORED_DOTDIR_LINK", re: /\]\([^)]*(\.impeccable|\.internal|\.agents|\.claude|\.cursor)\//, hint: "Markdown link pointing into a gitignored local directory" },
];

const SKIP_CONTENT_SCAN_PREFIXES = [
  "crates/meow-joy/.agents/",
  "skills/galxai-documentation-sovereignty/",
  "bin/verify-public-surface.mjs",
];

function isTextScanCandidate(rel) {
  if (SKIP_CONTENT_SCAN_PREFIXES.some((p) => rel.startsWith(p))) return false;
  const lower = rel.toLowerCase();
  return (
    lower.endsWith(".md") ||
    lower.endsWith(".markdown") ||
    lower === "llms.txt" ||
    lower.startsWith("spec/") ||
    lower.startsWith(".githooks/") ||
    lower.startsWith(".github/")
  );
}

function isSourcePathScanCandidate(rel) {
  if (SKIP_CONTENT_SCAN_PREFIXES.some((p) => rel.startsWith(p))) return false;
  const lower = rel.toLowerCase();
  return (
    lower.endsWith(".rs") ||
    lower.endsWith(".swift") ||
    lower.endsWith(".mjs") ||
    lower.endsWith(".js") ||
    lower.endsWith(".ts") ||
    lower.endsWith(".sh") ||
    lower.endsWith(".yml") ||
    lower.endsWith(".yaml") ||
    lower.endsWith(".toml") ||
    lower.endsWith(".json")
  );
}

function listPublicFiles() {
  const hasGit = fs.existsSync(path.join(root, ".git"));
  if (hasGit) {
    const res = spawnSync("git", ["ls-files", "-z"], { cwd: root, encoding: "utf8", maxBuffer: 20 * 1024 * 1024 });
    if (res.status === 0) {
      return {
        mode: "git",
        files: res.stdout.split("\0").filter(Boolean),
      };
    }
  }
  const files = [];
  const walk = (dir, base = "") => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      if (entry.name === ".git" || entry.name === "target" || entry.name === "node_modules" || entry.name === ".build") {
        continue;
      }
      if (entry.isSymbolicLink()) continue;
      const rel = base ? `${base}/${entry.name}` : entry.name;
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) walk(full, rel);
      else if (entry.isFile()) files.push(rel);
    }
  };
  walk(root);
  return { mode: "fs", files };
}

function checkTrackedIgnored(mode) {
  if (mode !== "git") return [];
  const res = spawnSync("git", ["ls-files", "-ci", "--exclude-standard", "-z"], {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 20 * 1024 * 1024,
  });
  if (res.status !== 0) return [];
  return res.stdout.split("\0").filter(Boolean);
}

function main() {
  const missingGitignoreRules = [];
  const gitignorePath = path.join(root, ".gitignore");
  if (!fs.existsSync(gitignorePath)) {
    missingGitignoreRules.push(".gitignore file missing");
  } else {
    const lines = new Set(
      fs
        .readFileSync(gitignorePath, "utf8")
        .split(/\r?\n/)
        .map((l) => l.trim())
    );
    for (const rule of REQUIRED_GITIGNORE_RULES) {
      if (!lines.has(rule)) missingGitignoreRules.push(rule);
    }
  }

  const { mode, files } = listPublicFiles();
  const trackedIgnored = checkTrackedIgnored(mode);
  const forbiddenPaths = files.filter((rel) =>
    FORBIDDEN_PUBLIC_PATH_PATTERNS.some((re) => re.test(rel))
  );

  const contentLeaks = [];
  let docsScanned = 0;
  for (const rel of files) {
    if (!isTextScanCandidate(rel)) continue;
    const full = path.join(root, rel);
    if (!fs.existsSync(full)) continue;
    docsScanned += 1;
    const raw = fs.readFileSync(full, "utf8");
    const lines = raw.split(/\r?\n/);
    for (let i = 0; i < lines.length; i += 1) {
      for (const rule of FORBIDDEN_DOC_CONTENT_RULES) {
        if (rule.re.test(lines[i])) {
          contentLeaks.push({
            file: rel,
            line: i + 1,
            rule: rule.id,
            hint: rule.hint,
          });
        }
      }
    }
  }

  // Also scan ALL tracked source, script, config, and test files for hardcoded personal developer paths
  for (const rel of files) {
    if (!isSourcePathScanCandidate(rel)) continue;
    const full = path.join(root, rel);
    if (!fs.existsSync(full)) continue;
    const raw = fs.readFileSync(full, "utf8");
    const lines = raw.split(/\r?\n/);
    for (let i = 0; i < lines.length; i += 1) {
      if (/\/Users\/bozoegg\b/i.test(lines[i])) {
        contentLeaks.push({
          file: rel,
          line: i + 1,
          rule: "LOCAL_USER_PATH",
          hint: "Hardcoded personal filesystem path in tracked source/config/script",
        });
      }
    }
  }

  const passed =
    missingGitignoreRules.length === 0 &&
    trackedIgnored.length === 0 &&
    forbiddenPaths.length === 0 &&
    contentLeaks.length === 0;

  const report = {
    passed,
    mode,
    publicFilesAudited: files.length,
    docsScanned,
    missingGitignoreRules,
    trackedIgnoredCount: trackedIgnored.length,
    trackedIgnored: trackedIgnored.slice(0, 25),
    forbiddenPathsCount: forbiddenPaths.length,
    forbiddenPaths: forbiddenPaths.slice(0, 25),
    contentLeaksCount: contentLeaks.length,
    contentLeaks: contentLeaks.slice(0, 25),
  };

  if (wantJson) {
    console.log(JSON.stringify(report, null, 2));
    process.exit(passed ? 0 : 1);
  }

  if (!passed) {
    console.error("======================================================================");
    console.error("  HEAV3NS-MICRO PUBLIC SURFACE EXPOSURE GUARD — FAILED");
    console.error("======================================================================");
    for (const r of missingGitignoreRules) console.error(`  [MISSING .gitignore] ${r}`);
    for (const f of report.trackedIgnored) console.error(`  [TRACKED IGNORED]    ${f}`);
    for (const f of report.forbiddenPaths) console.error(`  [FORBIDDEN PATH]     ${f}`);
    for (const l of report.contentLeaks) {
      console.error(`  [CONTENT LEAK]       ${l.file}:${l.line} (${l.rule}: ${l.hint})`);
    }
    console.error("======================================================================");
    process.exit(1);
  }

  console.log(
    `PUBLIC SURFACE OK — ${report.publicFilesAudited} public files audited (${report.docsScanned} docs/specs scanned, mode=${mode}), 0 tracked ignored files, 0 forbidden internal paths, 0 content/path leaks`
  );
}

main();
