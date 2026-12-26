#!/usr/bin/env python3
"""Live preview harness for Onset.

Frozen for the live-preview work. Change it only as its own commit, and re-take
the baseline when you do.

What it measures
    Each clip plays at speaking pace through the real dictation path
    (`crates/inflect-engine/examples/preview_timeline.rs`), followed by GAP ms
    of silence, and the end of the file is the key release. For every preview
    that reaches the engine observer it records the time since key down, which
    is the clip's audio position. Reference word timings come from one
    recognizer pass over the whole clip with word timestamps.

    gap_ms      longest wait between bar updates while speech is continuous.
                Speech is split into stretches at word gaps of 300 ms or more,
                and each stretch counts from its first word's start to its last
                word's end, so the wait for the first words counts too.
    lag_ms      per spoken word, the time from the end of the word to the
                first preview that shows it, median over words. A word first
                shown only at release counts from its end to the release.
    rewrites    words already shown that the next preview changed or removed,
                per 100 reference words: words of a preview outside its longest
                common subsequence with the next one (case and punctuation
                ignored). rewrites_raw counts the same on the text as shown,
                so a full stop that becomes a comma counts too.
    ready_ms    release_to_insert_ms - deliver_ms from the session timings.
    cpu         CPU seconds of this process (the engine) and of the speech
                helper for the one dictation, and the helper's peak footprint.
    foreign     whether another speech or language model helper or bench ran
                during the dictation. They share the GPU, so those rows are
                listed but left out of the RESULT medians.

Usage
    timeline.py words --bin DIR --out FILE CLIP...
    timeline.py run --bin DIR --mode MODE --label NAME [--gap-ms N] [--cut-ms A,B,...]
                    [--repeats N] [--model ID] [--vocab TERM] [--words FILE]
                    [--live-words] CLIP...
    timeline.py report RUN.jsonl... [--words FILE]

DIR holds inflect-stt-worker, inflect-llm-worker and preview_timeline. Output
goes to .audit/preview/<label>/. The last line `run` prints is a RESULT record.
"""

import argparse
import json
import os
import pathlib
import re
import statistics
import subprocess
import sys
import tempfile
import threading
import time
import uuid
import wave

ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT = ROOT / ".audit" / "preview"
MODELS = pathlib.Path(subprocess.check_output([ROOT / "scripts/models-dir.sh"], text=True).strip())
COHERE = MODELS / "cohere-transcribe-2.0-nano-Q8_0.gguf"
PAUSE_SPLIT_MS = 300


def env_for(bin_dir, home):
    env = dict(os.environ)
    env.update(
        INFLECT_HOME=str(home),
        INFLECT_MODELS_DIR=str(MODELS),
        INFLECT_PASTEBOARD=f"app.onset.live.{uuid.uuid4()}",
        INFLECT_STT_WORKER=str(bin_dir / "inflect-stt-worker"),
        INFLECT_LLM_WORKER=str(bin_dir / "inflect-llm-worker"),
    )
    env.pop("INFLECT_AUDIO_WAV", None)
    return env


