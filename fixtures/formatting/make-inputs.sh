#!/bin/bash
# Speaks every script in spoken.tsv with macOS `say`, runs the clip through the named speech
# model in Raw mode, and prints id<TAB>kind<TAB>model<TAB>what the recognizer wrote.
# The fixture's inputs (cases.tsv) were made this way, so they read the way the recognizers
# really deliver speech.
#
#   BIN=<dir holding inflect and both helpers> fixtures/formatting/make-inputs.sh > recognized.tsv
#
# MODEL=<name> transcribes every script with that model instead of the one its row names, and
# SCRIPTS=<file> reads the scripts from another file with the same columns.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
BIN=${BIN:-$here/../../target/release}
models_dir=${INFLECT_MODELS_DIR:-"$HOME/Library/Application Support/Inflect/models"}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
model_id() {
    case "$1" in
        cohere) echo cohere-transcribe-2.0-nano ;;
        parakeet) echo parakeet-unified-en-0.6b ;;
        whisper) echo whisper-large-v3-turbo ;;
        *) echo "$1" ;;
    esac
}
tail -n +2 "${SCRIPTS:-$here/spoken.tsv}" | while IFS=$'\t' read -r id kind model voice rate script; do
    model=${MODEL:-$model}
    say -v "$voice" -r "$rate" -o "$work/$id.aiff" "$script"
    ffmpeg -y -loglevel error -i "$work/$id.aiff" -ar 16000 -ac 1 -c:a pcm_s16le "$work/$id.wav"
    text=$(INFLECT_HOME="$work/home" INFLECT_MODELS_DIR="$models_dir" \
        INFLECT_PASTEBOARD="app.onset.format.$(uuidgen)" \
        INFLECT_STT_WORKER="$BIN/inflect-stt-worker" INFLECT_LLM_WORKER="$BIN/inflect-llm-worker" \
        "$BIN/inflect" transcribe "$work/$id.wav" --mode raw --model "$(model_id "$model")" </dev/null | tr '\n' ' ')
    printf '%s\t%s\t%s\t%s\n' "$id" "$kind" "$model" "${text% }"
done
