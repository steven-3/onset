#!/bin/bash
set -euo pipefail
export INFLECT_PASTEBOARD="${INFLECT_PASTEBOARD:-app.onset.check.$(uuidgen)}"
cd "$(dirname "$0")/.."
export INFLECT_AUDIO_WAV="${1:?Pass an absolute path to a speech WAV with audio in the first half second}"
test -f "$INFLECT_AUDIO_WAV"
export INFLECT_MODELS_DIR="$HOME/Library/Application Support/Inflect/models"
unset INFLECT_LLM_WORKER INFLECT_STT_WORKER
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
mkdir -p .audit
log=.audit/latency.log
app=.build/Build/Products/Release/Onset.app/Contents/MacOS/Onset
flags=(--verify-live --remain --measure)
./build.sh --release --build-checks
for i in {1..20}; do
    INFLECT_HOME="$dir/$i" "$app" "${flags[@]}"
    if (( i <= 5 )); then
        INFLECT_HOME="$dir/menu$i" "$app" "${flags[@]}" --menu
    fi
done | tee "$log"
python3 - "$log" <<'PY'
import math, statistics, sys
rows = [line.split() for line in open(sys.argv[1]) if line.strip()]
for key, count in [('pill_ms', 20), ('begin_ms', 20), ('call_ms', 20), ('status_ms', 20), ('cold_ms', 5), ('warm_ms', 5)]:
    samples = sorted(float(row[row.index(key)+1]) for row in rows if key in row)
    assert len(samples) == count, (key, len(samples))
    print(key, 'n', count, 'median', statistics.median(samples), 'p95', samples[math.ceil(.95*count)-1],
          'range', samples[0], samples[-1])
print('PASS all windows visible, zero failed samples')
PY
