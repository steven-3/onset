#!/usr/bin/env python3
"""Builds the word file the iPhone keyboard maps into memory.

    uv run --with numpy --with pyarrow scripts/ios-words/build.py <folder for downloads>

Sources and licences are in apps/ios/THIRD_PARTY.md. The format is described in
apps/ios/Shared/Keys/WordList.swift; both must change together.
"""
import array, base64, bz2, collections, gzip, hashlib, json, math, pathlib, re, struct, sys, unicodedata, urllib.request

import numpy as np
import pyarrow.parquet as parquet

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parents[1]
OUT = ROOT / "apps/ios/Keyboard/Keys/words.bin"
AOSP = "https://android.googlesource.com/platform/packages/inputmethods/LatinIME/+/refs/heads/main/dictionaries/"
HF = "https://huggingface.co/datasets/"
CENSUS = "https://www2.census.gov/topics/genealogy/1990surnames/"
SOURCES = {
    "en_US_wordlist.combined.gz": (AOSP + "en_US_wordlist.combined.gz?format=TEXT", "0f78dd455b532be1"),
    "en_wordlist.combined.gz": (AOSP + "en_wordlist.combined.gz?format=TEXT", "07682388185c285d"),
    # These grow or move upstream; the hash says which edition the shipped file came from.
    "tatoeba.tsv.bz2": ("https://downloads.tatoeba.org/exports/per_language/eng/eng_sentences.tsv.bz2", "3de4dfae557e97f7"),
    "soda_test.parquet": (HF + "allenai/soda/resolve/main/test.parquet", "edd0a57b460fa7fa"),
    "soda_valid.parquet": (HF + "allenai/soda/resolve/main/valid.parquet", "3e813e5b14c4edca"),
    "soda_train.parquet": (HF + "allenai/soda/resolve/main/train.parquet", "b21314575fdc4cbf"),
    "enable1.txt": ("https://raw.githubusercontent.com/dolph/dictionary/master/enable1.txt", "3f16130220645692"),
    "oasst.gz": (HF + "OpenAssistant/oasst1/resolve/main/2023-04-12_oasst_ready.messages.jsonl.gz", "286a6e9a5a413b32"),
    "dist.male.first": (CENSUS + "dist.male.first", "0a5078ef6effe3b4"),
    "dist.female.first": (CENSUS + "dist.female.first", "bd2f310fc4e5d5e5"),
    "dist.all.last": (CENSUS + "dist.all.last", "b0e2b3743ccbad64"),
}
WORDS = 90_000
PAIRS = 900_000
MAX_LETTERS = 24
TOKEN = re.compile(r"[^\W\d_]+(?:['’][^\W\d_]+)*|[.!?\n]+|[^\s\w]|\S+")


def fetch(folder):
    folder.mkdir(parents=True, exist_ok=True)
    for name, (url, digest) in SOURCES.items():
        path = folder / name
        if not path.exists():
            data = urllib.request.urlopen(url, timeout=300).read()
            path.write_bytes(base64.b64decode(data) if "format=TEXT" in url else data)
        if not hashlib.sha256(path.read_bytes()).hexdigest().startswith(digest):
            print(f"note: {name} is a newer edition than the one last shipped")


def letters(word):
    """The keys a word is typed on: no accents, no apostrophes. None if it needs another key."""
    flat = unicodedata.normalize("NFD", word)
    flat = "".join(c for c in flat if not unicodedata.combining(c)).lower()
    flat = flat.replace("'", "").replace("’", "")
    return flat if re.fullmatch(r"[a-z]+", flat) and len(flat) <= MAX_LETTERS else None


