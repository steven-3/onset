# Toolchain settings for building the model runtimes for x86_64-pc-windows-gnu with mingw-w64.
# Sourced by build-windows-cross.sh and check-windows-tests.sh so both build them the same way.
# Needs x86_64-w64-mingw32-gcc on PATH.

# llama-cpp-sys-2 invokes bindgen via libclang targeting x86_64-pc-windows-gnu, which needs the
# mingw-w64 headers to resolve standard C includes such as <stdio.h>.
mingw_sysroot="$(x86_64-w64-mingw32-gcc -print-sysroot)"
if [ -n "$mingw_sysroot" ] && [ -d "$mingw_sysroot/x86_64-w64-mingw32/include" ]; then
    bindgen_extra="--sysroot=$mingw_sysroot -isystem $mingw_sysroot/x86_64-w64-mingw32/include"
elif [ -d "/usr/x86_64-w64-mingw32/include" ]; then
    bindgen_extra="-isystem /usr/x86_64-w64-mingw32/include"
else
    echo "windows-gnu-env: could not locate x86_64-w64-mingw32 include headers" >&2
    return 1
fi
export BINDGEN_EXTRA_CLANG_ARGS_x86_64_pc_windows_gnu="${BINDGEN_EXTRA_CLANG_ARGS_x86_64_pc_windows_gnu:+$BINDGEN_EXTRA_CLANG_ARGS_x86_64_pc_windows_gnu }$bindgen_extra"

# ggml's CMakeLists clears CMAKE_STATIC_LIBRARY_PREFIX on WIN32, producing ggml*.a without the
# `lib` prefix. Both rustc (for transcribe-cpp-sys) and llama-cpp-sys-2's `lib*.a` glob expect
# `libggml*.a`. Setting the per-language prefix overrides CMake's generic prefix without patching
# vendored registry sources.
#
# Cross-compiling disables GGML_NATIVE and all x86 SIMD tiers by default (plain SSE2). Enable an
# AVX2 + FMA + F16C floor (plus its SSE4.2 and AVX subsets) while keeping higher ISA tiers and
# OpenMP explicitly off.
cmake_prefix_and_isa_flags=(
    -DCMAKE_STATIC_LIBRARY_PREFIX_C=lib
    -DCMAKE_STATIC_LIBRARY_PREFIX_CXX=lib
    -DGGML_NATIVE=OFF
    -DGGML_SSE42=ON
    -DGGML_AVX=ON
    -DGGML_AVX2=ON
    -DGGML_FMA=ON
    -DGGML_F16C=ON
    -DGGML_BMI2=OFF
    -DGGML_AVX_VNNI=OFF
    -DGGML_AVX512=OFF
    -DGGML_AVX512_VBMI=OFF
    -DGGML_AVX512_VNNI=OFF
    -DGGML_AVX512_BF16=OFF
    -DGGML_OPENMP=OFF
)

export TRANSCRIBE_CMAKE_ARGS="${cmake_prefix_and_isa_flags[*]}"

# llama-cpp-sys-2 forwards CMAKE_* and GGML_* environment variables as CMake cache defines, and
# its cc wrapper honors CXXSTDLIB_STATIC_<target> to link libstdc++.a statically.
export CMAKE_STATIC_LIBRARY_PREFIX_C=lib
export CMAKE_STATIC_LIBRARY_PREFIX_CXX=lib
export GGML_NATIVE=OFF
export GGML_SSE42=ON
export GGML_AVX=ON
export GGML_AVX2=ON
export GGML_FMA=ON
export GGML_F16C=ON
export GGML_BMI2=OFF
export GGML_AVX_VNNI=OFF
export GGML_AVX512=OFF
export GGML_AVX512_VBMI=OFF
export GGML_AVX512_VNNI=OFF
export GGML_AVX512_BF16=OFF
export GGML_OPENMP=OFF
export CXXSTDLIB_STATIC_x86_64_pc_windows_gnu=1
