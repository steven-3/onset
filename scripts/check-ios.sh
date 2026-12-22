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

export PATH="$HOME/.cargo/bin:$PATH"
cd "$(dirname "$0")/.."

missing() {
    if ! xcrun --sdk iphoneos --show-sdk-path >/dev/null 2>&1; then
        echo "no Xcode with the iOS SDK"
    elif ! command -v xcodegen >/dev/null 2>&1; then
        echo "no xcodegen (brew install xcodegen)"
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
./scripts/build-ios-core.sh

echo "==> Testing what the app and the keyboard share"
for manifest in apps/ios/Package.swift apps/ios/*Tests/Package.swift; do
    # The pattern stays as it is when nothing matches.
    [[ -f "$manifest" ]] && swift test --package-path "$(dirname "$manifest")"
done

cd apps/ios
xcodegen generate -q
for platform in "iOS" "iOS Simulator"; do
    echo "==> Compiling for $platform"
    xcodebuild build -project Onset.xcodeproj -scheme Onset -quiet \
        -destination "generic/platform=$platform" -derivedDataPath .build/DD \
        ARCHS=arm64 CODE_SIGNING_ALLOWED=NO
done

python3 ../../scripts/check-ios-privacy.py .build/DD/Build/Products/Debug-iphoneos/Onset.app
echo "check-ios: tests passed, app, keyboard and widgets compile for a device and the simulator"
