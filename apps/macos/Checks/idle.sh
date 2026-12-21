#!/bin/bash
set -euo pipefail
export INFLECT_PASTEBOARD="${INFLECT_PASTEBOARD:-app.onset.check.$(uuidgen)}"
cd "$(dirname "$0")/.."
app=.build/Build/Products/Local/Onset.app/Contents/MacOS/Onset
dir=$(mktemp -d)
log="$dir/output"
trap 'rm -rf "$dir"' EXIT
xcrun clang -Wall -Werror Checks/usage.c -o "$dir/usage"
if [[ "${1:-}" == --live ]]; then
    shift
    export INFLECT_HOME="$dir/store"
    export INFLECT_MODELS_DIR="$HOME/Library/Application Support/Inflect/models"
    "$app" --verify-live --idle --remain "$@" >"$log" 2>&1 &
else
    "$app" --demo "$@" >"$log" 2>&1 &
fi
pid=$!
trap 'kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; rm -rf "$dir"' EXIT
if [[ "${1:-}" == "--verify-demo" || "${1:-}" == "--show" ]]; then
    # Include the walkthrough and the real panel linger. Diagnostics flush when the child exits.
    sleep 2
    for i in {1..90}; do
        pgrep -P "$pid" >/dev/null || break
        sleep 1
    done
    expected="PASS live window closed"
    if [[ "$1" == --verify-demo ]]; then expected="PASS demo walkthrough"; fi
    grep -q "^$expected" "$log" || { cat "$log" >&2; exit 1; }
else
    sleep 6
fi
if pgrep -P "$pid" >/dev/null; then echo "Onset still has a running child." >&2; exit 1; fi
echo 'monotonicSeconds residentBytes physicalFootprintBytes cpuSeconds packageIdleWakeups'
for i in {0..30}; do
    "$dir/usage" "$pid"
    if (( i < 30 )); then sleep 1; fi
done
