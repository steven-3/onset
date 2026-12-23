"""How far a finished text is from what an excellent assistant would have written, by rule."""

import re

from words import LIST_MARK, Word, clocks, has, norms, split, stem

# What a dictation can lose, out of 100. What does not apply to a case is left out of it.
WEIGHTS = {"words": 30, "names": 20, "meaning": 20, "filler": 10, "layout": 10, "marks": 10}

FILLERS = [f.split() for f in (
    "um", "uh", "er", "erm", "hmm", "you know", "i mean", "like", "basically", "kind of", "sort of",
    "honestly", "literally", "actually", "i guess")]
SPOKEN_MARKS = set("slash dot dash point underscore hash quote unquote end new line paragraph at".split())
# Cases whose speaker changes his mind on the way.
TAKEN_BACK = {"correction", "scratch", "restart", "abandon"}
# Words that join sentences: an editor may add them.
JOINING = set("also then this that these those there they them their when where which while with from into and but "
              "because would could should will have been were what does make take please just some need here".split())
GREETING = re.compile(r"^(hi|hey|hello|dear|good (morning|afternoon|evening)|to whom)\b", re.I)


# --- What the text should be: [optional] and {one|another} in `want`. ---

SLOT = re.compile(r"\[([^\]]*)\]|\{([^}]*)\}")


def slots(want):
    """`want` as a row of choices; each choice lists the texts that are as good."""
    out, at = [], 0
    for m in SLOT.finditer(want):
        out.append([want[at:m.start()]])
        out.append([m[1], ""] if m[1] is not None else m[2].split("|"))
        at = m.end()
    out.append([want[at:]])
    return out


def resolve(want, final, final_norms):
    """`want` with the choices that come closest to the final text."""
    if not SLOT.search(want):
        return want
    row = [(float(j), None) for j in range(len(final_norms) + 1)]
    for choices in slots(want):
        ends = []
        for n, choice in enumerate(choices):
            r = row
            for word in norms(choice):
                r = step(r, word, final_norms)
            # Of two that read the same, "16px" and "16 pixels", the one written there.
            written = -1e-3 if len(choices) > 1 and choice.strip() and choice.strip() in final else 0
            ends.append([(cost + n * 1e-6 + written, (path, choice)) for cost, path in r])
        row = [min((e[j] for e in ends), key=lambda c: c[0]) for j in range(len(row))]
    picks, path = [], row[-1][1]
    while path:
        path, choice = path
        picks.append(choice)
    text = ""
    for choice in reversed(picks):
        if not choice.strip() and choice == "" and text.endswith((" ", "\n")) or text == "" and choice == "":
            drop = True
        else:
            drop = False
        if drop:
            text += "\0"
        else:
            text += choice
    text = re.sub(r"\0 ?", "\0", text)
    # The next word starts the sentence when the one before it is left out.
    text = re.sub(r"(^|\n|[.?!:] |[-*] |\d\. )\0+(\w)", lambda m: m[1] + m[2].upper(), text)
    return re.sub(r"[ ]{2,}", " ", text.replace("\0", "")).strip()


def step(row, word, final):
    out = [(row[0][0] + 1, row[0][1])]
    for j, have in enumerate(final, 1):
        same = row[j - 1][0] + (0 if have == word else 1)
        out.append(min((same, row[j - 1][1]), (row[j][0] + 1, row[j][1]), (out[-1][0] + 1, out[-1][1]),
                       key=lambda c: c[0]))
    return out


# --- Words side by side. ---

def glue(words, others):
    """Joins words that the other text writes as one: 'follow up' and 'followup', '4 18' and '418'."""
    known = {w.norm for w in others}
    out, i = [], 0
    while i < len(words):
        for n in (4, 3, 2):
            run = words[i:i + n]
            joined = "".join(w.norm for w in run)
            if len(run) == n and len(joined) >= 3 and joined in known and (
                    not any(w.mark for w in run[:-1]) or all(len(w.norm) == 1 for w in run)):
                out.append(Word(joined, " ".join(w.text for w in run if w.text), run[-1].mark, run[0].line, run[0].first))
                i += n
                break
        else:
            out.append(words[i])
            i += 1
    return out


