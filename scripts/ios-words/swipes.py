#!/usr/bin/env python3
"""Turns the swipes people gave to swipe.futo.org into what training and the tests read.

    uv run --with orjson --with numpy scripts/ios-words/swipes.py <folder>

Writes <folder>/train.npz, more.npz, dev.npz and test.npz (6 GB are streamed, nothing else is
kept) and into apps/ios/Tests/Keys human-swipes.bin, 600 swipes from the test part, and
everyday-swipes.bin, 600 from the everyday sentences of swipe-2. The parts share no person.
`swipes.py --tests` only writes those two.
Data: https://huggingface.co/datasets/futo-org/swipe.futo.org, MIT.
"""
import array, hashlib, pathlib, re, struct, sys, urllib.request

import numpy as np
import orjson

from frames import resample

URL = "https://huggingface.co/datasets/futo-org/swipe.futo.org/resolve/main/"
TESTS = pathlib.Path(__file__).resolve().parents[2] / "apps/ios/Tests/Keys"
# Later rounds of the site, with product reviews and invented dialogues to copy.
MORE = ("swipe-3/swipe3", "swipe-4/swipe4", "swipe-5/swipe5")
# 60 of the people of swipe-2, by their hashed names. The weights in SwipeDecoder.swift were chosen
# on others of that round, never on these.
EVERYDAY = "swipe-2/swipe2"
EVERYDAY_PEOPLE = """
00373 01f9c 04036 08976 15674 1c690 1dab7 1eaf7 1ef5b 2fdf8 306d7 335a0 3ac73 3adbf 3cd4b
43863 48589 4d0fc 4fd0c 5314d 5adcd 60197 6a2cb 6a9f7 73395 7c03e 7d4ae 7e9e8 85b27 85b92
866bd 89eec 8ddf7 8eea2 95258 96c18 991a3 9d5c8 9f384 a474c a5ad9 aef19 aff1a b46cc bc1fd
bf63b c76fb c8c0e cc7d1 ccc6f cce89 cde2a cef5e d6e3d de08a e7387 eb511 f1cfb f7a64 fbf7b
""".split()
# The site scores how far a swipe is from its word. Above this most have the wrong word.
FARTHEST = 150


def key(word):
    word = word.lower().replace("'", "").replace("’", "").strip('.,!?;:"()-“”‘…—*[]')
    return word if re.fullmatch("[a-z]{1,24}", word) else ""


def swipes(part):
    """(keys, word before, x, y, milliseconds, distance, person), with x and y in keys."""
    for line in urllib.request.urlopen(URL + part + ".jsonl"):
        d = orjson.loads(line)
        # Later rounds have other languages and layouts too.
        if "en" not in str(d.get("language") or "en") or "qwerty" not in str(d.get("layout") or "qwerty").lower(): continue
        if isinstance(d["data"], dict): continue
        points, word = d["data"], key(d["word"])
        if not word or len(points) < 2 or not (d.get("orientation") or "portrait").startswith("portrait"): continue
        sentence, index = (d.get("sentence") or "").split(), d.get("word_idx") or 0
        yield (word, sentence[index - 1] if 0 < index <= len(sentence) else "",
               np.array([p["x"] * 10 - 0.5 for p in points], np.float32),
               np.array([p["y"] * 3 - 0.5 for p in points], np.float32),
               np.array([min(60000, max(0, p["t"] - points[0]["t"])) for p in points], np.float32),
               d.get("distance") or 0, hashlib.sha256((d.get("session") or "").encode()).hexdigest()[:5])


def write_frames(parts, path):
    """Training sees each swipe at its own speed, give or take a third."""
    rng = np.random.default_rng(1)
    values, ends, words = array.array("f"), [0], []
    for word, _, x, y, t, distance, _ in (s for part in parts for s in swipes(part)):
        if distance > FARTHEST: continue
        if parts not in (["dev"], ["test"]): t = t * np.exp(rng.normal(0, 0.3))
        frames = np.stack(resample(x, y, t), 1)
        values.extend(frames.astype(np.float32).ravel())
        ends.append(ends[-1] + len(frames))
        words.append(word)
    np.savez(path, f=np.frombuffer(values, np.float32).reshape(-1, 3).astype(np.float16), off=np.array(ends), key=np.array(words))
    print(path.stem, len(words))


def pack(name, chosen):
    out = bytearray(struct.pack("<I", len(chosen)))
    for word, before, x, y, t, *_ in chosen:
        for text in (word, before): out += bytes([len(text.encode())]) + text.encode()
        out += struct.pack("<H", len(x))
        for px, py, pt in zip(x, y, t): out += struct.pack("<hhH", round(float(px) * 1000), round(float(py) * 1000), int(pt))
    (TESTS / name).write_bytes(out)


def pack_tests():
    good = [s for s in swipes("test") if s[5] < 1e5]
    pack("human-swipes.bin", [good[i] for i in np.random.default_rng(2026).permutation(len(good))[:600]])
    theirs = {person: [] for person in EVERYDAY_PEOPLE}
    for swipe in swipes(EVERYDAY):
        if swipe[6] in theirs and swipe[5] < FARTHEST: theirs[swipe[6]].append(swipe)
    # Ten from each, over all the sentences they wrote.
    pack("everyday-swipes.bin", [rows[i * len(rows) // 10] for rows in theirs.values() for i in range(10)])


if __name__ == "__main__":
    if sys.argv[1] != "--tests":
        folder = pathlib.Path(sys.argv[1])
        folder.mkdir(parents=True, exist_ok=True)
        for name, parts in ("dev", ["dev"]), ("test", ["test"]), ("train", ["train"]), ("more", MORE):
            write_frames(list(parts), folder / f"{name}.npz")
    pack_tests()
