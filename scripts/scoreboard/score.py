#!/usr/bin/env python3
"""The scoreboard: how good a dictation comes out, from speech to finished text, in one page.

  score.py run --label base                      text in, finished text out
  score.py speak                                 the cases spoken into wav files by system voices
  score.py trouble                               those files with noise, a soft voice, a second voice
  score.py run --label base --wavs DIR|clips.tsv speech in, finished text out
  score.py compare base mine                     what got better and what got worse
  score.py show base mail-04                     one case: said, heard, finished, wanted, losses

README.md beside this file explains the cases, the plug-ins and the points.
"""

import argparse
import array
import concurrent.futures
import csv
import json
import os
import random
import re
import shlex
import statistics
import subprocess
import sys
import tempfile
import uuid
import wave
from collections import defaultdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import judge  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
CASES = ROOT / "fixtures/scoreboard"
OUT = Path(os.environ.get("SCOREBOARD_OUT", ROOT / ".audit/scoreboard"))
MODELS = Path(os.environ.get("SCOREBOARD_MODELS") or subprocess.check_output([ROOT / "scripts/models-dir.sh"], text=True).strip())
SPEECH = "cohere-transcribe-2.0-nano"
SPEECH_FILES = {"cohere-transcribe-2.0-nano": "cohere-transcribe-2.0-nano-Q8_0.gguf",
                "parakeet-unified-en-0.6b": "parakeet-unified-en-0.6b-Q8_0.gguf",
                "whisper-large-v3-turbo": "whisper-large-v3-turbo-Q8_0.gguf",
                "cohere-transcribe-2.0": "cohere-transcribe-2.0-Q8_0.gguf"}
LLM = "qwen2.5-1.5b-instruct-q4_k_m"
# The app gives the model this many ms after release. Rules write Clean and Prompt, and the model
# only takes more out.
LIMITS = {"clean": 400, "prompt": 400}
OTHER_LIMIT = 2500
VOICES = ["Samantha", "Daniel", "Karen", "Rishi", "Eddy (English (US))", "Moira", "Tessa", "Reed (English (US))"]
RATES = [175, 195, 215, 235, 165, 205]


# --- Cases ---

def places():
    out = {}
    for line in (CASES / "places.tsv").read_text().splitlines():
        if line and not line.startswith("#"):
            name, family, app, title = line.split("\t")
            out[name] = {"family": family, "app": app, "title": None if title == "-" else title}
    return out


def cases(half="all", only=None):
    where, out = places(), []
    for name in ("open", "held"):
        path = CASES / f"{name}.txt"
        if half not in ("all", name) or not path.is_file():
            continue
        for block in re.split(r"^@ ", path.read_text(), flags=re.M)[1:]:
            head, body = block.split("\n", 1)
            ident, place, *tags = head.split()
            case = {"id": ident, "place": place, "tags": tags, "half": name, "wants": [], "must": [], "never": [], **where[place]}
            for key, value in re.findall(r"^(said|want|or|must|never): (.*?)(?=^(?:said|want|or|must|never): |\Z)", body, re.S | re.M):
                value = value.strip()
                if key == "said":
                    case["said"] = value
                elif key in ("want", "or"):
                    case["wants"].append(value)
                else:
                    case[key] += [v.strip() for v in value.split(";") if v.strip()]
            if not (only and not re.search(only, " ".join([ident, place, *tags]))):
                out.append(case)
    return out


# --- Running ---

def model_dir(home, speech, llm):
    """A models folder of its own with just the models asked for, as copies that take no space."""
    folder = Path(home) / "models"
    folder.mkdir()

    def bring(path):
        subprocess.run(["cp", "-c", str(path), str(folder / path.name)], check=True)
        return folder / path.name

    if speech:
        path = Path(speech) if speech.endswith(".gguf") else MODELS / SPEECH_FILES.get(speech, speech + ".gguf")
        bring(path)
    if llm == "none":
        return folder, None
    path = Path(llm) if llm.endswith(".gguf") else MODELS / f"{llm}.gguf"
    return folder, bring(path)