def align(ref, hyp):
    """Pairs of (reference word, final word), with None where one side has none."""
    n, m = len(ref), len(hyp)
    cost = [[0] * (m + 1) for _ in range(n + 1)]
    for i in range(n + 1):
        cost[i][0] = i
    for j in range(m + 1):
        cost[0][j] = j
    for i in range(1, n + 1):
        above, here, word = cost[i - 1], cost[i], ref[i - 1].norm
        for j in range(1, m + 1):
            here[j] = min(above[j - 1] + (word != hyp[j - 1].norm), above[j] + 1, here[j - 1] + 1)
    pairs, i, j = [], n, m
    while i or j:
        if i and j and cost[i][j] == cost[i - 1][j - 1] + (ref[i - 1].norm != hyp[j - 1].norm):
            i, j = i - 1, j - 1
            pairs.append((ref[i], hyp[j]))
        elif i and cost[i][j] == cost[i - 1][j] + 1:
            i -= 1
            pairs.append((ref[i], None))
        else:
            j -= 1
            pairs.append((None, hyp[j]))
    return pairs[::-1]


def edits(ref_text, hyp_text):
    """Word errors and reference words, for a speech model's text against what was said."""
    ref = split(ref_text)
    hyp = split(clocks(hyp_text, [w.norm for w in ref]))
    ref, hyp = glue(ref, hyp), glue(hyp, ref)
    return sum(1 for r, h in align(ref, hyp) if not (r and h and r.norm == h.norm)), len(ref)


# --- Judging. ---

class Loss:
    """Shares of one part of the score, by kind of mistake."""

    def __init__(self):
        self.parts = {}
        self.items = []

    def set(self, part, score, mistakes):
        self.parts[part] = max(0.0, min(1.0, score))
        for kind, share, detail, stage in mistakes:
            self.items.append({"part": part, "kind": kind, "share": share, "detail": detail, "stage": stage})


ASSISTANTS = ("cursor", "vscode", "claude", "agent")


def told(want):
    """The same request told rather than asked: "Can you look into it?" and "Look into it." """
    return re.sub(r"(^|[.?!:]\s+|\n|- )(?:\[?And\]? )?(?:Can|Could) you (?:please )?(\w)([^.?!\n]*)\?",
                  lambda m: m[1] + m[2].upper() + m[3] + ".", want)


def judge(case, heard, final):
    """The best judgement over the texts that would be right. `heard` is what the speech model
    wrote, or the case's own words when no speech was heard."""
    best = None
    wants = case["wants"]
    if case["place"] in ASSISTANTS:
        wants = wants + [w for w in (told(w) for w in wants) if w not in wants]
    for want in wants:
        result = judge_one(case, want, heard, final)
        if best is None or result["points"] > best["points"]:
            best = result
    return best


