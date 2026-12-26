#!/usr/bin/env bash
# With app styles off, the branch must deliver what main delivers. Runs full dictation sessions
# over a folder of WAV clips with both binaries, in each mode, sides alternating, and compares
# the transcript and the delivered text clip by clip.
# Usage: off_equals_main.sh <clips dir> <out dir> <main inflect> <branch inflect> [mode...]
set -euo pipefail
CLIPS="$1"; OUT="$2"; MAIN="$3"; BRANCH="$4"; shift 4
MODES=("$@")
[[ $# -gt 0 ]] || MODES=(raw clean professional)
HELPERS="${HELPERS:-$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)/target/release}"
MODELS="$("$(dirname "${BASH_SOURCE[0]}")/../models-dir.sh")"
mkdir -p "$OUT"
for mode in "${MODES[@]}"; do
  for side in main branch; do
    bin="$MAIN"; [[ "$side" == branch ]] && bin="$BRANCH"
    home="$(mktemp -d)"
    INFLECT_HOME="$home" "$bin" config set app_styles.enabled false >/dev/null
    INFLECT_HOME="$home" \
    INFLECT_PASTEBOARD="app.onset.styles.$(uuidgen)" \
    INFLECT_MODELS_DIR="$MODELS" \
    INFLECT_STT_WORKER="$HELPERS/inflect-stt-worker" \
    INFLECT_LLM_WORKER="$HELPERS/inflect-llm-worker" \
      "$bin" bench --session "$CLIPS" --report "$OUT/$side-$mode" --mode "$mode" \
      --warm-repeats 1 --cold-repeats 0 --warmup 1 >/dev/null 2>"$OUT/$side-$mode.log"
    rm -rf "$home"
  done
done
python3 - "$OUT" "${MODES[@]}" <<'PY'
import json, sys
out, modes = sys.argv[1], sys.argv[2:]
def runs(side, mode):
    report = json.load(open(f"{out}/{side}-{mode}/report.json"))
    every = [r for f in report["fixtures"] for r in f["runs"]]
    failed = [r["clip_name"] for r in every if r["status"] != "ok"]
    if failed or not every:
        sys.exit(f"NOT COMPARED: {side} {mode} failed on {len(failed)} of {len(every)} runs {failed}")
    return {f["name"]: (r["raw_text"], r["actual_text"]) for f in report["fixtures"] for r in f["runs"]}
total = 0
for mode in modes:
    main, branch = runs("main", mode), runs("branch", mode)
    raw_diff = [n for n in main if main[n][0] != branch.get(n, (None,))[0]]
    final_diff = [n for n in main if main[n][1] != branch.get(n, (None, None))[1]]
    total += len(raw_diff) + len(final_diff)
    print(f"{mode}: clips={len(main)} raw_text differs={len(raw_diff)} final_text differs={len(final_diff)} {raw_diff + final_diff}")
print("IDENTICAL" if total == 0 else "DIFFERENT")
PY
