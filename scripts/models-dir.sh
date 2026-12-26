#!/usr/bin/env bash
# Prints the folder with the speech and language models: INFLECT_MODELS_DIR, else the one the
# installed Onset uses, else the one it used under its first name, Inflect.
set -euo pipefail

if [[ -n "${INFLECT_MODELS_DIR:-}" ]]; then
    echo "$INFLECT_MODELS_DIR"
    exit
fi
support="$HOME/Library/Application Support"
if [[ ! -d "$support/Onset/models" && -d "$support/Inflect/models" ]]; then
    echo "$support/Inflect/models"
else
    echo "$support/Onset/models"
fi
