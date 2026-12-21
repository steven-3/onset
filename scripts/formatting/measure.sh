#!/bin/bash
# Scores smart formatting on the text measures: the first round's cases, the review's probes,
# the reviewer's 113 everyday dictations and a mined corpus of written English.
#
#   scripts/formatting/measure.sh [CORPUS.tsv] [OUT_DIR]
#
# CORPUS defaults to .audit/formatting/corpus.tsv, mined first if missing
# (scripts/formatting/mine_corpus.py). OUT_DIR receives corpus-changes.tsv.
set -euo pipefail
cd "$(dirname "$0")/../.."
export PATH="$HOME/.cargo/bin:$PATH"
corpus=${1:-.audit/formatting/corpus.tsv}
out=${2:-.audit/formatting/latest}
if [ ! -f "$corpus" ]; then
    mkdir -p "$(dirname "$corpus")"
    python3 scripts/formatting/mine_corpus.py "$corpus"
fi
cargo build --release -q -p inflect-text --example score_formatting
for mode in clean professional; do
    target/release/examples/score_formatting --mode "$mode" \
        --cases fixtures/formatting/cases.tsv --cases fixtures/formatting/probes.tsv \
        --corpus "$corpus" --out "$out/$mode" | grep '^SCORE'
done
