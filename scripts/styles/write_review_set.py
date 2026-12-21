#!/usr/bin/env python3
"""Freezes the independent review of e0d0167 as regression sets in fixtures/styles/review/.

Usage: write_review_set.py <review results.tsv> <review routes.tsv>

The review graded 168 dictations (84 for Prompt, 42 each for Casual and Professional) and 38 app
contexts. Its cases were blind; they are spent now and stay as regression cases. Each case keeps
the review's requirement list: its words that the dictation holds, and every number in it,
become terms that must survive, and its tags become asks (`question`, `hedge`, `correction`)
that the score checks. The contexts keep the style the review expected. Run once; the TSV files
are the frozen artifact."""
import csv, pathlib, re, sys

ROOT = pathlib.Path(__file__).resolve().parents[2] / "fixtures" / "styles" / "review"
TAGS = {
    "question": "question",
    "uncertain": "hedge",
    "uncertainty": "hedge",
    "tentative": "hedge",
    "correction": "correction",
}
# Words of a requirement list that only join it.
JOINING = {"a", "an", "the", "of", "for", "to", "in", "on", "at", "and", "or", "is", "be", "it",
           "its", "by", "with", "as", "vs", "versus"}


def words(text):
    return re.findall(r"[a-z0-9]+(?:'[a-z]+)?", text.lower().replace("\u2019", "'"))


def stem(word):
    for suffix in ("ing", "ed", "es", "ly", "s", "d"):
        if word.endswith(suffix) and len(word) - len(suffix) >= 3:
            return word[: -len(suffix)]
    return word


def requirements(text, must_survive):
    said = {stem(w) for w in words(text)} | set(words(text))
    keep, asks = [], []
    for word in must_survive.split():
        low = word.lower().strip(".,")
        if low in TAGS:
            if TAGS[low] not in asks:
                asks.append(TAGS[low])
        elif low not in JOINING and (low in said or stem(low) in said) and low not in keep:
            keep.append(low)
    # Every number the dictation holds must survive too, as written ("7:05", "$1,025.80").
    for number in re.findall(
            r"(?<![A-Za-z0-9.,:])[$]?\d[\d.,:%]*\d%?(?![A-Za-z])|(?<![A-Za-z0-9.,:])\d(?![A-Za-z0-9]|[.,:]\d)",
            text):
        if number not in keep:
            keep.append(number)
    return keep, asks


def main(results, routes):
    ROOT.mkdir(parents=True, exist_ok=True)
    sets = {}
    with open(results) as f:
        for row in csv.DictReader(f, delimiter="\t", quoting=csv.QUOTE_NONE):
            sets.setdefault(row["style"], []).append(row)
    header = (
        "# The independent review of e0d0167, frozen as regression cases: {n} {style} dictations.\n"
        "# Columns: id, input, terms that must survive (' | ' between), fluff (none), asks the\n"
        "# style must keep (' | ' between): question, hedge, correction. Written by\n"
        "# scripts/styles/write_review_set.py from the review's requirement lists. Do not edit to\n"
        "# fit an output.\n"
        "id\tinput\tkeep\tfluff\tasks\n"
    )
    for style, rows in sets.items():
        with open(ROOT / f"{style}.tsv", "w") as out:
            out.write(header.format(n=len(rows), style=style))
            for row in rows:
                keep, asks = requirements(row["input"], row["must_survive"])
                out.write(f"R{style[:2].upper()}{int(row['case']):02d}\t{row['input']}\t"
                          f"{' | '.join(keep)}\t\t{' | '.join(asks)}\n")
        print(style, len(rows))
    with open(routes) as f, open(ROOT / "routing.tsv", "w") as out:
        out.write(
            "# The independent review's 38 app contexts, frozen. Columns: bundle id, AppUserModelID\n"
            "# or exe name; window title; the style that must apply (clean: none).\n"
        )
        count = 0
        for line in f:
            if line.strip():
                out.write(line if line.endswith("\n") else line + "\n")
                count += 1
        print("routing", count)


if __name__ == "__main__":
    main(*sys.argv[1:3])
