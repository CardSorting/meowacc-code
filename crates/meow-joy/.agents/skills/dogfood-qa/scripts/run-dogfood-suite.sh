#!/usr/bin/env bash
# [LAYER: UI]
# MEOW-JOY Portable Dog Food & QA Verification Harness (Zero External Dependencies)
# Delegates to single-source-of-truth Rust test suites (avoiding dual-language duplication),
# optionally validates the release binary and external repos read-only, and writes
# structured evidence outside target repositories.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
BUILD_MODE="debug"
OUT_DIR="${MEOW_JOY_QA_DIR:-$HOME/.local/state/meow-joy/qa}"
EXTRA_REPO=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --release)
      BUILD_MODE="release"
      shift
      ;;
    --out-dir)
      OUT_DIR="$2"
      shift 2
      ;;
    --extra-repo)
      EXTRA_REPO="$2"
      shift 2
      ;;
    -h|--help)
      echo "Usage: run-dogfood-suite.sh [--release] [--out-dir DIR] [--extra-repo PATH]"
      exit 0
      ;;
    *)
      echo "Unknown argument: $1" >&2
      exit 2
      ;;
  esac
done

RUN_ID="$(date -u +%Y%m%dT%H%M%SZ)"
RUN_DIR="$OUT_DIR/run-$RUN_ID"
mkdir -p "$RUN_DIR"
LOG_FILE="$RUN_DIR/dogfood.log"
: > "$LOG_FILE"

PASS_COUNT=0
FAIL_COUNT=0
CHECKS_JSON=""

record_step() {
  local id="$1"
  local title="$2"
  local status="$3"
  local detail="$4"
  if [[ "$status" == "PASS" ]]; then
    PASS_COUNT=$((PASS_COUNT + 1))
    printf '[PASS] %s — %s (%s)\n' "$id" "$title" "$detail" | tee -a "$LOG_FILE"
  else
    FAIL_COUNT=$((FAIL_COUNT + 1))
    printf '[FAIL] %s — %s (%s)\n' "$id" "$title" "$detail" | tee -a "$LOG_FILE"
  fi
  [[ -n "$CHECKS_JSON" ]] && CHECKS_JSON="${CHECKS_JSON},"
  CHECKS_JSON="${CHECKS_JSON}{\"id\":\"${id}\",\"status\":\"${status}\",\"title\":\"${title}\",\"detail\":\"${detail}\"}"
}

echo "=== MEOW-JOY Dog Food & QA Suite ($RUN_ID) ===" | tee -a "$LOG_FILE"
echo "Repo: $REPO_ROOT | Mode: $BUILD_MODE | Evidence: $RUN_DIR" | tee -a "$LOG_FILE"
cd "$REPO_ROOT"

# Step 1: Static analysis (zero clippy warnings)
if cargo clippy --all-targets -- -D warnings >> "$LOG_FILE" 2>&1; then
  record_step "QA-01" "Clippy static analysis (-D warnings)" "PASS" "0 warnings"
else
  record_step "QA-01" "Clippy static analysis (-D warnings)" "FAIL" "clippy warnings or errors"
fi

# Step 2: Single-source-of-truth Rust test suites (unit + integration + QA regressions + CLI contracts + self-audit)
if cargo test >> "$LOG_FILE" 2>&1; then
  record_step "QA-02" "Rust unit, integration, regression & CLI contract suites" "PASS" "cargo test clean"
else
  record_step "QA-02" "Rust unit, integration, regression & CLI contract suites" "FAIL" "cargo test failed"
fi

# Step 3: Release binary build & Zenith self-audit (only in --release mode)
if [[ "$BUILD_MODE" == "release" ]]; then
  if cargo build --release >> "$LOG_FILE" 2>&1 \
    && "$REPO_ROOT/target/release/meow-joy" check "$REPO_ROOT" --rot --doctor --theme zenith --no-cache >> "$LOG_FILE" 2>&1; then
    record_step "QA-03" "Release binary build & Zenith self-audit" "PASS" "SOVEREIGN release binary"
  else
    record_step "QA-03" "Release binary build & Zenith self-audit" "FAIL" "release build or self-audit failed"
  fi
  BIN="$REPO_ROOT/target/release/meow-joy"
else
  BIN="$REPO_ROOT/target/debug/meow-joy"
fi

# Step 4 (optional): External real-world repo read-only smoke audit
if [[ -n "$EXTRA_REPO" && -d "$EXTRA_REPO" ]]; then
  set +e
  "$BIN" check "$EXTRA_REPO" --rot --doctor --theme zenith --no-cache --json > "$RUN_DIR/extra_repo.json" 2>> "$LOG_FILE"
  EXTRA_RC=$?
  set -e
  if [[ "$EXTRA_RC" -eq 0 || "$EXTRA_RC" -eq 1 ]]; then
    record_step "QA-04" "External real-repo read-only smoke audit" "PASS" "exit=$EXTRA_RC"
  else
    record_step "QA-04" "External real-repo read-only smoke audit" "FAIL" "unexpected crash/usage exit=$EXTRA_RC"
  fi
fi

OVERALL="PASS"
[[ "$FAIL_COUNT" -ne 0 ]] && OVERALL="FAIL"

cat > "$RUN_DIR/summary.json" <<EOF
{
  "runId": "$RUN_ID",
  "buildMode": "$BUILD_MODE",
  "passed": $PASS_COUNT,
  "failed": $FAIL_COUNT,
  "overall": "$OVERALL",
  "checks": [$CHECKS_JSON]
}
EOF

echo "=== Summary: $PASS_COUNT passed, $FAIL_COUNT failed ===" | tee -a "$LOG_FILE"
echo "Artifacts: $RUN_DIR/summary.json | $LOG_FILE"
[[ "$FAIL_COUNT" -eq 0 ]]
