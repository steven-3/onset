#!/bin/bash
set -euo pipefail
export INFLECT_PASTEBOARD="${INFLECT_PASTEBOARD:-app.onset.check.$(uuidgen)}"
fixtures=$(cd "${1:?Pass the STT fixtures directory containing manifest.json}" && pwd)
cd "$(dirname "$0")/.."
mkdir -p .audit
exec > >(tee .audit/dictation.log) 2>&1
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
export INFLECT_MODELS_DIR="$HOME/Library/Application Support/Inflect/models"
unset INFLECT_LLM_WORKER INFLECT_STT_WORKER
./build.sh --release --build-checks
xcrun swiftc -swift-version 6 -default-isolation MainActor Checks/Clipboard.swift -o "$dir/clipboard"
app="$PWD/.build/Build/Products/Release/Onset.app/Contents/MacOS/Onset"
python3 - "$fixtures" "$dir" "$app" <<'PY'
import json, os, pathlib, re, subprocess, sys, wave
sys.dont_write_bytecode = True
sys.path.insert(0, "Checks")
import transcript
fixtures, root, app = map(pathlib.Path, sys.argv[1:])
repo_fixtures = pathlib.Path("../..").resolve() / "fixtures"
vocab_txt = repo_fixtures / "vocab-notesector.txt"
vocab_wav = repo_fixtures / "vocab-notesector.wav"
if not vocab_wav.is_file():
    aiff = root / "vocab-notesector.aiff"
    vocab_wav = root / "vocab-notesector-src.wav"
    subprocess.run(["say", "-v", os.environ.get("INFLECT_SAY_VOICE", "Samantha"), "-r", "270",
                    "-f", str(vocab_txt), "-o", str(aiff)], check=True)
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", str(aiff),
                    "-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le", str(vocab_wav)], check=True)
manifest = json.loads((fixtures / "manifest.json").read_text())
cases = [
    (fixtures / "dur_10s.wav", "dur_10s.wav", manifest["duration"]["dur_10s"]),
    (vocab_wav, "vocab-notesector.wav", {"reference": vocab_txt.read_text().strip()}),
    (fixtures / "pause/pause_12s.wav", "pause/pause_12s.wav", {"reference": manifest["pause"]["combined_text"]}),
]
for path, relative, case in cases:
    # The core auto-finishes at EOF. Leave enough silence to exercise the actual release call.
    padded = root / pathlib.Path(relative).name
    with wave.open(str(path)) as wav, wave.open(str(padded), 'wb') as output:
        duration = wav.getnframes() / wav.getframerate()
        output.setparams(wav.getparams())
        output.writeframes(wav.readframes(wav.getnframes()))
        output.writeframes(bytes(wav.getframerate() * wav.getnchannels() * wav.getsampwidth()))
    print(relative, "reference", case["reference"], flush=True)
    env = dict(os.environ, INFLECT_AUDIO_WAV=str(padded), INFLECT_HOME=str(root / path.stem),
               INFLECT_CHECK_SECONDS=str(duration))
    run = subprocess.run([root / "clipboard", app, "--verify-live", "--dictate", "--remain"],
                         env=env, stdout=subprocess.PIPE, text=True)
    print(run.stdout, flush=True)
    run.check_returncode()
    # The delivered text can span lines. It runs from "final " to the next check result.
    lines = run.stdout.splitlines()
    start = next(i for i, line in enumerate(lines) if line.startswith("final "))
    end = next(i for i in range(start + 1, len(lines)) if lines[i].startswith(("PASS ", "FAIL ")))
    final = "\n".join([lines[start][6:], *lines[start + 1:end]])
    # Count word edits ignoring case, punctuation and smart formatting (Checks/transcript.py).
    # A wrong number or a misnumbered list fails whatever the count.
    try:
        edits, words = transcript.compare(final, case["reference"])
    except transcript.Mismatch as wrong:
        sys.exit(f"FAIL {wrong}")
    if edits / words > 0.1:
        sys.exit(f"FAIL {edits} word edits for {words} reference words")
    print("PASS", edits, "word edits for", words, "reference words")
print("PASS live dictation")
PY
