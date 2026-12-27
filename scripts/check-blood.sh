#!/bin/sh
# Checks the Blood port: its own tests, the Mac and iPhone libraries, and that every ported module
# gives the same answers as the Rust it replaces. It also runs the helper of docs/HELPER.md against a
# made-up server. Of the apps, only the iPhone's uses it, see scripts/build-ios-core.sh.
#
# scripts/check-blood.sh [MODULE...]   only these modules, such as `text.phonetic` or all of `core`
set -eu
cd "$(dirname "$0")/.."
PATH="$HOME/.blood/bin:$HOME/.cargo/bin:$PATH"
command -v blood >/dev/null || {
    echo "Blood is not installed. See https://github.com/anomalyco/blood#get-started" >&2
    exit 1
}
out="${CARGO_TARGET_DIR:-$PWD/target}/blood"
mkdir -p "$out"
scripts/blood-data.py --check
(
    cd blood
    blood check
    blood lint
    blood build compare --emit cdylib -o "$out/libcompare.dylib"
    [ $# -eq 0 ] || exit 0
    blood test --skip-tag runtimes
    blood build onset --emit staticlib --target macos-arm64 -o "$out/libonset.a"
    blood build onset.mobile --emit staticlib --target ios-arm64 --rt-prefix onset --opt z -o "$out/libonset-ios.a"
    blood build onset_helper.main --release -o "$out/onset-helper"
    python3 helper/check.py "$out/onset-helper"
    # The comparison is not part of what ships.
    if nm "$out/libonset.a" "$out/libonset-ios.a" 2>/dev/null | grep -q '_compare[_.]'; then
        echo "a library that ships contains the comparison" >&2
        exit 1
    fi
)
ONSET_BLOOD_LIB="$out/libcompare.dylib" cargo run --quiet --release \
    --manifest-path blood/compare/Cargo.toml --target-dir "$out/compare" -- "$@"
