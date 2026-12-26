#!/usr/bin/env bash
# The one gate for a commit that may touch shared code. It runs every check for all apps and
# prints one line per check. A check that cannot run here says "skipped" and why. Nothing passes
# without having run.
#
# Usage:
#   ./scripts/gate.sh [tag]        (or: make gate, make gate GATE_TAG=name)
#
# Logs go to target/gate/<tag>/<check>.log. The default tag is the short commit plus the time.
#
# Environment variables:
#   GATE_STRICT=1     A skipped check fails the gate.
#   GATE_ONLY=a,b     Run only the named checks (names as printed).
#   CARGO_BUILD_JOBS  Passed through to cargo (default 6).
#
# The Wine check runs the Windows programs under Wine in a Linux VM. It is not Windows. It needs
# the Lima VM `onset-wine`; `make check-windows-wine` creates it. Without the VM the gate prints
# "wine: skipped: no VM".
#
# The iPhone check needs Xcode with the iOS SDK, XcodeGen and the Rust targets for iPhone. It runs
# on this Mac and compiles for the iPhone. It launches neither an iPhone nor a simulator.
#
# The Windows setup program needs NSIS: brew install makensis.
set -uo pipefail

export PATH="$HOME/.cargo/bin:$PATH"
REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$REPO_ROOT"

tag="${1:-$(git rev-parse --short HEAD)-$(date -u +%Y%m%dT%H%M%SZ)}"
log_dir="$REPO_ROOT/target/gate/$tag"
mkdir -p "$log_dir"

# Tests get their own data folder and their own pasteboard, never the real ones.
INFLECT_HOME="$(mktemp -d)"
export INFLECT_HOME
trap 'rm -rf "$INFLECT_HOME"' EXIT
INFLECT_PASTEBOARD="app.onset.gate.$(uuidgen)"
export INFLECT_PASTEBOARD
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-6}"
unset INFLECT_MODELS_DIR
# The full gate runs every Wine step on the setup program it just built. Settings left over in
# the shell from a partial Wine run must not narrow it.
unset WINE_STEPS WINE_SKIP_TESTS WINE_INSTALLER

failed=()
skipped=()

wanted() {
    [[ -z "${GATE_ONLY:-}" ]] && return 0
    [[ ",${GATE_ONLY}," == *",$1,"* ]]
}

# Sums the "test result" lines of a cargo test log.
test_counts() {
    awk '/^test result/ {p+=$4; f+=$6; i+=$8; seen=1}
         END {if (seen) printf " (passed=%d failed=%d ignored=%d)", p, f, i}' "$1"
}

run() {
    local name="$1"
    shift
    wanted "$name" || return 0
    local log="$log_dir/$name.log"
    local started=$SECONDS
    "$@" >"$log" 2>&1
    local rc=$?
    local took=$((SECONDS - started))
    # A preview test that lacks a model or clip returns early. Cargo counts it as a pass.
    if [[ $rc -eq 0 && "$name" == helpers ]] && grep -q '^skipped: needs ' "$log"; then
        echo "helpers: partial, missing speech model or fixture, see $log"
        skipped+=(live-preview)
    elif [[ $rc -eq 0 ]]; then
        echo "$name: ok$(test_counts "$log") ${took}s"
    else
        echo "$name: FAILED exit=$rc$(test_counts "$log") ${took}s, see $log"
        failed+=("$name")
    fi
}

skip() {
    wanted "$1" || return 0
    echo "$1: skipped: $2"
    skipped+=("$1")
}

wine_vm_exists() {
    command -v limactl >/dev/null 2>&1 && limactl list -q 2>/dev/null | grep -qx "onset-wine"
}

echo "gate: commit $(git rev-parse --short HEAD)$(git diff --quiet HEAD 2>/dev/null || echo ' plus uncommitted changes'), logs in $log_dir"

run fmt cargo fmt --all -- --check
run parity make parity
run mac-suite make check
run helpers make check-helpers
ios_missing="$(./scripts/check-ios.sh --missing)"
if [[ -z "$ios_missing" ]]; then
    run ios make check-ios
else
    skip ios "$ios_missing"
fi
run windows-lint make check-windows
run windows-tests make check-windows-tests
run windows-cross make windows-cross
# After the cross build, whose C++ runtimes it uses.
run windows-helpers make check-windows-helpers
# The setup program is built from the cross build. Wine step 6d installs it, and fails without it.
run windows-installer make windows-installer

# Wine runs what the Windows builds made, for ten minutes or more. After a failed build it could only
# fail too, or test the programs of an earlier commit.
broken_windows=""
for name in ${failed[@]+"${failed[@]}"}; do
    case "$name" in windows-tests | windows-cross | windows-installer) broken_windows+=" $name" ;; esac
done

if [[ -n "$broken_windows" ]]; then
    skip wine "failed before it:$broken_windows"
elif wine_vm_exists; then
    if wanted wine; then
        # A run that stops early writes no report, and must not show the one of the run before it.
        rm -rf "$REPO_ROOT/target/windows-wine/report" "$log_dir/wine-report"
    fi
    run wine make check-windows-wine
    if wanted wine; then
        cp -R "$REPO_ROOT/target/windows-wine/report" "$log_dir/wine-report" 2>/dev/null
        if [[ -f "$log_dir/wine-report/summary.md" ]]; then
            echo "wine: $(grep -o 'PASS=.*' "$log_dir/wine-report/summary.md" | head -1), report in $log_dir/wine-report"
        fi
    fi
else
    skip wine "no VM"
fi

if [[ ${#failed[@]} -gt 0 ]]; then
    echo "gate: FAILED: ${failed[*]}"
    exit 1
fi
if [[ ${#skipped[@]} -gt 0 ]]; then
    if [[ "${GATE_STRICT:-0}" == "1" ]]; then
        echo "gate: FAILED: skipped under GATE_STRICT=1: ${skipped[*]}"
        exit 1
    fi
    echo "gate: passed what ran, skipped: ${skipped[*]}"
    exit 0
fi
echo "gate: passed"
