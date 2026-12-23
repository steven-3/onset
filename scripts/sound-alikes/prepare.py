#!/usr/bin/env python3
"""Turns open text into what train.py learns from.

    uv run --with numpy --with pyarrow scripts/sound-alikes/prepare.py <folder>

Writes ids.npy (the text as word numbers), vocab.json and vectors.npy (a first vector for each
word, from counts of what stands beside it) into the folder. About 1.7 GB of downloads, 6 GB of
memory and 20 minutes. Sources and licences are in apps/ios/THIRD_PARTY.md.
"""
import array, bz2, collections, gzip, json, multiprocessing, pathlib, re, sys, urllib.request

import numpy as np
import pyarrow.parquet as parquet

HF = "https://huggingface.co/datasets/"
COSMO = HF + "HuggingFaceTB/cosmopedia-100k/resolve/8fdb6dada238c1d46dd8cf61da2fb4f9c36f654d/data/"
SOURCES = {
    "tatoeba.tsv.bz2": "https://downloads.tatoeba.org/exports/per_language/eng/eng_sentences.tsv.bz2",
    "oasst.gz": HF + "OpenAssistant/oasst1/resolve/main/2023-04-12_oasst_ready.messages.jsonl.gz",
    "glaive.json": HF + "glaiveai/glaive-code-assistant/resolve/398ce053096475671e8d3872b8e5b28b59f8fcec/c9bc9129-eba0-4b10-8292-4ae70fc7fa0d.json",
    "cosmo0.parquet": COSMO + "train-00000-of-00002.parquet",
    "cosmo1.parquet": COSMO + "train-00001-of-00002.parquet",
    "ultrachat.parquet": HF + "HuggingFaceH4/ultrachat_200k/resolve/main/data/train_gen-00000-of-00003-a6c9fb894be3e50b.parquet",
    "soda_test.parquet": HF + "allenai/soda/resolve/main/test.parquet",
    "soda_valid.parquet": HF + "allenai/soda/resolve/main/valid.parquet",
    "soda_train.parquet": HF + "allenai/soda/resolve/main/train.parquet",
}
FOLDER = pathlib.Path(sys.argv[1])
GROUPS = [line.split() for line in open(pathlib.Path(__file__).parent / "groups.txt") if line[0] != "#"]
KNOWN, WIDTH = 20_000, 64
# Endings that say what an unknown word is, as in network.rs.
ENDINGS = ["ing", "ed", "s", "ly", "er", "tion", "y"]
SPECIAL = ["\0", "<", ",", ".", "#", "\x01name", "\x01"] + ["\x01" + e for e in ENDINGS]
CODE_BLOCK, CODE = re.compile(r"```.*?(```|$)", re.S), re.compile(r"`([^`\n]*)`")


def tokens(text):
    """Words, and "." or "," where a sentence or a clause ends. `tokens` in sound_alikes.rs does the same."""
    out = []
    for chunk in text.replace("’", "'").split():
        a, b = 0, len(chunk)
        while a < b and not chunk[a].isalnum(): a += 1
        if a == b: continue
        while not chunk[b - 1].isalnum(): b -= 1
        out.append(chunk[a:b])
        if any(c in chunk[b:] for c in ".!?"): out.append(".")
        elif any(c in chunk[b:] for c in ",;:"): out.append(",")
    return out


def texts(name, part):
    path = FOLDER / name
    plain = lambda text: CODE.sub(r"\1", CODE_BLOCK.sub("\n", text))
    if name.startswith("soda"):
        table = parquet.ParquetFile(path).read_row_group(part, columns=["dialogue", "narrative"])
        for turns, story in zip(table["dialogue"].to_pylist(), table["narrative"].to_pylist()):
            yield story
            yield "\n".join(turns)
    elif name.startswith("ultrachat"):
        for talk in parquet.ParquetFile(path).read_row_group(part, columns=["messages"])["messages"].to_pylist():
            yield from (plain(message["content"]) for message in talk)
    elif name.startswith("cosmo"):
        yield from parquet.ParquetFile(path).read_row_group(part, columns=["text"])["text"].to_pylist()
    elif name.startswith("glaive"):
        for row in json.load(open(path)):
            yield plain(row["question"])
            yield plain(row["answer"])
    elif name.startswith("tatoeba"):
        yield from (line.rstrip("\n").split("\t")[2] for line in bz2.open(path, "rt"))
    else:
        for message in map(json.loads, gzip.open(path, "rt")):
            if message["lang"] == "en": yield plain(message["text"])


