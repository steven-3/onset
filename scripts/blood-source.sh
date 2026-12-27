#!/bin/sh
# Prints the folder to build the Mac app's Blood from: blood/ itself, or a copy under target/ with other values in
# core/build_values.blood, so that a build changes no file of the repository. The copy is made when one of these is set:
#
#   ONSET_VERSION, ONSET_BUILD, ONSET_CHANNEL        a release
#   ONSET_APP_ID, ONSET_APP_NAME, ONSET_FIRST_SHORTCUT   an app beside the normal one (apps/macos/build-test-app.sh)
set -eu
cd "$(dirname "$0")/.."
python3 scripts/blood-data.py >&2
if [ -z "${ONSET_VERSION:-}${ONSET_BUILD:-}${ONSET_CHANNEL:-}${ONSET_APP_ID:-}${ONSET_APP_NAME:-}${ONSET_FIRST_SHORTCUT:-}" ]; then
    echo "$PWD/blood"
    exit
fi
copy="${CARGO_TARGET_DIR:-$PWD/target}/blood-source"
mkdir -p "$copy"
rsync -a --delete --exclude /core/build_values.blood blood/ "$copy/"
python3 - blood/core/build_values.blood "$copy/core/build_values.blood" <<'PY'
import json, os, pathlib, re, sys

text = pathlib.Path(sys.argv[1]).read_text()
for name, variable in {"VERSION": "ONSET_VERSION", "BUILD": "ONSET_BUILD", "CHANNEL": "ONSET_CHANNEL",
                       "APP_ID": "ONSET_APP_ID", "DATA_FOLDER": "ONSET_APP_NAME", "FIRST_SHORTCUT": "ONSET_FIRST_SHORTCUT"}.items():
    value = os.environ.get(variable)
    if not value:
        continue
    value = str(int(value)) if name == "BUILD" else json.dumps(value).replace("$", "\\$")
    text, changed = re.subn(rf"(?m)^(pub const {name}: \w+ = ).*$", lambda m: m[1] + value, text)
    assert changed == 1, f"{name} is not in build_values.blood"
out = pathlib.Path(sys.argv[2])
if not out.exists() or out.read_text() != text:
    out.write_text(text)
PY
echo "$copy"
