#!/usr/bin/env python3
"""Mines written English from text already on this machine into a corpus of dictation-sized
items that contain the words smart formatting reacts to.

Written prose holds no spoken formatting commands, so a list, command, quote or spelling rule
that changes one of these items has made a false change. Each item comes twice: as written, and
the way a recognizer delivers speech (sentence case, no commas, colons or brackets, no final
full stop). An item with an acronym comes a third time with the acronym spelled out in
capital letters ("the A P I docs"), the way a recognizer writes a spoken acronym.

    scripts/formatting/mine_corpus.py OUT.tsv

Sources, in this order, all local: the man pages under /usr/share/man and the Homebrew and
Command Line Tools man folders (rendered with mandoc), the README files of the crates in
~/.cargo/registry/src, the Rust toolchain docs under ~/.rustup/toolchains/*/share/doc, and this
repository's Markdown. No network. The output is sorted and deduplicated, so a rerun on the
same machine writes the same file. Columns: id, source, variant, sentences, triggers, text.
"""

import glob
import hashlib
import os
import re
import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
MAN_DIRS = [
    "/usr/share/man",
    "/opt/homebrew/share/man",
    "/Library/Developer/CommandLineTools/usr/share/man",
]
SECTIONS = ("man1", "man5", "man7", "man8")

NUMBER_WORDS = (
    "zero one two three four five six seven eight nine ten eleven twelve thirteen fourteen "
    "fifteen sixteen seventeen eighteen nineteen twenty thirty forty fifty sixty seventy eighty "
    "ninety hundred thousand million"
).split()
ORDINALS = (
    "first second third fourth fifth sixth seventh eighth ninth tenth firstly secondly thirdly "
    "finally lastly"
).split()
MONTHS = (
    "january february march april may june july august september october november december"
).split()

# The cue words of each rule family.
TRIGGERS = {
    "list": re.compile(
        r"\b(?:" + "|".join(ORDINALS + NUMBER_WORDS[1:11]) + r"|number)\b"
        r"|(?:^|\s)(?:[1-9]|1[0-9])[.)](?:\s|$)",
        re.I,
    ),
    "command": re.compile(
        r"\b(?:quote|quotes|quoted|quotation|quotations|unquote|paren|parens|parenthesis|"
        r"parentheses|new line|next line|new paragraph|next paragraph)\b",
        re.I,
    ),
    "spelling": re.compile(
        r"\b[A-Za-z](?:[ -][A-Za-z]){2,}\b|\bspel(?:led|lt|ling)\b", re.I
    ),
    "number": re.compile(
        r"\b(?:" + "|".join(NUMBER_WORDS + ORDINALS[:10] + MONTHS) + r"|percent|dollars?|"
        r"[ap]\.?m\.?)\b",
        re.I,
    ),
}

CODE_CHARS = re.compile(r"[{}<>=\\|`~^]|::|->|=>|\$\(|//|\w/\w|\w\.\w+\(|_\w|\w_")
SENTENCE_END = re.compile(r"(?<=[.!?])[\"')\]]?\s+(?=[\"'(\[]?[A-Z])")
ABBREVIATIONS = re.compile(r"\b(?:e\.g|i\.e|etc|vs|cf|Mr|Mrs|Dr|St|No|Fig|approx)\.$", re.I)


def run_mandoc(path):
    try:
        out = subprocess.run(
            ["mandoc", "-T", "ascii", "-O", "width=1000", path],
            capture_output=True,
            timeout=20,
        ).stdout
    except (subprocess.TimeoutExpired, OSError):
        return ""
    text = out.decode("utf-8", "replace")
    # Strip overstrike bold and underline.
    return re.sub(r".\x08", "", text)


def man_paragraphs():
    for root in MAN_DIRS:
        for section in SECTIONS:
            for path in sorted(glob.glob(os.path.join(root, section, "*"))):
                if os.path.isdir(path):
                    continue
                text = run_mandoc(path)
                rel = os.path.relpath(path, root)
                for para in re.split(r"\n\s*\n", text):
                    lines = [l for l in para.splitlines() if l.strip()]
                    # Prose paragraphs are indented body text, not headings or option lists.
                    if not lines or not lines[0].startswith("     "):
                        continue
                    yield f"man:{rel}", " ".join(l.strip() for l in lines)


def markdown_paragraphs(path, label):
    try:
        text = Path(path).read_text(encoding="utf-8", errors="replace")
    except OSError:
        return
    text = re.sub(r"```.*?```", "\n\n", text, flags=re.S)
    text = re.sub(r"<!--.*?-->", " ", text, flags=re.S)
    for para in re.split(r"\n\s*\n", text):
        lines = [l for l in para.splitlines() if l.strip()]
        if not lines:
            continue
        if lines[0].lstrip().startswith(("#", "|", "    ", "\t", ">", "<", "[!")):
            continue
        # List items are written lists; keep only running prose.
        if re.match(r"\s*(?:[-*+]|\d+[.)])\s", lines[0]):
            continue
        joined = " ".join(l.strip() for l in lines)
        joined = re.sub(r"!?\[([^\]]*)\]\([^)]*\)", r"\1", joined)
        joined = re.sub(r"\[([^\]]*)\]\[[^\]]*\]", r"\1", joined)
        joined = re.sub(r"(\*\*|__|\*)(\S(?:.*?\S)?)\1", r"\2", joined)
        yield label, joined


