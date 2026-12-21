#!/bin/bash
# Compare unscaled Paper exports to 1x native sRGB captures.
set -euo pipefail
reference=${1:?Pass the directory of Paper exports}
render=${2:?Pass the directory of rendered snapshots}
out=${3:?Pass a directory for the comparison images}
mkdir -p "$out"
for ref in "$reference"/v3-*.png; do
    name=$(basename "$ref" .png)
    png="$render/$name.png"
    case "$name" in
        v3-logo-[123]-*) png="$render/v3-logo-pitch.png" ;;
    esac
    size=$(magick identify -format '%wx%h' "$ref")
    test "$(magick identify -format '%wx%h' "$png")" = "$size" || { echo "Size mismatch for $name" >&2; exit 1; }
    magick "$ref" "$png" -alpha off -colorspace sRGB -compose difference -composite "$out/$name-diff.png"
    magick "$ref" "$png" +append "$out/$name-pair.png"
    magick "$out/$name-diff.png" -format "$name $size %[fx:mean*100]\n" info:
done
