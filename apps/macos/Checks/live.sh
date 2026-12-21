#!/bin/bash
set -euo pipefail
export INFLECT_PASTEBOARD="${INFLECT_PASTEBOARD:-app.onset.check.$(uuidgen)}"
cd "$(dirname "$0")/.."
mkdir -p .audit
exec > >(tee .audit/live.log) 2>&1
INFLECT_HOME="$(mktemp -d "${TMPDIR:-/tmp}/inflect-live.XXXXXX")"
export INFLECT_HOME
trap 'rm -rf "$INFLECT_HOME"' EXIT
export INFLECT_MODELS_DIR="$HOME/Library/Application Support/Inflect/models"
unset INFLECT_LLM_WORKER INFLECT_STT_WORKER
app=.build/Build/Products/Local/Onset.app/Contents/MacOS/Onset

./build.sh --verify-live --show --catalog
grep -q 'AlpineCheck' "$INFLECT_HOME/vocab.json"
echo 'PASS vocab.json on disk'
"$app" --verify-live --show --relaunch
# Only the last launch can install or delete a model.
export INFLECT_MODELS_DIR="$INFLECT_HOME/models"
"$app" --verify-live --show --download
echo 'PASS live app'