def padded(clip, gap_ms, work, cut_ms=None):
    """The clip, cut at cut_ms when given, followed by gap_ms of digital silence, so the
    release comes gap_ms after it."""
    tag = f".cut{cut_ms}" if cut_ms is not None else ""
    out = work / f"{clip.stem}.gap{gap_ms}{tag}.wav"
    with wave.open(str(clip)) as src, wave.open(str(out), "wb") as dst:
        dst.setparams(src.getparams())
        n = src.getnframes()
        if cut_ms is not None:
            n = min(n, src.getframerate() * cut_ms // 1000)
        dst.writeframes(src.readframes(n))
        frames = src.getframerate() * gap_ms // 1000
        dst.writeframes(bytes(frames * src.getsampwidth() * src.getnchannels()))
    return out


FOREIGN = re.compile(r"inflect-stt-worker|inflect-llm-worker|inflect bench")


class ForeignWatch:
    """Samples, every half second, whether a GPU user other than this run is alive."""

    def __init__(self, own_dir):
        self.own = str(own_dir)
        self.busy = []
        self.stop = threading.Event()
        self.thread = threading.Thread(target=self.run, daemon=True)
        self.thread.start()

    def run(self):
        while not self.stop.is_set():
            out = subprocess.run(["ps", "-Ao", "command"], stdout=subprocess.PIPE, text=True).stdout
            if any(FOREIGN.search(l) and self.own not in l for l in out.splitlines()):
                self.busy.append(time.time() * 1000)
            self.stop.wait(0.5)

    def during(self, start_ms, length_ms):
        return any(start_ms <= t <= start_ms + length_ms for t in self.busy)

    def close(self):
        self.stop.set()
        self.thread.join()


def norm(text):
    return re.findall(r"[\w']+", text.casefold())


def coverage(preview, reference):
    """Index of the last reference word the preview covers, by semi-global word alignment
    (reference words after the preview's end cost nothing). -1 when it covers none."""
    p, r = preview, reference
    if not p:
        return -1
    inf = 10**9
    # dp[i][j]: cost of aligning p[:i] with r[:j]; back pointers recover the alignment.
    dp = [[inf] * (len(r) + 1) for _ in range(len(p) + 1)]
    back = [[None] * (len(r) + 1) for _ in range(len(p) + 1)]
    dp[0] = list(range(len(r) + 1))
    for i in range(1, len(p) + 1):
        dp[i][0] = i
        back[i][0] = "ins"
        for j in range(1, len(r) + 1):
            options = [
                (dp[i - 1][j - 1] + (p[i - 1] != r[j - 1]), "sub"),
                (dp[i - 1][j] + 1, "ins"),
                (dp[i][j - 1] + 1, "del"),
            ]
            dp[i][j], back[i][j] = min(options)
    j = min(range(len(r) + 1), key=lambda k: (dp[len(p)][k], k))
    i = len(p)
    # Walk back to the reference word paired with the last preview word.
    while i > 0 and j > 0:
        step = back[i][j]
        if step == "sub":
            return j - 1
        if step == "ins":
            i -= 1
        else:
            j -= 1
    return j - 1


def lcs(a, b):
    row = [0] * (len(b) + 1)
    for x in a:
        prev = 0
        for j, y in enumerate(b):
            cur = row[j + 1]
            row[j + 1] = prev + 1 if x == y else max(row[j + 1], row[j])
            prev = cur
    return row[-1]


def rewrites(partials, split):
    return sum(len(split(a)) - lcs(split(a), split(b))
               for (_, a), (_, b) in zip(partials, partials[1:]))


def stretches(words):
    """Continuous speech: runs of reference words split at gaps of PAUSE_SPLIT_MS or more."""
    out = []
    for _, start, end in words:
        if out and start - out[-1][1] < PAUSE_SPLIT_MS:
            out[-1][1] = end
        else:
            out.append([start, end])
    return out


def metrics(run, words):
    ref = [norm(w[0]) for w in words]
    ref_flat, owner = [], []
    for idx, toks in enumerate(ref):
        for t in toks:
            ref_flat.append(t)
            owner.append(idx)
    partials = [(t, text) for t, text in run["partials"]]
    release_ms = run["finished_ms"] - (run["release_to_insert_ms"] or 0)

    gaps = []
    for start, end in stretches(words):
        points = [start] + [t for t, _ in partials if start < t < end] + [end]
        gaps.append(max(b - a for a, b in zip(points, points[1:])))

    first_shown = {}
    for t, text in partials:
        c = coverage(norm(text), ref_flat)
        if c < 0:
            continue
        for idx in range(owner[c] + 1):
            first_shown.setdefault(idx, t)
    lags = []
    for idx, (_, _, end) in enumerate(words):
        lags.append(first_shown.get(idx, release_ms) - end)

    ready = None
    if run["release_to_insert_ms"] is not None:
        ready = run["release_to_insert_ms"] - (run["deliver_ms"] or 0)
    return {
        "clip": pathlib.Path(run["wav"]).name.split(".gap")[0] + cut_tag(run["wav"]),
        "mode": run.get("mode"),
        "previews": len(partials),
        "gap_ms": round(max(gaps)) if gaps else None,
        "lag_ms": round(statistics.median(lags)) if lags else None,
        "lag_p90_ms": round(sorted(lags)[int(0.9 * (len(lags) - 1))]) if lags else None,
        "rewrites_per_100": round(100 * rewrites(partials, norm) / max(1, len(ref_flat)), 1),
        "rewrites_raw_per_100": round(
            100 * rewrites(partials, str.split) / max(1, len(ref_flat)), 1),
        "ready_ms": ready,
        "main_cpu_s": run["main_cpu_s"],
        "helper_cpu_s": run["helper_cpu_s"],
        "helper_peak_mb": round(run["helper_peak_footprint"] / 2**20, 1),
        "load": run["load"],
        "foreign": int(bool(run.get("foreign"))),
        "final_text": run["final_text"],
    }


def heard(run):
    """A dictation without words ends without text, and so without times."""
    return "finished_ms" in run


def measure(runs, words):
    for run in runs:
        if not heard(run):
            print(f"no words heard: {run['wav']}", file=sys.stderr)
    return [metrics(run, words[pathlib.Path(run["wav"]).stem.split(".gap")[0]])
            for run in runs if heard(run)]


def cut_tag(wav):
    m = re.search(r"\.cut(\d+)", str(wav))
    return f"@{m.group(1)}" if m else ""


def load_words(path):
    table = {}
    for line in pathlib.Path(path).read_text().splitlines():
        d = json.loads(line)
        table[pathlib.Path(d["wav"]).stem] = d["words"]
    return table


def cmd_words(args):
    bin_dir = pathlib.Path(args.bin).resolve()
    clips = [str(pathlib.Path(c).resolve()) for c in args.clips]
    with tempfile.TemporaryDirectory() as home:
        out = subprocess.run(
            [bin_dir / "preview_timeline", "words", str(COHERE), *clips],
            env=env_for(bin_dir, home),
            check=True,
            stdout=subprocess.PIPE,
            text=True,
        ).stdout
    pathlib.Path(args.out).write_text(out)
    print(f"wrote {args.out} ({len(out.splitlines())} clips)")


def summarize(rows):
    clean = [r for r in rows if not r["foreign"]]

    def med(key):
        vals = [r[key] for r in clean if r[key] is not None]
        return statistics.median(vals) if vals else None

    return {k: med(k) for k in ("previews", "gap_ms", "lag_ms", "rewrites_per_100",
                                "rewrites_raw_per_100", "ready_ms", "main_cpu_s",
                                "helper_cpu_s", "helper_peak_mb")}


def print_rows(rows):
    cols = ["clip", "mode", "previews", "gap_ms", "lag_ms", "lag_p90_ms", "rewrites_per_100",
            "rewrites_raw_per_100", "ready_ms", "main_cpu_s", "helper_cpu_s", "helper_peak_mb", "load",
            "foreign"]
    print("\t".join(cols))
    for r in rows:
        cells = []
        for c in cols:
            v = r[c]
            cells.append(f"{v:.3f}" if isinstance(v, float) and c.endswith("cpu_s") else
                         f"{v:.2f}" if isinstance(v, float) else str(v))
        print("\t".join(cells))


def cmd_run(args):
    bin_dir = pathlib.Path(args.bin).resolve()
    words = load_words(args.words)
    out_dir = OUT / args.label
    out_dir.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as work:
        work = pathlib.Path(work)
        cuts = [int(c) for c in args.cut_ms.split(",")] if args.cut_ms else [None]
        clips = [padded(pathlib.Path(c), args.gap_ms, work, cut) for c in args.clips for cut in cuts]
        home = work / "home"
        home.mkdir()
        cmd = [bin_dir / "preview_timeline", "run", "--mode", args.mode,
               "--repeats", str(args.repeats), "--warmup", "1"]
        if args.model:
            cmd += ["--model", args.model]
        for term in args.vocab:
            cmd += ["--vocab", term]
        if args.live_words:
            cmd += ["--live-words"]
        watch = ForeignWatch(bin_dir)
        raw = subprocess.run(cmd + [str(c) for c in clips], env=env_for(bin_dir, home),
                             stdout=subprocess.PIPE, text=True)
        watch.close()
    path = out_dir / f"{args.mode}.jsonl"
    path.write_text(raw.stdout)
    runs = [json.loads(line) for line in raw.stdout.splitlines()]
    for run in runs:
        if heard(run):
            run["foreign"] = watch.during(run["started_unix_ms"], run["finished_ms"])
    path.write_text("".join(json.dumps(run) + "\n" for run in runs))
    errors = raw.returncode != 0
    rows = measure(runs, words)
    print_rows(rows)
    summary = summarize(rows)
    print("RESULT", json.dumps({"label": args.label, "mode": args.mode, "runs": len(rows),
                                "silent": len(runs) - len(rows),
                                "foreign": sum(r["foreign"] for r in rows),
                                "errors": int(errors), **summary}))
    leftover = subprocess.run(["pgrep", "-f", str(bin_dir / "inflect-stt-worker")],
                              stdout=subprocess.PIPE, text=True).stdout.split()
    if leftover:
        print(f"WARNING helper processes left: {leftover}", file=sys.stderr)
    return 1 if errors else 0


def cmd_report(args):
    words = load_words(args.words)
    rows = measure([json.loads(line) for path in args.runs
                    for line in pathlib.Path(path).read_text().splitlines()], words)
    print_rows(rows)
    print("RESULT", json.dumps(summarize(rows)))


def main():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    w = sub.add_parser("words")
    w.add_argument("--bin", required=True)
    w.add_argument("--out", required=True)
    w.add_argument("clips", nargs="+")
    r = sub.add_parser("run")
    r.add_argument("--bin", required=True)
    r.add_argument("--mode", default="clean")
    r.add_argument("--label", required=True)
    r.add_argument("--gap-ms", type=int, default=300)
    r.add_argument("--repeats", type=int, default=1)
    r.add_argument("--model")
    r.add_argument("--vocab", action="append", default=[])
    r.add_argument("--live-words", action="store_true",
                   help="turn the live words setting on, so previews run (builds that have it)")
    r.add_argument("--words", default=str(OUT / "words.jsonl"))
    r.add_argument("--cut-ms", help="comma-separated cut points; each clip is cut there and "
                   "released gap-ms later, for a release in the middle of speech")
    r.add_argument("clips", nargs="+")
    p = sub.add_parser("report")
    p.add_argument("--words", default=str(OUT / "words.jsonl"))
    p.add_argument("runs", nargs="+")
    args = ap.parse_args()
    return {"words": cmd_words, "run": cmd_run, "report": cmd_report}[args.cmd](args) or 0


if __name__ == "__main__":
    sys.exit(main())
