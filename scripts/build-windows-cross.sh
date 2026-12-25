#!/usr/bin/env bash
# Cross-compiles a self-contained folder of 64-bit Windows executables from a Mac or Linux host:
# the resident tray app (`Onset.exe`), the CLI (`inflect.exe`), both CPU-only model helpers
# (`inflect-stt-worker.exe` and `inflect-llm-worker.exe`), and the three platform probes
# (`hotkey-watch.exe`, `paste-check.exe`, `permissions.exe`).
#
# These executables use the GNU (mingw-w64) toolchain so they can be built without Windows or the
# Microsoft SDK. The build that ships will use MSVC on a real Windows machine.
#
# Both model runtimes are built CPU-only (no GPU features, no OpenMP) with an explicit x86-64
# AVX2 + FMA + F16C instruction-set floor, and linked statically against the C++/GCC/pthreads
# runtimes so only standard Windows 10/11 system DLLs are imported.
#
# Prerequisites on macOS: `brew install mingw-w64 cmake` (plus rustup).
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"
repo_root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$repo_root"

gnu="x86_64-pc-windows-gnu"
target_dir="${CARGO_TARGET_DIR:-$repo_root/target}"
release_dir="$target_dir/$gnu/release"
# The speech helper needs a linker flag that the rewrite helper cannot have. In one folder, cargo
# would build the crates they share again for each of them, on every run.
stt_target_dir="$target_dir/windows-cross-stt"
stt_release_dir="$stt_target_dir/$gnu/release"
bundle_dir="$target_dir/windows-cross/Onset"

require_tool() {
    local tool="$1"
    local hint="$2"
    if ! command -v "$tool" >/dev/null 2>&1; then
        echo "build-windows-cross: $tool not found. $hint" >&2
        exit 1
    fi
}

require_tool "x86_64-w64-mingw32-gcc" "Install it with: brew install mingw-w64"
require_tool "x86_64-w64-mingw32-objdump" "Install it with: brew install mingw-w64"
require_tool "cmake" "Install it with: brew install cmake"
require_tool "cargo" "Install Rust with rustup."
require_tool "rustup" "Install Rust with rustup."

if ! rustup target list --installed | grep -qx "$gnu"; then
    rustup target add "$gnu"
fi

# shellcheck source=windows-gnu-env.sh
source "$repo_root/scripts/windows-gnu-env.sh"
# shellcheck source=hide-build-paths.sh
source "$repo_root/scripts/hide-build-paths.sh"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="$hide_paths_rust"

cmake_cache_matches() {
    local cache="$1"
    local expected=(
        '^CMAKE_STATIC_LIBRARY_PREFIX_C:[^=]*=lib$'
        '^CMAKE_STATIC_LIBRARY_PREFIX_CXX:[^=]*=lib$'
        '^GGML_NATIVE:BOOL=OFF$'
        '^GGML_SSE42:BOOL=ON$'
        '^GGML_AVX:BOOL=ON$'
        '^GGML_AVX2:BOOL=ON$'
        '^GGML_FMA:BOOL=ON$'
        '^GGML_F16C:BOOL=ON$'
        '^GGML_BMI2:BOOL=OFF$'
        '^GGML_AVX_VNNI:BOOL=OFF$'
        '^GGML_AVX512:BOOL=OFF$'
        '^GGML_OPENMP:BOOL=OFF$'
    )
    local pattern
    for pattern in "${expected[@]}"; do
        if ! grep -Eq "$pattern" "$cache"; then
            return 1
        fi
    done
    return 0
}

# llama-cpp-sys-2 sets always_configure(false), so a stale CMakeCache.txt from an earlier build
# without these flags would silently keep plain SSE2 or unprefixed ggml*.a archives. Clear only
# build directories whose cache disagrees with our settings so repeat runs stay incremental.
clear_mismatched_cmake_builds() {
    local crate_prefix="$1" release_dir="$2"
    local dir cache
    shopt -s nullglob
    for dir in "$release_dir/build/${crate_prefix}"-*; do
        [ -d "$dir" ] || continue
        cache="$dir/out/build/CMakeCache.txt"
        if [ -f "$cache" ]; then
            if ! cmake_cache_matches "$cache" || [ ! -f "$dir/out/lib/libggml.a" ]; then
                echo "==> Clearing stale CMake build dir: $dir"
                rm -rf "$dir"
            fi
        fi
    done
    shopt -u nullglob
}

