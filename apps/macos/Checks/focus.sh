#!/bin/bash
set -euo pipefail
export INFLECT_PASTEBOARD="${INFLECT_PASTEBOARD:-app.onset.check.$(uuidgen)}"
cd "$(dirname "$0")/.."
export INFLECT_HOME="${INFLECT_HOME:-$(mktemp -d)}"
# behavior.sh leaves a build in the same place that only runs its own checks.
./build.sh --build-checks >/dev/null
mkdir -p .audit .build/Focus.app/Contents/MacOS
probe="$PWD/.build/Focus.app"
xcrun swiftc -parse-as-library -swift-version 6 -default-isolation MainActor Checks/Focus.swift -o "$probe/Contents/MacOS/Focus"
cat > "$probe/Contents/Info.plist" <<'PLIST'
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>local.inflect.focusprobe</string>
<key>CFBundleName</key><string>Focus</string>
<key>CFBundleExecutable</key><string>Focus</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>
PLIST
codesign --sign - --force "$probe"
log="$PWD/.audit/focus.log"
> "$log"
run() {
    open -n -W --env "INFLECT_PASTEBOARD=$INFLECT_PASTEBOARD" --env "INFLECT_HOME=$INFLECT_HOME" --stdout "$log" --stderr "$PWD/.audit/focus-errors.log" "$probe" --args "$PWD/.build/Build/Products/Local/Onset.app/Contents/MacOS/Onset" "$@"
}
# Opened on its own, because only the app in front can hand focus to one that is starting.
run --while-starting
run
cat "$log"
if grep -q '^FAIL' "$log"; then exit 1; fi
grep -q '^PASS another app kept its key window' "$log"
grep -q '^PASS switching to Onset while it starts' "$log"
grep -q '^PASS one quit ended both processes' "$log"
grep -q '^PASS activation from a quitting app' "$log"
grep -q '^PASS a restart after an update opens no window' "$log"
grep -q '^PASS Onset is in the Dock once after repeated crashes' "$log"