def helper(build, name):
    """The helper beside the build, or the one in SCOREBOARD_HELPERS when that build has none."""
    beside = build / name
    return beside if beside.is_file() else Path(os.environ.get("SCOREBOARD_HELPERS", ROOT / "target/release")) / name


def engine(rows, args, wavs=False, llm=None):
    """The rows through Onset itself. Each row has an id, a place and a text or a wav."""
    build = Path(args.bin)
    with tempfile.TemporaryDirectory(prefix="scoreboard-") as home:
        speech = args.speech if wavs else None
        folder, llm_path = model_dir(home, speech, llm or args.llm)
        command = [str(build / "examples/scoreboard"), "--smart", args.smart, "--styles", args.styles]
        if args.mode:
            command += ["--mode", args.mode]
        if speech and not speech.endswith(".gguf"):
            command += ["--speech", speech]
        if llm_path:
            command += ["--llm", str(llm_path)]
        if not args.limits:
            command += ["--wait-ms", "15000"]
        if args.words:
            command += ["--words", args.words]
        if args.session:
            command += ["--session"]
        env = {**os.environ, "INFLECT_HOME": str(Path(home) / "home"), "INFLECT_MODELS_DIR": str(folder),
               "INFLECT_PASTEBOARD": f"app.onset.scoreboard.{uuid.uuid4()}",
               "INFLECT_STT_WORKER": str(helper(build, "inflect-stt-worker")),
               "INFLECT_LLM_WORKER": str(helper(build, "inflect-llm-worker"))}
        lines = "".join(json.dumps(r) + "\n" for r in rows)
        done = subprocess.run(command, input=lines, stdout=subprocess.PIPE, text=True, env=env)
        out = [json.loads(line) for line in done.stdout.splitlines() if line.startswith("{")]
        if done.returncode or not out or not out[-1].get("done"):
            sys.exit(f"the engine stopped after {len(out)} of {len(rows)} cases")
        return {r["id"]: r for r in out[:-1]}, out[-1]["memory_mb"]


def plug_in(command, rows, field):
    """The rows through a command of yours.

    With {in} in it, it runs once per case, with the path of the wav or of a text file in its
    place, and prints the text. Without, it runs once: it reads one JSON object per line, and
    writes one per line with the same `id` and the `text`."""
    if "{in}" in command:
        out = {}
        for row in rows:
            with tempfile.NamedTemporaryFile("w", suffix=".txt") as file:
                path = row.get("wav")
                if not path:
                    file.write(row[field])
                    file.flush()
                    path = file.name
                text = subprocess.run(command.replace("{in}", shlex.quote(path)), shell=True, stdout=subprocess.PIPE,
                                      text=True, check=True).stdout
            out[row["id"]] = {"text": text.strip()}
        return out
    lines = "".join(json.dumps(r) + "\n" for r in rows)
    done = subprocess.run(command, shell=True, input=lines, stdout=subprocess.PIPE, text=True, check=True)
    out = {r["id"]: r for r in map(json.loads, filter(lambda l: l.startswith("{"), done.stdout.splitlines()))}
    missing = [r["id"] for r in rows if r["id"] not in out]
    if missing:
        sys.exit(f"the command gave no answer for {len(missing)} cases, the first is {missing[0]}")
    return out


