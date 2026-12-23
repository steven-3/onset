#!/usr/bin/env bash
# Taps the real iPhone keyboard between its keys, in a simulator of its own that is deleted after.
# `make check-ios` launches nothing, so it cannot see whether iOS gives the keyboard these touches.
#
#   ./scripts/ios-keyboard-taps.sh [device type] [runtime]     After ./scripts/build-ios-core.sh
set -euo pipefail
cd "$(dirname "$0")/../apps/ios"

test=(-project Onset.xcodeproj -scheme KeyboardTaps -derivedDataPath .build/DD ARCHS=arm64 CODE_SIGN_IDENTITY=-)
phone="$(xcrun simctl create "Onset taps" "${1:-iPhone 18 Pro}" ${2:+"$2"})"
trap 'xcrun simctl shutdown "$phone" 2>/dev/null || true; xcrun simctl delete "$phone"' EXIT
xcodegen generate -q
xcodebuild build-for-testing "${test[@]}" -destination "generic/platform=iOS Simulator" -quiet

start() { xcrun simctl bootstatus "$phone" -b >/dev/null; }
# What Settings writes when a person adds the keyboard.
add() {
    xcrun simctl spawn "$phone" pluginkit -e use -i app.onset.dictation.keyboard
    xcrun simctl spawn "$phone" defaults write .GlobalPreferences AppleKeyboards \
        -array "en_US@sw=QWERTY;hw=Automatic" app.onset.dictation.keyboard
    # Without this iOS takes its own list.
    xcrun simctl spawn "$phone" defaults write .GlobalPreferences AppleKeyboardsExpanded -int 1
}
start
xcrun simctl install "$phone" .build/DD/Build/Products/Debug-iphonesimulator/Onset.app
# Else Apple's keyboard first explains swiping.
xcrun simctl spawn "$phone" defaults write com.apple.keyboard.preferences DidShowContinuousPathIntroduction -bool true
add
# The phone reads the list when it starts, and can write its own over it while it does.
xcrun simctl shutdown "$phone"
start
add

xcodebuild test-without-building "${test[@]}" -destination "id=$phone"
