#!/usr/bin/env bash
# Installs the version of Blood that this repository uses into ~/.blood, for a Mac that has none. The
# download has to be exactly the file below. After a change of the version in blood/workspace.blood,
# take the new sum from SHA256SUMS.txt of that release.
set -euo pipefail
version=0.0.25
sha256=d480f13c805a11a829297fd5dcc9cb0cef71fbcbbacae87725dd3edaabdbe566
root="${BLOOD_ROOT:-$HOME/.blood}"

cd "$(dirname "$0")/.."
if ! grep -q "toolchain: \"$version\"" blood/workspace.blood; then
    echo "blood/workspace.blood names another version of Blood than this script. Change both." >&2
    exit 1
fi
if [[ -x "$root/toolchains/v$version/blood" ]]; then
    echo "Blood $version is installed."
    exit 0
fi
download="$(mktemp -d)"
trap 'rm -rf "$download"' EXIT
archive="$download/blood.tar.gz"
curl -fsSL -o "$archive" "https://github.com/anomalyco/blood/releases/download/v$version/blood-$version-macos-arm64.tar.gz"
echo "$sha256  $archive" | shasum -a 256 -c - >/dev/null
mkdir -p "$download/unpacked" "$root/toolchains" "$root/bin"
tar -xzf "$archive" -C "$download/unpacked"
program="$(find "$download/unpacked" -maxdepth 2 -name blood -type f | head -1)"
mv "$(dirname "$program")" "$root/toolchains/v$version"
if [[ ! -e "$root/bin/blood" ]]; then
    ln -sfn "toolchains/v$version" "$root/default"
    ln -s ../default/blood "$root/bin/blood"
fi
echo "Installed Blood $version in $root."
