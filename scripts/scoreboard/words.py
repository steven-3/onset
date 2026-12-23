"""Words as the scoreboard compares them: numbers as digits, marks and capitals kept beside them."""

import re
import unicodedata

UNITS = {w: i for i, w in enumerate(
    "zero one two three four five six seven eight nine ten eleven twelve thirteen fourteen "
    "fifteen sixteen seventeen eighteen nineteen".split())}
TENS = {w: (i + 2) * 10 for i, w in enumerate(
    "twenty thirty forty fifty sixty seventy eighty ninety".split())}
SCALES = {"hundred": 100, "thousand": 1000, "million": 1_000_000, "billion": 1_000_000_000}
ORDINALS = {w: i + 1 for i, w in enumerate(
    "first second third fourth fifth sixth seventh eighth ninth tenth eleventh twelfth thirteenth "
    "fourteenth fifteenth sixteenth seventeenth eighteenth nineteenth twentieth".split())}
ORDINALS["thirtieth"] = 30
MONTHS = set("january february march april may june july august september october november december".split())
# One word for what people write in several ways.
SAME = {
    "ok": "okay", "p.m": "pm", "a.m": "am", "alright": "allright", "percent": "%", "gonna": "going to",
    "wanna": "want to", "gotta": "got to", "cuz": "because", "cause": "because", "till": "until",
    "kinda": "kind of", "sorta": "sort of", "cannot": "can not", "can't": "can not", "won't": "will not",
    "cancelling": "canceling", "cancelled": "canceled", "travelling": "traveling", "colour": "color", "mb": "megabytes", "km": "kilometers", "cm": "centimeters", "ml": "milliliters", "px": "pixels",
    "grey": "gray",
}
CONTRACTIONS = [(re.compile(p), w) for p, w in (
    (r"n't$", " not"), (r"'re$", " are"), (r"'ll$", " will"), (r"'ve$", " have"), (r"^i'm$", "i am"),
    (r"^(it|that|what|there|he|she|here|who|whoever|how|where)'s$", r"\1 is"))]
ENDS = ".!?"
SOFT = ",;:—–"
OPEN = "\"'“‘([{*`"
CLOSE = "\"'”’)]}*`"


class Word:
    """A written word: `norm` compares, `text` is as written, `mark` follows it."""

    __slots__ = ("norm", "text", "mark", "line", "first", "listed", "quoted")

    def __init__(self, norm, text, mark="", line=0, first=False, listed=False, quoted=False):
        self.norm, self.text, self.mark, self.line, self.first = norm, text, mark, line, first
        self.listed, self.quoted = listed, quoted

    def __repr__(self):
        return f"{self.norm}{self.mark}"


def split(text):
    """The words of `text`, with list marks left out and numbers written as digits."""
    words = []
    for number, line in enumerate(text.split("\n")):
        listed = bool(LIST_MARK.match(line.strip()))
        line = LIST_MARK.sub("", line.strip())
        first = True
        for raw in line.split():
            for word in pieces(raw):
                word.line, word.first, word.listed = number, first, listed
                word.quoted = raw[0] in "\"“‘'`"
                words.append(word)
                first = False
    return numbers(words)


LIST_MARK = re.compile(r"^(?:[-*•–]|\d{1,2}[.)])\s+")
MONEY = re.compile(r"^([$£€])(\d[\d,]*(?:\.\d+)?)([kKmM]?)$")


