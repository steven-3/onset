#!/usr/bin/env python3
"""Compare the exact transcripts of two harness runs of one suite.

WER ignores case and punctuation, so it cannot see a false sentence break. This prints every
clip whose text differs between two labels and exits 1 when `--strict` is given and any differ.

Usage: textdiff.py <label-a> <label-b> <suite> [--strict]
"""

import json
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2] / ".audit" / "hillclimb"


def rows(label, suite):
    summary = json.loads((ROOT / label / suite / "summary.json").read_text())
    return {row["clip"]: row["text"] for row in summary["rows"]}


def main():
    args = [a for a in sys.argv[1:] if a != "--strict"]
    if len(args) != 3:
        sys.exit(__doc__)
    label_a, label_b, suite = args
    a, b = rows(label_a, suite), rows(label_b, suite)
    differ = 0
    for clip in sorted(a.keys() | b.keys()):
        if clip not in a or clip not in b:
            differ += 1
            print(f"ONLY IN {label_a if clip in a else label_b}: {clip}")
        elif a[clip] != b[clip]:
            differ += 1
            print(f"DIFF {clip}\n  {label_a}: {a[clip]}\n  {label_b}: {b[clip]}")
    print(f"{suite}: {len(a)} clips, {differ} differ ({label_a} vs {label_b})")
    if differ and "--strict" in sys.argv:
        sys.exit(1)


if __name__ == "__main__":
    main()
