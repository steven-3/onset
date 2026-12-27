#!/usr/bin/env bash
# Builds the text engine for iPhone, the iPhone simulator and this Mac (where the tests run), and
# its Swift side, into apps/ios/OnsetText. Run it before opening the Xcode project, and after
# changing blood/mobile, blood/text, blood/core or apps/ios/OnsetText/Blood. Also: make ios-core.
#
#   ONSET_TEXT_ENGINE=rust ./scripts/build-ios-core.sh
#
# takes the Rust library (crates/inflect-mobile) in its place, until the Blood one has run on real
# iPhones. The app is the same for both. Everything that builds the app reads the variable:
# make ios-core, make check-ios, scripts/ios-testflight.sh.
set -euo pipefail

export PATH="${HOME}/.blood/bin:${HOME}/.cargo/bin:${PATH}"
export IPHONEOS_DEPLOYMENT_TARGET=26.0
export MACOSX_DEPLOYMENT_TARGET=26.0

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PKG_DIR="${REPO_ROOT}/apps/ios/OnsetText"
SWIFT_SIDE="${PKG_DIR}/Sources/OnsetText/OnsetText.swift"
XCFRAMEWORK="${PKG_DIR}/Artifacts/OnsetTextFFI.xcframework"
CARGO_OUT="${CARGO_TARGET_DIR:-${REPO_ROOT}/target}"

cd "${REPO_ROOT}"
# This library ships inside the app, so it must not carry the builder's home folder.
source scripts/hide-build-paths.sh

STAGING="$(mktemp -d "${TMPDIR:-/tmp}/onset-ios-core.XXXXXX")"
trap 'rm -rf "${STAGING}"' EXIT
mkdir -p "${STAGING}/headers" "${PKG_DIR}/Artifacts" "${SWIFT_SIDE%/*}"

with_blood() {
    command -v blood >/dev/null || {
        echo "Blood is not installed. See https://github.com/anomalyco/blood#get-started" >&2
        exit 1
    }
    # Two files that git leaves out, see blood/AGENTS.md.
    python3 scripts/blood-data.py
    local target
    for target in ios-arm64 ios-sim-arm64 macos-arm64; do
        echo "==> Building the text engine in Blood for ${target}"
        mkdir "${STAGING}/${target}"
        # From this namespace, so that nothing of the Mac app comes along. Small before fast: a dictation
        # takes 0.03 ms, and the whole keyboard may use 60 MB.
        (cd blood && blood build onset.mobile --emit staticlib --target "${target}" --rt-prefix onset --opt z \
            --emit-header "${STAGING}/headers/OnsetTextFFI.h" -o "${STAGING}/${target}/libonset_text.a")
        libraries+=("${STAGING}/${target}/libonset_text.a")
    done
    echo 'module OnsetTextFFI { header "OnsetTextFFI.h" export * }' >"${STAGING}/headers/module.modulemap"
    cp "${PKG_DIR}/Blood/OnsetText.swift" "${SWIFT_SIDE}"
}

with_rust() {
    local targets=(aarch64-apple-ios aarch64-apple-ios-sim aarch64-apple-darwin) target
    for target in "${targets[@]}"; do
        if ! rustup target list --installed | grep -qx "${target}"; then
            echo "Missing Rust target ${target}. Run: rustup target add ${target}" >&2
            exit 1
        fi
        libraries+=("${CARGO_OUT}/${target}/release/libinflect_mobile.a")
    done
    echo "==> Building the text engine in Rust for ${targets[*]}"
    CARGO_PROFILE_RELEASE_STRIP=debuginfo RUSTFLAGS="${RUSTFLAGS:-} ${hide_paths_rust}" cargo build --release -p inflect-mobile \
        --target "${targets[0]}" --target "${targets[1]}" --target "${targets[2]}"
    echo "==> Generating Swift bindings"
    cargo run -q -p inflect-bindgen --features cli --bin uniffi-bindgen-swift -- \
        --swift-sources --headers --modulemap \
        --module-name OnsetTextFFI --modulemap-filename module.modulemap \
        "${libraries[1]}" "${STAGING}/bindgen"
    cp "${STAGING}/bindgen/OnsetText.swift" "${SWIFT_SIDE}"
    cp "${STAGING}/bindgen/"*.h "${STAGING}/bindgen/module.modulemap" "${STAGING}/headers/"
}

libraries=()
engine="${ONSET_TEXT_ENGINE:-blood}"
case "${engine}" in
blood) with_blood ;;
rust) with_rust ;;
*)
    echo "ONSET_TEXT_ENGINE is blood or rust, not ${engine}" >&2
    exit 1
    ;;
esac
# What the tests ask, and whoever wonders which one an app was built with.
echo "public let textEngineLanguage = \"${engine}\"" >"${SWIFT_SIDE%/*}/Language.swift"

echo "==> Assembling ${XCFRAMEWORK}"
rm -rf "${XCFRAMEWORK}"
arguments=()
for library in "${libraries[@]}"; do arguments+=(-library "${library}" -headers "${STAGING}/headers"); done
xcodebuild -create-xcframework "${arguments[@]}" -output "${XCFRAMEWORK}"