def pieces(raw):
    text = raw.strip(OPEN)
    mark = ""
    while text and text[-1] in ENDS + SOFT + CLOSE + "…":
        if text[-1] in ENDS + SOFT + "…":
            mark = text[-1] if not mark or text[-1] in "?" else mark
        text = text[:-1]
    if not text:
        # A lone dash or mark belongs to nothing here.
        return []
    lower = plain_letters(text.lower().replace("’", "'"))
    money = MONEY.match(lower)
    if money:
        value = scaled(money[2].replace(",", ""), money[3])
        name = {"$": "dollars", "£": "pounds", "€": "euros"}[money[1]]
        return [Word(value, text), Word(name, "", mark)]
    if re.fullmatch(r"\d[\d,]*(?:\.\d+)*%", lower):
        return [Word(lower[:-1].replace(",", ""), text), Word("%", "", mark)]
    if re.fullmatch(r"\d{1,3}(,\d{3})+(\.\d+)?", lower):
        return [Word(lower.replace(",", ""), text, mark)]
    if re.fullmatch(r"\d+(\.\d+)+", lower) or re.fullmatch(r"\d+(st|nd|rd|th)?", lower):
        return [Word(lower, text, mark)]
    clock = re.fullmatch(r"(\d{1,2}):(\d\d)([ap]m)?", lower)
    if clock:
        out = [Word(clock[1], text)]
        if clock[2] != "00":
            out.append(Word(clock[2], ""))
        if clock[3]:
            out.append(Word(clock[3], ""))
        out[-1].mark = mark
        return out
    unit = re.fullmatch(r"(\d+(?:\.\d+)?)(am|pm|k|mb|gb|px|km|cm|ml|g|kg|x)", lower)
    if unit:
        if unit[2] == "k":
            return [Word(scaled(unit[1], "k"), text, mark)]
        return [Word(unit[1], text), Word(SAME.get(unit[2], unit[2]), "", mark)]
    whole_word = lower
    for pattern, full in CONTRACTIONS:
        lower = pattern.sub(full, lower) if lower not in SAME else lower
    if lower in SAME:
        parts = SAME[lower].split()
    elif lower != whole_word:
        parts = lower.split()
    else:
        parts = [p for p in re.split(r"[^\w']+|_", lower.replace("'", "")) if p]
        # "6B" is said "six B" and "S3" "S three".
        parts = [q for p in parts for q in (
            [p] if re.fullmatch(r"\d+(st|nd|rd|th)", p) else re.findall(r"\d+|[^\d]+", p))]
    if not parts:
        return []
    parts = [SAME.get(p, p) for p in parts]
    out = [Word(p, "") for p in parts]
    out[0].text = text
    out[-1].mark = mark
    return out


def plain_letters(text):
    """Without accents: Tromsø and Tromso are one word here, and how it is written counts elsewhere."""
    text = text.replace("ø", "o").replace("ß", "ss").replace("æ", "ae").replace("ł", "l")
    return "".join(c for c in unicodedata.normalize("NFKD", text) if not unicodedata.combining(c))


def clocks(text, right):
    """`text` with 8.15 read as the time 8:15, where the words of `right` have that time."""
    times = {f"{a}.{b}" for a, b in zip(right, right[1:]) if re.fullmatch(r"\d{1,2}", a) and re.fullmatch(r"[0-5]\d", b)}
    return re.sub(r"\b\d{1,2}\.\d\d\b(?!\.\d)", lambda m: m[0].replace(".", ":") if m[0] in times - set(right) else m[0], text)


def scaled(value, suffix):
    by = {"k": 1000, "m": 1_000_000}.get(suffix.lower() if suffix else "", 1)
    number = float(value) * by
    return str(int(number)) if number == int(number) else ("%.2f" % number if by == 1 else str(number))


def numbers(words):
    """Number words as digits: 'two hundred and five' is 205, 'five point six' is 5.6."""
    out = []
    i = 0
    while i < len(words):
        value, used = whole(words, i)
        if value is None:
            word = words[i]
            if word.norm in ORDINALS and word.norm != "second":
                word.norm = ordinal(ORDINALS[word.norm])
            elif word.norm == "second":
                word.norm = "2nd"
            out.append(word)
            i += 1
            continue
        text = str(value)
        # A version or a decimal: point, dot.
        while i + used + 1 < len(words) and words[i + used].norm in ("point", "dot") and not words[i + used].mark:
            digits, more = decimals(words, i + used + 1)
            if digits is None:
                break
            text += "." + digits
            used += 1 + more
        # A day of the month: twenty second.
        after = words[i + used] if i + used < len(words) else None
        if after and value in TENS.values() and ORDINALS.get(after.norm, 99) < 10 and not words[i + used - 1].mark:
            text = ordinal(value + ORDINALS[after.norm])
            used += 1
        first, last = words[i], words[i + used - 1]
        out.append(Word(text, first.text if used == 1 else " ".join(w.text for w in words[i:i + used] if w.text),
                        last.mark, first.line, first.first, first.listed))
        i += used
    for before, word in zip(out, out[1:]):
        # March 14 is said March fourteenth.
        if before.norm in MONTHS and re.fullmatch(r"\d{1,2}", word.norm) and int(word.norm) < 32:
            word.norm = ordinal(int(word.norm))
    return joined_digits(money_cents(out))


def ordinal(n):
    ending = "th" if n % 100 in (11, 12, 13) else {1: "st", 2: "nd", 3: "rd"}.get(n % 10, "th")
    return f"{n}{ending}"


