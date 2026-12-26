#!/usr/bin/env python3
"""Release-to-text latency harness for Inflect.

Frozen for the performance pass. Change it only as its own commit, and re-take
the baseline when you do.

What it measures
    A person holds the shortcut, speaks, stops, and lets go a moment later.
    Each workload clip is a speech fixture cut at the end of its last word,
    followed by GAP milliseconds of room noise. The engine reads the clip at
    speaking pace through the real session path and treats end of file as the
    key release. Two gaps are always measured: 300 ms (the release "a moment
    later") and 0 ms (release at the instant speech ends).

    ready_ms = release_to_insert_ms - deliver_ms, per dictation, both taken
    from the engine's own session timings. It is the time from release until
    the final text is handed to delivery.

Usage
    scripts/hillclimb/harness.py prepare <fixtures-dir>
    scripts/hillclimb/harness.py run <suite> --label <name> [--passes N] [--model ID]
    scripts/hillclimb/harness.py suites

Suites
    primary       five ~10 s utterances, Clean, warm
    raw           the same clips, Raw, warm
    professional  the same clips at the 300 ms gap, Professional (local model), warm
    professional-distinct
                  25 different utterances once each, Professional, warm
    lengths       ~3 s and ~30 s utterances, Clean, warm
    cold          one ~10 s utterance, helpers stopped before every dictation
    cold-professional
                  the same, Professional
    wer           every fixture once at the 300 ms gap, Raw, warm
    vocab         six ~4 s utterances that name a vocabulary term, Clean, warm
    sweep         one ~10 s utterance at gaps 0 to 600 ms, Clean, warm

Output goes to .audit/hillclimb/<label>/<suite>/ and the last line printed is
a one-line RESULT record.
"""

import argparse
import array
import json
import math
import os
import pathlib
import random
import shutil
import subprocess
import sys
import tempfile
import wave
import zlib

ROOT = pathlib.Path(__file__).resolve().parents[2]
WORK = ROOT / "target" / "hillclimb"
OUT = ROOT / ".audit" / "hillclimb"
SAMPLE_RATE = 16_000
FRAME = 320  # 20 ms
SPEECH_RMS = 0.008  # same threshold the speech helper trims with
TAIL_KEEP_MS = 40  # decay of the last phoneme kept before the gap
NOISE_RMS = 0.002  # quiet-room microphone floor used for the gap
GAPS = (0, 300)
SWEEP_GAPS = (0, 100, 200, 300, 450, 600)

TEN_SECOND = [
    "dur_10s",
    "librispeech/260-123286-0002",
    "librispeech/4446-2275-0007",
    "librispeech/6930-75918-0004",
    "librispeech/1188-133604-0032",
]
SHORT = ["dur_03s", "librispeech/6930-75918-0000", "librispeech/260-123286-0001"]
LONG = ["dur_30s", "librispeech/6930-75918-0003"]
JOIN_PAUSE_MS = 250  # quiet between the sentences of a joined passage


def passage(name, book, first, last):
    return (name, [f"librispeech/{book}-{i:04d}" for i in range(first, last + 1)])


# Consecutive sentences of one reader, joined into dictations of 27 to 46 s. Recordings this
# long are where a recognizer may be asked to commit text before the key is released.
PASSAGES = [
    passage("passage_6930_46s", "6930-75918", 0, 3),
    passage("passage_6930_34s", "6930-75918", 3, 4),
    passage("passage_260_31s", "260-123286", 0, 4),
    passage("passage_1188_27s", "1188-133604", 29, 33),
    ("passage_tts_37s", ["dur_30s", "dur_10s"]),
]

