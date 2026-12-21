#!/usr/bin/env bash
# Builds the Windows setup program target/windows-cross/Onset-Setup-<version>.exe from a folder of
# built Windows programs. NSIS compiles it on this machine: no Windows and no VM.
#
# Usage:
#   ./scripts/build-windows-installer.sh [folder]
#
# The folder holds Onset.exe, inflect.exe, inflect-stt-worker.exe and inflect-llm-worker.exe
# (default: target/windows-cross/Onset from `make windows-cross`). The probe programs in it are
# not shipped. The version is [workspace.package] version in Cargo.toml.
#
# Prerequisite on macOS: brew install makensis
set -euo pipefail

repo_root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$repo_root"

if ! command -v makensis >/dev/null 2>&1; then
    echo "build-windows-installer: makensis not found. Install it with: brew install makensis" >&2
    exit 1
fi

bundle="${1:-}"
if [[ -z "$bundle" ]]; then
    bundle="$repo_root/target/windows-cross/Onset"
fi
if [[ ! -d "$bundle" ]]; then
    echo "build-windows-installer: folder does not exist: $bundle (run make windows-cross first)" >&2
    exit 1
fi
bundle="$(cd "$bundle" && pwd)"
for program in Onset.exe inflect.exe inflect-stt-worker.exe inflect-llm-worker.exe; do
    if [[ ! -f "$bundle/$program" ]]; then
        echo "build-windows-installer: $bundle has no $program" >&2
        exit 1
    fi
done

version="${ONSET_VERSION:-$(awk '/^\[workspace\.package\]/ {s=1; next} /^\[/ {s=0} s && /^version *=/ {gsub(/^[^"]*"|".*$/, ""); print; exit}' Cargo.toml)}"
if [[ ! "$version" =~ ^([0-9]+)\.([0-9]+)\.([0-9]+)([-+].*)?$ ]]; then
    echo "build-windows-installer: cannot read a version like 1.2.3 from ONSET_VERSION or Cargo.toml (got '$version')" >&2
    exit 1
fi
# Windows file versions are four numbers.
vi_version="${BASH_REMATCH[1]}.${BASH_REMATCH[2]}.${BASH_REMATCH[3]}.0"

out_dir="$repo_root/target/windows-cross"
out="$out_dir/Onset-Setup-$version.exe"
mkdir -p "$out_dir"
rm -f "$out"

makensis -V2 -WX \
    "-DVERSION=$version" \
    "-DVI_VERSION=$vi_version" \
    "-DBUNDLE_DIR=$bundle" \
    "-DOUT_FILE=$out" \
    "$repo_root/apps/windows/installer/onset.nsi"

echo "build-windows-installer: wrote $out ($(du -h "$out" | cut -f1 | tr -d ' '))"
