#!/usr/bin/env bash
# Lints the Windows build of the workspace from a Mac or Linux host.
#
# This proves that the code type-checks for Windows. It runs nothing, so it says nothing about
# shortcuts, audio or paste. It does not compile the inference code inside the two model helpers.
#
# Two passes, because no single target covers everything from a Mac:
#   1. x86_64-pc-windows-msvc, the target that ships, for the crates with no C dependency.
#   2. x86_64-pc-windows-gnu for the whole workspace. aws-lc-sys compiles C against Windows
#      headers, and mingw-w64 provides them without the Microsoft SDK. `brew install mingw-w64`.
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"
cd "$(dirname "$0")/.."

msvc=x86_64-pc-windows-msvc
gnu=x86_64-pc-windows-gnu

if ! command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1; then
    echo "check-windows: x86_64-w64-mingw32-gcc not found. Install it with: brew install mingw-w64" >&2
    exit 1
fi
installed="$(rustup target list --installed)"
for target in "$msvc" "$gnu"; do
    if ! grep -qx "$target" <<<"$installed"; then
        rustup target add "$target"
    fi
done

cargo fmt --all -- --check

no_c_packages=(inflect-core inflect-text inflect-audio inflect-stt inflect-platform)
args=()
for package in "${no_c_packages[@]}"; do
    args+=(-p "$package")
done
cargo clippy --target "$msvc" "${args[@]}" --all-targets -- -D warnings
cargo clippy --target "$gnu" --workspace --all-targets -- -D warnings
cargo clippy --target "$gnu" -p inflect-windows --all-targets --features test-updates -- -D warnings

echo "check-windows: lint clean (${no_c_packages[*]} for $msvc, whole workspace for $gnu)"
