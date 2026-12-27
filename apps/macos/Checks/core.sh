#!/bin/bash
# The Swift side of both engines: every function of InflectCore with the same made-up data, and what comes back
# compared. Then each writes settings, words and History that the other reads. Only the texts of the system's own errors
# differ, "(os error 2)" and the like, and the times.
#
#   Checks/core.sh             compare the two
#   Checks/core.sh traps       what the app gets when calls trap, Blood only
#   Checks/core.sh memory      the memory after many calls, saves, and engines opened and closed
#
# ONSET_UPDATE_FEED_URL names a feed for the update check, such as file:///folder with a signed manifest and its zip.
# Without one it says for both that there is none.
set -euo pipefail
cd "$(dirname "$0")/.."
work="$PWD/.build/core"
what="${1:-all}"
export INFLECT_PASTEBOARD="app.onset.core.$(uuidgen)"
export ONSET_UPDATE_FEED_URL="${ONSET_UPDATE_FEED_URL:-file:///nowhere}"
# As build.sh does, or cargo builds everything again for the next app.
source ../../scripts/hide-build-paths.sh
export CARGO_TARGET_AARCH64_APPLE_DARWIN_RUSTFLAGS="${CARGO_TARGET_AARCH64_APPLE_DARWIN_RUSTFLAGS:-} -C link-arg=$(xcrun clang -print-file-name=libclang_rt.osx.a) $hide_paths_rust"
frameworks=()
for name in AppKit ApplicationServices AudioToolbox AVFoundation Carbon CoreAudio CoreFoundation CoreGraphics Foundation Security; do
    frameworks+=(-framework "$name")
done

build() {
    local engine="$1" out="$work/$1" options=(-O)
    # A named call only traps on purpose in a debug build.
    if [[ "$what" == traps ]]; then options=(-Onone -DDEBUG); fi
    mkdir -p "$out"
    if [[ "$engine" == blood ]]; then
        ONSET_ENGINE=blood MACOSX_DEPLOYMENT_TARGET=14.4 ../../scripts/build-apple.sh
    else
        ONSET_ENGINE=rust MACOSX_DEPLOYMENT_TARGET=14.0 ../../scripts/build-apple.sh
    fi >"$out/build.log" 2>&1 || { tail -20 "$out/build.log" >&2 && exit 1; }
    local slice=InflectCore/Artifacts/InflectCoreFFI.xcframework/macos-arm64
    xcrun swiftc -swift-version 6 -wmo "${options[@]}" -target arm64-apple-macos14.4 -I "$slice/Headers" -parse-as-library \
        -module-name InflectCore -emit-module -emit-module-path "$out/InflectCore.swiftmodule" -c \
        $(find InflectCore/Sources/InflectCore -name '*.swift' ! -name InflectCorePackage.swift) -o "$out/InflectCore.o"
    cp Checks/Core.swift "$out/main.swift"
    xcrun swiftc -swift-version 6 "${options[@]}" -target arm64-apple-macos14.4 -I "$out" -I "$slice/Headers" "$out/main.swift" \
        "$out/InflectCore.o" "$slice"/*.a "${frameworks[@]}" -o "$out/core"
}

# A data folder with made-up History.
home() {
    rm -rf "$1" && mkdir -p "$1"
    python3 - "$1/history.jsonl" <<'PY'
import json, sys
rows = [
    ("h1", "please ask ren feld about the lamp", "Please ask Ren Feld about the lamp.", "clean", "delivered", {}),
    ("h2", "um hello", "Hello.", "casual", "cancelled",
     {"style": {"style": "casual", "rule": "mail"}, "rewrite": {"outcome": "Used"}}),
    ("h3", "secret", "Secret.", "casual", {"not_pasted": "secure_field"}, {"sensitive": True, "blocked_by": "Terminal"}),
    ("h4", "a lamp", "A lamp.", "casual", {"not_pasted": "delivery_failed"},
     {"style": {"style": "casual", "rule": "mail", "app_changed": True}}),
    ("h5", "last ä €", "Last ä € 🙂\n1. One", "clean", "delivered", {}),
]
with open(sys.argv[1], "w") as file:
    for i, (id, raw, final, mode, status, more) in enumerate(rows):
        file.write(json.dumps({
            "id": id, "created_at": 1798000000 + i, "raw_text": raw, "final_text": final, "mode": mode, "model": "speech-a",
            "app": {"bundle_id": "com.apple.mail", "app_name": "Mail", "window_title": None, "is_secure_field": False},
            "audio_ms": 1200, "timings": {"key_down_to_first_sample_ms": 5, "stt_ms": 100, "polish_ms": 1, "deliver_ms": 9,
                                          "release_to_insert_ms": 111},
            "status": status, **more}, ensure_ascii=False, separators=(",", ":")) + "\n")
PY
}

run() { INFLECT_HOME="$2" "$work/$1/core" "${@:2}"; }

case "$what" in
traps)
    build blood
    for call in open settings update_settings status stop list_vocab answer core_version learned_word known retry shutdown; do
        home "$work/home"
        echo "== $call"
        # The app goes on: the program reaches its end whatever traps.
        # Opening has no name: its input is the folder.
        if [[ "$call" == open ]]; then call="$(python3 -c 'import json, sys; print(json.dumps(sys.argv[1]).replace("/", "\\/"))' "$work/home")"; fi
        ONSET_TRAP_IN="$call" run blood "$work/home" traps
    done
    ;;
memory)
    build rust
    build blood
    for round in calls saves engines; do
        for engine in rust blood; do
            home "$work/home-$engine-$round"
            run "$engine" "$work/home-$engine-$round" "$round" >"$work/$engine/$round.txt" &
        done
        wait
        paste "$work/rust/$round.txt" "$work/blood/$round.txt"
    done
    ;;
all)
    build rust
    build blood
    for engine in rust blood; do
        home "$work/home-$engine"
        run "$engine" "$work/home-$engine" >"$work/$engine/all.txt" 2>"$work/$engine/errors.txt" &
    done
    wait
    wc -l "$work"/*/all.txt
    system='os error|No such file|onnection refused|not connect'
    alike() { grep -aEv "$system" "$work/$1/all.txt" | sed -E 's/(rulesMs|totalMs): [0-9]+/\1: N/g'; }
    diff -a <(alike rust) <(alike blood)
    cmp "$work/home-rust/settings.json" "$work/home-blood/settings.json"
    echo "PASS the same answers"
    for pair in rust:blood blood:rust; do
        from="${pair%:*}" to="${pair#*:}"
        home "$work/exchange"
        run "$from" "$work/exchange" write >/dev/null
        run "$from" "$work/exchange" read >"$work/$from/read.txt"
        cp "$work/exchange/settings.json" "$work/settings.json"
        run "$to" "$work/exchange" read >"$work/$to/read.txt"
        diff "$work/$from/read.txt" "$work/$to/read.txt"
        cmp "$work/exchange/settings.json" "$work/settings.json"
        echo "PASS $to reads and keeps what $from wrote"
    done
    ;;
*)
    echo "all, traps or memory, not $what" >&2
    exit 1
    ;;
esac
