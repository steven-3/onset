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
# The window process starts over in place when it is idle, and then has none of its first flags.
fresh() { ps -o args= -p "$(pgrep -P "$pid" | head -1)" | grep -qE -- '--panels( --demo)?$'; }
if [[ "${1:-}" == "--verify-demo" || "${1:-}" == "--show" ]]; then
    # Include the walkthrough and the minute the window process waits. Diagnostics flush when it starts over.
    sleep 2
    for i in {1..90}; do
        fresh && break
        sleep 1
    done
    fresh || { cat "$log" >&2; echo "The window process kept what it had loaded." >&2; exit 1; }
    expected="PASS live window closed"
    if [[ "$1" == --verify-demo ]]; then expected="PASS demo walkthrough"; fi
    grep -q "^$expected" "$log" || { cat "$log" >&2; exit 1; }
fi
sleep 6
window=$(pgrep -P "$pid")
if [[ $(wc -w <<<"$window") -ne 1 ]]; then echo "Onset has other children than its window process: $window" >&2; exit 1; fi
echo 'process monotonicSeconds residentBytes physicalFootprintBytes cpuSeconds packageIdleWakeups'
for i in {0..30}; do
    echo "app $("$dir/usage" "$pid")"
    echo "window $("$dir/usage" "$window")"
    if (( i < 30 )); then sleep 1; fi
done