def judge_one(case, want, heard, final):
    family = case["family"]
    final = as_written = final.strip()
    right = norms(re.sub(r"[\[\]{}|]", " ", want))
    final, heard = clocks(final, right), clocks(heard, right)
    final_norms = norms(final)
    want = resolve(want, final, final_norms)
    ref, hyp = split(want), split(final)
    ref, hyp = glue(ref, hyp), glue(hyp, ref)
    pairs = align(ref, hyp)
    said, heard_norms = norms(case["said"]), norms(heard)
    said_stems, heard_stems = {stem(w) for w in said}, {stem(w) for w in heard_norms}
    want_stems = {stem(w) for text in case["wants"] for w in norms(re.sub(r"[\[\]{}|]", " ", text))}
    loss = Loss()
    loss.wrote, loss.silent = bool(final_norms), "clean-up" if heard.strip() else "speech"

    def stage(missing=None, extra=None):
        """Who lost it: the speech model when it was said and not heard, or heard and not said."""
        if missing and stem(missing) in said_stems and stem(missing) not in heard_stems:
            return "speech"
        if extra and stem(extra) in heard_stems and stem(extra) not in said_stems:
            return "speech"
        return "clean-up"

    # Words.
    wrong = []
    for r, h in pairs:
        if r and h and r.norm == h.norm:
            continue
        by = stage(r.norm if r else None, h.norm if h else None)
        detail = f"{r.norm if r else '-'} > {h.norm if h else '-'}"
        if by == "speech":
            kind = "misheard word"
        elif h and stem(h.norm) not in said_stems and stem(h.norm) not in heard_stems:
            kind = "word put in that nobody said"
        elif h and h.norm in SPOKEN_MARKS:
            kind = "spoken mark or command written out"
        elif h and not r:
            kind = "taken back or started over, left in" if TAKEN_BACK & set(case["tags"]) else "talk left in that nobody would write"
        else:
            kind = "word lost" if not h else "word changed"
        wrong.append((kind, 1, detail, by))
    words = max(len(ref), 1)
    loss.set("words", 1 - 3 * len(wrong) / words, wrong)

    # Names and numbers.
    items = key_items(want)
    if items:
        written = [t.strip("\"'“”‘’()[]`*.,;:!?…") for t in as_written.split()]
        folded = {t.casefold() for t in written}
        bad, score = [], 0.0
        for item in items:
            plain = norms(item)
            number = bool(re.search(r"\d", item))
            what = "number" if number else "name"
            if item.casefold() in folded:
                score += 1
            elif has(final_norms, plain) or has([w.norm for w in hyp], plain):
                # Right, and written another way. "12" and "twelve" are as good as each other.
                if small_or_round(item):
                    score += 1
                else:
                    score += 0.5
                    bad.append((f"{what} not written the way {what}s are", 0.5, item, "clean-up"))
            else:
                by = "clean-up" if has(heard_norms, plain) or not has(said, plain) else "speech"
                bad.append((f"{what} lost or changed" if by == "clean-up" else f"{what} misheard", 1, item, by))
        loss.set("names", score / len(items), bad)

    # Meaning.
    failed = []
    stems = [stem(w) for w in final_norms]
    for need in case["must"]:
        options = [[stem(w) for w in norms(o)] for o in need.split("~")]
        if not any(has(stems, o) for o in options):
            by = "speech" if not any(has([stem(w) for w in heard_norms], o) for o in options) and any(
                has([stem(w) for w in said], o) for o in options) else "clean-up"
            failed.append(("something needed is gone" if by == "clean-up" else "something needed was misheard", 1, need, by))
    for banned in case["never"]:
        if has(final_norms, norms(banned)):
            failed.append(("taken back or started over, left in", 1, banned, "clean-up"))
    for word in dict.fromkeys(final_norms):
        s = stem(word)
        if len(word) >= 4 and word.isalpha() and word not in JOINING and not any(
                s in known for known in (said_stems, want_stems, heard_stems)):
            failed.append(("word put in that nobody said", 1, word, "clean-up"))
    for word in dict.fromkeys(w.norm for w in ref):
        s = stem(word)
        if len(word) >= 5 and word.isalpha() and word not in JOINING and s in said_stems and s in heard_stems and s not in stems:
            failed.append(("word lost", 0.5, word, "clean-up"))
    loss.set("meaning", 1 - 0.5 * sum(f[1] for f in failed), failed)

    # Filler.
    may_stay = [count(norms(re.sub(r"[\[\]]", " ", re.sub(r"\{([^|}]*)[^}]*\}", r"\1", w))), f) for f in FILLERS for w in [want]]
    due, left = 0, []
    raw_wants = [norms(re.sub(r"[\[\]]", "", re.sub(r"\{([^|}]*)[^}]*\}", r"\1", w))) for w in case["wants"]]
    for f, stays in zip(FILLERS, may_stay):
        stays = max([stays] + [count(w, f) for w in raw_wants])
        extra = max(0, count(said, f) - stays)
        due += extra
        over = min(extra, max(0, count(final_norms, f) - stays))
        left += [("filler left in", 1, " ".join(f), "clean-up")] * over
    said_twice, still = doubles(said), doubles(final_norms)
    for pair in doubles(norms(want)):
        for pile in (said_twice, still):
            if pair in pile:
                pile.remove(pair)
    due += len(said_twice)
    left += [("said twice, written twice", 1, d, "clean-up") for d in still[: len(said_twice)]]
    if due:
        loss.set("filler", 1 - len(left) / due, left)

    # Layout.
    checks = layout(want, final, family)
    if checks:
        loss.set("layout", sum(ok for _, ok in checks) / len(checks),
                 [(kind, 1 - ok, "", "clean-up") for kind, ok in checks if ok < 1])

    # Marks and capitals.
    slips, most = marks(pairs, family)
    loss.set("marks", 1 - sum(s[1] for s in slips) / most, slips)

    return add_up(loss, want, len(wrong), words, items)


