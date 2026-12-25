#!/usr/bin/env bash
# Puts a release of transcribe-cpp-sys into vendor/, without the parts Onset never builds and with
# Onset's change in it. See vendor/README.md.
#
#   scripts/vendor-transcribe-cpp.sh 0.6.0
set -euo pipefail

version="${1:?usage: $0 <version>}"
root="$(cd "$(dirname "$0")/.." && pwd)"
to="$root/vendor/transcribe-cpp-sys"
change="$root/vendor/transcribe-cpp-sys.patch"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

curl -fsSL "https://static.crates.io/crates/transcribe-cpp-sys/transcribe-cpp-sys-$version.crate" |
    tar -xz -C "$work"
new="$work/transcribe-cpp-sys-$version"

# What cargo adds to a package, and the graphics and accelerator code no build of Onset turns on.
# CMakePresets.json stays: the build script watches it, and cargo builds the library again each time
# when a watched file is missing.
rm -f "$new"/.cargo* "$new/Cargo.lock" "$new/Cargo.toml.orig"
for backend in cann et hexagon musa opencl openvino rpc sycl virtgpu webgpu zdnn zendnn; do
    rm -rf "$new/ggml/src/ggml-$backend"
done

# Stops here when the change no longer fits. vendor/ is as it was then.
(cd "$new" && GIT_CEILING_DIRECTORIES="$work" git apply --whitespace=nowarn "$change")

rm -rf "$to"
mv "$new" "$to"
echo "vendor/transcribe-cpp-sys is $version. What to check now is in vendor/README.md."
