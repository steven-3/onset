#!/usr/bin/env bash
# Checks the iPhone app from a Mac: the tests of the code the app and its keyboard share, a compile
# of the app, the keyboard and the widgets for a device and for the simulator, and their privacy
# manifests against what the programs link. Nothing is signed.
#
# It launches no iPhone and no simulator, so it says nothing about the microphone, Apple's
# recognizer or a real text field.
#
#   ./scripts/check-ios.sh              (or: make check-ios)
#   ./scripts/check-ios.sh --missing    Prints what this machine lacks to run it, or nothing.
set -euo pipefail

export PATH="$HOME/.blood/bin:$HOME/.cargo/bin:$PATH"
cd "$(dirname "$0")/.."

missing() {
    if ! xcrun --sdk iphoneos --show-sdk-path >/dev/null 2>&1; then
        echo "no Xcode with the iOS SDK"
    elif ! command -v xcodegen >/dev/null 2>&1; then
        echo "no xcodegen (brew install xcodegen)"
    elif [[ "${ONSET_TEXT_ENGINE:-blood}" == blood ]]; then
        command -v blood >/dev/null 2>&1 || echo "no Blood (https://github.com/anomalyco/blood#get-started)"
    else
        local installed target
        installed="$(rustup target list --installed 2>/dev/null)"
        for target in aarch64-apple-ios aarch64-apple-ios-sim; do
            if ! grep -qx "$target" <<<"$installed"; then
                echo "no Rust target $target (rustup target add $target)"
                return
            fi
        done
    fi
}

lacks="$(missing)"
if [[ "${1:-}" == "--missing" ]]; then
    echo "$lacks"
    exit 0
fi
if [[ -n "$lacks" ]]; then
    echo "check-ios: $lacks" >&2
    exit 1
fi

python3 scripts/generate-tokens.py --check
# CI builds the text engine in a step of its own, or has it from an earlier run.
[[ -n "${IOS_CORE_IS_BUILT:-}" ]] || ./scripts/build-ios-core.sh

echo "==> Testing what the app and the keyboard share"
# Swift's backtracer waits for ever on a Mac whose developer mode is off. A crash then never ends.
export SWIFT_BACKTRACE=enable=no
# Apart, because the typing tests keep the main thread busy for seconds, and the others wait for it
# by the clock. Those run alone, or a loaded machine fails them. The typing tests only compute, so
# they run side by side, each group a program of its own. Everything is built by then, and without
# `--ignore-lock` SwiftPM would let one wait for the other.
# The index serves an editor, and nobody opens these builds in one, so none is written.
swift build --build-tests --disable-index-store --package-path apps/ios
run() { swift test --skip-build --ignore-lock --package-path apps/ios "$@"; }
swipes="SwipeDecoderTests"
taps="TypingAccuracyTests|TypingEngineTests|KeyTypingTests|KeyTouchesTests|PhraseTests"
sound="RealSpeechTests|WebMicrophoneTests"
run --filter "$swipes" &
swiping=$!
run --filter "$taps" || { wait "$swiping" || true; exit 1; }
wait "$swiping"
run --filter "$sound"
run --skip "$swipes|$taps|$sound"
swift test --disable-index-store --package-path apps/ios/AppTests

cd apps/ios
xcodegen generate -q
for platform in "iOS" "iOS Simulator"; do
    echo "==> Compiling for $platform"
    xcodebuild build -project Onset.xcodeproj -scheme Onset -quiet \
        -destination "generic/platform=$platform" -derivedDataPath .build/DD \
        ARCHS=arm64 CODE_SIGNING_ALLOWED=NO COMPILER_INDEX_STORE_ENABLE=NO
done

python3 ../../scripts/check-ios-privacy.py .build/DD/Build/Products/Debug-iphoneos/Onset.app
echo "check-ios: tests passed, app, keyboard and widgets compile for a device and the simulator"
