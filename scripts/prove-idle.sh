#!/usr/bin/env bash
set -euo pipefail

export PATH="${HOME}/.cargo/bin:${PATH}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
IDLE_SECS="${1:-10}"
WAV_PATH="${2:-}"
MODE="${3:-clean}"
UNLOAD_SECS="${4:-2}"
MODELS_DIR="$("${REPO_ROOT}/scripts/models-dir.sh")"
TMP_HOME="$(mktemp -d "${TMPDIR:-/tmp}/inflect-idle-home.XXXXXX")"
PROBE_LOG="${TMP_HOME}/probe.log"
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
    "${BIN}" "${PROBE_ARGS[@]}" >"${PROBE_LOG}" &
PID=$!
trap 'kill "${PID}" 2>/dev/null || true; cat "${PROBE_LOG}"; rm -rf "${TMP_HOME}"' EXIT

# The probe names the idle window once the dictation is over and its models are unloaded.
until grep -q "idle_window_secs=" "${PROBE_LOG}"; do
    if ! kill -0 "${PID}" 2>/dev/null; then
        echo "prove-idle: the probe ended before its idle window" >&2
        wait "${PID}"
        exit 1
    fi
    sleep 0.1
done

echo "=== child helper processes during idle window ==="
pgrep -P "${PID}" -l || echo "(none)"

echo "=== ps -M (start of idle window) ==="
ps -M -p "${PID}"
echo "rss_kb=$(ps -o rss= -p "${PID}" | tr -d ' ')"

sleep "$((IDLE_SECS > 4 ? IDLE_SECS - 2 : 1))"
echo "=== ps -M (end of idle window) ==="
ps -M -p "${PID}"
echo "rss_kb=$(ps -o rss= -p "${PID}" | tr -d ' ')"
echo "=== child helper processes at end of idle window ==="
pgrep -P "${PID}" -l || echo "(none)"

wait "${PID}"