SUITES = {
    "primary": dict(clips=TEN_SECOND, gaps=GAPS, mode="clean", passes=4),
    "raw": dict(clips=TEN_SECOND, gaps=GAPS, mode="raw", passes=4),
    "professional": dict(clips=TEN_SECOND, gaps=(300,), mode="professional", passes=4),
    "lengths": dict(clips=SHORT + LONG, gaps=GAPS, mode="clean", passes=4),
    "cold": dict(clips=["dur_10s"], gaps=(300,), mode="clean", passes=5, cold=True),
    "cold-professional": dict(
        clips=["dur_10s"], gaps=(300,), mode="professional", passes=5, cold=True
    ),
    "wer": dict(clips="all", gaps=(300,), mode="raw", passes=1),
    "vocab": dict(
        clips=[f"rates/ss_0{i}_r180" for i in range(1, 7)],
        gaps=(300,),
        mode="clean",
        passes=4,
        vocab=[("NoteSector", ["note sector", "note sektor"])],
    ),
    # The bench runs every pass of a clip back to back, so in "professional" three of four
    # samples repeat the text of the dictation before them. Nobody dictates the same sentence
    # twice in a row, and anything that reuses work between dictations looks better there than
    # it is. This suite runs 25 different utterances once each. Its first row repeats the
    # warm-up clip, so that row is left out of the numbers.
    "professional-distinct": dict(
        clips="librispeech", gaps=(300,), mode="professional", passes=1, skip_first_row=True
    ),
    "sweep": dict(clips=["dur_10s", "librispeech/4446-2275-0007"], gaps=SWEEP_GAPS, mode="clean", passes=4),
    "long": dict(clips=PASSAGES, gaps=GAPS, mode="clean", passes=1),
}


def read_wav(path):
    with wave.open(str(path)) as w:
        if w.getframerate() != SAMPLE_RATE or w.getsampwidth() != 2:
            sys.exit(f"{path}: expected 16 kHz 16-bit PCM")
        data = array.array("h")
        data.frombytes(w.readframes(w.getnframes()))
        if w.getnchannels() > 1:
            data = data[:: w.getnchannels()]
        return data


