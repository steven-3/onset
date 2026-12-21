#!/usr/bin/env bash
# Lints the Windows build of the two helper binaries and their CPU-only C++ runtimes from a Mac
# or Linux host using mingw-w64.
#
# This proves that `inflect-llm-worker` (`local-llama-worker`), `inflect-stt-worker` (`native`),
# and their Windows-only code type-check and lint cleanly for `x86_64-pc-windows-gnu`. It runs
# nothing, and cross-compiling the C++ runtimes takes minutes on the first run.
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"
cd "$(dirname "$0")/.."

gnu=x86_64-pc-windows-gnu

if ! command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1; then
    echo "check-windows-helpers: x86_64-w64-mingw32-gcc not found. Install it with: brew install mingw-w64" >&2
    exit 1
fi
if ! command -v cmake >/dev/null 2>&1; then
    echo "check-windows-helpers: cmake not found. Install it with: brew install cmake" >&2
    exit 1
fi
if ! rustup target list --installed | grep -qx "$gnu"; then
    rustup target add "$gnu"
fi

# llama-cpp-sys-2 invokes bindgen via libclang targeting x86_64-pc-windows-gnu, which needs the
# mingw-w64 headers to resolve standard C includes such as <stdio.h>.
mingw_sysroot="$(x86_64-w64-mingw32-gcc -print-sysroot)"
if [ -n "$mingw_sysroot" ] && [ -d "$mingw_sysroot/x86_64-w64-mingw32/include" ]; then
    extra="--sysroot=$mingw_sysroot -isystem $mingw_sysroot/x86_64-w64-mingw32/include"
elif [ -d "/usr/x86_64-w64-mingw32/include" ]; then
    extra="-isystem /usr/x86_64-w64-mingw32/include"
else
    echo "check-windows-helpers: could not locate x86_64-w64-mingw32 include headers" >&2
    exit 1
fi

export BINDGEN_EXTRA_CLANG_ARGS_x86_64_pc_windows_gnu="${BINDGEN_EXTRA_CLANG_ARGS_x86_64_pc_windows_gnu:+$BINDGEN_EXTRA_CLANG_ARGS_x86_64_pc_windows_gnu }$extra"

cargo clippy --target "$gnu" -p inflect-llm --features local-llama-worker --all-targets -- -D warnings
cargo clippy --target "$gnu" -p inflect-stt --features native --all-targets -- -D warnings

echo "check-windows-helpers: lint clean (inflect-llm local-llama-worker and inflect-stt native for $gnu)"
