#!/bin/bash
set -euo pipefail
default_fixtures="$(cd "$(dirname "$0")/../../.." && pwd)/.audit/fixtures/stt"
fixtures=$(cd "${1:-$default_fixtures}" && pwd)
repo_root=$(cd "$(dirname "$0")/../../.." && pwd)
audit_dir="$repo_root/.audit/diagnostics"
mkdir -p "$audit_dir"
exec > >(tee "$audit_dir/run.log") 2>&1

export PATH="$HOME/.cargo/bin:$PATH"
export INFLECT_MODELS_DIR="$HOME/Library/Application Support/Inflect/models"
export INFLECT_PASTEBOARD="${INFLECT_PASTEBOARD:-app.onset.diagnostics.$(uuidgen)}"
unset INFLECT_LLM_WORKER INFLECT_STT_WORKER

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
home="$work/home"
doctor_home="$work/doctor-home"

cd "$repo_root/apps/macos"
./build.sh --release --build-checks
app="$PWD/.build/Build/Products/Release/Onset.app/Contents/MacOS/Onset"

cd "$repo_root"
cargo build --release -p inflect-cli
cli="$repo_root/target/release/inflect"

python3 - "$fixtures" "$work" "$home" "$doctor_home" "$app" "$cli" "$audit_dir" <<'PY'
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import wave

fixtures, work, home, doctor_home, app, cli, audit_dir = map(pathlib.Path, sys.argv[1:])
manifest = json.loads((fixtures / "manifest.json").read_text())
case = manifest["duration"]["dur_10s"]
wav_src = fixtures / "dur_10s.wav"

padded = work / "dur_10s.wav"
with wave.open(str(wav_src)) as wav, wave.open(str(padded), "wb") as output:
    duration = wav.getnframes() / wav.getframerate()
    output.setparams(wav.getparams())
    output.writeframes(wav.readframes(wav.getnframes()))
    output.writeframes(bytes(wav.getframerate() * wav.getnchannels() * wav.getsampwidth()))

snapshot_path = audit_dir / "snapshot.json"
if snapshot_path.exists():
    snapshot_path.unlink()

env = dict(
    os.environ,
    INFLECT_HOME=str(home),
    INFLECT_AUDIO_WAV=str(padded),
    INFLECT_CHECK_SECONDS=str(duration),
    INFLECT_DIAGNOSTICS_OUT=str(snapshot_path),
)
run = subprocess.run(
    [str(app), "--verify-live", "--diagnostics", "--remain"],
    env=env,
    stdout=subprocess.PIPE,
    stderr=subprocess.STDOUT,
    text=True,
)
print(run.stdout, flush=True)
run.check_returncode()

final_line = next(
    (line[6:] for line in run.stdout.splitlines() if line.startswith("final ")),
    None,
)
assert final_line, "Missing final transcript line in diagnostics output"

log_src = home / "logs" / "inflect.log"
assert log_src.is_file(), f"Missing app log file at {log_src}"
assert (log_src.parent.stat().st_mode & 0o777) == 0o700, f"Expected 0700 logs dir, got {oct(log_src.parent.stat().st_mode & 0o777)}"
assert (log_src.stat().st_mode & 0o777) == 0o600, f"Expected 0600 log file, got {oct(log_src.stat().st_mode & 0o777)}"
log_dst = audit_dir / "inflect.log"
shutil.copyfile(log_src, log_dst)
log_text = log_dst.read_text()

snapshot_text = snapshot_path.read_text()
snapshot = json.loads(snapshot_text)

doctor_env = dict(os.environ, INFLECT_HOME=str(doctor_home))
doctor_run = subprocess.run(
    [str(cli), "doctor", "--json"],
    env=doctor_env,
    stdout=subprocess.PIPE,
    stderr=subprocess.PIPE,
    text=True,
)
doctor_run.check_returncode()
doctor_path = audit_dir / "doctor.json"
doctor_path.write_text(doctor_run.stdout)
doctor = json.loads(doctor_run.stdout)
assert not (doctor_home / "logs").exists(), "CLI doctor --json must never create logs/"

