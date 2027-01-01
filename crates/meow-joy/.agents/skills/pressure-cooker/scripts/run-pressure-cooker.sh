#!/usr/bin/env bash
# Portable PRESSURE-COOKER runner (MAJO: DOWNWARD PRESSURE)
# Wraps `meow-joy pressure` when installed; falls back cleanly with clear diagnostics.
set -euo pipefail

TARGET="."
LEVEL="4"
SESSION_ID=""
OUT_DOSSIER=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --target) TARGET="$2"; shift 2 ;;
    --level) LEVEL="$2"; shift 2 ;;
    --id) SESSION_ID="$2"; shift 2 ;;
    --out) OUT_DOSSIER="$2"; shift 2 ;;
    -h|--help)
      echo "Usage: $0 [--target <dir>] [--level 1..4] [--id <session-id>] [--out <dossier.md>]"
      exit 0
      ;;
    *)
      echo "Unknown argument: $1" >&2
      exit 2
      ;;
  esac
done

MEOW_BIN=""
if command -v meow-joy >/dev/null 2>&1; then
  MEOW_BIN="meow-joy"
elif [[ -x "${TARGET}/target/release/meow-joy" ]]; then
  MEOW_BIN="${TARGET}/target/release/meow-joy"
elif [[ -x "./target/release/meow-joy" ]]; then
  MEOW_BIN="./target/release/meow-joy"
elif [[ -x "./target/debug/meow-joy" ]]; then
  MEOW_BIN="./target/debug/meow-joy"
fi

if [[ -z "${MEOW_BIN}" ]]; then
  echo "[PRESSURE-COOKER] meow-joy binary not found on PATH; run conceptual examination using SKILL.md and explicitly record missing runtime tooling in Stage 0." >&2
  exit 1
fi

INVOKE_ARGS=(pressure invoke "${TARGET}" --level "${LEVEL}" --json)
if [[ -n "${SESSION_ID}" ]]; then
  INVOKE_ARGS+=(--id "${SESSION_ID}")
fi

JSON_OUT="$("${MEOW_BIN}" "${INVOKE_ARGS[@]}")"
RESOLVED_ID="$(printf '%s' "${JSON_OUT}" | sed -n 's/.*"sessionId"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"

echo "[PRESSURE-COOKER] MAJO: DOWNWARD PRESSURE invoked (session=${RESOLVED_ID}, level=${LEVEL})"
"${MEOW_BIN}" pressure status "${RESOLVED_ID}"
"${MEOW_BIN}" pressure gate "${RESOLVED_ID}" || true

if [[ -n "${OUT_DOSSIER}" ]]; then
  "${MEOW_BIN}" pressure dossier "${RESOLVED_ID}" --out "${OUT_DOSSIER}"
  echo "[PRESSURE-COOKER] 14-section dossier written to ${OUT_DOSSIER}"
fi
