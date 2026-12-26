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

# With Automatic the helpers stay loaded for good, so they have to be quiet too. ggml keeps the
# model's memory in place for some minutes after a pass. A second here, so that this ends soon.
if [[ -n "${WAV_PATH}" && "$(uname)" == "Darwin" ]]; then
    echo "=== loaded helpers at rest ==="
    GGML_METAL_RESIDENCY_KEEP_ALIVE_S=1 INFLECT_HOME="${TMP_HOME}" INFLECT_MODELS_DIR="${MODELS_DIR}" \
        INFLECT_STT_WORKER="${REPO_ROOT}/target/release/inflect-stt-worker" \
        INFLECT_LLM_WORKER="${REPO_ROOT}/target/release/inflect-llm-worker" \
        "${BIN}" --idle-secs 0 --unload-secs 15 --mode "${MODE}" --wav "${WAV_PATH}" >"${TMP_HOME}/loaded.log" &
    PID=$!
    until grep -q post_dictation "${TMP_HOME}/loaded.log"; do
        kill -0 "${PID}" 2>/dev/null || { cat "${TMP_HOME}/loaded.log"; exit 1; }
        sleep 0.2
    done
    sleep 4
    python3 - "${PID}" <<'PY'
import ctypes, subprocess, sys, time

libproc = ctypes.CDLL("/usr/lib/libproc.dylib")

def wakeups(pid):
    info = (ctypes.c_uint64 * 64)()
    # rusage_info_v2: 16 bytes of uuid, two times, then the wakeups from idle and by interrupts.
    if libproc.proc_pid_rusage(pid, 2, ctypes.byref(info)):
        sys.exit(f"prove-idle: helper {pid} is gone")
    return info[4] + info[5]

rows = subprocess.run(["pgrep", "-lP", sys.argv[1]], capture_output=True, text=True).stdout.splitlines()
# macOS cuts the names off after 15 letters.
speech = "inflect-stt-wor"
helpers = {name: int(pid) for pid, name in (r.split(None, 1) for r in rows)}
if speech not in helpers:
    sys.exit(f"prove-idle: no speech helper is loaded: {rows}")
before = {name: wakeups(pid) for name, pid in helpers.items()}
time.sleep(5)
rates = {name: (wakeups(pid) - before[name]) / 5 for name, pid in helpers.items()}
for name, rate in rates.items():
    print(f"{'speech' if name == speech else 'rewrite'} helper: {rate:.1f} wakeups a second")
# The rewrite helper still wakes: vendor/README.md says why.
if rates[speech] > 10:
    sys.exit("prove-idle: the loaded speech helper does not come to rest")
PY
    wait "${PID}"
fi
