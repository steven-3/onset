#!/bin/sh
# Checks the Blood port: its own tests, the Mac and iPhone libraries, and that every ported module
# gives the same answers as the Rust it replaces. The app does not use any of it yet.
set -eu
cd "$(dirname "$0")/.."
PATH="$HOME/.blood/bin:$HOME/.cargo/bin:$PATH"
command -v blood >/dev/null || {
    echo "Blood is not installed. See https://github.com/anomalyco/blood#get-started" >&2
    exit 1
}
out="${CARGO_TARGET_DIR:-$PWD/target}/blood"
mkdir -p "$out"
(
    cd blood
    blood check
    blood lint
    blood test
    blood build onset --emit staticlib --target macos-arm64 -o "$out/libonset.a"
    blood build onset --emit staticlib --target ios-arm64 -o "$out/libonset-ios.a"
)
# `onset.os.mac` calls Objective-C, so every program with the whole library needs its runtime.
RUSTFLAGS="${RUSTFLAGS:-} -lobjc" ONSET_BLOOD_LIB_DIR="$out" cargo run --quiet --release \
    --manifest-path blood/compare/Cargo.toml --target-dir "$out/compare"