def markdown_sources():
    for path in sorted(glob.glob(os.path.expanduser("~/.cargo/registry/src/*/*/README*.md"))):
        crate = Path(path).parent.name
        yield from markdown_paragraphs(path, f"crate:{crate}")
    for path in sorted(glob.glob(os.path.expanduser("~/.rustup/toolchains/*/share/doc/**/*.md"), recursive=True)):
        yield from markdown_paragraphs(path, "rustup:" + Path(path).name)
    for path in sorted(REPO.glob("**/*.md")):
        if "target" in path.parts or ".audit" in path.parts or ".build" in path.parts:
            continue
        yield from markdown_paragraphs(path, "repo:" + str(path.relative_to(REPO)))


def sentences(paragraph):
    parts = []
    for piece in SENTENCE_END.split(paragraph):
        if parts and ABBREVIATIONS.search(parts[-1]):
            parts[-1] += " " + piece
        else:
            parts.append(piece)
    return [p.strip() for p in parts if p.strip()]


def prose(sentence):
    words = sentence.split()
    if not 4 <= len(words) <= 60:
        return False
    if CODE_CHARS.search(sentence) or not sentence[0].isupper():
        return False
    if not sentence.endswith((".", "?", "!")):
        return False
    wordish = sum(1 for w in words if re.fullmatch(r"[\"'(\[]*[A-Za-z][A-Za-z'’-]*[.,;:!?\"')\]]*", w))
    return wordish / len(words) >= 0.85


def triggers(text):
    return ",".join(name for name, rx in TRIGGERS.items() if rx.search(text))


def spoken(text):
    """The way a recognizer writes the sentence: sentence case, commas, colons, semicolons,
    brackets and quotation marks gone, and no full stop at the end."""
    out = []
    for k, word in enumerate(text.split()):
        m = re.fullmatch(r"([^\w$]*)(.*?)([^\w%]*)", word)
        core, trail = m.group(2), m.group(3)
        if not core:
            continue
        stop = next((c for c in trail if c in ".!?"), "")
        starts_sentence = k == 0 or out[-1].endswith((".", "!", "?"))
        if not starts_sentence and core[:1].isupper() and core[1:].islower() and core not in ("I", "I'm", "I'll", "I've", "I'd"):
            core = core[0].lower() + core[1:]
        out.append(core + stop)
    return " ".join(out).rstrip(".!?")


ACRONYM = re.compile(r"\b[A-Z]{2,5}\b")


def lettered(text):
    """The spoken form with each acronym written as separate letters, or None."""
    body = spoken(text)
    if not ACRONYM.search(body):
        return None
    return ACRONYM.sub(lambda m: " ".join(m.group(0)), body)


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    seen = set()
    items = []
    for source, para in list(man_paragraphs()) + list(markdown_sources()):
        para = re.sub(r"\s+", " ", para).strip()
        sents = [s for s in sentences(para)]
        good = [prose(s) for s in sents]
        # Single sentences, and runs of two or three prose sentences from one paragraph, since
        # a list or a quotation can span sentences.
        for size in (1, 2, 3):
            for start in range(0, len(sents) - size + 1):
                if not all(good[start : start + size]):
                    continue
                text = " ".join(sents[start : start + size])
                found = triggers(text)
                if not found:
                    continue
                key = text.casefold()
                if key in seen:
                    continue
                seen.add(key)
                items.append((source, size, found, text))
    items.sort(key=lambda it: (it[1], hashlib.sha1(it[3].encode()).hexdigest()))
    with open(sys.argv[1], "w", encoding="utf-8") as out:
        out.write("id\tsource\tvariant\tsentences\ttriggers\ttext\n")
        for n, (source, size, found, text) in enumerate(items, 1):
            variants = [("written", text), ("spoken", spoken(text))]
            if (letters := lettered(text)) is not None:
                variants.append(("letters", letters))
            for variant, body in variants:
                out.write(f"M{n:05d}\t{source}\t{variant}\t{size}\t{found}\t{body}\n")
    singles = sum(1 for it in items if it[1] == 1)
    per = {name: sum(1 for it in items if it[1] == 1 and name in it[2]) for name in TRIGGERS}
    print(
        f"items={len(items)} single_sentences={singles} "
        + " ".join(f"{k}={v}" for k, v in per.items()),
        file=sys.stderr,
    )


if __name__ == "__main__":
    main()
