#!/usr/bin/env bash
# Runs Onset's Windows x86_64 executables under Hangover Wine inside a dedicated Lima VM
# (`onset-wine`, arm64 Debian 13 on Apple Virtualization without Rosetta) and writes reports
# to target/windows-wine/report/.
#
# Usage:
#   ./scripts/check-windows-wine.sh [folder]
#
# Environment variables:
#   KEEP_VM=1           Leave the `onset-wine` VM running at exit (default: stop it).
#   INFLECT_MODELS_DIR  Optional read-only models directory for Step 5 / Step 6c tests.
#   WINE_STEPS          Optional comma-separated step filter (e.g. 6c or 1,5,6c).
#   WINE_SKIP_TESTS=1   Skip Step 7 (cargo test executables).
#   WINE_REAL_DOWNLOAD=1  At the end of Step 6e, the real setup program and app download the
#                       speech model from its real address (528 MB).
#   ALLOW_LOW_DISK=1    Skip the 30 GiB minimum macOS free-space guard on VM creation.
#   WINE_INSTALLER      Installer for Step 6d (default: target/windows-cross/Onset-Setup-<version>.exe
#                       from `make windows-installer`). Step 6d fails when it is missing.
#
# Step 6e, a fresh PC, builds a setup program of its own and serves the speech model from
# INFLECT_MODELS_DIR to it. It is skipped when that folder does not have the model.
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"
REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$REPO_ROOT"

VM_NAME="onset-wine"
VM_YAML="$REPO_ROOT/scripts/wine/onset-wine.yaml"
RUNNER_PY="$REPO_ROOT/scripts/wine/run-checks-in-vm.py"
WORK_DIR="$REPO_ROOT/target/windows-wine"
HELPERS_BIN_DIR="$WORK_DIR/bin"
REPORT_DIR="$WORK_DIR/report"

for cmd in limactl x86_64-w64-mingw32-gcc python3 lockf; do
    if ! command -v "$cmd" >/dev/null 2>&1; then
        echo "check-windows-wine: required tool '$cmd' not found on PATH" >&2
        exit 1
    fi
done

# Every checkout shares the one VM, and a run remounts and stops it. Runs wait for each other.
if [[ -z "${ONSET_WINE_CHECK_LOCKED:-}" ]]; then
    lock_file="${XDG_CACHE_HOME:-$HOME/.cache}/onset/wine-check.lock"
    mkdir -p "$(dirname "$lock_file")"
    if ! lockf -k -t 0 "$lock_file" true 2>/dev/null; then
        echo "check-windows-wine: another run is using the VM, waiting for it to finish..."
    fi
    ONSET_WINE_CHECK_LOCKED=1 exec lockf -k "$lock_file" "$REPO_ROOT/scripts/check-windows-wine.sh" "$@"
fi

# Resolve binary folder.
if [[ $# -ge 1 && -n "${1:-}" ]]; then
    if [[ ! -d "$1" ]]; then
        echo "check-windows-wine: folder does not exist: $1" >&2
        exit 1
    fi
    BIN_DIR="$(cd "$1" && pwd)"
else
    if [[ -d "$REPO_ROOT/target/windows-cross/Onset" && -f "$REPO_ROOT/target/windows-cross/Onset/inflect.exe" ]]; then
        BIN_DIR="$REPO_ROOT/target/windows-cross/Onset"
    else
        BIN_DIR="$REPO_ROOT/target/x86_64-pc-windows-gnu/debug"
        if [[ ! -f "$BIN_DIR/inflect.exe" || ! -f "$BIN_DIR/examples/paste-check.exe" || ! -f "$BIN_DIR/examples/hotkey-watch.exe" || ! -f "$BIN_DIR/examples/permissions.exe" ]]; then
            echo "check-windows-wine: building Windows debug executables in $BIN_DIR..."
            cargo build --target x86_64-pc-windows-gnu -p inflect-cli -p inflect-platform --bins --examples
        fi
    fi
fi

# The installer Step 6d checks. It is passed even when missing, so that step fails, not skips.
if [[ -n "${WINE_INSTALLER:-}" ]]; then
    INSTALLER="$WINE_INSTALLER"
else
    version="$(awk '/^\[workspace\.package\]/ {s=1; next} /^\[/ {s=0} s && /^version *=/ {gsub(/^[^"]*"|".*$/, ""); print; exit}' Cargo.toml)"
    INSTALLER="$REPO_ROOT/target/windows-cross/Onset-Setup-$version.exe"
fi
if [[ -f "$INSTALLER" ]]; then
    INSTALLER="$(cd "$(dirname "$INSTALLER")" && pwd)/$(basename "$INSTALLER")"
