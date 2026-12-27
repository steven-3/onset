#!/bin/bash
# "Onset Blood": the app with the Blood engine, to try beside the Onset that is installed. It shares nothing with it: its
# own id and so its own permissions, sign-ins and login item, and its own folder, Library/Application Support/Onset Blood.
# It listens for Control + left Option + Space, because Onset has Right Option. It never updates itself.
#
#   apps/macos/build-test-app.sh            builds it and prints where it is
#   apps/macos/build-test-app.sh --install  puts it into /Applications as well
#
# With CODESIGN_IDENTITY set, its permissions outlive the next build.
set -euo pipefail
cd "$(dirname "$0")"
unset ONSET_VERSION ONSET_BUILD ONSET_CHANNEL
export ONSET_ENGINE=blood ONSET_APP_ID=app.onset.mac.blood ONSET_APP_NAME="Onset Blood"
export ONSET_FIRST_SHORTCUT="${ONSET_FIRST_SHORTCUT:-Control+LeftOption+Space}"
./build.sh --release
app="$PWD/.build/Build/Products/Release/$ONSET_APP_NAME.app"
if [[ "${1:-}" == --install ]]; then
    rm -rf "/Applications/$ONSET_APP_NAME.app"
    ditto "$app" "/Applications/$ONSET_APP_NAME.app"
    echo "/Applications/$ONSET_APP_NAME.app"
fi
