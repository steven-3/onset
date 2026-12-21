#!/bin/bash
set -euo pipefail
export INFLECT_PASTEBOARD="${INFLECT_PASTEBOARD:-app.onset.check.$(uuidgen)}"
cd "$(dirname "$0")/.."
exec ./build.sh --verify-behavior
