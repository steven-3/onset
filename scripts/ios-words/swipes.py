#!/usr/bin/env python3
"""Turns the swipes people gave to swipe.futo.org into what training and the tests read.

    uv run --with orjson --with numpy scripts/ios-words/swipes.py <folder>

Writes <folder>/train.npz, dev.npz and test.npz (5 GB are streamed, nothing else is kept) and
apps/ios/Tests/Keys/human-swipes.bin, 600 swipes from the test part. The parts share no person.
Data: https://huggingface.co/datasets/futo-org/swipe.futo.org, MIT.
"""
import array, pathlib, re, struct, sys, urllib.request

import numpy as np
import orjson

from frames import resample

URL = "https://huggingface.co/datasets/futo-org/swipe.futo.org/resolve/main/"
FIXTURE = pathlib.Path(__file__).resolve().parents[2] / "apps/ios/Tests/Keys/human-swipes.bin"
# The site scores how far a swipe is from its word. Above this most have the wrong word.
FARTHEST = 150


def key(word):
    word = word.lower().replace("'", "").replace("’", "").strip('.,!?;:"()-“”‘…—*[]')
    return word if re.fullmatch("[a-z]{1,24}", word) else ""


def swipes(part):
    """(keys, word before, x, y, milliseconds, distance), with x and y in keys."""
    for line in urllib.request.urlopen(URL + part + ".jsonl"):
        d = orjson.loads(line)
        points, word = d["data"], key(d["word"])
        if not word or len(points) < 2 or not d.get("orientation", "portrait").startswith("portrait"): continue
        sentence, index = (d.get("sentence") or "").split(), d.get("word_idx") or 0
        yield (word, sentence[index - 1] if 0 < index <= len(sentence) else "",
               np.array([p["x"] * 10 - 0.5 for p in points], np.float32),
               np.array([p["y"] * 3 - 0.5 for p in points], np.float32),
               np.array([min(60000, max(0, p["t"] - points[0]["t"])) for p in points], np.float32),
               d.get("distance") or 0)


def write_frames(part, path):
    """Training sees each swipe at its own speed, give or take a third."""
    rng = np.random.default_rng(1)
    values, ends, words = array.array("f"), [0], []
    for word, _, x, y, t, distance in swipes(part):
        if distance > FARTHEST: continue
        if part == "train": t = t * np.exp(rng.normal(0, 0.3))
        frames = np.stack(resample(x, y, t), 1)
        values.extend(frames.astype(np.float32).ravel())
        ends.append(ends[-1] + len(frames))
        words.append(word)
    np.savez(path, f=np.frombuffer(values, np.float32).reshape(-1, 3).astype(np.float16), off=np.array(ends), key=np.array(words))
    print(part, len(words))


def pack_fixture():
    good = [s for s in swipes("test") if s[5] < 1e5]
    chosen = np.random.default_rng(2026).permutation(len(good))[:600]
    out = bytearray(struct.pack("<I", len(chosen)))
    for word, before, x, y, t, _ in (good[i] for i in chosen):
        for text in (word, before): out += bytes([len(text.encode())]) + text.encode()
        out += struct.pack("<H", len(x))
        for px, py, pt in zip(x, y, t): out += struct.pack("<hhH", round(float(px) * 1000), round(float(py) * 1000), int(pt))
    FIXTURE.write_bytes(out)


if __name__ == "__main__":
    folder = pathlib.Path(sys.argv[1])
    folder.mkdir(parents=True, exist_ok=True)
    for part in ("dev", "test", "train"): write_frames(part, folder / f"{part}.npz")
    pack_fixture()
