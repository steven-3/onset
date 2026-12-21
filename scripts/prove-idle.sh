#!/usr/bin/env bash
set -euo pipefail

export PATH="${HOME}/.cargo/bin:${PATH}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
IDLE_SECS="${1:-10}"
WAV_PATH="${2:-}"
MODE="${3:-clean}"
UNLOAD_SECS="${4:-2}"
MODELS_DIR="${INFLECT_MODELS_DIR:-${HOME}/Library/Application Support/Inflect/models}"
TMP_HOME="$(mktemp -d "${TMPDIR:-/tmp}/inflect-idle-home.XXXXXX")"
trap 'rm -rf "${TMP_HOME}"' EXIT

cd "${REPO_ROOT}"
cargo build --release -p inflect-stt --features native --bin inflect-stt-worker
cargo build --release -p inflect-llm --features local-llama-worker --bin inflect-llm-worker
cargo build --release -p inflect-engine --example idle_probe

BIN="${REPO_ROOT}/target/release/examples/idle_probe"
PROBE_ARGS=(--idle-secs "${IDLE_SECS}" --unload-secs "${UNLOAD_SECS}" --mode "${MODE}")
if [[ -n "${WAV_PATH}" ]]; then
    PROBE_ARGS+=(--wav "${WAV_PATH}")
fi

INFLECT_HOME="${TMP_HOME}" INFLECT_MODELS_DIR="${MODELS_DIR}" \
    INFLECT_STT_WORKER="${REPO_ROOT}/target/release/inflect-stt-worker" \
    INFLECT_LLM_WORKER="${REPO_ROOT}/target/release/inflect-llm-worker" \
    "${BIN}" "${PROBE_ARGS[@]}" &
PID=$!

if [[ -n "${WAV_PATH}" ]]; then
    # Wait for dictation + idle-unload period to finish before sampling idle threads.
    sleep "$((UNLOAD_SECS + 6))"
else
    sleep 1
fi

echo "=== child helper processes during idle window ==="
pgrep -P "${PID}" -l || echo "(none)"

echo "=== ps -M (start of idle window) ==="
ps -M -p "${PID}"
echo "rss_kb=$(ps -o rss= -p "${PID}" | tr -d ' ')"

sleep "$((IDLE_SECS > 4 ? IDLE_SECS - 4 : 1))"
echo "=== ps -M (end of idle window) ==="
ps -M -p "${PID}"
echo "rss_kb=$(ps -o rss= -p "${PID}" | tr -d ' ')"
echo "=== child helper processes at end of idle window ==="
pgrep -P "${PID}" -l || echo "(none)"

wait "${PID}"