verify_cmake_caches() {
    local crate_prefix="$1" release_dir="$2"
    local found=0
    local dir cache
    shopt -s nullglob
    for dir in "$release_dir/build/${crate_prefix}"-*; do
        cache="$dir/out/build/CMakeCache.txt"
        if [ -f "$cache" ]; then
            found=1
            if ! cmake_cache_matches "$cache"; then
                echo "build-windows-cross: $cache does not match required AVX2/FMA/F16C CPU-only flags" >&2
                exit 1
            fi
        fi
    done
    shopt -u nullglob
    if [ "$found" -eq 0 ]; then
        echo "build-windows-cross: no CMakeCache.txt found for $crate_prefix under $release_dir/build" >&2
        exit 1
    fi
}

clear_mismatched_cmake_builds "transcribe-cpp-sys" "$stt_release_dir"
clear_mismatched_cmake_builds "llama-cpp-sys-2" "$release_dir"

# Clear RUSTFLAGS / CARGO_ENCODED_RUSTFLAGS so host-side flags cannot override target settings.
echo "==> Building Onset.exe for $gnu (release)"
env -u RUSTFLAGS -u CARGO_ENCODED_RUSTFLAGS \
    cargo build --release --target "$gnu" -p inflect-windows --bin Onset

echo "==> Building inflect.exe for $gnu (release)"
env -u RUSTFLAGS -u CARGO_ENCODED_RUSTFLAGS \
    cargo build --release --target "$gnu" -p inflect-cli --bin inflect

echo "==> Building inflect-platform probes for $gnu (release)"
env -u RUSTFLAGS -u CARGO_ENCODED_RUSTFLAGS \
    cargo build --release --target "$gnu" -p inflect-platform --examples

# transcribe-cpp-sys's static link manifest assumes MSVC on WIN32 and omits libstdc++.
# Passing static:-bundle=stdc++ via target RUSTFLAGS places libstdc++.a right after
# libtranscribe_cpp_sys.rlib and before Rust's static pthread/libgcc_eh runtime tail.
echo "==> Building inflect-stt-worker.exe for $gnu (release, CPU AVX2+FMA+F16C)"
env -u RUSTFLAGS -u CARGO_ENCODED_RUSTFLAGS \
    CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="$hide_paths_rust -l static:-bundle=stdc++" \
    cargo build --release --target "$gnu" --target-dir "$stt_target_dir" \
    -p inflect-stt --features native --bin inflect-stt-worker

# llama-cpp-sys-2 only emits advapi32 on MSVC, even though ggml-cpu calls RegOpenKeyExA/
# RegQueryValueExA/RegCloseKey on all Windows targets.
echo "==> Building inflect-llm-worker.exe for $gnu (release, CPU AVX2+FMA+F16C)"
env -u RUSTFLAGS -u CARGO_ENCODED_RUSTFLAGS \
    cargo rustc --release --target "$gnu" \
    -p inflect-llm --features local-llama-worker --bin inflect-llm-worker -- \
    -C link-arg=-ladvapi32

verify_cmake_caches "transcribe-cpp-sys" "$stt_release_dir"
verify_cmake_caches "llama-cpp-sys-2" "$release_dir"

echo "==> Staging Windows bundle into $bundle_dir"
rm -rf "$bundle_dir"
mkdir -p "$bundle_dir"

binaries=(
    "$release_dir/Onset.exe"
    "$release_dir/inflect.exe"
    "$stt_release_dir/inflect-stt-worker.exe"
    "$release_dir/inflect-llm-worker.exe"
    "$release_dir/examples/hotkey-watch.exe"
    "$release_dir/examples/paste-check.exe"
    "$release_dir/examples/permissions.exe"
)

for src in "${binaries[@]}"; do
    if [ ! -f "$src" ]; then
        echo "build-windows-cross: expected binary missing: $src" >&2
        exit 1
    fi
    cp "$src" "$bundle_dir/$(basename "$src")"
done

