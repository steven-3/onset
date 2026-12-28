# transcribe.cpp and llama.cpp on one ggml, as static libraries for the model helpers. The ggml is
# the one that transcribe.cpp brings. llama.cpp leaves its own out when a project around it has one.
# scripts/build-runtimes.sh names the two source folders. Neither is changed here.
cmake_minimum_required(VERSION 3.21)
project(onset_runtimes C CXX)

set(BUILD_SHARED_LIBS OFF CACHE BOOL "" FORCE)
foreach(off TRANSCRIBE_BUILD_TESTS TRANSCRIBE_BUILD_EXAMPLES TRANSCRIBE_BUILD_TOOLS
        TRANSCRIBE_BUILD_SHARED TRANSCRIBE_USE_OPENMP TRANSCRIBE_USE_SYSTEM_BLAS
        LLAMA_BUILD_TESTS LLAMA_BUILD_EXAMPLES LLAMA_BUILD_SERVER LLAMA_BUILD_TOOLS LLAMA_BUILD_APP
        LLAMA_BUILD_COMMON GGML_NATIVE)
    set(${off} OFF CACHE BOOL "" FORCE)
endforeach()
set(TRANSCRIBE_METAL ON CACHE BOOL "" FORCE)
set(GGML_METAL_EMBED_LIBRARY ON CACHE BOOL "" FORCE)

add_subdirectory("${TRANSCRIBE_SOURCE}" transcribe EXCLUDE_FROM_ALL)
# It looks for its headers in the folder of the outermost project, which is this one.
target_include_directories(transcribe PUBLIC "${TRANSCRIBE_SOURCE}/include")
add_subdirectory("${LLAMA_SOURCE}" llama EXCLUDE_FROM_ALL)
add_custom_target(runtimes ALL DEPENDS transcribe llama)

# The Metal programs come compiled, from scripts/metal-pack.py, and not as text that every Mac compiles.
target_compile_definitions(ggml-metal PRIVATE GGML_METAL_PACKED=1)
# These two build graphs and leave the counting to ggml, so small costs no time (docs/BLOOD.md). ggml stays
# at -O3.
target_compile_options(transcribe PRIVATE -Os)
target_compile_options(llama PRIVATE -Os)
