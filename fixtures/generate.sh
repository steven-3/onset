#!/usr/bin/env bash
set -euo pipefail

FIXTURES_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
VOICE="${INFLECT_SAY_VOICE:-Samantha}"

mode="${1:-}"

command -v say >/dev/null 2>&1 || {
    echo "error: macOS 'say' command is required to generate speech fixtures" >&2
    exit 1
}

command -v ffmpeg >/dev/null 2>&1 || {
    echo "error: 'ffmpeg' is required to convert speech fixtures to 16 kHz mono WAV" >&2
    exit 1
}

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

generate_fixture() {
    local name="$1"
    local rate="$2"
    local txt_path="${FIXTURES_DIR}/${name}.txt"
    local aiff_path="${TMP_DIR}/${name}.aiff"
    local wav_path="${FIXTURES_DIR}/${name}.wav"

    if [[ "$mode" == "--missing" && -s "$wav_path" ]]; then return 0; fi
    if [[ ! -f "$txt_path" ]]; then
        echo "error: missing transcript file $txt_path" >&2
        exit 1
    fi

    say -v "$VOICE" -r "$rate" -f "$txt_path" -o "$aiff_path"
    ffmpeg -y -loglevel error -i "$aiff_path" -ar 16000 -ac 1 -c:a pcm_s16le "$wav_path"
    echo "wrote ${wav_path} (${rate} wpm, 16 kHz mono PCM)"
}

generate_fixture "normal-pace" 185
generate_fixture "fast-260" 260
generate_fixture "fast-320" 320
generate_fixture "filler-heavy" 200
generate_fixture "vocab-notesector" 270
generate_fixture "names" 200
generate_fixture "names-heard-right" 180
