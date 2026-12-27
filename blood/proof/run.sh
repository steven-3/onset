#!/bin/sh
# Step 0 of docs/BLOOD.md: builds the small Swift app and the small Blood programs, runs what needs
# no permission, and measures. With `rust`, it builds the same with the Rust crates of Onset and
# prints both. Needs the static libraries of llama.cpp that `make check-helpers` leaves in
# target/, or their folder in LLAMA_LIB_DIR.
set -eu
cd "$(dirname "$0")/../.."
PATH="$HOME/.blood/bin:$HOME/.cargo/bin:$PATH"
out="${CARGO_TARGET_DIR:-$PWD/target}/proof"
mkdir -p "$out"
swift="swiftc -O -wmo -target arm64-apple-macos15.0 -I $out blood/proof/swift/Core.swift blood/proof/swift/main.swift -framework CoreAudio -Xlinker -dead_strip"
cp blood/proof/swift/module.modulemap "$out/"

(
    cd blood
    blood build onset.proof --emit staticlib --target macos-arm64 --rt-prefix onset \
        --emit-header "$out/onset_proof.h" -o "$out/libonset_proof.a"
    blood build onset_tool.main --release -o "$out/tool"
)
$swift "$out/libonset_proof.a" -o "$out/app"
apps=app
tools=tool
if [ "${1:-}" = rust ]; then
    MACOSX_DEPLOYMENT_TARGET=15.0 cargo build --quiet --release --manifest-path blood/proof/rust/Cargo.toml --target-dir "$out/rust"
    cp "$out/rust/release/onset-tool-rust" "$out/tool-rust"
    $swift "$out/rust/release/libonset_proof_rust.a" -framework Carbon -framework AudioToolbox -framework AVFoundation -o "$out/app-rust"
    apps="app app-rust"
    tools="tool tool-rust"
fi
: "${LLAMA_LIB_DIR:=$(dirname "$(find target -name libllama.a -path '*out/lib*' 2>/dev/null | head -1)")}"
if [ -f "$LLAMA_LIB_DIR/libllama.a" ]; then
    (cd blood && LIBRARY_PATH="$LLAMA_LIB_DIR" blood build llama.main --release -o "$out/language-helper")
else
    echo "no libllama.a: the language helper is not built" >&2
fi

"$out/app" traps
for app in $apps; do
    echo "== $app"
    "$out/$app" calls
    "$out/$app" field
    "$out/$app" parts
done

# A helper has to end when Onset is killed.
for helper in "$out/tool echo" "$out/language-helper"; do
    [ -x "${helper%% *}" ] || continue
    "$out/tool" parent $helper >"$out/parent.txt" 2>/dev/null &
    parent=$!
    for _ in $(seq 100); do grep -q '^helpers' "$out/parent.txt" && break; sleep 0.1; done
    cat "$out/parent.txt"
    pids=$(sed -n 's/^helpers //p' "$out/parent.txt")
    kill -0 $pids
    kill -9 "$parent"
    wait "$parent" 2>/dev/null || true
    # A helper notices when it next reads, so one that still starts up takes longer.
    waited=0
    while ps -p "$(echo $pids | tr " " ,)" >/dev/null; do
        [ "$waited" -lt 100 ] || { echo "FAIL  $pids outlive their parent"; exit 1; }
        sleep 0.1
        waited=$((waited + 1))
    done
    echo "ok    both ended at most $((waited + 1)) tenths of a second after their parent was killed"
done

# Idle, and idle after every part of macOS was used once.
for app in $apps; do
    "$out/$app" idle "${IDLE_SECONDS:-60}" >"$out/$app.idle" &
    echo $! >"$out/$app.pid"
    "$out/$app" idle 5 parts https://example.com >"$out/$app-used.idle" &
    echo $! >"$out/$app-used.pid"
done
sleep 4
for app in $apps; do
    for state in "$app" "$app-used"; do
        footprint "$(cat "$out/$state.pid")" | sed -n 's/^.*Footprint: \(.*\) (.*/\1/p' >"$out/$state.footprint"
    done
done
wait
echo "program, bytes, bytes without symbols"
for program in $apps $tools language-helper; do
    [ -f "$out/$program" ] || continue
    strip -x "$out/$program" -o "$out/$program.stripped" 2>/dev/null
    echo "$program, $(stat -f %z "$out/$program"), $(stat -f %z "$out/$program.stripped")"
done
for app in $apps; do
    for state in "$app" "$app-used"; do echo "$state: $(cat "$out/$state.footprint"), $(grep '^idle' "$out/$state.idle")"; done
done
for tool in $tools; do
    for job in echo "get https://example.com"; do
        /usr/bin/time -l "$out/$tool" $job </dev/null 2>&1 | sed -n "s|^ *\([0-9]*\)  peak memory footprint|$tool $job: \1 bytes at its peak|p"
    done
done