def small_or_round(item):
    """A number that reads well as a word: twelve, two hundred. Not a code, a year or a price."""
    number = re.fullmatch(r"([\d,]+)(st|nd|rd|th)?", item)
    return bool(number) and (int(number[1].replace(",", "")) <= 100 or int(number[1].replace(",", "")) % 100 == 0)


def add_up(loss, want, wrong, words, items):
    whole = sum(WEIGHTS[p] for p in loss.parts)
    if not loss.wrote:
        # Nothing came out. No part of nothing is right.
        loss.parts = dict.fromkeys(loss.parts, 0.0)
        loss.items = [{"part": p, "kind": "nothing came out", "share": 1, "detail": "", "stage": loss.silent} for p in loss.parts]
    points = 100 * sum(WEIGHTS[p] * s for p, s in loss.parts.items()) / whole
    for part, score in loss.parts.items():
        mine = [i for i in loss.items if i["part"] == part]
        total = sum(i["share"] for i in mine) or 1
        for item in mine:
            item["points"] = 100 * WEIGHTS[part] * (1 - score) / whole * item["share"] / total
    noticed = [i for i in loss.items if i["kind"] not in ("comma", "comma for a full stop") and i["share"] > 0]
    return {"points": points, "ready": not noticed, "parts": loss.parts, "wrong": wrong, "words": words,
            "keys": len(items), "losses": [i for i in loss.items if i["share"] > 0], "want": want}


def key_items(want):
    """Names, numbers, files, versions, addresses in the text: what has to be exactly right."""
    items = []
    for line in want.split("\n"):
        starts = True
        line = LIST_MARK.sub("", line.strip())
        for raw in line.split():
            bare = raw.strip("\"'“”‘’()[]`*.,;:!?…")
            ends = bool(re.search(r"[.!?:][\"”')]*$", raw))
            if bare and bare not in ("I", "I'm", "I'll", "I'd", "I've", "OK", "AM", "PM"):
                inner = bool(re.search(r"\w[./_@:]\w|^[#$£€@-]|\d|[a-z][A-Z]|[A-Z]{2}", bare)) and bare != "p.m"
                if inner or (bare[0].isupper() and not starts):
                    items.append(bare)
            starts = ends or not bare
    return items


def count(words, phrase):
    n = len(phrase)
    return sum(words[i:i + n] == phrase for i in range(len(words) - n + 1))


def doubles(words):
    out, i = [], 0
    while i < len(words):
        for n in (3, 2, 1):
            if words[i:i + n] == words[i + n:i + 2 * n] and len(words[i:i + n]) == n and not words[i].isdigit():
                out.append(" ".join(words[i:i + n]))
                i += n
                break
        else:
            i += 1
    return out


def shape(text):
    lines = [l.strip() for l in text.strip().split("\n") if l.strip()]
    listed = [l for l in lines if LIST_MARK.match(l)]
    plain = [l for l in lines if not LIST_MARK.match(l)]
    return lines, listed, plain


