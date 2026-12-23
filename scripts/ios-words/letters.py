#!/usr/bin/env python3
"""Writes the letter model of the iPhone keyboard from its word file.

    uv run --with numpy scripts/ios-words/letters.py

Run it after build.py. The format is described in apps/ios/Shared/Keys/LetterModel.swift.
"""
import pathlib, struct

import numpy as np

KEYS = pathlib.Path(__file__).resolve().parents[2] / "apps/ios/Keyboard/Keys"


def words():
    data = (KEYS / "words.bin").read_bytes()
    header = struct.unpack("<13I", data[:52])
    count, (_, starts, text, *_) = header[3], header[5:]
    places = struct.unpack(f"<{count + 1}I", data[starts:starts + 4 * (count + 1)])
    for start, end in zip(places, places[1:]):
        word = data[text + start:text + end].decode()
        yield [ord(c) - 96 for c in word.lower() if "a" <= c <= "z"]


def main():
    # Every word counts once: a rare name should look possible too.
    three = np.zeros((27, 27, 27))
    count = 0
    for word in words():
        count += 1
        row = [0, 0] + word + [0]
        for a, b, c in zip(row, row[1:], row[2:]):
            three[a, b, c] += 1
    two, one = three.sum(0), three.sum((0, 1))
    # What was seen seldom leans on pairs, and those on single letters.
    unit = one.sum() / count / 8
    p1 = (one + unit) / (one.sum() + 27 * unit)
    p2 = (two + 10 * unit * p1) / (two.sum(1, keepdims=True) + 10 * unit)
    p3 = (three + 10 * unit * p2) / (three.sum(2, keepdims=True) + 10 * unit)
    steps = np.clip(np.round(-np.log(p3) * 16), 0, 255).astype(np.uint8)
    (KEYS / "letters.bin").write_bytes(steps.tobytes())
    print(f"{count} words, the least likely letter {np.max(-np.log(p3)):.1f}")


main()
