#!/bin/bash
set -euo pipefail
export INFLECT_PASTEBOARD="${INFLECT_PASTEBOARD:-app.onset.check.$(uuidgen)}"
cd "$(dirname "$0")/.."
./build.sh --verify-behavior
# The menu bar popover and the permissions. Shows no window.
.build/Build/Products/Local/Onset.app/Contents/MacOS/Onset --access
# The same pages with the scroll bars that are always shown.
.build/Build/Products/Local/Onset.app/Contents/MacOS/Onset --scroll-bars -AppleShowScrollBars Always