fi
# The guest sees only the checkout. An installer from elsewhere is copied in, never mounted, so
# the guest cannot read the folder it came from.
if [[ -f "$INSTALLER" && "$INSTALLER" != "$REPO_ROOT"/* ]]; then
    staged_dir="$WORK_DIR/installer"
    rm -rf "$staged_dir"
    mkdir -p "$staged_dir"
    cp "$INSTALLER" "$staged_dir/"
    echo "check-windows-wine: copied $INSTALLER into $staged_dir for the guest"
    INSTALLER="$staged_dir/$(basename "$INSTALLER")"
fi

# Resolve optional read-only models directory for Step 5.
MODELS_DIR=""
if [[ -n "${INFLECT_MODELS_DIR:-}" && -d "$INFLECT_MODELS_DIR" ]]; then
    MODELS_DIR="$(cd "$INFLECT_MODELS_DIR" && pwd)"
elif [[ -d "$HOME/Library/Application Support/Onset/models" ]]; then
    MODELS_DIR="$HOME/Library/Application Support/Onset/models"
elif [[ -d "$HOME/Library/Application Support/Inflect/models" ]]; then
    MODELS_DIR="$HOME/Library/Application Support/Inflect/models"
fi

# Compile small test-only Windows helpers into target/windows-wine/bin/.
mkdir -p "$HELPERS_BIN_DIR" "$REPORT_DIR"

compile_helper() {
    local src="$1"
    local out="$2"
    shift 2
    if [[ ! -f "$out" || "$src" -nt "$out" ]]; then
        x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -o "$out" "$src" "$@"
    fi
}

compile_helper "$REPO_ROOT/scripts/wine/cpuid-check.c" "$HELPERS_BIN_DIR/cpuid-check.exe"
compile_helper "$REPO_ROOT/scripts/wine/file-lock-holder.c" "$HELPERS_BIN_DIR/file-lock-holder.exe" -municode
compile_helper "$REPO_ROOT/scripts/wine/send-key.c" "$HELPERS_BIN_DIR/send-key.exe"
compile_helper "$REPO_ROOT/scripts/wine/paste-target.c" "$HELPERS_BIN_DIR/paste-target.exe" -municode -lgdi32 -luser32
compile_helper "$REPO_ROOT/scripts/wine/win-probe.c" "$HELPERS_BIN_DIR/win-probe.exe" -municode -luser32

# As in check-windows-tests.sh, or everything it built is built again.
export CARGO_PROFILE_DEV_DEBUG=0

# Onset with a test feed and a throwaway key, for the update part of Step 6d.
echo "check-windows-wine: building the update check program..."
cargo build --quiet --target x86_64-pc-windows-gnu -p inflect-windows \
    --features test-updates --example update-check
cp "$REPO_ROOT/target/x86_64-pc-windows-gnu/debug/examples/update-check.exe" "$HELPERS_BIN_DIR/"

# For Step 6e: a setup program for a fresh PC whose Onset.exe is `first-run-check.rs`, the whole
# app with its models from a server in the guest. It has a version of its own, so it never stands
# in for the real setup program.
FRESH_INSTALLER=""
if [[ -z "${WINE_STEPS:-}" || "${WINE_STEPS}" == *6e* ]] && [[ -f "$BIN_DIR/inflect-stt-worker.exe" ]]; then
    echo "check-windows-wine: building the fresh PC setup program..."
    cargo build --quiet --target x86_64-pc-windows-gnu -p inflect-windows \
        --features test-updates --example first-run-check
    fresh_dir="$WORK_DIR/fresh-pc"
    mkdir -p "$fresh_dir"
    for program in inflect.exe inflect-stt-worker.exe inflect-llm-worker.exe; do
        cp "$BIN_DIR/$program" "$fresh_dir/"
    done
    x86_64-w64-mingw32-strip -o "$fresh_dir/Onset.exe" \
        "$REPO_ROOT/target/x86_64-pc-windows-gnu/debug/examples/first-run-check.exe"
    ONSET_VERSION="0.0.1-fresh-pc-check" "$REPO_ROOT/scripts/build-windows-installer.sh" "$fresh_dir" >/dev/null
    FRESH_INSTALLER="$REPO_ROOT/target/windows-cross/Onset-Setup-0.0.1-fresh-pc-check.exe"
fi

check_free_space_gib() {
    local avail_kb
    avail_kb="$(df -k /System/Volumes/Data 2>/dev/null | awk 'NR==2 {print $4}')"
    if [[ -n "$avail_kb" ]]; then
        local avail_gib=$((avail_kb / 1024 / 1024))
        echo "check-windows-wine: macOS free space on /System/Volumes/Data: ${avail_gib} GiB"
        if [[ "${ALLOW_LOW_DISK:-0}" != "1" && "$avail_gib" -lt 30 ]]; then
            echo "check-windows-wine: refusing to create VM with < 30 GiB free (${avail_gib} GiB available; set ALLOW_LOW_DISK=1 to override)" >&2
            exit 1
        fi
    fi
}

vm_exists() {
    limactl list -q 2>/dev/null | grep -qx "$VM_NAME"
}

vm_status() {
    limactl list --format '{{.Name}} {{.Status}}' 2>/dev/null | awk -v n="$VM_NAME" '$1==n {print $2}'
}

stop_vm_on_exit() {
    if [[ "${KEEP_VM:-0}" == "1" ]]; then
        echo "check-windows-wine: KEEP_VM=1 set; leaving VM '$VM_NAME' running."
        return 0
    fi
    if vm_exists && [[ "$(vm_status)" == "Running" ]]; then
        echo "check-windows-wine: stopping VM '$VM_NAME'..."
        limactl stop "$VM_NAME" >/dev/null 2>&1 || true
    fi
}
trap stop_vm_on_exit EXIT

# The guest runs third-party emulation software, so it sees only the folders this check needs,
# read-only: this checkout, the executables if they live elsewhere, and the models folder. It
# never sees the rest of the home folder.
mount_args=(--mount-only "$REPO_ROOT")
case "$BIN_DIR/" in
    "$REPO_ROOT"/*) ;;
    *) mount_args+=(--mount-only "$BIN_DIR") ;;
esac
if [[ -n "$MODELS_DIR" ]]; then
    mount_args+=(--mount-only "$MODELS_DIR")
fi

if ! vm_exists; then
    check_free_space_gib
    echo "check-windows-wine: creating Lima VM '$VM_NAME' (arm64 Debian 13 + Hangover Wine)..."
    limactl create --name="$VM_NAME" --tty=false "${mount_args[@]}" "$VM_YAML"
    limactl start --tty=false "$VM_NAME"
else
    status="$(vm_status)"
    if [[ "$status" != "Running" ]]; then
        echo "check-windows-wine: starting existing Lima VM '$VM_NAME'..."
        limactl edit --tty=false "${mount_args[@]}" "$VM_NAME"
        limactl start --tty=false "$VM_NAME"
    else
        # A VM left running by an earlier run keeps the folders that run gave it. Reuse it only
        # when they are exactly the ones this run needs. Otherwise restart it with these.
        wanted_mounts="$(printf '%s\n' "${mount_args[@]}" | grep -v '^--mount-only$' | sort)"
        current_mounts="$(limactl list --format '{{range .Config.Mounts}}{{.Location}}{{"\n"}}{{end}}' "$VM_NAME" 2>/dev/null | sed '/^$/d' | sort)"
        if [[ "$current_mounts" == "$wanted_mounts" ]]; then
            echo "check-windows-wine: reusing running Lima VM '$VM_NAME'..."
        else
            echo "check-windows-wine: the running VM '$VM_NAME' has other folders mounted, restarting it with this run's..."
            limactl stop "$VM_NAME" >/dev/null 2>&1 || true
            limactl edit --tty=false "${mount_args[@]}" "$VM_NAME"
            limactl start --tty=false "$VM_NAME"
        fi
    fi
fi

# The test executables from `make check-windows-tests`, if they were built. Set
# WINE_SKIP_TESTS=1 to leave them out of a quick run.
TESTS_TSV=""
if [[ "${WINE_SKIP_TESTS:-0}" != "1" && -f "$REPO_ROOT/target/windows-tests/tests.tsv" ]]; then
    TESTS_TSV="$REPO_ROOT/target/windows-tests/tests.tsv"
fi

# The spoken test sentences are made on this Mac, not kept in the repository.
if [[ ! -f "$REPO_ROOT/fixtures/normal-pace.wav" || ! -f "$REPO_ROOT/fixtures/filler-heavy.wav" ]]; then
    "$REPO_ROOT/fixtures/generate.sh"
fi

GUEST_REPORT_DIR="/tmp/onset-wine-report-$$"
echo "check-windows-wine: running checks against $BIN_DIR..."

set +e
limactl shell "$VM_NAME" -- python3 "$RUNNER_PY" \
    --bin-dir "$BIN_DIR" \
    --helpers-dir "$HELPERS_BIN_DIR" \
    --fixtures-dir "$REPO_ROOT/fixtures" \
    --models-dir "$MODELS_DIR" \
    --tests-tsv "$TESTS_TSV" \
    --repo-root "$REPO_ROOT" \
    --steps "${WINE_STEPS:-}" \
    --installer "$INSTALLER" \
    --fresh-installer "$FRESH_INSTALLER" \
    --real-download "${WINE_REAL_DOWNLOAD:-0}" \
    --report-dir "$GUEST_REPORT_DIR"
RUNNER_RC=$?
set -e

rm -rf "$REPORT_DIR"
mkdir -p "$REPORT_DIR"
limactl shell "$VM_NAME" -- tar -C "$GUEST_REPORT_DIR" -cf - . | tar -C "$REPORT_DIR" -xf -
limactl shell "$VM_NAME" -- rm -rf "$GUEST_REPORT_DIR" || true

echo "check-windows-wine: report written to $REPORT_DIR/summary.md and $REPORT_DIR/summary.json"
exit "$RUNNER_RC"
