#!/usr/bin/env python3
"""Data for the Blood port. blood/AGENTS.md, "Word lists", says which form is for what.

  scripts/blood-data.py            write blood/text/data/*.blood from the word files and the network,
                                   and blood/models/data/catalog.blood from the list of models
  scripts/blood-data.py --check    fail if one of them but the network is stale
  scripts/blood-data.py --list crates/inflect-text/src/letter.rs GREETINGS
                                   print a list of a Rust file as a Blood `match`, to paste

The network is 6 MB as source, so git ignores it, and both of the first two write it when it is stale.
"""

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
FROM = ROOT / "crates" / "inflect-text" / "data"
NETWORK = ROOT / "crates" / "inflect-text" / "src" / "smart" / "sound_alikes" / "network.bin"
TO = ROOT / "blood" / "text" / "data"
CATALOG = ROOT / "crates" / "inflect-models" / "data" / "catalog.json"
WIDTH = 110
STRING = r'"((?:[^"\\]|\\.)*)"'


def data_files() -> dict[pathlib.Path, str]:
    out = {}
    for path in sorted(FROM.glob("*.txt")):
        words = path.read_text().split("\n")
        assert words.pop() == "" and words == sorted(set(words)), f"{path} is not sorted"
        out[TO / f"{path.stem}.blood"] = (
            f"namespace onset.text.data.{path.stem}\n\n"
            f"// Generated from {path.relative_to(ROOT)} by scripts/blood-data.py. Do not edit.\n\n"
            f"/// Sorted, for `onset.core.strings.has_line`.\n"
            f'pub const WORDS: str = """\n' + "\n".join(words) + '\n"""\n'
        )
    catalog = CATALOG.read_text()
    assert '"#' not in catalog
    out[ROOT / "blood" / "models" / "data" / "catalog.blood"] = (
        "namespace onset.models.data.catalog\n\n"
        f"// Generated from {CATALOG.relative_to(ROOT)} by scripts/blood-data.py. Do not edit.\n\n"
        f'pub const JSON: str = r#"{catalog}"#\n'
    )
    return out


def network() -> str:
    """`network.bin` in the parts `network.rs` reads. Blood takes 1 MB in one constant of bytes."""
    data = NETWORK.read_bytes()
    known, width = 20_000, 64
    hashes, vectors = known * 4, known * width
    cuts = {
        "HASHES": (0, hashes),
        "VECTORS_1": (hashes, hashes + vectors // 2),
        "VECTORS_2": (hashes + vectors // 2, hashes + vectors),
        "LAYERS": (hashes + vectors, len(data)),
    }
    out = f"namespace onset.text.data.network\n\n// Generated from {NETWORK.relative_to(ROOT)} by scripts/blood-data.py. Do not edit.\n"
    plain = {byte: chr(byte) for byte in range(32, 127) if chr(byte) not in '"\\'}
    for name, (start, end) in cuts.items():
        text = "".join(plain.get(byte) or f"\\x{byte:02x}" for byte in data[start:end])
        out += f'\npub const {name}: [u8; {end - start}] = b"{text}"\n'
    return out


def write(path: pathlib.Path, text: str) -> None:
    path.parent.mkdir(exist_ok=True)
    if not path.exists() or path.read_text() != text:
        path.write_text(text)


def rust_list(source: str, name: str) -> str:
    """The text between the brackets of `const NAME: … = &[…]`."""
    found = re.search(rf"^\s*(?:pub(?:\(\w+\))? )?(?:const|static) {name}: ([^=]*)= &?\[", source, re.M)
    if not found:
        sys.exit(f"no list {name}")
    depth, at = 1, found.end()
    for token in re.finditer(rf"{STRING}|//[^\n]*|[\[\]]", source[at:]):
        depth += {"[": 1, "]": -1}.get(token.group(), 0)
        if depth == 0:
            return re.sub(rf"({STRING})|//[^\n]*", r"\1", source[at : at + token.start()])
    sys.exit(f"{name} has no end")


def as_match(source: str, name: str) -> str:
    body = rust_list(source, name)
    pairs = re.findall(rf"\(\s*{STRING}\s*,\s*{STRING}\s*,?\s*\)", body)
    if pairs:
        # Two words that mean the same come under one arm, and only the first of two equal words counts.
        arms = dict(reversed(pairs))
        rows = [f'        "{word}" => .Some("{arms[word]}")' for word in dict.fromkeys(word for word, _ in pairs)]
        return "\n".join([f"priv fn {name.lower()}(word: str) -> Option<str> {{", "    match word {", *rows, "        _ => .None", "    }", "}"])
    rest = re.sub(STRING, "", body)
    if rest.replace(",", "").strip():
        sys.exit(f"{name} is more than words or pairs of words: {rest.split()[0]}")
    rows, row = [], ""
    for word in dict.fromkeys(re.findall(STRING, body)):
        part = f'"{word}"'
        if row and len(row) + len(part) + 3 > WIDTH:
            rows.append(row)
            row = part
        else:
            row = f"{row} | {part}" if row else part
    rows.append(row)
    lines = "\n            | ".join(rows)
    return f"priv fn {name.lower()}(word: str) -> bool {{\n    match word {{\n        {lines} => true\n        _ => false\n    }}\n}}"


def main() -> None:
    if sys.argv[1:2] == ["--list"]:
        source = pathlib.Path(sys.argv[2]).read_text()
        print("\n\n".join(as_match(source, name) for name in sys.argv[3:]))
        return
    write(TO / "network.blood", network())
    files = data_files()
    if sys.argv[1:] == ["--check"]:
        stale = [path for path, text in files.items() if not path.exists() or path.read_text() != text]
        stale += [path for path in TO.glob("*.blood") if path not in files and path.name != "network.blood"]
        if stale:
            sys.exit("stale, run scripts/blood-data.py: " + ", ".join(path.name for path in stale))
        return
    for path, text in files.items():
        write(path, text)


main()