def speech_end(samples):
    last = None
    for start in range(0, len(samples) - FRAME + 1, FRAME):
        acc = 0
        for v in samples[start : start + FRAME]:
            acc += v * v
        if math.sqrt(acc / FRAME) / 32768 >= SPEECH_RMS:
            last = start + FRAME
    if last is None:
        sys.exit("fixture holds no speech")
    return min(len(samples), last + SAMPLE_RATE * TAIL_KEEP_MS // 1000)


def room_noise(ms, seed):
    rng = random.Random(seed)
    sigma = NOISE_RMS * 32768
    return array.array(
        "h", (int(max(-32768, min(32767, rng.gauss(0, sigma)))) for _ in range(SAMPLE_RATE * ms // 1000))
    )


def write_clip(dest, samples, end, gap_ms, seed):
    gap = room_noise(gap_ms, seed)
    with wave.open(str(dest), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(SAMPLE_RATE)
        w.writeframes(samples[:end].tobytes())
        w.writeframes(gap.tobytes())


def fixture_index(fixtures):
    manifest = json.loads((fixtures / "manifest.json").read_text())
    index = {}
    for key, entry in manifest["duration"].items():
        index[key] = (pathlib.Path(entry["wav"]), entry["reference"])
    for entry in manifest["synthetic_rates"]:
        index[f"rates/{entry['id']}"] = (pathlib.Path(entry["wav"]), entry["reference"])
    for entry in manifest["librispeech"]:
        index[f"librispeech/{entry['id']}"] = (pathlib.Path(entry["wav"]), entry["reference"])
    resolved = {}
    for key, (wav, reference) in index.items():
        if not wav.is_file():
            wav = fixtures / f"{key}.wav"
        if not wav.is_file():
            sys.exit(f"missing fixture audio for {key}")
        resolved[key] = (wav, reference)
    return resolved


def prepare(fixtures):
    index = fixture_index(fixtures)
    if WORK.exists():
        shutil.rmtree(WORK / "workload", ignore_errors=True)
    for suite, spec in SUITES.items():
        if spec["clips"] == "all":
            clips = sorted(index)
        elif spec["clips"] == "librispeech":
            clips = sorted(key for key in index if key.startswith("librispeech/"))
        else:
            clips = spec["clips"]
        dest_dir = WORK / "workload" / suite
        dest_dir.mkdir(parents=True, exist_ok=True)
        for key in clips:
            if isinstance(key, tuple):
                key, parts = key
                samples, references = array.array("h"), []
                for part in parts:
                    wav, reference = index[part]
                    spoken = read_wav(wav)
                    if references:
                        samples.extend(room_noise(JOIN_PAUSE_MS, zlib.crc32(f"{key}:{part}".encode())))
                    samples.extend(spoken[: speech_end(spoken)])
                    references.append(reference)
                end, reference = len(samples), " ".join(references)
            else:
                wav, reference = index[key]
                samples = read_wav(wav)
                end = speech_end(samples)
            for gap in spec["gaps"]:
                stem = f"{key.replace('/', '_')}__g{gap:03d}"
                write_clip(dest_dir / f"{stem}.wav", samples, end, gap, seed=zlib.crc32(f"{key}:{gap}".encode()))
                (dest_dir / f"{stem}.txt").write_text(reference + "\n")
        print(f"prepared {suite}: {len(clips)} clips x gaps {list(spec['gaps'])}")


def percentile(values, pct):
    ordered = sorted(values)
    if not ordered:
        return None
    rank = max(1, math.ceil(pct / 100 * len(ordered)))
    return ordered[rank - 1]


def median(values):
    ordered = sorted(values)
    if not ordered:
        return None
    mid = len(ordered) // 2
    return ordered[mid] if len(ordered) % 2 else (ordered[mid - 1] + ordered[mid]) / 2


def stats(values):
    return dict(
        n=len(values),
        p50=median(values),
        p95=percentile(values, 95),
        min=min(values) if values else None,
        max=max(values) if values else None,
    )


def run(suite, label, passes, model=None):
    spec = SUITES[suite]
    workload = WORK / "workload" / suite
    if not workload.is_dir():
        sys.exit("run `harness.py prepare <fixtures-dir>` first")
    passes = passes or spec["passes"]
    out = OUT / label / suite
    out.mkdir(parents=True, exist_ok=True)
    binary = ROOT / "target" / "release" / "inflect"
    home = tempfile.mkdtemp(prefix="inflect-hillclimb-")
    env = dict(os.environ)
    env["INFLECT_HOME"] = home
    env["INFLECT_MODELS_DIR"] = subprocess.check_output(
        [str(ROOT / "scripts" / "models-dir.sh")], text=True
    ).strip()
    # Deliveries go to a private pasteboard, so a run never touches what the person last copied.
    # ready_ms leaves delivery time out, so this does not move the numbers.
    env["INFLECT_PASTEBOARD"] = "app.inflect.bench"
    for name in ("INFLECT_AUDIO_WAV", "INFLECT_STT_WORKER", "INFLECT_LLM_WORKER"):
        env.pop(name, None)
    cold = spec.get("cold", False)
    for term, heard_as in spec.get("vocab", []):
        add = [str(binary), "vocab", "add", term]
        for alias in heard_as:
            add += ["--heard", alias]
        subprocess.run(add, env=env, check=True, stdout=subprocess.DEVNULL)
    cmd = [
        str(binary),
        "bench",
        str(workload),
        "--session",
        "--mode",
        spec["mode"],
        "--warm-repeats",
        "0" if cold else str(passes),
        "--cold-repeats",
        str(passes) if cold else "0",
        "--warmup",
        "1",
        "--exact-per-clip",
        *(["--model", model] if model else []),
        "--report",
        str(out),
    ]
    load_before = os.getloadavg()
    try:
        proc = subprocess.run(cmd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    finally:
        shutil.rmtree(home, ignore_errors=True)
    (out / "bench.log").write_text(proc.stdout)
    if proc.returncode != 0:
        print(proc.stdout[-2000:])
        sys.exit(f"bench exited with {proc.returncode}")
    load_after = os.getloadavg()
    leftover = subprocess.run(
        ["pgrep", "-f", "inflect-(stt|llm)-worker"], stdout=subprocess.PIPE, text=True
    ).stdout.split()

    report = json.loads((out / "report.json").read_text())
    by_gap = {}
    rows = []
    errors = 0
    work = dict(dictations=0, audio_s=0.0, words=0)
    edits = 0
    ref_words = 0
    fixtures = report["fixtures"][1:] if spec.get("skip_first_row") else report["fixtures"]
    for fixture in fixtures:
        gap = int(fixture["name"].rsplit("__g", 1)[1])
        ready, total, stt, polish, deliver = [], [], [], [], []
        row_edits = 0
        row_words = 0
        for item in fixture["runs"]:
            if item["status"] != "ok":
                errors += 1
                continue
            t = item["timings"]
            if t["release_to_insert_ms"] is None or not item.get("actual_text"):
                errors += 1
                continue
            ready.append(t["release_to_insert_ms"] - (t["deliver_ms"] or 0))
            total.append(t["release_to_insert_ms"])
            stt.append(t["stt_ms"] or 0)
            polish.append(t["polish_ms"] or 0)
            deliver.append(t["deliver_ms"] or 0)
            work["dictations"] += 1
            work["audio_s"] += (item["audio_ms"] or 0) / 1000
            work["words"] += len(item["actual_text"].split())
            row_edits += item["word_errors"] or 0
            row_words += item["reference_words"] or 0
        edits += row_edits
        ref_words += row_words
        by_gap.setdefault(gap, []).extend(ready)
        rows.append(
            dict(
                clip=fixture["name"],
                gap_ms=gap,
                ready=stats(ready),
                release_to_insert=stats(total),
                stt_p50=median(stt),
                polish_p50=median(polish),
                deliver_p50=median(deliver),
                wer=(row_edits / row_words) if row_words else None,
                text=next((r["actual_text"] for r in fixture["runs"] if r.get("actual_text")), None),
            )
        )
    summary = dict(
        suite=suite,
        label=label,
        mode=spec["mode"],
        cold=cold,
        passes=passes,
        commit=subprocess.run(
            ["git", "-C", str(ROOT), "rev-parse", "--short", "HEAD"], stdout=subprocess.PIPE, text=True
        ).stdout.strip(),
        dirty=bool(
            subprocess.run(
                ["git", "-C", str(ROOT), "status", "--porcelain", "--untracked-files=no"],
                stdout=subprocess.PIPE,
                text=True,
            ).stdout.strip()
        ),
        load_before=load_before,
        load_after=load_after,
        errors=errors,
        helpers_left_alive=len(leftover),
        work=work,
        wer=(edits / ref_words) if ref_words else None,
        word_edits=edits,
        reference_words=ref_words,
        ready_by_gap={str(gap): stats(values) for gap, values in sorted(by_gap.items())},
        rows=rows,
    )
    (out / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")

    print(f"suite={suite} label={label} mode={spec['mode']} cold={cold} commit={summary['commit']}{'+dirty' if summary['dirty'] else ''}")
    print(f"{'clip':44} {'gap':>4} {'n':>3} {'ready p50':>9} {'p95':>5} {'min':>5} {'max':>5} {'stt':>5} {'pol':>5} {'del':>4} {'wer':>6}")
    for row in rows:
        r = row["ready"]
        wer = "-" if row["wer"] is None else f"{row['wer'] * 100:.1f}%"
        print(
            f"{row['clip'][:44]:44} {row['gap_ms']:>4} {r['n']:>3} {r['p50']!s:>9} {r['p95']!s:>5} {r['min']!s:>5} {r['max']!s:>5} "
            f"{row['stt_p50']!s:>5} {row['polish_p50']!s:>5} {row['deliver_p50']!s:>4} {wer:>6}"
        )
    parts = []
    for gap, s in summary["ready_by_gap"].items():
        parts.append(f"gap{gap}: p50={s['p50']} p95={s['p95']} min={s['min']} max={s['max']} n={s['n']}")
    wer = "-" if summary["wer"] is None else f"{summary['wer'] * 100:.2f}%"
    print(
        f"RESULT suite={suite} label={label} ready_ms {' | '.join(parts)} | errors={errors} "
        f"dictations={work['dictations']} audio_s={work['audio_s']:.0f} words={work['words']} "
        f"wer={wer} ({edits}/{ref_words}) helpers_left={len(leftover)} "
        f"load={load_before[0]:.2f}->{load_after[0]:.2f}"
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)
    p = sub.add_parser("prepare")
    p.add_argument("fixtures", type=pathlib.Path)
    r = sub.add_parser("run")
    r.add_argument("suite", choices=sorted(SUITES))
    r.add_argument("--label", required=True)
    r.add_argument("--passes", type=int)
    r.add_argument("--model", help="speech model id; the selected model when omitted")
    sub.add_parser("suites")
    args = parser.parse_args()
    if args.command == "prepare":
        prepare(args.fixtures.resolve())
    elif args.command == "run":
        run(args.suite, args.label, args.passes, args.model)
    else:
        for name, spec in SUITES.items():
            print(name, spec)


if __name__ == "__main__":
    main()