def read_wavs(source, chosen):
    """The clips to hear: a folder made by `speak` or `trouble`, or a tsv with a wav and its words."""
    source = Path(source)
    by_id = {c["id"]: c for c in chosen}
    if source.is_dir():
        found = [({**by_id[p.stem]}, p) for p in sorted(source.glob("*.wav")) if p.stem in by_id]
        return [c for c, _ in found], {c["id"]: str(p.resolve()) for c, p in found}
    with source.open() as file:
        rows = list(csv.DictReader((l for l in file if not l.startswith("#")), delimiter="\t", quoting=csv.QUOTE_NONE))
    where, clips, wavs = places(), [], {}

    def pick(row, *names):
        return next((row[n] for n in names if row.get(n)), "")

    for n, row in enumerate(rows):
        wav = Path(pick(row, "wav", "path", "file", "clip"))
        text = pick(row, "text", "want", "reference", "words", "transcript")
        ident = pick(row, "id") or f"clip-{n:03}"
        wavs[ident] = str(wav if wav.is_absolute() else (source.parent / wav).resolve())
        kind = pick(row, "kind", "set", "source", "type", "condition") or "clip"
        # Only the words said are known, so only words and names can be judged.
        clips.append({"id": ident, "place": "notes", "tags": [kind.replace(" ", "-")], "half": "held" if "held" in pick(row, "half", "split") else "open",
                      "wants": [text], "said": text, "must": [], "never": [], "plain_words": True, **where["notes"]})
    return clips, wavs


