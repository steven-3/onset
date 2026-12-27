#!/bin/sh
# Builds the speech and the language helper in Blood, one program under two names, and checks that
# broken input ends neither of them badly. The first time it also builds the runtimes in C++.
# Prints the folder. The Mac app still ships the helpers in Rust, see docs/BLOOD.md.
set -eu
cd "$(dirname "$0")/.."
PATH="$HOME/.blood/bin:$PATH"
command -v blood >/dev/null || {
    echo "Blood is not installed. See https://github.com/anomalyco/blood#get-started" >&2
    exit 1
}
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-14.4}"
libs="$(scripts/build-runtimes.sh)"
out="${CARGO_TARGET_DIR:-$PWD/target}/helpers"
mkdir -p "$out"
(
    cd blood
    export LIBRARY_PATH="$libs"
    blood test onset_worker
    blood build onset_worker.main --release -o "$out/inflect-stt-worker"
    blood build onset_worker.ask.main --release -o "$out/ask"
) >&2
ln -f "$out/inflect-stt-worker" "$out/inflect-llm-worker"
python3 blood/worker/check.py frames "$out/inflect-stt-worker" "$out/inflect-llm-worker" >&2
echo "$out"
