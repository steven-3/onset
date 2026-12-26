#!/usr/bin/env bash
# Lints the Windows build of the two helper binaries and their CPU-only C++ runtimes from a Mac
# or Linux host using mingw-w64.
#
# This proves that `inflect-llm-worker` (`local-llama-worker`), `inflect-stt-worker` (`native`),
# and their Windows-only code type-check and lint cleanly for `x86_64-pc-windows-gnu`. It runs
# nothing, and cross-compiling the C++ runtimes takes minutes unless `make windows-cross` has done it.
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

# The settings and folders of build-windows-cross.sh, in release, so that the C++ runtimes it built
# are used here and not built again. Different settings would build them twice.
# shellcheck source=windows-gnu-env.sh
source scripts/windows-gnu-env.sh
# shellcheck source=hide-build-paths.sh
source scripts/hide-build-paths.sh
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS

CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="$hide_paths_rust" \
    cargo clippy --release --target "$gnu" \
    -p inflect-llm --features local-llama-worker --all-targets -- -D warnings
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="$hide_paths_rust -l static:-bundle=stdc++" \
    cargo clippy --release --target "$gnu" --target-dir "${CARGO_TARGET_DIR:-target}/windows-cross-stt" \
    -p inflect-stt --features native --all-targets -- -D warnings

echo "check-windows-helpers: lint clean (inflect-llm local-llama-worker and inflect-stt native for $gnu)"
