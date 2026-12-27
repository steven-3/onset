#!/usr/bin/env python3
"""A model helper without a model, for the tests of the app's side. It crashes, hangs or lies when it is
told to.

  fake.py MODE [LOG]              the speech helper
  fake.py --model PATH ...        the language helper. The name of the file is how it starts, and
                                  what the user says in a request is what it does with that one.
"""

import json
import os
import select
import struct
import sys
import time

LOG = ""


def note(line):
    if LOG:
        with open(LOG, "a") as log:
            log.write(line + "\n")


def say(data):
    try:
        while data:
            data = data[os.write(1, data):]
    except OSError:
        os._exit(0)


def hang():
    time.sleep(60)
    os._exit(0)


class Speech:
    LONG_PASS = 16_000

    def __init__(self, mode):
        self.mode, self.active, self.last, self.samples, self.feeds, self.preview = mode, None, None, 0, 0, False
        self.heard = 0

    def read(self, n):
        data = b""
        while len(data) < n:
            more = os.read(0, n - len(data))
            if not more:
                note("the pipe is closed")
                os._exit(0)
            data += more
        return data

    def frame(self):
        return self.read(struct.unpack("<I", self.read(4))[0])

    def answer(self, tag, body=b""):
        body = body if isinstance(body, bytes) else json.dumps(body).encode()
        say(struct.pack("<IB", 1 + len(body), tag) + body)

    def transcript(self, text, samples):
        self.answer(0x84, {"text": text, "segments": [], "language": "en", "audio_ms": samples // 16, "infer_ms": 1})

    def live(self, stream, revision, shown):
        self.answer(0x89, {"stream_id": stream, "live": {"revision": revision, "shown": shown, "settled": None}})

    def run(self):
        while True:
            frame = self.frame()
            getattr(self, f"on_{frame[0]:02x}")(frame[1:])

    def on_01(self, body):
        if self.mode == "hang on load":
            hang()
        if self.mode == "half a frame on load":
            say(struct.pack("<I", 200) + b"short")
            os._exit(0)
        if self.mode == "too long on load":
            say(b"\xff\xff\xff\xff")
            hang()
        if self.mode == "nonsense on load":
            self.answer(0x81, b"{")
            hang()
        whisper = self.mode == "whisper"
        self.answer(0x81, {"capabilities": {"vocabulary_hints": True, "word_timings": True, "streaming": not whisper},
                           "arch": "whisper" if whisper else "fake", "variant": "fake", "backend": "cpu"})

    def on_02(self, body):
        self.answer(0x82)

    def on_03(self, body):
        if self.mode == "closes its output":
            os.close(1)
            time.sleep(5)
            os._exit(0)
        self.heard = 0
        self.answer(0x83)

    def on_04(self, body):
        self.heard += len(body) // 4
        self.answer(0x83)

    def on_05(self, body):
        if self.mode == "crash on transcribe":
            os.abort()
        if self.mode == "no memory":
            os.kill(os.getpid(), 9)
        if self.last and self.preview and self.active is None:
            self.live(self.last, self.feeds + 1, "too late")
            note("late live")
        if self.mode in ("interruptible", "deaf") and self.heard > self.LONG_PASS:
            note("transcribing")
            if self.mode == "deaf":
                hang()
            while self.frame() != b"\x0d":
                pass
            note("interrupt")
            self.answer(0xFF, {"kind": "Interrupted", "message": "the pass was interrupted"})
            return
        self.transcript(f"samples={self.heard}", self.heard)

    def on_06(self, body):
        self.active = self.last = struct.unpack("<Q", body[:8])[0]
        self.samples = self.feeds = 0
        self.preview = json.loads(body[8:])["live_preview"]
        note("stream")
        self.answer(0x85, body[:8])

    def on_07(self, body):
        self.feeds += 1
        self.samples += (len(body) - 8) // 4
        if self.mode == "dies in a dictation" and self.feeds == 2:
            os._exit(42)
        if self.mode == "too long on feed":
            say(struct.pack("<I", 10 << 20))
            hang()
        if self.preview:
            self.live(self.active, self.feeds, f"live:{self.samples}")
        self.answer(0x86, body[:8])

    def on_10(self, body):
        note("names " + body[8:].decode())
        self.answer(0x86, body[:8])

    def on_09(self, body):
        if self.mode == "slow":
            time.sleep(0.5)
        if self.mode == "hang on finish":
            hang()
        self.active = None
        self.transcript(f"stream={self.samples}", self.samples)
        if self.mode == "own voice":
            self.answer(0x8A, struct.pack("<2f", 0.5, -0.5))

    def on_0a(self, body):
        self.active = None
        self.answer(0x83)

    def on_0b(self, body):
        note("shutdown")
        os._exit(0)

    def on_0d(self, body):
        note("interrupt")

    def on_0e(self, body):
        note("own voice " + body.decode())

    def on_0f(self, body):
        note("known voice " + str(list(struct.unpack(f"<{len(body) // 4}f", body))))


class Language:
    def __init__(self, path, idle):
        self.start, self.idle = os.path.basename(path).removesuffix(".gguf"), idle
        self.data, self.cancelled = b"", 0

    def answer(self, kind, **more):
        say(json.dumps({"type": kind, **more}).encode() + b"\n")

    def done(self, tokens=1):
        self.answer("done", infer_ms=1, prompt_tokens=5, completion_tokens=tokens)

    def request(self, wait):
        """The next one, or None after `wait` seconds."""
        while b"\n" not in self.data:
            if not select.select([0], [], [], wait)[0]:
                return None
            more = os.read(0, 65536)
            if not more:
                note("the pipe is closed")
                os._exit(0)
            self.data += more
        line, self.data = self.data.split(b"\n", 1)
        return json.loads(line)

    def run(self):
        note(f"start {os.getpid()}")
        if self.start == "hangs":
            hang()
        if self.start == "dies":
            os._exit(3)
        if self.start == "nonsense":
            say(b"hello\n")
            hang()
        if self.start == "no model":
            self.answer("error", message="failed to load model")
            os._exit(1)
        self.answer("ready", load_ms=1)
        if self.start == "never reads":
            hang()
        while True:
            it = self.request(self.idle)
            if it is None or it["cmd"] == "shutdown":
                note("shutdown")
                os._exit(0)
            if it["cmd"] == "complete":
                note(f"{it['system_prompt']}|{it['user_prompt']}|{it['max_tokens']}")
                self.complete(it["id"], it["user_prompt"])

    def complete(self, number, words):
        if words == "die":
            self.answer("token", text="half an ")
            os.kill(os.getpid(), 9)
        if words == "hang":
            hang()
        if words == "nonsense":
            say(b"{\"type\":\"to\n")
            hang()
        if words == "error":
            self.answer("error", message="prompt decode failed")
            return
        if words == "wait":
            note("waiting")
            it = self.request(10)
            if it == {"cmd": "cancel", "id": number}:
                note("cancelled")
                self.answer("cancelled")
                return
        if words == "flood":
            while not select.select([0], [], [], 0)[0]:
                self.answer("token", text="x" * 100)
            self.request(1)
            self.answer("cancelled")
            return
        self.answer("token", text="ok:")
        self.answer("token", text=words)
        self.done(2)


def main():
    global LOG
    args = sys.argv[1:]
    if args[0] == "--model":
        LOG = os.path.join(os.path.dirname(args[1]), "log")
        idle = float(args[args.index("--idle-timeout-ms") + 1]) / 1000 if "--idle-timeout-ms" in args else None
        Language(args[1], idle).run()
    LOG = args[1] if len(args) > 1 else ""
    Speech(args[0]).run()


main()
