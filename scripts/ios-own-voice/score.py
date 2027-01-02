#!/usr/bin/env python3
"""Counts what "Write only my voice" took away: score.py <clips.json> <results.jsonl>

"User" is how many words of the user are missing or wrong, "others" how many words were written
that the user did not say. "Before" is the same recognizer without the setting.
"""

import collections
import json
import re
import sys


def words(text):
    return re.sub(r"[^a-z0-9' ]", " ", text.lower().replace("’", "'")).split()


def errors(said, written):
    """Words of `said` that are missing or wrong, and words of `written` too many."""
    row = [(n, 0, n) for n in range(len(written) + 1)]
    for index, word in enumerate(said, 1):
        new = [(index, index, 0)]
        for place, other in enumerate(written, 1):
            wrong = word != other
            (a, b, c), (d, e, f), (g, h, i) = row[place - 1], row[place], new[-1]
            new.append(min((a + wrong, b + wrong, c), (d + 1, e + 1, f), (g + 1, h, i + 1)))
        row = new
    return row[-1][1:]


def main(clips, results):
    clips = {clip["wav"]: clip for clip in json.load(open(clips))}
    kinds, times = collections.OrderedDict(), []
    for line in open(results):
        result = json.loads(line)
        clip = clips[result["wav"]]
        said = words(clip["user"])
        before, after = errors(said, words(result["before"])), errors(said, words(result["after"]))
        times.append(result["ms"])
        for kind in (clip["kind"], "all"):
            row = kinds.setdefault(kind, [0] * 6)
            for place, value in enumerate((1, len(said), before[0], after[0], before[1], after[1])):
                row[place] += value
    kinds.move_to_end("all")
    print("| | Clips | Words of the user | User, before | after | Others, before | after |\n|---|---|---|---|---|---|---|")
    for kind, row in kinds.items():
        print(f"| {kind} | {' | '.join(map(str, row))} |")
    times.sort()
    print(f"\nLast look after Stop: {times[len(times) // 2]:.0f} ms in the middle, {times[-1]:.0f} ms at most")


if __name__ == "__main__":
    main(*sys.argv[1:3])
