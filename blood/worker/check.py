#!/usr/bin/env python3
"""Runs the model helpers as Onset does, without the app.

  check.py frames SPEECH [LANGUAGE]            what a helper does with broken input. Needs no model.
  check.py speech MODEL OLD NEW WAV...         two speech helpers on the same recordings
  check.py language MODEL OLD NEW              two language helpers on the same requests
  check.py voices MODEL VOICES OLD NEW         two speech helpers with the speaker model, on two people
  check.py app ASK stt|llm MODEL OLD NEW ...   what the app side in Blood (`ask.blood`) gets from two
                                               helpers, and that they end when the app is killed

`speech` and `language` print one line of JSON for each answer as it comes, then what differs, the
speed and the memory. Both load a model on the graphics chip: run one at a time.
"""

import array
import json
import os
import queue
import re
import struct
import subprocess
import sys
import tempfile
import threading
import time
import wave

RATE = 16_000
TAGS = {0x81: "loaded", 0x82: "warmed_up", 0x83: "ack", 0x84: "transcript", 0x85: "stream_begun",
        0x86: "stream_ack", 0x89: "live", 0x8A: "learned_voice", 0xFF: "error"}


def footprint(pid):
    """Megabytes now and at the most, as Activity Monitor counts them."""
    text = subprocess.run(["footprint", "-p", str(pid)], capture_output=True, text=True).stdout
    found = {}
    for name in ("phys_footprint", "phys_footprint_peak"):
        at = re.search(rf"\b{name}: ([\d.]+) (\w+)", text)
        scale = {"B": 1 / 1048576, "KB": 1 / 1024, "MB": 1, "GB": 1024}
        found[name] = round(float(at[1]) * scale[at[2]], 1) if at else None
    return found["phys_footprint"], found["phys_footprint_peak"]


class Helper:
    def __init__(self, args, env=None):
        self.started = time.monotonic()
        self.p = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                  env={**os.environ, **(env or {})})
        self.answers = queue.Queue()
        self.errors = b""
        threading.Thread(target=self._read, daemon=True).start()
        threading.Thread(target=self._read_errors, daemon=True).start()

    def _read_errors(self):
        self.errors = self.p.stderr.read()

    def next(self, timeout=120):
        """The next answer with the time it came, or None at the end of the pipe."""
        return self.answers.get(timeout=timeout)

    def write(self, data):
        self.p.stdin.write(data)
        self.p.stdin.flush()

    def end(self, timeout=10):
        if not self.p.stdin.closed:
            self.p.stdin.close()
        return self.p.wait(timeout)