def whole(words, i):
    """The number that starts at word `i`, and how many words it takes."""
    first = words[i].norm
    if re.fullmatch(r"\d+", first) and i + 1 < len(words) and words[i + 1].norm in SCALES and not words[i].mark:
        return int(first) * SCALES[words[i + 1].norm], 2
    if first == "a" and i + 1 < len(words) and words[i + 1].norm in ("hundred", "thousand", "million"):
        return SCALES[words[i + 1].norm], 2
    if re.fullmatch(r"0\d+|\d+(\.\d+)+", first):
        return first, 1
    if first not in UNITS and first not in TENS:
        return (int(first), 1) if re.fullmatch(r"\d+", first) else (None, 0)
    total, group, used, last = 0, 0, 0, None
    while i + used < len(words):
        word = words[i + used].norm
        if used and words[i + used - 1].mark:
            break
        if word in UNITS and last in (None, "tens", "scale") and not (last == "tens" and UNITS[word] in (0, *range(10, 20))):
            group += UNITS[word]
            last = "unit"
        elif word in TENS and last in (None, "scale"):
            group += TENS[word]
            last = "tens"
        elif word in SCALES and last in ("unit", "tens", "scale"):
            if word == "hundred":
                group *= 100
            else:
                total += (group or 1) * SCALES[word]
                group = 0
            last = "scale"
        elif word == "and" and last == "scale" and i + used + 1 < len(words) and (
                words[i + used + 1].norm in UNITS or words[i + used + 1].norm in TENS):
            pass
        else:
            break
        used += 1
    value = total + group
    # A year: nineteen eighty four, twenty twenty six.
    if used == 1 and value in (18, 19, 20) and not words[i].mark and i + 1 < len(words):
        tail, more = whole(words, i + 1) if words[i + 1].norm in TENS or words[i + 1].norm in UNITS else (None, 0)
        if tail is not None and 10 <= tail < 100:
            return value * 100 + tail, used + more
    return value, used


def decimals(words, i):
    digits, used = "", 0
    while i + used < len(words):
        word = words[i + used].norm
        if used and (words[i + used - 1].mark or words[i + used].norm in TENS):
            break
        if re.fullmatch(r"\d+", word):
            digits += word
        elif word in UNITS:
            digits += str(UNITS[word])
        elif word in TENS and not used:
            value, more = whole(words, i)
            return str(value), more
        else:
            break
        used += 1
        if word in UNITS and UNITS[word] >= 10:
            break
    return (digits, used) if digits else (None, 0)


def money_cents(words):
    """'45 dollars and 50 cents' as '45.50 dollars', 'three and a half' as '3.5'."""
    out = []
    i = 0
    while i < len(words):
        norms = [w.norm for w in words[i:i + 5]]
        if len(norms) == 5 and norms[1] == "dollars" and norms[2] == "and" and norms[4] == "cents" and norms[0].isdigit():
            out.append(Word(f"{norms[0]}.{norms[3]:0>2}", words[i].text, "", words[i].line, words[i].first))
            out.append(Word("dollars", "", words[i + 4].mark, words[i].line))
            i += 5
        elif len(norms) >= 4 and norms[0].isdigit() and norms[1:4] == ["and", "a", "half"]:
            out.append(Word(f"{norms[0]}.5", words[i].text, words[i + 3].mark, words[i].line, words[i].first))
            i += 4
        else:
            out.append(words[i])
            i += 1
    return out


def joined_digits(words):
    """Digits said one by one, as in a phone number or a code, as one number."""
    out = []
    i = 0
    while i < len(words):
        j = i
        while j < len(words) and (re.fullmatch(r"\d", words[j].norm) or (j > i and words[j].norm in ("oh", "o"))):
            j += 1
        if j - i >= 3:
            digits = "".join("0" if w.norm in ("oh", "o") else w.norm for w in words[i:j])
            # A phone number is said in groups with a pause between them.
            start = 0
            group = ""
            for k in range(i, j):
                group += digits[k - i]
                if words[k].mark or k == j - 1:
                    out.append(Word(group, words[i + start].text, words[k].mark, words[i].line, words[i + start].first))
                    start, group = k - i + 1, ""
            i = j
        else:
            out.append(words[i])
            i += 1
    return out


def stem(word):
    for ending in ("ings", "ing", "edly", "ed", "ies", "es", "s", "ly", "er", "e", "y"):
        if word.endswith(ending) and len(word) - len(ending) >= 3:
            word = word[: -len(ending)]
            break
    return word[:-1] if len(word) > 3 and word[-1] == word[-2] else word


def norms(text):
    return [w.norm for w in split(text)]


def has(words, phrase):
    """Whether the words of `phrase` stand in a row in `words`, or run together."""
    if not phrase:
        return True
    n = len(phrase)
    if any(words[i:i + n] == phrase for i in range(len(words) - n + 1)):
        return True
    glued = "".join(phrase)
    if len(glued) < 6:
        return False
    for i in range(len(words)):
        run = ""
        for word in words[i:i + n + 2]:
            run += word
            if run == glued:
                return True
            if len(run) > len(glued):
                break
    return False
