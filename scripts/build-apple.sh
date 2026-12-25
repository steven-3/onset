#!/usr/bin/env bash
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

STAGING_DIR="$(mktemp -d "${TMPDIR:-/tmp}/inflect-apple-build.XXXXXX")"
trap 'rm -rf "${STAGING_DIR}"' EXIT

BINDGEN_OUT="${STAGING_DIR}/bindgen"
HEADERS_DIR="${STAGING_DIR}/headers"
mkdir -p "${BINDGEN_OUT}" "${HEADERS_DIR}" "${ARTIFACTS_DIR}" "${HELPERS_DIR}" "${SWIFT_SOURCES_DIR}"

echo "==> Generating Swift bindings via UniFFI"
cargo run \
    -p inflect-ffi \
    --features bindgen-cli \
    --bin uniffi-bindgen-swift -- \
    --swift-sources \
    --headers \
    --modulemap \
    --module-name InflectCoreFFI \
    --modulemap-filename module.modulemap \
    "${STATIC_LIB}" \
    "${BINDGEN_OUT}"

# Xcode goes by dates. A new date on the same Swift file or header makes it compile the whole app
# again, so what did not change is left alone. After most Rust edits only the library is new, and
# then Xcode only links.
if ! cmp -s "${BINDGEN_OUT}/InflectCore.swift" "${SWIFT_SOURCES_DIR}/InflectCore.swift"; then
    cp "${BINDGEN_OUT}/InflectCore.swift" "${SWIFT_SOURCES_DIR}/InflectCore.swift"
fi
cp "${BINDGEN_OUT}"/*.h "${HEADERS_DIR}/"
cp "${BINDGEN_OUT}/module.modulemap" "${HEADERS_DIR}/module.modulemap"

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
cp "${STT_WORKER_BIN}" "${HELPERS_DIR}/inflect-stt-worker"
cp "${LLM_WORKER_BIN}" "${HELPERS_DIR}/inflect-llm-worker"
chmod +x "${HELPERS_DIR}/inflect-stt-worker" "${HELPERS_DIR}/inflect-llm-worker"

echo "==> Built local Swift package at ${PKG_DIR}"
echo "==> Helper binaries ready in ${HELPERS_DIR}:"
echo "    - ${HELPERS_DIR}/inflect-stt-worker"
echo "    - ${HELPERS_DIR}/inflect-llm-worker"
