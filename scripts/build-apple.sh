#!/usr/bin/env bash
# Builds the engine for the Mac app, its Swift side and the two model helpers into apps/macos/InflectCore.
#
# The engine is the one in Blood (blood/ffi/mac.blood).
#
#   ONSET_ENGINE=rust scripts/build-apple.sh
#
# takes the one in Rust (crates/inflect-ffi) instead, to compare the two. The app is the same
# for both, and so are its settings, History, words, models and sign-ins. Everything that builds the app reads the
# variable: apps/macos/build.sh, its checks and scripts/release.sh.
set -euo pipefail

export PATH="${HOME}/.cargo/bin:${PATH}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TARGET="aarch64-apple-darwin"
PKG_DIR="${REPO_ROOT}/apps/macos/InflectCore"
ARTIFACTS_DIR="${PKG_DIR}/Artifacts"
HELPERS_DIR="${ARTIFACTS_DIR}/Helpers"
XCFRAMEWORK_PATH="${ARTIFACTS_DIR}/InflectCoreFFI.xcframework"
SWIFT_SOURCES_DIR="${PKG_DIR}/Sources/InflectCore"
TARGET_RELEASE_DIR="${REPO_ROOT}/target/${TARGET}/release"
STATIC_LIB="${TARGET_RELEASE_DIR}/libinflect_ffi.a"
STT_WORKER_BIN="${TARGET_RELEASE_DIR}/inflect-stt-worker"
LLM_WORKER_BIN="${TARGET_RELEASE_DIR}/inflect-llm-worker"

cd "${REPO_ROOT}"

STAGING_DIR="$(mktemp -d "${TMPDIR:-/tmp}/inflect-apple-build.XXXXXX")"
trap 'rm -rf "${STAGING_DIR}"' EXIT
HEADERS_DIR="${STAGING_DIR}/headers"
SWIFT_DIR="${STAGING_DIR}/swift"
mkdir -p "${HEADERS_DIR}" "${SWIFT_DIR}" "${ARTIFACTS_DIR}" "${HELPERS_DIR}" "${SWIFT_SOURCES_DIR}"

with_rust() {
    echo "==> Building libinflect_ffi.a for ${TARGET} (release)"
    CARGO_PROFILE_RELEASE_STRIP=none cargo build \
        --release \
        --target "${TARGET}" \
        -p inflect-ffi

    echo "==> Building inflect-stt-worker for ${TARGET} (release)"
    cargo build \
        --release \
        --target "${TARGET}" \
        -p inflect-stt \
        --features native \
        --bin inflect-stt-worker

    echo "==> Building inflect-llm-worker for ${TARGET} (release)"
    cargo build \
        --release \
        --target "${TARGET}" \
        -p inflect-llm \
        --features local-llama-worker \
        --bin inflect-llm-worker

    echo "==> Generating Swift bindings via UniFFI"
    BINDGEN_OUT="${STAGING_DIR}/bindgen"
    mkdir -p "${BINDGEN_OUT}"
    cargo run \
        -p inflect-bindgen \
        --features cli \
        --bin uniffi-bindgen-swift -- \
        --swift-sources \
        --headers \
        --modulemap \
        --module-name InflectCoreFFI \
        --modulemap-filename module.modulemap \
        "${STATIC_LIB}" \
        "${BINDGEN_OUT}"
    cp "${BINDGEN_OUT}/InflectCore.swift" "${SWIFT_DIR}/"
    cp "${BINDGEN_OUT}"/*.h "${BINDGEN_OUT}/module.modulemap" "${HEADERS_DIR}/"
}

with_blood() {
    export PATH="${HOME}/.blood/bin:${PATH}"
    # The oldest macOS that Blood builds for.
    export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-14.4}"
    STATIC_LIB="${STAGING_DIR}/libonset_mac.a"
    local source helpers
    # Also says when Blood is not installed.
    helpers="$(scripts/build-helpers.sh)"
    source="$(scripts/blood-source.sh)"
    echo "==> Building libonset_mac.a (release)"
    # From this namespace, so that nothing of the iPhone library comes along. Small before fast: what takes time in a
    # dictation is in the helpers.
    (cd "${source}" && blood build onset.ffi.mac --emit staticlib --target macos-arm64 --rt-prefix onset --opt z \
        --emit-header "${HEADERS_DIR}/InflectCoreFFI.h" -o "${STATIC_LIB}")
    echo 'module InflectCoreFFI { header "InflectCoreFFI.h" export * }' >"${HEADERS_DIR}/module.modulemap"
    cp "${PKG_DIR}/Blood/"*.swift "${SWIFT_DIR}/"
    STT_WORKER_BIN="${helpers}/inflect-stt-worker"
    LLM_WORKER_BIN=""
}

case "${ONSET_ENGINE:-blood}" in
rust) with_rust ;;
blood) with_blood ;;
*)
    echo "ONSET_ENGINE is rust or blood, not ${ONSET_ENGINE}" >&2
    exit 1
    ;;
esac

# Xcode goes by dates. A new date on the same Swift file or header makes it compile the whole app
# again, so what did not change is left alone. After most edits only the library is new, and
# then Xcode only links.
for file in "${SWIFT_SOURCES_DIR}"/*.swift; do
    # InflectCorePackage.swift is in git.
    [[ -f "${SWIFT_DIR}/${file##*/}" || "${file##*/}" == InflectCorePackage.swift ]] || rm -f "${file}"
done
for file in "${SWIFT_DIR}"/*.swift; do
    cmp -s "${file}" "${SWIFT_SOURCES_DIR}/${file##*/}" || cp "${file}" "${SWIFT_SOURCES_DIR}/"
done

SLICE="${XCFRAMEWORK_PATH}/macos-arm64"
SLICE_LIB="${SLICE}/$(basename "${STATIC_LIB}")"
if [[ -f "${SLICE_LIB}" ]] && diff -r "${HEADERS_DIR}" "${SLICE}/Headers" >/dev/null 2>&1; then
    echo "==> Keeping the headers in ${XCFRAMEWORK_PATH}"
    cmp -s "${STATIC_LIB}" "${SLICE_LIB}" || cp "${STATIC_LIB}" "${SLICE_LIB}"
else
    echo "==> Assembling ${XCFRAMEWORK_PATH}"
    rm -rf "${XCFRAMEWORK_PATH}"
    xcodebuild -create-xcframework \
        -library "${STATIC_LIB}" \
        -headers "${HEADERS_DIR}" \
        -output "${XCFRAMEWORK_PATH}"
fi

echo "==> Staging helper binaries into ${HELPERS_DIR}"
rm -f "${HELPERS_DIR}/inflect-stt-worker" "${HELPERS_DIR}/inflect-llm-worker"
cp "${STT_WORKER_BIN}" "${HELPERS_DIR}/inflect-stt-worker"
if [[ -n "${LLM_WORKER_BIN}" ]]; then
    cp "${LLM_WORKER_BIN}" "${HELPERS_DIR}/inflect-llm-worker"
else
    # One program, which goes by the name it is called with.
    ln -s inflect-stt-worker "${HELPERS_DIR}/inflect-llm-worker"
fi
chmod +x "${HELPERS_DIR}/inflect-stt-worker" "${HELPERS_DIR}/inflect-llm-worker"

echo "==> Built local Swift package at ${PKG_DIR}"
echo "==> Helper binaries ready in ${HELPERS_DIR}:"
echo "    - ${HELPERS_DIR}/inflect-stt-worker"
echo "    - ${HELPERS_DIR}/inflect-llm-worker"
