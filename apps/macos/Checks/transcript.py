"""Compares a delivered dictation with what was said.

compare(final, reference) returns the word edits between them, ignoring case, punctuation and
smart formatting, or raises Mismatch when a number is wrong: every number must come out as
said ("ten" may arrive as "10", never as "11"), and a spoken list must arrive as lines numbered
1, 2, 3, one for each spoken marker ("First,", "Second,", "Finally,").

    python3 apps/macos/Checks/transcript.py    runs the self-test
"""

import re

MARKERS = re.compile(r"(?:^|(?<=[.!?] ))(?:First|Second|Third|Fourth|Fifth|Finally|Lastly), ")
UNITS = "zero one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen".split()
TENS = "twenty thirty forty fifty sixty seventy eighty ninety".split()


class Mismatch(Exception):
    pass


def numbers(text):
    """The numbers in `text`, in order, from digits or number words ("twenty five" is 25)."""
    values = []
    pending_tens = False
    for token in re.findall(r"\d+(?:[.,:]\d+)*|[a-z]+", text.casefold()):
        if token[0].isdigit():
            values.append(token.replace(",", ""))
            pending_tens = False
        elif token in TENS:
            values.append(str(20 + 10 * TENS.index(token)))
            pending_tens = True
        elif token in UNITS:
            value = UNITS.index(token)
            if pending_tens and 0 < value < 10:
                values[-1] = str(int(values[-1]) + value)
            else:
                values.append(str(value))
            pending_tens = False
        else:
            pending_tens = False
    return values


def compare(final, reference):
    """Word edits between `final` and `reference`, and the reference's length in words."""
    numbered = [int(m.group(1)) for m in re.finditer(r"(?m)^(\d+)\. ", final)]
    if numbered:
        if numbered != list(range(1, len(numbered) + 1)):
            raise Mismatch(f"list numbered {numbered}")
        final = re.sub(r"(?m)^\d+\. ", "", final)
        reference, markers = MARKERS.subn("", reference)
        if markers != len(numbered):
            raise Mismatch(f"{len(numbered)} numbered lines for {markers} spoken list markers")
    if numbers(final) != numbers(reference):
        raise Mismatch(f"numbers {numbers(final)} for {numbers(reference)}")

    spelled = UNITS[:13]

    def spoken(text):
        words = re.findall(r"\w+", text.casefold())
        return [spelled[int(w)] if w.isdigit() and int(w) < len(spelled) else w for w in words]

    ref = spoken(reference)
    row = list(range(len(ref) + 1))
    for word in spoken(final):
        next_row = [row[0] + 1]
        for i, expected in enumerate(ref):
            next_row.append(min(row[i] + (word != expected), row[i + 1] + 1, next_row[i] + 1))
        row = next_row
    return row[-1], len(ref)


def _self_test():
    ref = ("First, check the release checklist and verify every binary is signed. Second, run the "
           "latency benchmark on the ten second dictation clip. Finally, paste the summary table "
           "into the architecture note.")
    good = ("1. Check the release checklist and verify every binary is signed\n2. Run the latency "
            "benchmark on the 10 second dictation clip\n3. Paste the summary table into the "
            "architecture note")
    assert compare(good, ref) == (0, 28)
    assert compare(good.replace("10 second", "ten second"), ref) == (0, 28)
    plain = ref.replace("is signed", "assigned")
    assert compare(plain, ref)[0] == 2
    for wrong in [good.replace("10 second", "11 second"), good.replace("2. Run", "9. Run"),
                  good.replace("\n3. Paste", " Paste")]:
        try:
            compare(wrong, ref)
        except Mismatch:
            continue
        raise AssertionError(f"accepted {wrong!r}")
    assert numbers("twenty five dollars and 3:30 PM") == ["25", "3:30"]
    print("transcript.py self-test passed")


if __name__ == "__main__":
    _self_test()
