#!/usr/bin/env bash
# Release-to-insert and key-down-to-first-sample for app styles against main, sides alternating.
# Usage: speed.sh <fixtures dir> <out dir> <rounds> <side>...
# A side is name=binary:mode[:app bundle id]. Each round runs every side once over every clip,
# in an order that rotates by one each round. Every run gets a fresh INFLECT_HOME and a
# private pasteboard; both sides use the helpers in $HELPERS (default: this worktree's).
# A side with an app turns app styles on in its home first, as the user would, and load.tsv
# records the modes its dictations were written in, read from History. The app's field
# counts as plain text (--app-plain-field): a system password dialog left open turns secure
# input on for every app, and a password field switches rules off.
set -euo pipefail
FIXTURES="$1"; OUT="$2"; ROUNDS="$3"; shift 3
SIDES=("$@")
HELPERS="${HELPERS:-$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)/target/release}"
MODELS="$("$(dirname "${BASH_SOURCE[0]}")/../models-dir.sh")"
mkdir -p "$OUT"
for ((round = 0; round < ROUNDS; round++)); do
  n=${#SIDES[@]}
  for ((k = 0; k < n; k++)); do
    side="${SIDES[$(((k + round) % n))]}"
    name="${side%%=*}"; rest="${side#*=}"
    IFS=: read -r bin mode app <<<"$rest"
    home="$(mktemp -d)"
    load="$(uptime | sed 's/.*load averages: //')"
    app_args=()
    if [[ -n "${app:-}" ]]; then
      INFLECT_HOME="$home" "$bin" config set app_styles.enabled true >/dev/null
      app_args=(--app "$app" --app-plain-field)
    fi
    INFLECT_HOME="$home" \
    INFLECT_PASTEBOARD="app.onset.styles.$(uuidgen)" \
    INFLECT_MODELS_DIR="$MODELS" \
    INFLECT_STT_WORKER="$HELPERS/inflect-stt-worker" \
    INFLECT_LLM_WORKER="$HELPERS/inflect-llm-worker" \
      "$bin" ${app_args[@]+"${app_args[@]}"} bench --session "$FIXTURES" --report "$OUT/$name-r$round" \
      --mode "$mode" --warm-repeats 1 --cold-repeats 0 --warmup 1 >/dev/null 2>"$OUT/$name-r$round.log" \
      || echo "round $round side $name failed" >&2
    modes="$(grep -o '"mode":"[a-z_]*"' "$home/history.jsonl" 2>/dev/null | cut -d'"' -f4 \
      | sort | uniq -c | awk '{printf "%s%s:%s", sep, $2, $1; sep=","}' || true)"
    echo -e "$round\t$name\t$load\t${modes:-none}" >> "$OUT/load.tsv"
    rm -rf "$home"
  done
done