def android_words(folder):
    """word -> (log10 share of running text, is it marked offensive)"""
    words = {}
    for name in ("en_wordlist.combined.gz", "en_US_wordlist.combined.gz"):
        for line in gzip.open(folder / name, "rt", encoding="utf-8"):
            found = re.match(r" word=([^,]+),f=(\d+),flags=([^,]*)", line)
            if not found: continue
            word, f, flags = found[1], int(found[2]), found[3]
            marked = "possibly_offensive=true" in line and "medical" not in flags
            old = words.get(word)
            words[word] = (max(f, old[0] if old else 0), marked or bool(old and old[1]))
    # f runs from 0 to 255 on a log scale; 1.15 per step is the scale Android decodes it with.
    result = {w: (0.0607 * (f - 222) - 1.35, m) for w, (f, m) in words.items() if f > 0}
    for line in (HERE / "modern.txt").read_text().splitlines():
        if line.startswith("#") or not line: continue
        share, *new = line.split()
        for word in new:
            word = word.replace("’", "'")
            result[word] = (max(float(share), result.get(word, (-9,))[0]), False)
    add_names(folder, result)
    result["OK"] = (-5.0, False)  # people write "ok"
    return result


def add_names(folder, words):
    """The commoner American names. The Android list lacks some, Danny and Liam among them."""
    for name, most, part in (("dist.male.first", 800, 0.003), ("dist.female.first", 1200, 0.003), ("dist.all.last", 2000, 0.001)):
        for line in (folder / name).read_text().splitlines()[:most]:
            capitals, percent = line.split()[:2]
            word = capitals.title() if capitals[:2] != "MC" else "Mc" + capitals[2:].title()
            # Will, May and Long are words first.
            if word.lower() in words: continue
            share = math.log10(max(float(percent), 0.002) / 100 * part)
            words[word] = (max(share, words.get(word, (-9,))[0]), False)


def sentences(folder):
    """(source, text), in the order of how close each source is to a message someone types."""
    for line in bz2.open(folder / "tatoeba.tsv.bz2", "rt", encoding="utf-8"):
        text = line.rstrip("\n").split("\t")[-1]
        # Tatoeba tells every story about Tom and Mary.
        if not re.search(r"\b(Tom|Mary|Sami|Layla|Ziri|Yanni|Skura|Boston)\b", text): yield "tatoeba", text
    for name in ("soda_test.parquet", "soda_valid.parquet", "soda_train.parquet"):
        for batch in parquet.ParquetFile(folder / name).iter_batches(columns=["dialogue"], batch_size=4096):
            for talk in batch.column(0).to_pylist():
                for turn in talk: yield "soda", turn
    for line in gzip.open(folder / "oasst.gz", "rt", encoding="utf-8"):
        message = json.loads(line)
        if message["lang"] == "en" and message["role"] == "prompter": yield "oasst", message["text"]


def tokens(text):
    for sentence in re.split(r"(?<=[.!?])\s+|\n+", text):
        yield [t.replace("’", "'") for t in TOKEN.findall(sentence)]


class PairCounter:
    """Counts pairs of word numbers, a few million at a time, so memory stays small."""

    def __init__(self):
        self.waiting = array.array("Q")
        self.codes, self.counts = np.empty(0, np.uint64), np.empty(0, np.int64)

    def add(self, first, second):
        self.waiting.append(first << 32 | second)
        if len(self.waiting) >= 4_000_000: self.settle()

    def settle(self):
        new, n = np.unique(np.frombuffer(self.waiting, np.uint64), return_counts=True)
        codes, place = np.unique(np.concatenate([self.codes, new]), return_inverse=True)
        counts = np.zeros(len(codes), np.int64)
        np.add.at(counts, place, np.concatenate([self.counts, n]))
        self.codes, self.counts, self.waiting = codes, counts, array.array("Q")