def layout(want, final, family):
    if family == "command":
        return []
    want_lines, want_list, want_plain = shape(want)
    lines, listed, plain = shape(final)
    checks = []
    if want_list:
        checks.append(("list not made", 1.0 if len(listed) == len(want_list) else 0.5 if listed and
                       abs(len(listed) - len(want_list)) == 1 else 0.0))
    elif listed:
        checks.append(("list where none belongs", 0.0))
    if len(want_lines) > 1 and GREETING.match(want_lines[0]) and len(want_lines[0].split()) <= 6:
        ok = bool(lines) and norms(lines[0]) == norms(want_lines[0]) or bool(
            lines and GREETING.match(lines[0]) and len(norms(lines[0])) == len(norms(want_lines[0])))
        checks.append(("greeting not on its own line", float(ok)))
        want_plain, plain = want_plain[1:], plain[1:] if ok else plain
    if family == "mail" or (len(want_lines) > 3 and want_lines[-2].endswith(",") and len(want_lines[-2].split()) <= 4):
        tail = 2 if len(want_lines) > 2 and want_lines[-2].endswith(",") and len(want_lines[-2].split()) <= 4 else (
            1 if len(want_lines) > 1 and len(want_lines[-1].split()) <= 2 and want_lines[-1][-1:].isalpha() else 0)
        if tail:
            ok = len(lines) > tail and all(len(norms(a)) == len(norms(b)) for a, b in zip(lines[-tail:], want_lines[-tail:]))
            checks.append(("sign-off not on its own line", float(ok)))
            want_plain, plain = want_plain[:-tail], plain[:-tail] if ok else plain
    p, q = len(want_plain), len(plain)
    if any(not ok for _, ok in checks):
        return checks
    if p >= 2:
        checks.append(("no paragraphs", float(q >= 2 and abs(p - q) <= max(1, p // 2))))
    elif q > max(p, 1):
        checks.append(("broken into lines", 0.0))
    if not checks and len(want.split()) < 30:
        return []
    return checks or [("", 1.0)]


def kind_of(mark):
    return "?" if mark == "?" else "." if mark in (".", "!", "…") and mark else "," if mark else ""


def marks(pairs, family):
    """Slips in full stops, question marks, commas and capitals, and how many could be made."""
    loose = family in ("casual", "search", "command")
    slips, chances = [], 0.0
    after_end, ref_end = True, True
    both = [(r, h) for r, h in pairs]
    for n, (r, h) in enumerate(both):
        if not (r and h and r.norm == h.norm):
            # Words that differ are counted there.
            if r:
                ref_end = kind_of(r.mark) in (".", "?") or last_of_line(both, n, 0)
            if h:
                after_end = kind_of(h.mark) in (".", "?") or last_of_line(both, n, 1)
            continue
        # Capitals.
        if r.text and h.text and r.text[0].isalpha() and h.text[0].isalpha():
            starts = r.first or ref_end
            must = r.text[0].isupper()
            if starts and loose or (h.first or after_end) != starts or r.quoted or h.quoted or r.norm in ("am", "pm"):
                pass
            else:
                chances += 0.5 if must else 0
                if must != h.text[0].isupper() and not (family == "search"):
                    slips.append(("capital missing" if must else "capital where none belongs", 0.5, h.text, "clean-up"))
        want, got = kind_of(r.mark), kind_of(h.mark)
        line_r, line_h = last_of_line(both, n, 0), last_of_line(both, n, 1)
        ref_end, after_end = want in (".", "?") or line_r, got in (".", "?") or line_h
        last = n == len(both) - 1 or all(x is None or y is None for x, y in both[n + 1:])
        if want == "?" or got == "?":
            chances += want == "?"
            if want != got and not (family == "search"):
                slips.append(("question mark missing" if want == "?" else "question mark where none belongs", 1, h.text or h.norm, "clean-up"))
            continue
        if family in ("search", "command"):
            if last and got == ".":
                slips.append(("full stop where none belongs", 1, h.text or h.norm, "clean-up"))
            continue
        if loose or (line_r and line_h and (r.listed or h.listed or want != ".")) or (last and want == ""):
            continue
        if line_h != line_r:
            continue
        chances += {".": 1, ",": 0.25}.get(want, 0)
        if want == got or {want, got} == {",", "."} and (r.mark in ";:—–" or h.mark in ";:—–"):
            continue
        if want == "." and got == "":
            slips.append(("sentence end missing", 1, h.text or h.norm, "clean-up"))
        elif want == ".":
            slips.append(("comma for a full stop", 0.5, h.text or h.norm, "clean-up"))
        elif got == ".":
            slips.append(("sentence cut in two", 0.5 if want == "," else 1, h.text or h.norm, "clean-up"))
        else:
            slips.append(("comma", 0.25, h.text or h.norm, "clean-up"))
    return slips, max(chances, 2.0)


def last_of_line(pairs, n, side):
    word = pairs[n][side]
    if word is None:
        return False
    for later in pairs[n + 1:]:
        if later[side] is not None:
            return later[side].line != word.line
    return True