# Allowlist of inbox Windows 10 and 11 system DLLs (lowercased; PE import names are case-insensitive).
# Excludes all MinGW/GCC runtime DLLs (libstdc++-6.dll, libgcc_s_seh-1.dll, libwinpthread-1.dll,
# libgomp-1.dll), MSVC redistributables (vcruntime140.dll, msvcp140.dll), and GPU/ggml DLLs.
# netapi32.dll is for the name on an account of this PC, asked of this PC alone on a thread of its own.
is_allowed_windows_system_dll() {
    case "$1" in
        advapi32.dll|\
        bcrypt.dll|\
        bcryptprimitives.dll|\
        combase.dll|\
        crypt32.dll|\
        d2d1.dll|\
        dbghelp.dll|\
        dwmapi.dll|\
        dwrite.dll|\
        gdi32.dll|\
        imm32.dll|\
        kernel32.dll|\
        mmdevapi.dll|\
        msvcrt.dll|\
        netapi32.dll|\
        ntdll.dll|\
        ole32.dll|\
        oleaut32.dll|\
        powrprof.dll|\
        propsys.dll|\
        psapi.dll|\
        secur32.dll|\
        shell32.dll|\
        shlwapi.dll|\
        ucrtbase.dll|\
        uiautomationcore.dll|\
        user32.dll|\
        userenv.dll|\
        uxtheme.dll|\
        version.dll|\
        winmm.dll|\
        ws2_32.dll|\
        wtsapi32.dll|\
        api-ms-win-core-synch-l1-2-0.dll|\
        api-ms-win-core-winrt-error-l1-1-0.dll|\
        api-ms-win-crt-conio-l1-1-0.dll|\
        api-ms-win-crt-convert-l1-1-0.dll|\
        api-ms-win-crt-environment-l1-1-0.dll|\
        api-ms-win-crt-filesystem-l1-1-0.dll|\
        api-ms-win-crt-heap-l1-1-0.dll|\
        api-ms-win-crt-locale-l1-1-0.dll|\
        api-ms-win-crt-math-l1-1-0.dll|\
        api-ms-win-crt-multibyte-l1-1-0.dll|\
        api-ms-win-crt-private-l1-1-0.dll|\
        api-ms-win-crt-process-l1-1-0.dll|\
        api-ms-win-crt-runtime-l1-1-0.dll|\
        api-ms-win-crt-stdio-l1-1-0.dll|\
        api-ms-win-crt-string-l1-1-0.dll|\
        api-ms-win-crt-time-l1-1-0.dll|\
        api-ms-win-crt-utility-l1-1-0.dll)
            return 0
            ;;
        *)
            return 1
            ;;
    esac
}

verify_pe64_and_imports() {
    local exe="$1"
    local dump
    dump="$(x86_64-w64-mingw32-objdump -p "$exe")"

    if ! grep -q "file format pei-x86-64" <<<"$dump"; then
        echo "build-windows-cross: $exe is not a 64-bit x86-64 PE file" >&2
        exit 1
    fi
    if ! grep -Eq "Magic[[:space:]]+020b[[:space:]]+\(PE32\+\)" <<<"$dump"; then
        echo "build-windows-cross: $exe is not PE32+" >&2
        exit 1
    fi
    if ! grep -Eq "^[[:space:]]+executable$" <<<"$dump" || grep -Eq "^[[:space:]]+DLL$" <<<"$dump"; then
        echo "build-windows-cross: $exe is not a Windows executable image" >&2
        exit 1
    fi

    local dlls
    dlls="$(awk '/^[[:space:]]*DLL Name:/ { print tolower($3) }' <<<"$dump" | sort -u)"
    if [ -z "$dlls" ]; then
        echo "build-windows-cross: no DLL imports found in $exe" >&2
        exit 1
    fi

    local bad=0
    local dll
    while IFS= read -r dll; do
        [ -n "$dll" ] || continue
        if ! is_allowed_windows_system_dll "$dll"; then
            echo "build-windows-cross: disallowed DLL import in $(basename "$exe"): $dll" >&2
            bad=1
        fi
    done <<<"$dlls"
    if [ "$bad" -ne 0 ]; then
        exit 1
    fi
}

echo "==> Verifying 64-bit Windows executables and DLL import tables"
verified_count=0
for exe in "$bundle_dir"/*; do
    verify_pe64_and_imports "$exe"
    verified_count=$((verified_count + 1))
done
if [ "$verified_count" -ne "${#binaries[@]}" ]; then
    echo "build-windows-cross: expected ${#binaries[@]} binaries in $bundle_dir, found $verified_count" >&2
    exit 1
fi

echo ""
echo "Windows cross-build bundle ready: $bundle_dir"
for src in "${binaries[@]}"; do
    name="$(basename "$src")"
    path="$bundle_dir/$name"
    bytes="$(wc -c < "$path" | tr -d ' ')"
    mib="$(awk -v b="$bytes" 'BEGIN { printf "%.2f MiB", b / 1048576 }')"
    printf "  %-24s %10s (%s bytes)\n" "$name" "$mib" "$bytes"
done
