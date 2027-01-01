#!/usr/bin/env node
/** [LAYER: UI] */
/**
 * Cross-platform npm CLI launcher for HEAV3NS-MICRO.
 * Resolves a local or cached `heav3ns-micro` binary, or installs it on first run
 * from GitHub Releases / Cargo before forwarding all CLI arguments.
 */

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execFileSync, spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const pkgRoot = path.resolve(__dirname, "..");
const pkg = JSON.parse(fs.readFileSync(path.join(pkgRoot, "package.json"), "utf8"));
const VERSION = pkg.version || "1.1.0";
const REPO = "CardSorting/meowacc-code";

function binaryName() {
  return process.platform === "win32" ? "heav3ns-micro.exe" : "heav3ns-micro";
}

function resolveTargetTriple() {
  const key = `${process.platform}/${process.arch}`;
  switch (key) {
    case "darwin/arm64":
      return "darwin-arm64";
    case "darwin/x64":
      return "darwin-x86_64";
    case "linux/x64":
      return "linux-x86_64";
    case "linux/arm64":
      return "linux-arm64";
    default:
      return null;
  }
}

function isExecutable(filePath) {
  try {
    fs.accessSync(filePath, fs.constants.X_OK);
    return fs.statSync(filePath).isFile();
  } catch {
    return false;
  }
}

function findExistingBinary() {
  const name = binaryName();
  const cacheBin = path.join(os.homedir(), ".heav3ns", "bin", name);
  const candidates = [
    process.env.HEAV3NS_MICRO_BIN,
    path.join(pkgRoot, "target", "release", name),
    path.join(pkgRoot, "target", "debug", name),
    cacheBin,
  ].filter(Boolean);

  for (const candidate of candidates) {
    if (isExecutable(candidate)) return candidate;
  }

  const cargoBin = path.join(os.homedir(), ".cargo", "bin", name);
  if (isExecutable(cargoBin)) return cargoBin;

  return null;
}

function installBinary() {
  const name = binaryName();
  const cacheDir = path.join(os.homedir(), ".heav3ns", "bin");
  const cacheBin = path.join(cacheDir, name);
  fs.mkdirSync(cacheDir, { recursive: true });

  const target = resolveTargetTriple();
  if (target) {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "heav3ns-micro-"));
    try {
      const urls = [
        {
          archive: `meowacc-runtime-${VERSION}-${target}.tar.gz`,
          url: `https://github.com/${REPO}/releases/latest/download/meowacc-runtime-${VERSION}-${target}.tar.gz`,
        },
        {
          archive: `heav3ns-micro-${VERSION}-${target}.tar.gz`,
          url: `https://github.com/${REPO}/releases/download/v${VERSION}/heav3ns-micro-${VERSION}-${target}.tar.gz`,
        },
        {
          archive: `heav3ns-micro-${target}.tar.gz`,
          url: `https://github.com/${REPO}/releases/latest/download/heav3ns-micro-${target}.tar.gz`,
        },
      ];
      for (const item of urls) {
        const archivePath = path.join(tmpDir, item.archive);
        const dl = spawnSync("curl", ["-fsSL", item.url, "-o", archivePath], { stdio: "ignore" });
        if (dl.status === 0 && fs.existsSync(archivePath)) {
          execFileSync("tar", ["-xzf", archivePath, "-C", tmpDir], { stdio: "ignore" });
          const extracted = path.join(tmpDir, name);
          if (fs.existsSync(extracted)) {
            fs.copyFileSync(extracted, cacheBin);
            fs.chmodSync(cacheBin, 0o755);
            return cacheBin;
          }
        }
      }
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  }

  const cargoCheck = spawnSync("cargo", ["--version"], { stdio: "ignore" });
  if (cargoCheck.status === 0) {
    console.error(`[heav3ns-micro] Prebuilt binary unavailable; building v${VERSION} from source via cargo...`);
    execFileSync(
      "cargo",
      ["install", "--git", `https://github.com/${REPO}.git`, "--locked"],
      { stdio: "inherit" }
    );
    const cargoBin = path.join(os.homedir(), ".cargo", "bin", name);
    if (isExecutable(cargoBin)) return cargoBin;
  }

  console.error(
    `[heav3ns-micro] Could not locate or install '${name}'. ` +
      `Install Rust (https://rustup.rs) and run: cargo install --git https://github.com/${REPO}.git`
  );
  process.exit(1);
}

const binPath = findExistingBinary() || installBinary();
const res = spawnSync(binPath, process.argv.slice(2), { stdio: "inherit" });
if (res.error) {
  console.error(`[heav3ns-micro] Failed to launch ${binPath}: ${res.error.message}`);
  process.exit(1);
}
process.exit(res.status ?? 1);
