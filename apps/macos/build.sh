#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"
export MACOSX_DEPLOYMENT_TARGET=14.0
configuration=Local
if [[ "${1:-}" == --release ]]; then configuration=Release; shift; fi
condition=""
case "${1:-}" in
    --build-checks) condition=WALKTHROUGH; shift ;;
    --verify-demo|--verify-live) condition=WALKTHROUGH ;;
    --verify-behavior) condition=BEHAVIOR ;;
esac

mkdir -p .build/Helpers
cargo metadata --no-deps --format-version 1 >.build/workspace.json
workers=()
for worker in inflect-llm-worker inflect-stt-worker; do
    rm -f ".build/Helpers/$worker"
    if python3 - "$worker" <<'PY'
import json, sys
workspace = json.load(open(".build/workspace.json"))
sys.exit(0 if any(t["name"] == sys.argv[1] and "bin" in t["kind"]
                  for p in workspace["packages"] for t in p["targets"]) else 1)
PY
    then
        workers+=("$worker")
    else
        echo "$worker is missing from the Cargo workspace. Merge its crate before building for release." >&2
        if [[ "$configuration" == Release ]]; then exit 1; fi
    fi
done

# Rust passes -nodefaultlibs. The Metal backends use Clang's runtime
# availability checks when targeting an older version of macOS.
runtime=$(xcrun clang -print-file-name=libclang_rt.osx.a)
# shellcheck source=../../scripts/hide-build-paths.sh
source ../../scripts/hide-build-paths.sh
export CARGO_TARGET_AARCH64_APPLE_DARWIN_RUSTFLAGS="${CARGO_TARGET_AARCH64_APPLE_DARWIN_RUSTFLAGS:-} -C link-arg=$runtime $hide_paths_rust"
touch .build/apple-build-start
../../scripts/build-apple.sh

sign_args=(--force --options runtime --sign "${CODESIGN_IDENTITY:--}")
if [[ -n "${CODESIGN_IDENTITY:-}" && -n "${CODESIGN_KEYCHAIN:-}" ]]; then
    sign_args+=(--keychain "$CODESIGN_KEYCHAIN")
fi
if [[ "${CODESIGN_TIMESTAMP:-0}" == "1" && -n "${CODESIGN_IDENTITY:-}" ]]; then
    sign_args+=(--timestamp)
fi

for worker in "${workers[@]}"; do
    # Prefer a helper staged by this run of the package builder. Older
    # revisions build only the bindings, so build available binaries here.
    binary="InflectCore/Artifacts/Helpers/$worker"
    if [[ ! -x "$binary" || ! "$binary" -nt .build/apple-build-start ]]; then
        case "$worker" in
            inflect-llm-worker) feature=local-llama-worker ;;
            inflect-stt-worker) feature=native ;;
        esac
        cargo build --release --target aarch64-apple-darwin -p "${worker%-worker}" --features "$feature" --bin "$worker"
        binary="../../target/aarch64-apple-darwin/release/$worker"
    fi
    install -m 755 "$binary" ".build/Helpers/$worker"
    codesign "${sign_args[@]}" ".build/Helpers/$worker"
done

# The helper for Apple's on-device model. It starts on any macOS and says when there is no model.
# It needs the macOS 26 SDK, which an older Xcode does not have. Another Xcode on this computer
# then compiles the helper, and the app itself is built with the chosen one as before.
has_apple_model() {
    local sdk
    sdk=$(DEVELOPER_DIR="$1" xcrun --sdk macosx --show-sdk-path 2>/dev/null) || return 1
    [[ -n "$sdk" && -d "$sdk/System/Library/Frameworks/FoundationModels.framework" ]]
}
apple_worker=.build/Helpers/inflect-apple-worker
rm -f "$apple_worker"
apple_model_xcode=""
for xcode in "${DEVELOPER_DIR:-$(xcode-select -p)}" /Applications/Xcode*.app/Contents/Developer; do
    if has_apple_model "$xcode"; then apple_model_xcode="$xcode"; break; fi
done
if [[ -n "$apple_model_xcode" ]]; then
    DEVELOPER_DIR="$apple_model_xcode" xcrun --sdk macosx swiftc -O -swift-version 6 \
        -target arm64-apple-macos14.0 -file-prefix-map "$PWD=." AppleModel/main.swift -o "$apple_worker"
    codesign "${sign_args[@]}" "$apple_worker"
else
    echo "No Xcode here has the macOS 26 SDK, so Prompt cannot ask Apple's model. Install Xcode 26 or newer." >&2
    if [[ "$configuration" == Release ]]; then exit 1; fi
fi

# The helper that follows T3 Code (docs/HELPER.md), in Blood. Blood builds for macOS 15 and has no
# switch for it. The newest thing the program calls came with macOS 14.4, which is also what the app
# asks for before it starts it.
blood_helper=.build/Helpers/onset-helper
rm -f "$blood_helper"
blood="$(command -v blood || echo "$HOME/.blood/bin/blood")"
if [[ -x "$blood" ]]; then
    helper_out="$PWD/$blood_helper.new"
    (cd ../../blood && "$blood" build onset_helper.main --release -o "$helper_out")
    xcrun vtool -set-build-version macos 14.4 "$(xcrun --sdk macosx --show-sdk-version)" -replace -output "$blood_helper" "$helper_out" 2>/dev/null
    rm -f "$helper_out"
    chmod 755 "$blood_helper"
    codesign "${sign_args[@]}" "$blood_helper"
else
    echo "Blood is not installed, so this build cannot follow T3 Code. Run scripts/install-blood.sh to get it." >&2
    if [[ "$configuration" == Release ]]; then exit 1; fi
fi

xcodegen generate

version_args=()
if [[ -n "${ONSET_VERSION:-}" ]]; then
    version_args+=("MARKETING_VERSION=$ONSET_VERSION")
fi
if [[ -n "${ONSET_BUILD:-}" ]]; then
    cf_bundle_version=$(python3 - "$ONSET_BUILD" <<'PY'
import sys
b = int(sys.argv[1])
print(f"{b // 100_000_000}.{(b // 10_000) % 10_000}.{b % 10_000}")
PY
)
    version_args+=("CURRENT_PROJECT_VERSION=$cf_bundle_version")
fi

xcodebuild -quiet -project Inflect.xcodeproj -scheme Inflect -configuration "$configuration" \
    -destination 'platform=macOS,arch=arm64' -derivedDataPath .build ARCHS=arm64 \
    "SWIFT_ACTIVE_COMPILATION_CONDITIONS=$condition" ${version_args[@]+"${version_args[@]}"} build
app="$PWD/.build/Build/Products/$configuration/Onset.app"
if [[ -n "${CODESIGN_IDENTITY:-}" ]]; then
    codesign "${sign_args[@]}" --entitlements "$PWD/Inflect.entitlements" "$app"
fi
codesign --verify --deep --strict "$app"
if (( $# )); then exec "$app/Contents/MacOS/Onset" "$@"; fi
echo "$app"
