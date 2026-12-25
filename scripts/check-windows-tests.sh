#!/usr/bin/env bash
# Builds every test executable in the workspace (and the helper binaries they spawn) for
# x86_64-pc-windows-gnu without running them, and writes their repo-relative paths one per line
# to target/windows-tests/manifest.txt.
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

gnu=x86_64-pc-windows-gnu

if ! command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1; then
    echo "check-windows-tests: x86_64-w64-mingw32-gcc not found. Install it with: brew install mingw-w64" >&2
    exit 1
fi
if ! rustup target list --installed | grep -qx "$gnu"; then
    rustup target add "$gnu"
fi

out_dir="target/windows-tests"
manifest="$out_dir/manifest.txt"
mkdir -p "$out_dir"

build_json="$(mktemp "$out_dir/cargo-build.XXXXXX.jsonl")"
worker_json="$(mktemp "$out_dir/cargo-worker.XXXXXX.jsonl")"
trap 'rm -f "$build_json" "$worker_json"' EXIT

# Each of the 65 test programs carries its own debug info, over 10 GB in all. Nobody debugs them here.
export CARGO_PROFILE_DEV_DEBUG=0
cargo test --workspace --no-run --target "$gnu" --message-format=json-render-diagnostics > "$build_json"

# worker_cancel.rs starts the real rewrite helper, so it needs llama.cpp. It is built in release,
# since a debug llama.cpp is too slow under emulation, with the cross build's toolchain settings,
# in its own target folder so neither the cross build nor the debug test build has to rebuild.
# llama-cpp-sys-2 names advapi32 only for MSVC; the cross build adds it the same way.
(
    # shellcheck source=windows-gnu-env.sh
    source scripts/windows-gnu-env.sh
    env -u RUSTFLAGS -u CARGO_ENCODED_RUSTFLAGS \
        CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="-C link-arg=-ladvapi32" \
        cargo test --release --no-run --target "$gnu" --target-dir target/windows-worker-tests \
        -p inflect-llm --features local-llama-worker --test worker_cancel \
        --message-format=json-render-diagnostics
) > "$worker_json"

python3 - "$REPO_ROOT" "$manifest" "$build_json" "$worker_json" <<'PY'
import json
import os
import sys

repo_root = os.path.realpath(sys.argv[1])
manifest_path = sys.argv[2]
json_paths = sys.argv[3:]
worker_json_path = json_paths[-1]

required_helpers = {
    ("bin", "inflect"),
    ("example", "fake_stt_worker"),
    ("example", "fake_stt_bench_worker"),
    ("example", "fake_llm_worker"),
}

test_exes = set()
test_pkg_dirs = {}
helper_exes = {}

def to_rel(path: str) -> str:
    real = os.path.realpath(path)
    if real.startswith(repo_root + os.sep):
        return os.path.relpath(real, repo_root)
    return path

def json_lines():
    for path in json_paths:
        with open(path, "r", encoding="utf-8") as fh:
            for line in fh:
                yield path, line

for json_path, line in json_lines():
    line = line.strip()
    if not line or not line.startswith("{"):
        continue
    msg = json.loads(line)
    if msg.get("reason") != "compiler-artifact":
        continue
    exe = msg.get("executable")
    if not exe:
        continue
    profile = msg.get("profile") or {}
    target = msg.get("target") or {}
    kinds = set(target.get("kind") or [])
    name = target.get("name") or ""

    if profile.get("test"):
        # The workspace build of worker_cancel lacks the real helper and has no tests. The
        # release build from the worker step is the one to run.
        if name == "worker_cancel" and json_path != worker_json_path:
            continue
        # A test of AppKit is an empty program here.
        if name.startswith("macos_"):
            continue
        test_exes.add(to_rel(exe))
        # cargo runs a test with its package folder as the working directory.
        pkg_manifest = msg.get("manifest_path") or ""
        test_pkg_dirs[to_rel(exe)] = to_rel(os.path.dirname(pkg_manifest)) if pkg_manifest else "."
    else:
        for kind, helper_name in required_helpers:
            if kind in kinds and name == helper_name:
                helper_exes[(kind, helper_name)] = to_rel(exe)

missing_helpers = sorted(required_helpers - set(helper_exes.keys()))
if missing_helpers:
    sys.stderr.write(f"check-windows-tests: missing required helper executables: {missing_helpers}\n")
    sys.exit(1)

if not test_exes:
    sys.stderr.write("check-windows-tests: cargo produced zero test executables\n")
    sys.exit(1)

ordered = sorted(test_exes) + sorted(helper_exes.values())

for rel in ordered:
    full = os.path.join(repo_root, rel) if not os.path.isabs(rel) else rel
    if not os.path.isfile(full) or os.path.getsize(full) == 0:
        sys.stderr.write(f"check-windows-tests: missing or empty executable: {rel}\n")
        sys.exit(1)
    if not rel.endswith(".exe"):
        sys.stderr.write(f"check-windows-tests: expected .exe output, got: {rel}\n")
        sys.exit(1)
    with open(full, "rb") as bin_fh:
        if bin_fh.read(2) != b"MZ":
            sys.stderr.write(f"check-windows-tests: not a valid Windows PE binary: {rel}\n")
            sys.exit(1)

with open(manifest_path, "w", encoding="utf-8") as out_fh:
    for rel in ordered:
        out_fh.write(rel + "\n")

# Test executables with the folder each must run from, tab separated.
with open(os.path.join(os.path.dirname(manifest_path), "tests.tsv"), "w", encoding="utf-8") as out_fh:
    for rel in sorted(test_exes):
        out_fh.write(f"{rel}\t{test_pkg_dirs.get(rel, '.')}\n")

print(
    f"check-windows-tests: linked {len(test_exes)} test executables and "
    f"{len(helper_exes)} helper executables -> {manifest_path}"
)
PY
