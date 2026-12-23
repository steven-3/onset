#!/usr/bin/env bash
# Builds the Rust text engine for iPhone, the iPhone simulator and this Mac (where the tests run),
# and its Swift bindings, into apps/ios/OnsetText. Run it before opening the Xcode project, and
# after changing inflect-mobile, inflect-text or inflect-core. Also: make ios-core.
set -euo pipefail

export PATH="${HOME}/.cargo/bin:${PATH}"
export IPHONEOS_DEPLOYMENT_TARGET=26.0
export MACOSX_DEPLOYMENT_TARGET=26.0

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PKG_DIR="${REPO_ROOT}/apps/ios/OnsetText"
XCFRAMEWORK="${PKG_DIR}/Artifacts/OnsetTextFFI.xcframework"
CARGO_OUT="${CARGO_TARGET_DIR:-${REPO_ROOT}/target}"
TARGETS=(aarch64-apple-ios aarch64-apple-ios-sim aarch64-apple-darwin)

cd "${REPO_ROOT}"
# This library ships inside the app, so it must not carry the builder's home folder.
source scripts/hide-build-paths.sh

for target in "${TARGETS[@]}"; do
    if ! rustup target list --installed | grep -qx "${target}"; then
        echo "Missing Rust target ${target}. Run: rustup target add ${target}" >&2
        exit 1
    fi
done

echo "==> Building the text engine for ${TARGETS[*]}"
CARGO_PROFILE_RELEASE_STRIP=debuginfo RUSTFLAGS="${RUSTFLAGS:-} ${hide_paths_rust}" cargo build --release -p inflect-mobile \
    --target "${TARGETS[0]}" --target "${TARGETS[1]}" --target "${TARGETS[2]}"

STAGING="$(mktemp -d "${TMPDIR:-/tmp}/onset-ios-core.XXXXXX")"
trap 'rm -rf "${STAGING}"' EXIT
mkdir -p "${STAGING}/headers" "${PKG_DIR}/Artifacts" "${PKG_DIR}/Sources/OnsetText"

echo "==> Generating Swift bindings"
cargo run -q -p inflect-mobile --features bindgen-cli --bin uniffi-bindgen-mobile -- \
    --swift-sources --headers --modulemap \
    --module-name OnsetTextFFI --modulemap-filename module.modulemap \
    "${CARGO_OUT}/${TARGETS[1]}/release/libinflect_mobile.a" "${STAGING}/bindgen"

cp "${STAGING}/bindgen/OnsetText.swift" "${PKG_DIR}/Sources/OnsetText/OnsetText.swift"
cp "${STAGING}/bindgen/"*.h "${STAGING}/bindgen/module.modulemap" "${STAGING}/headers/"

echo "==> Assembling ${XCFRAMEWORK}"
rm -rf "${XCFRAMEWORK}"
xcodebuild -create-xcframework \
    -library "${CARGO_OUT}/${TARGETS[0]}/release/libinflect_mobile.a" -headers "${STAGING}/headers" \
    -library "${CARGO_OUT}/${TARGETS[1]}/release/libinflect_mobile.a" -headers "${STAGING}/headers" \
    -library "${CARGO_OUT}/${TARGETS[2]}/release/libinflect_mobile.a" -headers "${STAGING}/headers" \
    -output "${XCFRAMEWORK}"
