#!/usr/bin/env python3
"""Packs ggml's Metal programs for the model helpers: metal-pack.py GGML OUT, prints the object file.

GGML is vendor/transcribe-cpp-sys/ggml. The object has three parts, which ggml-metal-device.m reads
when it is built with GGML_METAL_PACKED:

  library   the kernels our models use, compiled. macOS would otherwise compile all sources at the
            first start, about 5 s on an M4.
  tensor    the kernels for the matrix units of an M5, which need macOS 26 and its SDK.
  sources   every kernel as text, compressed. A kernel that is not in `library` comes from here,
            compiled on the user's Mac.

So a kernel that LEFT_OUT names by mistake costs time and never a model.
"""
import glob
import lzma
import os
import pathlib
import re
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor

# What no model in crates/inflect-models/data/catalog.json has. Their files hold f32, f16, q8_0, q4_K,
# q5_K and q6_K; q5_0 is in the smaller Qwen2.5, which was in the catalog. Nothing is left out because
# this Mac did not use it: ggml chooses other kernels for other chips, and those all stay.
LEFT_OUT = re.compile("|".join((
    r"flash_attn_ext_.*(q4_0|q4_1|q5_0|q5_1|q8_0)",       # attention over a compressed cache
    r"flash_attn_ext_.*_dk(?!64_dv64|128_dv128|256_dv256)",  # heads of another size than 64, 128 or 256
    r"fwht|lightning_indexer",                            # an operation of no model we know
    r"(?<!prec_)bf16",                                    # weights in that format, not sums in it
    r"mul_m[mv]_id_",                                     # mixtures of experts
    r"_(iq\d|tq\d|q[123]_[0K]|q4_[01]|q5_1|mxfp4|nvfp4)",  # weights that small, or in formats that rare
)))


def flat(name, ggml):
    """One source with what it includes, as ggml's own CMakeLists.txt puts it together."""
    folders = [ggml / "src/ggml-metal/kernels", ggml / "src/ggml-metal", ggml / "src"]
    seen = set()

    def lines(path):
        for line in path.read_text().splitlines():
            if line.strip() == "#pragma once":
                continue
            asked = re.match(r'\s*(?:#\s*include "([^"]+)"|__embed_(ggml-common\.h)__)', line)
            if not asked:
                yield line
                continue
            found = asked[1] or asked[2]
            if found not in seen:
                seen.add(found)
                yield from lines(next(f / found for f in folders if (f / found).is_file()))

    return "\n".join(lines(folders[0] / f"{name}.metal")) + "\n"


def run(*command):
    done = subprocess.run(command, capture_output=True, text=True)
    if done.returncode:
        sys.exit(f"{' '.join(map(str, command))}\n{done.stderr[-2000:]}")
    return done.stdout


def compiled(sources, out, name, *options):
    """The sources as one library, without the kernels that are left out."""
    def one(item):
        kind, text = item
        (out / f"{name}-{kind}.metal").write_text(text)
        run("xcrun", "metal", "-O3", "-DGGML_METAL_HAS_BF16=1", "-DGGML_METAL_EMBED_LIBRARY=1", *options,
            "-c", out / f"{name}-{kind}.metal", "-o", out / f"{name}-{kind}.air")
        return out / f"{name}-{kind}.air"

    with ThreadPoolExecutor(os.cpu_count()) as pool:
        parts = list(pool.map(one, sources.items()))
    kernels = set(re.findall(r"\b(kernel_\w+)$", run("xcrun", "metal-nm", "--defined-only", *parts), re.M))
    kept = {it for it in kernels if not LEFT_OUT.search(it)}
    assert 0 < len(kept) < len(kernels), "metal-nm shows the names of kernels in another way now"
    print(f"{name}: {len(kept)} of {len(kernels)} kernels", file=sys.stderr)
    (out / f"{name}.txt").write_text("\n".join(sorted(kept)))
    system = next(it for it in options if it.startswith("-mmacosx-version-min=")).split("=")[1]
    run("xcrun", "air-lld", "-arch", "air64", "-platform_version", "macos", system, system,
        "-exported_symbols_list", out / f"{name}.txt", *parts, "-o", out / f"{name}.metallib")
    # The linker adds a description for tools, 0.9 MB.
    run("xcrun", "metal-strip", out / f"{name}.metallib", "-o", out / f"{name}.metallib")
    return (out / f"{name}.metallib").read_bytes()


def main():
    ggml, out = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    device = (ggml / "src/ggml-metal/ggml-metal-device.m").read_text()
    # The runtime counts through the sources in this order.
    kinds = re.findall(r"^    X\(\w+,\s*(\w+)\)", device, re.M)
    assert len(kinds) > 30, "ggml-metal-device.m names its libraries in another way now"
    if subprocess.run(["xcrun", "metal", "--version"], capture_output=True).returncode:
        sys.exit("The compiler for Metal is not installed. Get it with: xcodebuild -downloadComponent MetalToolchain")
    sources = {kind: flat(kind, ggml) for kind in kinds}
    whole = {k: v for k, v in sources.items() if not re.match(r"fa_(vec_)?q", k)}
    parts = {"library": compiled(whole, out, "library", "-std=metal3.1", "-mmacosx-version-min=14.0")}
    parts["tensor"] = b""
    if float(".".join(run("xcrun", "--sdk", "macosx", "--show-sdk-version").strip().split(".")[:2])) >= 26:
        parts["tensor"] = compiled({k: sources[k] for k in ("mul_mm_tensor", "fa_tensor")}, out, "tensor",
                                   "-DGGML_METAL_HAS_TENSOR=1", "-mmacosx-version-min=26.0")
    text = b"\0".join(it.encode() for it in sources.values()) + b"\0"
    parts["sources"] = lzma.compress(text, lzma.FORMAT_XZ, check=lzma.CHECK_CRC32, preset=9 | lzma.PRESET_EXTREME)

    lines = [".section __TEXT,__ggml_metal"]
    for name, data in parts.items():
        (out / f"{name}.bin").write_bytes(data)
        lines += [".p2align 4", f".globl _ggml_metal_pack_{name}, _ggml_metal_pack_{name}_end", f"_ggml_metal_pack_{name}:",
                  f'.incbin "{out / name}.bin"', f"_ggml_metal_pack_{name}_end:"]
    lines += [".p2align 3", ".globl _ggml_metal_pack_text_size", "_ggml_metal_pack_text_size:", f".quad {len(text)}", ""]
    (out / "pack.s").write_text("\n".join(lines))
    run("xcrun", "clang", "-c", "-arch", "arm64", out / "pack.s", "-o", out / "pack.o")
    for file in glob.glob(f"{out}/*-*.air") + glob.glob(f"{out}/*-*.metal"):
        os.remove(file)
    print(out / "pack.o")
    print({name: len(data) for name, data in parts.items()}, file=sys.stderr)


main()
