#!/bin/bash
# Speaks every positive case the rules keep (the first round's spoken scripts, the review's
# probes and the reviewer's valid conversions) with macOS `say`, transcribes each clip with the
# default speech model in Raw mode, and scores the rules on what the recognizer wrote against
# the case's expected output.
#
#   BIN=<dir holding inflect and both helpers> scripts/formatting/recognizer_check.sh [OUT_DIR]
#
# Writes OUT_DIR/recognized.tsv (id, kind, model, recognizer text) and OUT_DIR/cases.tsv, then
# prints the scorer's misses and SCORE lines. A miss can be the recognizer's: read each one.
set -euo pipefail
cd "$(dirname "$0")/../.."
out=${1:-.audit/formatting/recognizer}
mkdir -p "$out"
export PATH="$HOME/.cargo/bin:$PATH"
python3 - "$out/scripts.tsv" <<'PY'
import csv, sys
rows = [["id", "kind", "model", "voice", "rate", "script"]]
spoken = list(csv.reader(open("fixtures/formatting/spoken.tsv"), delimiter="\t"))[1:]
rows += [r for r in spoken]
def fixture(path):
    lines = [l for l in open(path) if not l.startswith("#")]
    head = lines[0].rstrip("\n").split("\t")
    return [dict(zip(head, l.rstrip("\n").split("\t"))) for l in lines[1:]]
for case in fixture("fixtures/formatting/probes.tsv"):
    if case["expected"] != "=":
        rows.append([case["id"], case["kind"], "cohere", "Samantha", "180", case["input"]])
for case in fixture("fixtures/formatting/everyday.tsv"):
    if case["judgment"] == "acceptable":
        rows.append([case["id"], "number", "cohere", "Samantha", "180", case["input"]])
csv.writer(open(sys.argv[1], "w"), delimiter="\t", lineterminator="\n").writerows(rows)
PY
MODEL=${MODEL:-cohere} SCRIPTS="$out/scripts.tsv" fixtures/formatting/make-inputs.sh > "$out/recognized.tsv"
python3 - "$out/recognized.tsv" "$out/cases.tsv" <<'PY'
import sys
def fixture(path):
    lines = [l for l in open(path) if not l.startswith("#")]
    head = lines[0].rstrip("\n").split("\t")
    return {d["id"]: d for d in (dict(zip(head, l.rstrip("\n").split("\t"))) for l in lines[1:])}
expected = {}
for path in ["fixtures/formatting/cases.tsv", "fixtures/formatting/probes.tsv"]:
    expected.update({k: v["expected"] for k, v in fixture(path).items()})
expected.update({k: v["expected"] for k, v in fixture("fixtures/formatting/everyday.tsv").items()})
out = ["id\tkind\tsource\tinput\texpected"]
for line in open(sys.argv[1]):
    id_, kind, model, text = line.rstrip("\n").split("\t", 3)
    if id_ in expected:
        out.append(f"{id_}\t{kind}\t{model}-live\t{text}\t{expected[id_]}")
open(sys.argv[2], "w").write("\n".join(out) + "\n")
PY
cargo build --release -q -p inflect-text --example score_formatting
target/release/examples/score_formatting --cases "$out/cases.tsv" | grep -v '^ok' | grep -v '^SCORE everyday'