def count(folder, known):
    """How often each word and pair stands in the text, in the spelling `known` has for it."""
    lower = collections.defaultdict(list)
    for word in known: lower[word.lower()].append(word)
    names = list(known) + ["<s>"]
    number = {w: i for i, w in enumerate(names)}
    start = number["<s>"]
    singles, pairs = collections.defaultdict(collections.Counter), PairCounter()
    unknown = collections.Counter()

    def spelled(token, first):
        choices = lower.get(token.lower())
        if not choices: return None
        if len(choices) == 1: return choices[0]
        if not first and token in choices: return token
        return max(choices, key=lambda w: known[w][0])

    for source, text in sentences(folder):
        for sentence in tokens(text):
            before = start
            for index, token in enumerate(sentence):
                if not token[0].isalpha():
                    before = start if token[0] in ".!?" else None
                    continue
                word = spelled(token, index == 0)
                if word is None:
                    if index and letters(token): unknown[token] += 1
                    before = None
                    continue
                singles[source][word] += 1
                if before is not None: pairs.add(before, number[word])
                before = number[word]
    pairs.settle()
    often = pairs.counts >= 2
    once = collections.Counter(names[c >> 32] for c in pairs.codes[~often].tolist())
    kept = {(names[c >> 32], names[c & 0xFFFF_FFFF]): n for c, n in zip(pairs.codes[often].tolist(), pairs.counts[often].tolist())}
    return singles, kept, once, unknown


def shares(known, singles):
    """log10 share of each word: half general English, half the way people write to each other."""
    weights = {"tatoeba": 0.35, "soda": 0.45, "oasst": 0.2}
    totals = {s: sum(c.values()) for s, c in singles.items()}
    result = {}
    for word, (general, _) in known.items():
        talk = sum(w * singles[s][word] / totals[s] for s, w in weights.items())
        # Invented dialogues are full of names nobody has; names keep their general share.
        half = 0.15 if word[0].isupper() and word[:2] not in ("I", "I'") else 0.5
        result[word] = math.log10((1 - half) * 10 ** general + half * talk)
    return result


def quantised(log10_share):
    """0 to 255 in steps of 1/28 of a decade: 255 is every word, 0 is one in a billion."""
    return max(0, min(255, round(255 + 28.3 * log10_share)))


def build_trie(keys):
    """Nodes in breadth-first order, so the children of a node stand next to each other."""
    tree = {}
    for index, (key, _) in enumerate(keys):
        node = tree
        for c in key: node = node.setdefault(c, {})
        node.setdefault("words", []).append(index)
    return tree


