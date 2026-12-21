#!/usr/bin/env bash
# Scores every frozen style set, and the private held-out set when it is there, with score.sh.
# Usage: score_all.sh <label>
# Writes .audit/styles/<label>/ and prints one SCORE line per set.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
LABEL="$1"
SCORE="$ROOT/scripts/styles/score.sh"
for set in prompt review/prompt casual review/casual professional review/professional; do
  "$SCORE" "$set" "$LABEL" "$(basename "$set")" | grep SCORE
done
HELDOUT="$ROOT/.audit/styles/heldout.tsv"
if [[ -f "$HELDOUT" ]]; then
  "$SCORE" heldout "$LABEL" prompt "$HELDOUT" | grep SCORE
fi
