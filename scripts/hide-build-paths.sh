# shellcheck shell=bash
# Keeps the builder's home folder out of the programs we ship. Rust panic messages and C/C++
# asserts embed absolute source paths, so a build made on someone's own machine would otherwise
# publish their account name. Sourced by the Mac and Windows release builds.
# shellcheck disable=SC2034 # read by the scripts that source this
hide_paths_rust="--remap-path-prefix=$HOME=/build"
hide_paths_c="-ffile-prefix-map=$HOME=/build"
# The cc and cmake crates read these for every language the model runtimes use.
for hide_paths_var in CFLAGS CXXFLAGS OBJCFLAGS OBJCXXFLAGS; do
    if [[ " ${!hide_paths_var:-} " != *" $hide_paths_c "* ]]; then
        export "$hide_paths_var=${!hide_paths_var:+${!hide_paths_var} }$hide_paths_c"
    fi
done
