#!/usr/bin/env bash
# [LAYER: UI]
# MEOW-JOY Risk-Based Change-Impact Validation Runner
# Selects the smallest justified validation layer (1-5) from modified files using
# MEOW-JOY's measured blast-radius topology, failing safe to Layer 4 when uncertain.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
EXPLICIT_LAYER=""
FILES_CSV=""
DRY_RUN=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --layer)
      EXPLICIT_LAYER="$2"
      shift 2
      ;;
    --files)
      FILES_CSV="$2"
      shift 2
      ;;
    --dry-run)
      DRY_RUN=1
      shift
      ;;
    -h|--help)
      cat <<'USAGE'
Usage: validate-impact.sh [--files path1,path2,...] [--layer 1|2|3|4|5] [--dry-run]

Layers (adapted to MEOW-JOY's 5-zone blast-radius topology):
  1  Immediate:  cargo check --all-targets (or bash -n for pure shell/doc edits)
  2  Scoped:     Targeted test binary for modified zone (lib / qa_regression / cli_contract)
  3  Boundary:   Full cargo test (unit + integration + regression + CLI contracts + self-audit)
  4  Broad/Safe: cargo clippy --all-targets -- -D warnings + full cargo test
  5  Release:    Layer 4 + cargo build --release + release binary Zenith self-audit
USAGE
      exit 0
      ;;
    *)
      echo "Unknown argument: $1" >&2
      exit 2
      ;;
  esac
done

cd "$REPO_ROOT"

# Collect changed files: explicit --files, else git status if available, else unknown (fail safe -> Layer 4)
CHANGED_FILES=()
if [[ -n "$FILES_CSV" ]]; then
  IFS=',' read -r -a RAW_FILES <<< "$FILES_CSV"
  for f in "${RAW_FILES[@]}"; do
    f="${f#./}"
    [[ -n "$f" ]] && CHANGED_FILES+=("$f")
  done
elif [[ -z "$EXPLICIT_LAYER" ]] && git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  while IFS= read -r line; do
    [[ -n "$line" ]] && CHANGED_FILES+=("$line")
  done < <(git status --porcelain | awk '{print $NF}')
fi

SELECTED_LAYER="$EXPLICIT_LAYER"
SCOPED_CMD=""
RATIONALE=""

if [[ -z "$SELECTED_LAYER" ]]; then
  if [[ "${#CHANGED_FILES[@]}" -eq 0 ]]; then
    SELECTED_LAYER=4
    RATIONALE="No explicit --files and no git diff available; failing safe to Layer 4."
  else
    MAX_RISK=0
    HAS_RUST=0
    HAS_SH=0
    HAS_UI=0
    HAS_LIB=0
    for f in "${CHANGED_FILES[@]}"; do
      case "$f" in
        Cargo.toml|Cargo.lock|stability.config.json|src/lib.rs|src/domain/models.rs|src/domain/interfaces/mod.rs|src/plumbing/code_types.rs|src/plumbing/rot_healer.rs|src/plumbing/path_utils.rs)
          MAX_RISK=4
          HAS_RUST=1
          RATIONALE="High-blast-radius core contract or manifest modified ($f)."
          ;;
        src/core/*|src/infrastructure/*)
          [[ "$MAX_RISK" -lt 3 ]] && MAX_RISK=3 && RATIONALE="Cross-zone orchestrator or persistence adapter modified ($f)."
          HAS_RUST=1
          HAS_LIB=1
          ;;
        src/domain/*|src/plumbing/*|tests/integration_tests.rs|tests/qa_regression_tests.rs|tests/sweep_tests.rs)
          [[ "$MAX_RISK" -lt 2 ]] && MAX_RISK=2 && RATIONALE="Domain/plumbing logic or library test modified ($f)."
          HAS_RUST=1
          HAS_LIB=1
          ;;
        src/ui/*|src/main.rs|tests/cli_contract_tests.rs)
          [[ "$MAX_RISK" -lt 2 ]] && MAX_RISK=2 && RATIONALE="Leaf UI/CLI boundary modified ($f, blast=0)."
          HAS_RUST=1
          HAS_UI=1
          ;;
        *.sh)
          [[ "$MAX_RISK" -lt 1 ]] && MAX_RISK=1 && RATIONALE="Shell script modified ($f); syntax check only."
          HAS_SH=1
          ;;
        *.md|*.yml|*.yaml|.gitignore)
          [[ "$MAX_RISK" -lt 1 ]] && MAX_RISK=1 && RATIONALE="Documentation/config-only change ($f)."
          ;;
        *)
          MAX_RISK=4
          RATIONALE="Unclassified path ($f); failing safe to Layer 4."
          ;;
      esac
    done

    SELECTED_LAYER="$MAX_RISK"
    if [[ "$SELECTED_LAYER" -eq 2 ]]; then
      if [[ "$HAS_LIB" -eq 1 && "$HAS_UI" -eq 1 ]]; then
        SELECTED_LAYER=3
        RATIONALE="Both library and CLI boundary modified; running full cargo test."
      elif [[ "$HAS_UI" -eq 1 ]]; then
        SCOPED_CMD="cargo test --test cli_contract_tests"
      else
        SCOPED_CMD="cargo test --lib --test integration_tests --test qa_regression_tests --test sweep_tests"
      fi
    elif [[ "$SELECTED_LAYER" -eq 1 && "$HAS_RUST" -eq 0 ]]; then
      if [[ "$HAS_SH" -eq 1 ]]; then
        SCOPED_CMD="bash -n .agents/skills/dogfood-qa/scripts/*.sh"
      else
        SCOPED_CMD="true"
      fi
    fi
  fi
fi

run_cmd() {
  echo "+ $*"
  if [[ "$DRY_RUN" -eq 0 ]]; then
    eval "$@"
  fi
}

echo "=== MEOW-JOY Impact Validation: Layer $SELECTED_LAYER ==="
[[ -n "$RATIONALE" ]] && echo "Reason: $RATIONALE"

case "$SELECTED_LAYER" in
  1)
    if [[ -n "$SCOPED_CMD" ]]; then
      run_cmd "$SCOPED_CMD"
    else
      run_cmd "cargo check --all-targets"
    fi
    ;;
  2)
    run_cmd "${SCOPED_CMD:-cargo test --lib --test integration_tests --test qa_regression_tests}"
    ;;
  3)
    run_cmd "cargo test"
    ;;
  4)
    run_cmd "cargo clippy --all-targets -- -D warnings"
    run_cmd "cargo test"
    ;;
  5)
    run_cmd "cargo clippy --all-targets -- -D warnings"
    run_cmd "cargo test"
    run_cmd "cargo build --release"
    run_cmd "./target/release/meow-joy check . --rot --doctor --theme zenith --no-cache"
    ;;
  *)
    echo "Invalid layer: $SELECTED_LAYER (expected 1..5)" >&2
    exit 2
    ;;
esac

echo "=== Layer $SELECTED_LAYER validation PASSED ==="