app_log_before = log_src.read_bytes()
doctor_text_run = subprocess.run(
    [str(cli), "doctor"],
    env=dict(os.environ, INFLECT_HOME=str(home)),
    stdout=subprocess.PIPE,
    stderr=subprocess.PIPE,
    text=True,
)
doctor_text_run.check_returncode()
doctor_text = doctor_text_run.stdout
(audit_dir / "doctor.txt").write_text(doctor_text)
assert log_src.read_bytes() == app_log_before, "CLI doctor must never modify the app's log"
for expected_section in [
    "data_paths",
    "devices",
    "model",
    "stores",
    "engine_status",
    "app_log.readiness",
    "app_log.dictation",
    "from app log",
]:
    assert expected_section in doctor_text, f"Missing {expected_section!r} in doctor output:\n{doctor_text}"

required_keys = {
    "process",
    "microphone",
    "accessibility_trusted",
    "listen_event_access",
    "post_event_access",
    "secure_keyboard_input",
    "hotkey",
    "tap_received_event",
    "tap_reenable_count",
    "speech_model",
    "speech_model_loaded",
    "last_dictation",
}
assert required_keys.issubset(snapshot.keys()), f"Snapshot missing keys: {required_keys - snapshot.keys()}"
assert required_keys.issubset(doctor.keys()), f"Doctor missing keys: {required_keys - doctor.keys()}"

assert snapshot["process"] == "app", f"Expected app snapshot process, got {snapshot['process']!r}"
assert doctor["process"] == "cli", f"Expected cli doctor process, got {doctor['process']!r}"
assert snapshot["microphone"] in {"granted", "denied", "not_determined"}
assert isinstance(snapshot["accessibility_trusted"], bool)
assert isinstance(snapshot["listen_event_access"], bool)
assert isinstance(snapshot["post_event_access"], bool)
assert isinstance(snapshot["secure_keyboard_input"], bool)
assert snapshot["hotkey"]["state"] in {"not_started", "active", "failed"}
assert isinstance(snapshot["tap_received_event"], bool)
assert isinstance(snapshot["tap_reenable_count"], int) and snapshot["tap_reenable_count"] >= 0
assert snapshot["speech_model"] == "cohere-transcribe-2.0-nano"
assert snapshot["speech_model_loaded"] is True

last = snapshot["last_dictation"]
assert isinstance(last, dict), "last_dictation must be populated"
assert isinstance(last["at_ms"], int) and last["at_ms"] > 0
assert last["outcome"] == "completed"
assert isinstance(last["audio_ms"], int) and last["audio_ms"] > 0
assert isinstance(last["stt_ms"], int) and last["stt_ms"] >= 0
assert isinstance(last["polish_ms"], int) and last["polish_ms"] >= 0
assert isinstance(last["deliver_ms"], int) and last["deliver_ms"] >= 0
assert isinstance(last["release_to_insert_ms"], int) and last["release_to_insert_ms"] >= 0
assert last["char_count"] == len(final_line) and last["char_count"] > 0
assert last["delivery"]["kind"] == "clipboard"

lines = [line for line in log_text.splitlines() if line.strip()]
assert lines, "inflect.log must not be empty"
ts_re = re.compile(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z event=")
for line in lines:
    assert ts_re.match(line), f"Malformed log line: {line}"

expected_snippets = [
    "event=readiness trigger=launch ",
    "microphone=",
    "accessibility_trusted=",
    "listen_event_access=",
    "post_event_access=",
    "secure_keyboard_input=",
    "event=dictation.started ",
    "event=dictation.first_audio ",
    "event=model.loaded kind=speech speech_model=cohere-transcribe-2.0-nano ",
    "event=dictation.released ",
    "event=dictation.transcribed ",
    "event=dictation.polished ",
    "event=dictation.delivered ",
    "outcome=completed ",
    "delivery=clipboard",
    "event=model.unloaded kind=speech speech_model=cohere-transcribe-2.0-nano reason=idle",
]
for snippet in expected_snippets:
    assert snippet in log_text, f"Missing expected log snippet {snippet!r} in:\n{log_text}"

# Privacy assertions: spoken sentence and distinctive words must never appear in log or snapshot.
log_lower = log_text.casefold()
snap_lower = snapshot_text.casefold()
for forbidden in [case["reference"], final_line, "natural pace", "transcript", "cursor", "straight"]:
    needle = forbidden.casefold()
    assert needle not in log_lower, f"Privacy violation: {forbidden!r} appeared in inflect.log"
    assert needle not in snap_lower, f"Privacy violation: {forbidden!r} appeared in snapshot.json"

print("PASS snapshot fields populated and doctor JSON schema matches")
print("PASS inflect.log contains all expected lifecycle lines")
print("PASS privacy check: spoken sentence absent from log and snapshot")
print("artifacts:", audit_dir)
PY
