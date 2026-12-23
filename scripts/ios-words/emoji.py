#!/usr/bin/env python3
"""Builds the list of emoji the iPhone keyboard offers, with the words that find each one.

    python3 scripts/ios-words/emoji.py <folder for downloads>

Sources and licences are in apps/ios/THIRD_PARTY.md. `apps/ios/Shared/Keys/EmojiList.swift` reads
the file: a line "# title" for each category, then a line for each emoji with tabs between its
characters, the emoji version it came with, how it takes a skin tone (- not at all, 1 after its first
character, * after each person), its name and its other words.
"""
import json, pathlib, re, sys, urllib.request

ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT = ROOT / "apps/ios/Keyboard/Keys/emoji.txt"
SOURCES = {
    "emoji-test.txt": "https://www.unicode.org/Public/18.0.0/emoji/emoji-test.txt",
    "en.json": "https://raw.githubusercontent.com/unicode-org/cldr-json/main/cldr-json/"
    "cldr-annotations-full/annotations/en/annotations.json",
}
# As Apple groups them.
TITLES = {
    "Smileys & Emotion": "Smileys & People", "People & Body": "Smileys & People", "Animals & Nature": "Animals & Nature",
    "Food & Drink": "Food & Drink", "Activities": "Activity", "Travel & Places": "Travel & Places",
    "Objects": "Objects", "Symbols": "Symbols", "Flags": "Flags",
}
ORDER = ["Smileys & People", "Animals & Nature", "Food & Drink", "Activity", "Travel & Places", "Objects", "Symbols", "Flags"]
TONE, VARIANT = "\U0001F3FB", "\uFE0F"
# What a tone can follow, wherever it stands in a sequence of people.
PEOPLE = "\U0001F468\U0001F469\U0001F9D1\U0001FAF1\U0001FAF2"


def fetch(folder):
    folder.mkdir(parents=True, exist_ok=True)
    for name, url in SOURCES.items():
        if not (folder / name).exists():
            (folder / name).write_bytes(urllib.request.urlopen(url).read())


def toned(emoji, how):
    if how == "1":
        return emoji[0] + TONE + emoji[1:].removeprefix(VARIANT)
    return re.sub(f"([{PEOPLE}])", rf"\1{TONE}", emoji)


def main():
    folder = pathlib.Path(sys.argv[1])
    fetch(folder)
    words = json.loads((folder / "en.json").read_text())["annotations"]["annotations"]
    known, groups, title = set(), {}, None
    for line in (folder / "emoji-test.txt").read_text().splitlines():
        if line.startswith("# group:"):
            title = TITLES.get(line[8:].strip())
        found = re.match(r"([0-9A-F ]+); fully-qualified\s+# \S+ E(\d+)\.(\d+) (.*)", line)
        if found and title:
            emoji = "".join(chr(int(code, 16)) for code in found[1].split())
            known.add(emoji)
            if not any("\U0001F3FB" <= mark <= "\U0001F3FF" for mark in emoji):
                groups.setdefault(title, []).append((emoji, int(found[2]) * 10 + int(found[3]), found[4]))
    lines, count = [], 0
    for title in ORDER:
        items = groups[title]
        lines.append(f"# {title}")
        for emoji, version, name in items:
            how = next((how for how in "1*" if toned(emoji, how) in known and toned(emoji, how) != emoji), "-")
            entry = words.get(emoji) or words.get(emoji.replace(VARIANT, "")) or {}
            more = " ".join(entry.get("default", []) + (["flag"] if name.startswith("flag: ") else [])).lower().split()
            name = name.removeprefix("flag: ").lower()
            more = [word for word in dict.fromkeys(more) if word not in name.split()]
            lines.append("\t".join([emoji, str(version), how, name, " ".join(more)]))
            count += 1
    OUT.write_text("\n".join(lines) + "\n")
    print(f"{count} emoji, {OUT.stat().st_size} bytes, {sum('\t-\t' not in line for line in lines) - len(groups)} with tones")


if __name__ == "__main__":
    main()