def let_go_at_once(path, folder):
    """The clip without the silence at its end: people let go with the last word."""
    with wave.open(path) as file:
        what, sound = file.getparams(), array.array("h", file.readframes(file.getnframes()))
    loud = max(map(abs, sound), default=0) / 50
    end = next((n for n in range(len(sound) - 1, 0, -1) if abs(sound[n]) > loud), len(sound))
    out = Path(folder) / Path(path).name
    with wave.open(str(out), "wb") as file:
        file.setparams(what)
        file.writeframes(sound[: end + what.framerate // 50].tobytes())
    return str(out)


def run(args):
    chosen = cases(args.half, args.only)
    wavs = {}
    if args.wavs:
        chosen, wavs = read_wavs(args.wavs, chosen)
        chosen = [c for c in chosen if not args.only or re.search(args.only, " ".join([c["id"], c["place"], *c["tags"]]))]
    if args.every > 1:
        chosen = chosen[:: args.every]
    if not chosen:
        sys.exit("no case fits")
    cut = tempfile.TemporaryDirectory(prefix="scoreboard-wavs-")
    if args.session:
        wavs.update({c["id"]: let_go_at_once(wavs[c["id"]], cut.name) for c in chosen})
    memory = {}
    heard = {c["id"]: {"heard": c["said"]} for c in chosen}
    if args.heard:
        for row in load(args.heard)["rows"]:
            if row["id"] in heard:
                heard[row["id"]] = {k: row.get(k) for k in ("heard", "stt_ms", "audio_ms")}
    elif args.stt_cmd:
        for ident, row in plug_in(args.stt_cmd, [{"id": c["id"], "wav": wavs[c["id"]]} for c in chosen], "").items():
            heard[ident] = {"heard": row["text"], "stt_ms": row.get("ms")}
    from_wav = bool(args.wavs) and not args.heard and not args.stt_cmd

    rows = []
    for c in chosen:
        row = {"id": c["id"], "app": c["app"], "title": c["title"]}
        row.update({"wav": wavs[c["id"]]} if from_wav else {"text": heard[c["id"]]["heard"]})
        rows.append(row)
    # A clean-up command replaces the language model. It gets the rules' text, or the raw words.
    outside = bool(args.clean_cmd)
    if outside and args.clean_input == "heard" and not from_wav:
        done = {c["id"]: {"heard": heard[c["id"]]["heard"], "final": heard[c["id"]]["heard"]} for c in chosen}
    else:
        done, memory = engine(rows, args, wavs=from_wav, llm="none" if outside else None)
    if outside:
        field = "heard" if args.clean_input == "heard" else "final"
        given = [{"id": c["id"], "text": done[c["id"]][field], "app": c["app"], "place": c["place"],
                  "style": c["family"]} for c in chosen]
        for ident, row in plug_in(args.clean_cmd, given, "text").items():
            done[ident].update(final=row["text"], polish_ms=row.get("ms"), used_llm=True, why_not=None)

    for c in chosen:
        row = done[c["id"]]
        for key in ("stt_ms", "audio_ms"):
            row[key] = row.get(key) if row.get(key) is not None else heard[c["id"]].get(key)
        row["wav"] = wavs.get(c["id"])
    result = {"label": args.label, "setup": setup(args, wavs), "spoken": bool(wavs) or bool(args.heard),
              "memory_mb": memory}
    result["rows"] = [scored(c, done[c["id"]], result["spoken"]) for c in chosen]
    print(save(result, args.worst))


def scored(case, row, spoken):
    if case.get("plain_words"):
        verdict = words_only(case, row)
    else:
        verdict = judge.judge(case, row["heard"] if spoken else case["said"], row["final"])
    errors, of = judge.edits(case["said"], row["heard"])
    return {**{k: case[k] for k in ("id", "place", "family", "tags", "half", "said")}, **row, **verdict,
            "plain_words": bool(case.get("plain_words")), "heard_wrong": errors, "said_words": of}


def save(result, worst):
    folder = OUT / "runs"
    folder.mkdir(parents=True, exist_ok=True)
    (folder / f"{result['label']}.json").write_text(json.dumps(result, indent=0))
    page = report(result, worst)
    (folder / f"{result['label']}.txt").write_text(page)
    return page


def rejudge(args):
    """Runs from before a change to the cases or the points, judged again without running them."""
    known = {c["id"]: c for c in cases()}
    for label in args.labels:
        result = load(label)
        rows = []
        for row in result["rows"]:
            case = known.get(row["id"])
            if not case and row.get("plain_words"):
                case = {**row, "wants": [row["said"]], "must": [], "never": []}
            if case:
                rows.append(scored(case, row, result["spoken"]))
        result["rows"] = rows
        page = save(result, args.worst)
        print("\n".join(page.split("\n")[:8]) + "\n")


def words_only(case, row):
    """A clip whose words are known and nothing else: the speech model's own errors and names."""
    errors, of = judge.edits(case["said"], row["heard"])
    if not of:
        # Nobody spoke. Whatever was written is made up.
        losses = [{"part": "words", "kind": "words out of silence", "share": 1, "detail": "", "stage": "speech", "points": 100}]
        return {"points": 0.0 if errors else 100.0, "ready": not errors, "parts": {}, "wrong": errors, "words": 0, "keys": 0,
                "losses": losses if errors else [], "want": ""}
    items = judge.key_items(case["said"])
    heard = judge.norms(row["heard"])
    bad = [i for i in items if not judge.has(heard, judge.norms(i))]
    losses = [{"part": "words", "kind": "misheard", "share": errors, "detail": "", "stage": "speech", "points": 0}] if errors else []
    losses += [{"part": "names", "kind": "name or number misheard", "share": 1, "detail": i, "stage": "speech", "points": 0} for i in bad]
    words = max(0.0, 1 - 3 * errors / max(of, 1))
    names = 1 - len(bad) / len(items) if items else None
    parts = {"words": words, **({"names": names} if items else {})}
    whole = sum(judge.WEIGHTS[p] for p in parts)
    for loss in losses:
        same = sum(l["share"] for l in losses if l["part"] == loss["part"])
        loss["points"] = 100 * judge.WEIGHTS[loss["part"]] * (1 - parts[loss["part"]]) / whole * loss["share"] / same
    return {"points": 100 * sum(judge.WEIGHTS[p] * s for p, s in parts.items()) / whole, "ready": not errors and not bad,
            "parts": parts, "wrong": errors, "words": of, "keys": len(items), "losses": losses, "want": case["said"]}


def setup(args, wavs):
    rewrite = f"command ({args.clean_input}): {args.clean_cmd}" if args.clean_cmd else args.llm
    if args.stt_cmd:
        ears = f"command: {args.stt_cmd}"
    elif args.heard:
        ears = f"as heard in run {args.heard}"
    else:
        ears = args.speech if wavs else "none, the words as said"
    return {"speech": ears, "rewrite": rewrite, "smart": args.smart, "styles": args.styles, "mode": args.mode or "clean",
            "limits": args.limits, "session": args.session, "bin": str(args.bin), "wavs": args.wavs, "words": args.words}


# --- The page ---

def load(label):
    path = Path(label) if str(label).endswith(".json") else OUT / "runs" / f"{label}.json"
    if not path.is_file():
        sys.exit(f"no run {label}: {path}")
    return json.loads(path.read_text())


def mean(values):
    values = [v for v in values if v is not None]
    return sum(values) / len(values) if values else None


def percent(value):
    return "   -" if value is None else f"{100 * value:4.0f}"


def line(name, rows):
    part = lambda p: percent(mean(r["parts"].get(p) for r in rows))
    wrong = sum(r["wrong"] for r in rows if r["words"]) / max(1, sum(r["words"] for r in rows))
    return (f"{name[:22]:<22}{len(rows):>4}  {mean(r['points'] for r in rows):5.1f}  {percent(mean(r['ready'] for r in rows))}"
            f"  {100 * wrong:5.1f}  {part('names')}  {part('meaning')}   {part('filler')}  {part('layout')}  {part('marks')}")


HEAD = f"{'':<22}{'n':>4}  points  ready words  names meaning filler layout marks"


def report(result, worst=10):
    rows, how = result["rows"], result["setup"]
    page = [f"SCOREBOARD {result['label']}   {len(rows)} dictations",
            f"speech: {how['speech']} | rewrite: {how['rewrite']} | smart formatting {how['smart']} | app styles {how['styles']}"
            + (f" | {how['wavs']}" if how.get("wavs") else "") + ("" if how["limits"] else " | the model may take its time"),
            "",
            HEAD,
            f"{'':<22}{'':>4}  of 100     %  wrong%  right%  kept%  gone% right% right%"]
    page.append(line("ALL", rows))
    for half in ("open", "held"):
        some = [r for r in rows if r["half"] == half]
        if some and len(some) < len(rows):
            page.append(line(half + (" (tune here)" if half == "open" else " (never tune)"), some))
    page.append("")
    for key in ("place", "tags"):
        groups = defaultdict(list)
        for r in rows:
            for name in [r["place"]] if key == "place" else r["tags"]:
                groups[name].append(r)
        few = 1 if len(rows) < 60 else 4
        shown = [(n, g) for n, g in groups.items() if len(g) >= few]
        for name, group in sorted(shown, key=lambda g: mean(r["points"] for r in g[1])):
            page.append(line(name, group))
        page.append("")

    page.append("WHERE THE POINTS GO (of 100 per dictation)")
    kinds = defaultdict(lambda: [0.0, set()])
    for r in rows:
        for loss in r["losses"]:
            kinds[loss["kind"]][0] += loss["points"]
            kinds[loss["kind"]][1].add(r["id"])
    for kind, (points, where) in sorted(kinds.items(), key=lambda k: -k[1][0])[:16]:
        page.append(f"  {points / len(rows):5.2f}  {kind:<44} in {len(where)} dictations")
    if result["spoken"]:
        stages = defaultdict(float)
        for r in rows:
            for loss in r["losses"]:
                stages[loss["stage"]] += loss["points"]
        page.append("  by whom: " + ", ".join(f"{k} {v / len(rows):.1f}" for k, v in sorted(stages.items(), key=lambda s: -s[1])))
        heard = sum(r["heard_wrong"] for r in rows if r["said_words"]) / max(1, sum(r["said_words"] for r in rows))
        page.append(f"  the speech model alone: {100 * heard:.1f}% of the words said are wrong")

    page += ["", "TIME AND MEMORY"]
    for name, key in (("speech model", "stt_ms"), ("clean-up", "polish_ms"), ("release to text", "release_ms")):
        times = sorted(r[key] for r in rows if r.get(key) is not None)
        if times:
            page.append(f"  {name:<16} middle {statistics.median(times):5.0f} ms   nine of ten under {times[int(0.9 * (len(times) - 1))]:5.0f} ms   longest {times[-1]:5.0f} ms")
    late = [r["id"] for r in rows if (r.get("polish_ms") or 0) > LIMITS.get(r.get("mode"), OTHER_LIMIT)]
    if late and not how["limits"]:
        page.append(f"  {len(late)} rewrites took longer here than the app waits (Clean and Prompt 400 ms, others 2,500 ms); there the rules' text goes out")
    unused = [r for r in rows if r.get("why_not")]
    if unused:
        page.append(f"  the rewrite was refused in whole or part in {len(unused)} dictations")
    memory = {k: v for k, v in (result.get("memory_mb") or {}).items() if v}
    if memory:
        page.append("  most memory: " + ", ".join(f"{k} {v} MB" for k, v in memory.items()) + f", together {sum(memory.values())} MB")
    failed = [r["id"] for r in rows if r.get("error")]
    if failed:
        page.append(f"  {len(failed)} dictations ended in an error: {' '.join(failed[:8])}")

    open_rows = [r for r in rows if r["half"] == "open"]
    page += ["", f"THE {min(worst, len(open_rows))} WORST (open half only)"]
    for r in sorted(open_rows, key=lambda r: r["points"])[:worst]:
        page.append(f"{r['id']} {r['place']}  {r['points']:.0f} points: " + why(r))
        if result["spoken"]:
            page.append("  heard: " + short(r["heard"]))
        page.append("  wrote: " + short(r["final"]))
        page.append("  want:  " + short(r["want"]))
    return "\n".join(page) + "\n"


def why(row):
    parts = sorted(row["losses"], key=lambda l: -l["points"])
    seen = []
    for loss in parts:
        text = loss["kind"] + (f" [{loss['detail']}]" if loss["detail"] else "")
        if text not in seen:
            seen.append(text)
    return "; ".join(seen[:4])


def short(text, most=230):
    text = text.replace("\n", "⏎")
    return text if len(text) <= most else text[:most] + "…"


def compare(args):
    a, b = load(args.a), load(args.b)
    old, new = ({r["id"]: r for r in x["rows"]} for x in (a, b))
    both = [i for i in old if i in new]
    print(f"{args.a} -> {args.b}   {len(both)} dictations in both\n")
    names = ["points", "ready", "words wrong %", *judge.WEIGHTS]

    def value(row, name):
        if name == "points":
            return row["points"]
        if name == "ready":
            return 100 * row["ready"]
        if name == "words wrong %":
            return 100 * row["wrong"] / row["words"] if row["words"] else None
        part = row["parts"].get(name)
        return None if part is None else 100 * part

    print(f"{'':<16}{'before':>8}{'after':>8}{'change':>8}   sure?")
    for half in ("all", "open", "held"):
        ids = [i for i in both if half in ("all", old[i]["half"])]
        if not ids or half != "all" and len(ids) == len(both):
            continue
        print(half)
        for name in names if half == "all" else names[:3]:
            pairs = [(value(old[i], name), value(new[i], name)) for i in ids]
            pairs = [(x, y) for x, y in pairs if x is not None and y is not None]
            if not pairs:
                continue
            low, high = spread([y - x for x, y in pairs])
            sure = "yes" if low > 0 or high < 0 else "no, may be chance"
            print(f"  {name:<14}{mean(x for x, _ in pairs):8.1f}{mean(y for _, y in pairs):8.1f}"
                  f"{mean(y - x for x, y in pairs):+8.1f}   {sure} ({low:+.1f} to {high:+.1f})")
    moved = sorted(both, key=lambda i: new[i]["points"] - old[i]["points"])
    worse = [i for i in moved if new[i]["points"] < old[i]["points"] - 1]
    better = [i for i in moved[::-1] if new[i]["points"] > old[i]["points"] + 1]
    print(f"\nbetter {len(better)}, worse {len(worse)}, the same {len(both) - len(better) - len(worse)}")
    kinds = defaultdict(float)
    for i in both:
        for side, rows in ((-1, old), (1, new)):
            for loss in rows[i]["losses"]:
                kinds[loss["kind"]] += side * loss["points"] / len(both)
    print("\nPOINTS LOST BY KIND, CHANGE (minus is better)")
    for kind, change in sorted(kinds.items(), key=lambda k: k[1]):
        if abs(change) >= 0.05:
            print(f"  {change:+6.2f}  {kind}")
    for title, ids in (("WORSE", worse), ("BETTER", better)):
        ids = [i for i in ids if old[i]["half"] == "open"][: args.show]
        print(f"\n{title} (open half, the first {len(ids)})")
        for i in ids:
            print(f"{i}  {old[i]['points']:.0f} -> {new[i]['points']:.0f}: " + why(new[i] if title == "WORSE" else old[i]))
            print("  before: " + short(old[i]["final"]))
            print("  after:  " + short(new[i]["final"]))
    for name, key in (("speech model", "stt_ms"), ("clean-up", "polish_ms"), ("release to text", "release_ms")):
        times = [[r[key] for r in x["rows"] if r.get(key) is not None] for x in (a, b)]
        if all(times):
            print(f"\n{name}: middle {statistics.median(times[0]):.0f} -> {statistics.median(times[1]):.0f} ms", end="")
    print()


def spread(changes, rounds=2000):
    """The range the mean change stays in, 95 times of 100, when the cases are drawn again."""
    rng = random.Random(7)
    n = len(changes)
    means = sorted(sum(rng.choices(changes, k=n)) / n for _ in range(rounds))
    return means[int(0.025 * rounds)], means[int(0.975 * rounds)]


def show(args):
    for r in load(args.label)["rows"]:
        if r["id"] in args.ids:
            print(f"{r['id']} {r['place']} {r['half']}  {r['points']:.1f} points  mode {r.get('mode')}  model used: {r.get('used_llm')} {r.get('why_not') or ''}")
            for name, text in (("said", r["said"]), ("heard", r["heard"]), ("wrote", r["final"]), ("want", r["want"])):
                print(f"--- {name}\n{text}")
            for loss in r["losses"]:
                print(f"  {loss['points']:5.1f}  {loss['kind']} [{loss['detail']}]")
            print()


def check(_args):
    """The cases and the judge agree: a text that is wanted is worth 100, an empty one nothing."""
    chosen, wrong = cases(), []
    ids = [c["id"] for c in chosen]
    wrong += [f"{i}: twice" for i in set(ids) if ids.count(i) > 1]
    for c in chosen:
        if not c.get("said") or not c["wants"]:
            wrong.append(f"{c['id']}: needs said and want")
            continue
        for want in c["wants"]:
            verdict = judge.judge(c, c["said"], judge.resolve(want, "", []))
            if verdict["points"] < 99.5:
                wrong.append(f"{c['id']}: a wanted text gets {verdict['points']:.0f} points: {why(verdict)}")
        if judge.judge(c, c["said"], "")["points"] > 0:
            wrong.append(f"{c['id']}: nothing gets points")
    for said, written in (("two hundred and five", "205"), ("three thirty", "3:30"), ("one point eight point one", "1.8.1"),
                          ("nineteen eighty four", "1984"), ("nine oh four three", "9043"), ("March fourteenth", "March 14"),
                          ("three and a half percent", "3.5%"), ("nine hundred eighty dollars", "$980"), ("it is", "it's"), ("can not", "can't"), ("six B", "6B")):
        if judge.norms(said) != judge.norms(written):
            wrong.append(f"{said!r} is not read as {written!r}")
    if wrong:
        sys.exit("\n".join(wrong))
    print(f"{len(chosen)} cases are fine")


# --- Speech ---

def speak(args):
    folder = Path(args.out or OUT / "wav")
    folder.mkdir(parents=True, exist_ok=True)

    def one(job):
        n, case = job
        path = folder / f"{case['id']}.wav"
        if path.exists():
            return 0
        part = folder / f".{case['id']}.{os.getpid()}.wav"
        for voice in (VOICES[n % len(VOICES)], "Samantha"):
            done = subprocess.run(["say", "-v", voice, "-r", str(RATES[n % len(RATES)]), "-o", str(part),
                                   "--data-format=LEI16@16000", case["said"]], stderr=subprocess.PIPE)
            if done.returncode == 0 and part.exists() and part.stat().st_size > 8000:
                part.rename(path)
                return 1
        sys.exit(f"say failed for {case['id']}: {done.stderr.decode()}")

    jobs = list(enumerate(cases()))
    with concurrent.futures.ThreadPoolExecutor(6) as pool:
        made = sum(pool.map(one, [j for j in jobs if not args.only or re.search(args.only, j[1]["id"])]))
    print(f"{made} new clips in {folder}")


def trouble(args):
    import trouble as mix
    mix.make(Path(args.wavs or OUT / "wav"), Path(args.out or OUT), args.every)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(required=True)
    r = commands.add_parser("run", help="run the dictations and print the page")
    r.add_argument("--label", required=True)
    r.add_argument("--wavs", help="a folder of <case id>.wav, or a tsv with a wav and its words per line")
    r.add_argument("--heard", help="take what was heard from this earlier run, and only clean up again")
    r.add_argument("--speech", default=SPEECH, help="speech model id, or a .gguf")
    r.add_argument("--llm", default=LLM, help="rewriting model id, a .gguf, or none")
    r.add_argument("--smart", default="on", choices=["on", "off"])
    r.add_argument("--styles", default="on", choices=["on", "off"])
    r.add_argument("--mode", help="the mode selected in the app (clean)")
    r.add_argument("--words", help="taught names: name, tab, how it is heard")
    r.add_argument("--stt-cmd", help="your speech model: wav in, text out")
    r.add_argument("--clean-cmd", help="your clean-up: text in, text out, in place of the language model")
    r.add_argument("--clean-input", default="rules", choices=["rules", "heard"], help="what --clean-cmd gets")
    r.add_argument("--limits", action="store_true", help="give the model only as long as the app does (depends on this computer's load)")
    r.add_argument("--session", action="store_true", help="play each wav at speaking pace through a whole dictation, to time it")
    r.add_argument("--bin", default=ROOT / "target/release", help="the build to judge, for comparing versions")
    r.add_argument("--half", default="all", choices=["all", "open", "held"])
    r.add_argument("--only", help="cases whose id, place or tags fit this pattern")
    r.add_argument("--every", type=int, default=1, help="only every Nth case")
    r.add_argument("--worst", type=int, default=10)
    r.set_defaults(do=run)
    c = commands.add_parser("compare", help="what got better and worse from one run to another")
    c.add_argument("a")
    c.add_argument("b")
    c.add_argument("--show", type=int, default=6)
    c.set_defaults(do=compare)
    s = commands.add_parser("show", help="cases of a run in full")
    s.add_argument("label")
    s.add_argument("ids", nargs="+")
    s.set_defaults(do=show)
    j = commands.add_parser("rejudge", help="judge saved runs again after a change to the cases or the points")
    j.add_argument("labels", nargs="+")
    j.add_argument("--worst", type=int, default=10)
    j.set_defaults(do=rejudge)
    x = commands.add_parser("check", help="test the cases and the judge")
    x.set_defaults(do=check)
    k = commands.add_parser("speak", help="have system voices speak the cases into wav files")
    k.add_argument("--out")
    k.add_argument("--only")
    k.set_defaults(do=speak)
    t = commands.add_parser("trouble", help="mix noise, a soft voice and a second voice")
    t.add_argument("--wavs")
    t.add_argument("--out")
    t.add_argument("--every", type=int, default=4)
    t.set_defaults(do=trouble)
    args = parser.parse_args()
    args.do(args)


if __name__ == "__main__":
    main()
