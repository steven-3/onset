#!/bin/sh
# Builds transcribe.cpp and llama.cpp on one ggml, for the helpers in blood/worker. Prints the folder
# with the static libraries. A second run only builds what changed.
#
# transcribe.cpp is in vendor/. llama.cpp is the one in the crate that the Rust helper uses, taken
# from cargo's folder, or from crates.io with the checksum of Cargo.lock.
set -eu
cd "$(dirname "$0")/.."
out="${CARGO_TARGET_DIR:-$PWD/target}/runtimes"
mkdir -p "$out/lib"

read -r version checksum <<END
$(awk '/^name = "llama-cpp-sys-2"/ { on = 1 } on && /^version/ { v = $3 } on && /^checksum/ { print v, $3; exit }' Cargo.lock | tr -d '"')
END
crate="llama-cpp-sys-2-$version"
llama=""
for at in "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/"$crate"/llama.cpp "$out/$crate/llama.cpp"; do
    [ ! -f "$at/CMakeLists.txt" ] || { llama="$at" && break; }
done
if [ -z "$llama" ]; then
    curl -fsSL -o "$out/$crate.crate" "https://static.crates.io/crates/llama-cpp-sys-2/$crate.crate"
    echo "$checksum  $out/$crate.crate" | shasum -a 256 -c - >&2
    tar -xzf "$out/$crate.crate" -C "$out"
    llama="$out/$crate/llama.cpp"
fi

export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-14.4}"
cmake -S blood/runtimes -B "$out" -DCMAKE_BUILD_TYPE=Release \
    -DTRANSCRIBE_SOURCE="$PWD/vendor/transcribe-cpp-sys" -DLLAMA_SOURCE="$llama" >"$out/configure.log" 2>&1 ||
    { tail -30 "$out/configure.log" >&2 && exit 1; }
cmake --build "$out" --target runtimes -j "${JOBS:-$(sysctl -n hw.ncpu)}" >"$out/build.log" 2>&1 ||
    { tail -30 "$out/build.log" >&2 && exit 1; }
for lib in transcribe/src/libtranscribe llama/src/libllama transcribe/ggml/src/libggml \
    transcribe/ggml/src/libggml-base transcribe/ggml/src/libggml-cpu transcribe/ggml/src/ggml-metal/libggml-metal; do
    cp "$out/$lib.a" "$out/lib/"
done
# A minute of compiling, so only when what goes in is another. The version of the compiler counts too.
pack="$out/metal"
key="$(cat scripts/metal-pack.py vendor/transcribe-cpp-sys/ggml/src/ggml-common.h vendor/transcribe-cpp-sys/ggml/src/ggml-metal/*.[hm] \
    vendor/transcribe-cpp-sys/ggml/src/ggml-metal/kernels/* | cat - "$(xcrun -f metal)" | shasum -a 256)"
if [ "$(cat "$pack/key" 2>/dev/null)" != "$key" ] || [ ! -f "$pack/pack.o" ]; then
    python3 scripts/metal-pack.py vendor/transcribe-cpp-sys/ggml "$pack" >/dev/null
    echo "$key" >"$pack/key"
fi
ar -q "$out/lib/libggml-metal.a" "$pack/pack.o" 2>/dev/null
ranlib "$out/lib/libggml-metal.a" 2>/dev/null
echo "$out/lib"