def main():
    folder = pathlib.Path(sys.argv[1])
    fetch(folder)
    marks = [l.strip() for l in (HERE / "hidden.txt").read_text().splitlines()]
    hidden = {l.lower() for l in marks if l and l[0] not in "#+"}
    shown = {l[1:].lower() for l in marks if l.startswith("+")}

    known = {w: v for w, v in android_words(folder).items() if letters(w)}
    # One letter alone is a word only as "a" and "I".
    known = {w: v for w, v in known.items() if len(letters(w)) > 1 or w in ("a", "I")}
    # Fir and tins are missing there. A word game’s list has them, among many that nobody writes,
    # so a word from it counts only once the invented dialogues, which have no typing mistakes,
    # used it. ("wich" is a word there too.)
    extra = {w for w in (folder / "enable1.txt").read_text().split() if len(w) > 1 and w not in known and len(w) <= MAX_LETTERS}
    known.update((w, (-9.0, False)) for w in extra)
    singles, pairs, once, unknown = count(folder, known)
    print("not in the word list:", unknown.most_common(60))
    seen = lambda w: sum(c[w] for c in singles.values())
    known = {w: v for w, v in known.items() if w not in extra or singles["soda"][w] > 2}
    share = shares(known, singles)
    ranked = sorted(known, key=lambda w: (-share[w] - (0.5 if seen(w) > 2 else 0), w))[:WORDS]
    keep = set(ranked)
    keep.update(w for w in known if w.lower() in hidden)

    keys = collections.defaultdict(list)
    for w in keep: keys[letters(w)].append(w)
    tree = {}
    for key in sorted(keys):
        node = tree
        for c in key: node = node.setdefault(c, {})
        node["words"] = sorted(keys[key], key=lambda w: (-share[w], w))[:15]

    # Whatever its capitals: a name spelled like a slur is hidden with it.
    hidden |= {w.lower() for w in known if known[w][1] and w.lower() not in shown}
    is_hidden = lambda w: w.lower() in hidden or w.lower().removesuffix("'s") in hidden
    nodes, words, ids = [], [], {}
    queue, at = [(tree, 0)], 0
    while at < len(queue):
        node, letter = queue[at]; at += 1
        children = sorted(c for c in node if c != "words")
        first_word = len(words)
        for w in node.get("words", []):
            ids[w] = len(words); words.append(w)
        nodes.append([len(queue) if children else 0, len(children), letter, first_word, len(words) - first_word, 0])
        queue.extend((node[c], ord(c) - 96) for c in children)
    best = [0] * len(nodes)
    for i in range(len(nodes) - 1, -1, -1):
        child, n, _, w, wn, _ = nodes[i]
        best[i] = max([best[c] for c in range(child, child + n)] +
                      [quantised(share[words[k]]) for k in range(w, w + wn) if not is_hidden(words[k])] + [0])

    # Pairs: P(next | before) = (count - 0.7) / all + the rest * P(next). A pair that is not kept is
    # read as `left` * P(next), so `left` gets back what the dropped ones had, and those go
    # first whose reading changes least.
    after = collections.defaultdict(list)
    for (a, b), n in pairs.items():
        if b in ids and (a in ids or a == "<s>") and not is_hidden(b): after[a].append((b, n))
    candidates = []
    for a, row in after.items():
        total = sum(n for _, n in row) + once[a] + 5
        rest = (0.7 * len(row) + once[a] + 5) / total
        for b, n in row:
            p = max(0, n - 0.7) / total + rest * 10 ** share[b]
            candidates.append((n * abs(math.log10(p / (rest * 10 ** share[b]))), a, b, p))
    candidates.sort(reverse=True)
    rows, left = collections.defaultdict(list), {}
    kept = collections.defaultdict(lambda: [0.0, 0.0])
    for _, a, b, p in candidates[:PAIRS]:
        rows[a].append((ids[b], quantised(math.log10(p))))
        kept[a][0] += p; kept[a][1] += 10 ** share[b]
    for a, (p, plain) in kept.items(): left[a] = min(1, max(1e-4, (1 - p) / (1 - plain)))
    print("pairs seen twice or more:", len(candidates))

    text, offsets = bytearray(), []
    for w in words:
        offsets.append(len(text)); text += w.replace("'", "’").encode()
    offsets.append(len(text))
    starts, nexts = [], []
    for w in words + ["<s>"]:
        starts.append(len(nexts))
        nexts.extend(i | q << 20 for i, q in sorted(rows.get(w, [])))
    starts.append(len(nexts))

    node_a = np.array([c | n << 22 | l << 27 for c, n, l, *_ in nodes], np.uint32)
    node_b = np.array([w | wn << 20 | best[i] << 24 for i, (_, _, _, w, wn, _) in enumerate(nodes)], np.uint32)
    scores = np.array([quantised(share[w]) for w in words], np.uint8)
    flags = np.array([1 if is_hidden(w) else 0 for w in words], np.uint8)
    backoff = np.array([quantised(math.log10(left.get(w, 1.0))) for w in words + ["<s>"]], np.uint8)
    sections = [np.stack([node_a, node_b], 1).tobytes(), np.array(offsets, np.uint32).tobytes(), bytes(text),
                scores.tobytes(), flags.tobytes(), np.array(starts, np.uint32).tobytes(),
                np.array(nexts, np.uint32).tobytes(), backoff.tobytes()]
    header = struct.pack("<4sIIII", b"ONWD", 1, len(nodes), len(words), len(nexts))
    body, at = b"", 4 * (5 + len(sections))
    for s in sections:
        header += struct.pack("<I", at)
        s += b"\0" * (-len(s) % 4); body += s; at += len(s)
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_bytes(header + body)
    print(f"{len(words)} words, {len(nodes)} nodes, {len(nexts)} pairs, {OUT.stat().st_size / 1e6:.2f} MB")
    print("hidden:", int(flags.sum()), " last words kept:", ranked[-12:])


if __name__ == "__main__":
    main()