def read(source):
    """The words of one source, numbered in the order they come. \\x02 marks a capital inside a sentence."""
    seen, ids = {"<": 0}, array.array("I")
    for text in texts(*source):
        ids.append(0)
        last = "."
        for line in text.split("\n"):
            for core in tokens(line):
                word = "#" if any(c.isdigit() for c in core) else core.lower()
                if len(word) >= 20: word = "x" * 20
                if word not in (",", ".", "#") and core[0].isupper() and last != ".": word = "\x02" + word
                ids.append(seen.setdefault(word, len(seen)))
                last = core
            if last != ".":
                ids.append(seen.setdefault(".", len(seen)))
                last = "."
    ids.append(0)
    return list(seen), np.frombuffer(ids, np.uint32)


def unknown(word):
    if word[0] == "\x02": return "\x01name"
    return "\x01" + next((e for e in ENDINGS if word.endswith(e)), "")


def number():
    sources = []
    for name, url in SOURCES.items():
        path = FOLDER / name
        if not path.exists(): urllib.request.urlretrieve(url, path)
        parts = parquet.ParquetFile(path).num_row_groups if name.endswith("parquet") else 1
        sources += [(name, part) for part in range(parts)]
    counts, parts = collections.Counter(), []
    with multiprocessing.get_context("fork").Pool(4) as pool:
        for at, (seen, ids) in enumerate(pool.imap_unordered(read, sources)):
            for word, count in zip(seen, np.bincount(ids, minlength=len(seen))):
                counts[word.lstrip("\x02")] += int(count)
            np.save(FOLDER / f"part{at}.npy", ids)
            parts.append((seen, FOLDER / f"part{at}.npy"))
    first = sorted({w for group in GROUPS for w in group if counts[w] >= 30})
    rest = [w for w, _ in counts.most_common() if w not in SPECIAL and w not in set(first)]
    vocab = (SPECIAL + first + rest)[:KNOWN]
    where = {word: at for at, word in enumerate(vocab)}
    out = []
    for seen, path in parts:
        new = [where.get(w.lstrip("\x02"), None) for w in seen]
        new = np.array([where[unknown(w)] if n is None else n for w, n in zip(seen, new)], np.uint16)
        out.append(new[np.load(path)])
        path.unlink()
    ids = np.concatenate(out)
    # Recognizers leave commas out, so a quarter of the text, in stretches, has none.
    bare = np.random.default_rng(1).random(len(ids) // 2000 + 1) < 0.25
    ids = ids[~((ids == where[","]) & bare[np.arange(len(ids)) // 2000])]
    np.save(FOLDER / "ids.npy", ids)
    json.dump(vocab, open(FOLDER / "vocab.json", "w"))
    return ids


def first_vectors(ids):
    """How much more often than by chance each of 4,000 common words stands just before a word, just
    after it, or near it, cut down to WIDTH numbers."""
    common = np.argsort(-np.bincount(ids, minlength=KNOWN))[:4000]
    column = np.full(KNOWN, 4000)
    column[common] = np.arange(4000)
    size = 4001
    before, after, near = (np.zeros((KNOWN, size), np.float32) for _ in range(3))
    for at, start in enumerate(range(0, len(ids), 1 << 24)):
        words = ids[start:start + (1 << 24)].astype(np.int64)
        columns = column[words]
        for away in range(1, 8):
            if away > 2 and at % 2: continue
            pairs = lambda a, b: np.bincount(a * size + b, minlength=KNOWN * size).reshape(KNOWN, size)
            left, right = pairs(words[away:], columns[:-away]), pairs(words[:-away], columns[away:])
            if away <= 2:
                before += left / away
                after += right / away
            else:
                near += left
                near += right
    blocks = []
    for counts in (before, after, near):
        counts = counts[:, :4000]
        share = counts.sum(0) ** 0.75
        chance = (counts.sum(1, keepdims=True) + 1) * (share / share.sum())
        more = np.log(np.maximum(counts / chance, 1))
        more[counts < 3] = 0
        blocks.append(more.astype(np.float32))
    table = np.concatenate(blocks, 1)
    basis = np.random.default_rng(0).standard_normal((table.shape[1], WIDTH + 32), np.float32)
    for _ in range(4): basis, _ = np.linalg.qr(table.T @ (table @ basis))
    left, scale, _ = np.linalg.svd(table @ basis, full_matrices=False)
    vectors = left[:, :WIDTH] * scale[:WIDTH] ** 0.5
    np.save(FOLDER / "vectors.npy", (vectors / vectors.std() * 0.3).astype(np.float32))


if __name__ == "__main__":
    first_vectors(number())