class Speech(Helper):
    def _read(self):
        while len(head := self.p.stdout.read(4)) == 4:
            frame = self.p.stdout.read(struct.unpack("<I", head)[0])
            kind, body = TAGS.get(frame[0], frame[0]), frame[1:]
            if kind in ("loaded", "transcript", "error", "live"):
                body = json.loads(body)
            self.answers.put((kind, body, time.monotonic()))
        self.answers.put(None)

    def send(self, tag, body=b""):
        body = body if isinstance(body, bytes) else json.dumps(body).encode()
        self.write(struct.pack("<IB", 1 + len(body), tag) + body)

    def ask(self, tag, body=b""):
        self.send(tag, body)
        return self.reply()

    def reply(self):
        """The next answer to a request."""
        while (it := self.next()) and it[0] in ("live", "learned_voice"):
            pass
        return it

    def transcribe(self, pcm, opts):
        start = time.monotonic()
        self.send(0x03, opts)
        self.send(0x04, pcm)
        self.send(0x05)
        while (it := self.reply()) and it[0] == "ack":
            pass
        kind, body, at = it
        return kind, body, (at - start) * 1000

    def dictate(self, number, pcm, opts, pace=1.0):
        """As it is spoken, in steps of 32 ms. Also gives when the first words showed."""
        begun = time.monotonic()
        at = struct.pack("<Q", number)
        first = None
        shown = []
        self.send(0x06, at + json.dumps(opts).encode())
        step = 512 * 4
        for i in range(0, len(pcm), step):
            due = begun + (i // 4) / RATE / pace
            time.sleep(max(0, due - time.monotonic()))
            self.send(0x07, at + pcm[i:i + step])
        released = time.monotonic()
        self.send(0x09, at)
        while it := self.next():
            kind, body, when = it
            if kind == "live":
                if body["live"]["shown"]:
                    first = first or (when - begun) * 1000
                    shown.append(body["live"]["shown"])
            elif kind in ("transcript", "error"):
                return kind, body, (when - released) * 1000, first, shown
        raise SystemExit(f"the helper ended: {self.errors.decode()[-500:]}")


class Language(Helper):
    def _read(self):
        for line in self.p.stdout:
            it = json.loads(line)
            self.answers.put((it["type"], it, time.monotonic()))
        self.answers.put(None)

    def send(self, it):
        self.write(json.dumps(it).encode() + b"\n")

    def complete(self, number, system, user, most=200, temperature=0.0):
        start = time.monotonic()
        self.send({"cmd": "complete", "id": number, "system_prompt": system, "user_prompt": user,
                   "max_tokens": most, "temperature": temperature, "timeout_ms": 60_000})
        text, first = "", None
        while it := self.next():
            kind, body, at = it
            if kind == "token":
                first = first or (at - start) * 1000
                text += body["text"]
            else:
                return kind, body, text, (at - start) * 1000, first
        raise SystemExit(f"the helper ended: {self.errors.decode()[-500:]}")


def sound(path):
    with wave.open(path) as w:
        assert (w.getframerate(), w.getnchannels(), w.getsampwidth()) == (RATE, 1, 2), path
        return array.array("f", (s / 32768 for s in array.array("h", w.readframes(w.getnframes())))).tobytes()


def middle(values):
    return round(sorted(values)[len(values) // 2], 1) if values else None


def compare(kind, runs):
    """`runs` gives (name of the case, what has to be equal, milliseconds) for each helper."""
    differ = 0
    for name in runs[0]:
        if runs[0][name][0] != runs[1][name][0]:
            differ += 1
            print("DIFFERS", name, *(json.dumps(r[name][0], ensure_ascii=False) for r in runs), sep="\n  ")
    print(f"{len(runs[0])} {kind}, {differ} differ")
    return differ


def speech(model, programs, wavs):
    pcm = {os.path.basename(w): sound(w) for w in wavs}
    plain = {"language": "en", "hints": [], "word_timings": True}
    runs = []
    for program in programs:
        h, got, sums = Speech([program]), {}, {}
        ready = time.monotonic()
        kind, info, at = h.ask(0x01, {"model_path": model})
        assert kind == "loaded", info
        sums["load_ms"] = round((at - ready) * 1000)
        sums["idle_mb"] = footprint(h.p.pid)[0]
        got["loaded"] = (info,)
        for number, (name, it) in enumerate(pcm.items(), 1):
            kind, body, ms = h.transcribe(it, plain)
            body.pop("infer_ms", None)
            got[f"{name} whole"] = ([kind, body], ms)
            if info["arch"] == "whisper":  # Onset asks it only for whole recordings
                print(json.dumps({"program": program, "wav": name, "text": body.get("text", body), "whole_ms": round(ms)}), flush=True)
                continue
            kind, body, ms, first, shown = h.dictate(number, it, {**plain, "live_preview": True})
            body.pop("infer_ms", None)
            got[f"{name} dictated"] = ([kind, body], ms, first)
            print(json.dumps({"program": program, "wav": name, "text": body.get("text", body), "release_ms": round(ms), "first_word_ms": first and round(first), "shown": len(shown)}), flush=True)
        kind, body, _ = h.transcribe(next(iter(pcm.values())), {**plain, "word_timings": False, "hints": ["Onset"], "names": ["Onset"], "without_slips": True})
        body.pop("infer_ms", None)
        got["names and slips"] = ([kind, body], 0)
        sums["used_mb"], sums["peak_mb"] = footprint(h.p.pid)
        sums["whole_ms"] = middle([v[1] for k, v in got.items() if k.endswith("whole")])
        sums["release_ms"] = middle([v[1] for k, v in got.items() if k.endswith("dictated")])
        sums["first_word_ms"] = middle([v[2] for k, v in got.items() if k.endswith("dictated") and v[2]])
        sums["exit"] = h.end()
        runs.append(got)
        print(json.dumps({"program": program, **sums}), flush=True)
    return compare("answers", runs)


def say(*parts):
    """What two voices of this Mac say one after the other, the second one from across the room."""
    out = array.array("f")
    with tempfile.TemporaryDirectory() as folder:
        for who, text in parts:
            path = os.path.join(folder, "said.wav")
            subprocess.run(["say", "-v", who, "--data-format=LEI16@16000", "-o", path, text], check=True)
            part = array.array("f", sound(path))
            loud = (sum(s * s for s in part) / len(part)) ** 0.5
            gain = 10 ** ((-26 if who == USER else -46) / 20) / loud
            out.extend(s * gain for s in part)
            out.extend([0.0] * (RATE * 6 // 10))
    return out.tobytes()


USER, OTHER = "Samantha", "Daniel"
PLAN = [(USER, "The first draft of the plan is ready for everybody to read."),
        (OTHER, "I told him yesterday that the kitchen has to be painted again before the guests arrive."),
        (USER, "Please send your comments before the end of the week."),
        (OTHER, "And then we drove all the way back home because somebody had left the lights on."),
        (USER, "I will put them together on Monday morning and send a new version.")]


def voices(model, speakers, *programs):
    alone = say((USER, "This is only me, and I am talking about the weather of the last few days, which was cold and dry."))
    mixed = {"two people": say(*PLAN[:3]), "longer": say(*PLAN, *PLAN[1:])}
    plain, runs = {"language": "en", "hints": [], "word_timings": False}, []
    for program in programs:
        h, got = Speech([program]), {}
        h.send(0x0E, speakers)
        assert h.ask(0x01, {"model_path": model})[0] == "loaded"
        time.sleep(4)  # The speaker model loads beside.
        for number, (name, it) in enumerate({"alone": alone, "again": alone, **mixed}.items(), 1):
            kind, body, ms, *_ = h.dictate(number, it, plain, pace=2.0)
            print(json.dumps({"program": program, "case": name, "text": body.get("text", body), "release_ms": round(ms)}), flush=True)
            got[name] = ([kind, body.get("text")], ms)
        print(json.dumps({"program": program, "peak_mb": footprint(h.p.pid)[1], "exit": h.end()}), flush=True)
        runs.append(got)
    return compare("answers", runs)


SYSTEM = "Clean up the dictation. Remove fillers and slips, add punctuation, and keep the words. Answer with the text only."
SPOKEN = [
    "um so i think we should uh move the meeting to thursday because because the room is taken on wednesday",
    "please buy milk eggs and bread and also call the plumber about the kitchen sink before five",
    "der termin ist am montag um zehn uhr äh nein am dienstag um elf uhr",
    "the function returns a list of of pairs first the key then the value and it fails when the file is missing 👍",
]


def language(model, programs):
    runs = []
    for program in programs:
        h, got, sums = Language([program, "--model", model]), {}, {}
        kind, info, at = h.next()
        assert kind == "ready", info
        sums["load_ms"] = round((at - h.started) * 1000)
        sums["idle_mb"] = footprint(h.p.pid)[0]
        number = 0
        for temperature in (0.0, 0.2):  # What the app asks for.
            for at, words in enumerate(SPOKEN):
                number += 1
                kind, body, text, ms, first = h.complete(number, SYSTEM, f"<transcript>\n{words}\n</transcript>", temperature=temperature)
                body.pop("infer_ms", None)
                got[f"{at} at {temperature}"] = ([kind, body, text], ms, first)
                print(json.dumps({"program": program, "case": f"{at} at {temperature}", "ms": round(ms), "first_ms": first and round(first), "text": text}, ensure_ascii=False), flush=True)
        for name, system, user, most in (("no system", "", "Say hello.", 24), ("one word", SYSTEM, "hi", 1), ("instructions only", SYSTEM, "", 1), ("too long", SYSTEM, "word " * 3000, 8)):
            number += 1
            kind, body, text, ms, first = h.complete(number, system, user, most)
            body.pop("infer_ms", None)
            got[name] = ([kind, body, text], ms, first)
        sums["used_mb"], sums["peak_mb"] = footprint(h.p.pid)
        sums["answer_ms"] = middle([v[1] for k, v in got.items() if " at " in k])
        sums["first_ms"] = middle([v[2] for k, v in got.items() if " at " in k and v[2]])
        sums["exit"] = h.end()
        runs.append(got)
        print(json.dumps({"program": program, **sums}), flush=True)
    return compare("answers", runs)


def expect(what, ok, seen=""):
    print("ok   " if ok else "FAIL ", what, "" if ok else seen, flush=True)
    return 0 if ok else 1


def frames(program, language_program=None):
    bad = 0
    for name, data in (("a length over the limit", struct.pack("<I", 0xFFFF_FFFF)), ("half a frame, then the end", struct.pack("<IB", 100, 1) + b"{"),
                       ("nothing at all", b""), ("a frame of no bytes", struct.pack("<I", 0)), ("an unknown tag", struct.pack("<IB", 1, 0x77)),
                       ("text that is no JSON", struct.pack("<IB", 4, 1) + b"\xff\xfe{")):
        h = Speech([program])
        h.write(data)
        h.p.stdin.close()
        seen = []
        while it := h.next(10):
            seen.append(it[:2])
        code = h.p.wait(10)
        print("     ", name, code, seen, h.errors.decode().strip())
        bad += expect(f"speech: {name} ends the helper without a crash", code in (0, 1, 2), code)
    h = Speech([program])
    kind, body, _ = h.ask(0x01, {"model_path": "/none/of/these.gguf"})
    print("     ", kind, body)
    bad += expect("speech: a model that is not there is an error", kind == "error")
    for tag, body in ((0x03, {"language": None, "hints": [], "word_timings": False}), (0x04, b"\0" * 6), (0x05, b""), (0x09, struct.pack("<Q", 9)), (0x02, {"model_path": "/none"})):
        h.send(tag, body)
    h.send(0x0B)
    seen = []
    while it := h.next(10):
        seen.append(it[:2])
    print("     ", *seen, sep="\n      ")
    bad += expect("speech: it ends when it is asked to", h.p.wait(10) == 0)
    if language_program:
        for args in ([], ["--ctx", "x"], ["--what"], ["--model", "/none/of/these.gguf"], ["--model"]):
            h = Language([language_program, *args])
            seen = []
            while it := h.next(20):
                seen.append(it[1])
            print("     ", args, h.p.wait(10), seen)
            bad += expect(f"language: {args} is an error", h.p.returncode in (1, 2) and len(seen) == 1 and seen[0]["type"] == "error", seen)
    return bad


def is_alive(pid):
    """A process that ended and that nobody asked about still has a number."""
    state = subprocess.run(["ps", "-o", "stat=", "-p", str(pid)], capture_output=True, text=True).stdout.strip()
    return bool(state) and not state.startswith("Z")


def app(ask, kind, model, old, new, *rest):
    variable = {"stt": "INFLECT_STT_WORKER", "llm": "INFLECT_LLM_WORKER"}[kind]
    told, bad = [], 0
    for helper in (old, new):
        env = {**os.environ, variable: os.path.abspath(helper)}
        run = subprocess.run([ask, kind, model, *rest], env=env, capture_output=True, text=True, timeout=300)
        print(helper, run.stdout, run.stderr, sep="\n", flush=True)
        bad += expect(f"{kind}: the app gets its answers", run.returncode == 0 and run.stdout)
        # How often the text changes while somebody speaks, and how long all took, is not the same twice.
        told.append([{k: v for k, v in json.loads(line).items() if k not in ("ms", "pieces")} for line in run.stdout.splitlines()])
        waits = subprocess.Popen([ask, "hold", kind, model], env=env, stdout=subprocess.PIPE, text=True)
        pid = int(waits.stdout.readline())
        there = is_alive(pid)
        waits.kill()
        waits.wait()
        died = time.monotonic()
        while is_alive(pid) and time.monotonic() - died < 10:
            time.sleep(0.02)
        bad += expect(f"{kind}: the helper ends when the app is killed", there and not is_alive(pid), f"{time.monotonic() - died:.2f} s")
    return bad + expect(f"{kind}: the app gets the same from both", told[0] == told[1])


def main():
    what, *rest = sys.argv[1:] or [""]
    if what == "frames" and rest:
        return frames(*rest)
    if what == "speech" and len(rest) > 3:
        return speech(rest[0], rest[1:3], rest[3:])
    if what == "language" and len(rest) == 3:
        return language(rest[0], rest[1:])
    if what == "voices" and len(rest) == 4:
        return voices(*rest)
    if what == "app" and len(rest) > 5:
        return app(*rest)
    raise SystemExit(__doc__)


if __name__ == "__main__":
    sys.exit(1 if main() else 0)
