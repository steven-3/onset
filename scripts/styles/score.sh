#!/usr/bin/env bash
# Scores one style set through the real engine and local model.
# Usage: score.sh <set> <label> [mode] [cases.tsv]
# Writes .audit/styles/<label>/<set>.{log,tsv}. Uses a fresh INFLECT_HOME and a private pasteboard.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SET="$1"; LABEL="$2"; MODE="${3:-$1}"; FILE="${4:-}"
OUT="$ROOT/.audit/styles/$LABEL"; mkdir -p "$(dirname "$OUT/$SET")"
MODELS="$("$ROOT/scripts/models-dir.sh")"
HOME_DIR="$(mktemp -d)"
trap 'rm -rf "$HOME_DIR"' EXIT
LLM_WORKER="${INFLECT_LLM_WORKER:-$ROOT/target/release/inflect-llm-worker}"
INFLECT_HOME="$HOME_DIR" \
INFLECT_PASTEBOARD="app.onset.styles.$(uuidgen)" \
INFLECT_MODELS_DIR="$MODELS" \
INFLECT_LLM_WORKER="$LLM_WORKER" \
  "$ROOT/target/release/examples/score_styles" --set "$SET" --mode "$MODE" --out "$OUT/$SET.tsv" ${FILE:+--file "$FILE"} > "$OUT/$SET.log" 2>&1
echo "load=$(uptime | sed 's/.*load averages: //')" >> "$OUT/$SET.log"
tail -2 "$OUT/$SET.log"
