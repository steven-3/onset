#!/usr/bin/env python3
"""Generate Swift, Rust and Blood design token modules from design/tokens.toml.

Usage:
  python3 scripts/generate-tokens.py           # write generated files in place
  python3 scripts/generate-tokens.py --check   # fail if checked-in files are stale
"""

from __future__ import annotations

import argparse
import difflib
import json
import pathlib
import sys
import tempfile
import tomllib

REPO_ROOT = pathlib.Path(__file__).resolve().parent.parent
TOKENS_PATH = REPO_ROOT / "design" / "tokens.toml"
SWIFT_OUT = REPO_ROOT / "apps" / "macos" / "Inflect" / "Tokens.generated.swift"
IOS_OUT = REPO_ROOT / "apps" / "ios" / "Shared" / "Design" / "Tokens.generated.swift"
IOS_ACCENT_OUT = REPO_ROOT / "apps" / "ios" / "App" / "Assets.xcassets" / "AccentColor.colorset" / "Contents.json"
RUST_OUT = REPO_ROOT / "crates" / "inflect-core" / "src" / "tokens_generated.rs"
BLOOD_OUT = REPO_ROOT / "blood" / "core" / "tokens_generated.blood"

BANNER = "Generated from design/tokens.toml. Do not edit; edit design/tokens.toml and run `make tokens`."


def camel(name: str) -> str:
    parts = name.split("_")
    return parts[0] + "".join(p.capitalize() for p in parts[1:])


def shout(name: str) -> str:
    return name.upper()


def fmt_float_swift(value: float | int) -> str:
    f = float(value)
    return str(int(f)) if f.is_integer() else repr(f)


def fmt_float_rust(value: float | int) -> str:
    f = float(value)
    return f"{int(f)}.0" if f.is_integer() else repr(f)


def fmt_seconds_swift(ms: int) -> str:
    val = ms / 1000.0
    return f"{val:g}"


def swift_font_weight(weight: int) -> str:
    mapping = {
        100: ".ultraLight",
        200: ".thin",
        300: ".light",
        400: ".regular",
        500: ".medium",
        600: ".semibold",
        700: ".bold",
        800: ".heavy",
        900: ".black",
    }
    if weight not in mapping:
        raise ValueError(f"unsupported font weight: {weight}")
    return mapping[weight]


def render_swift(data: dict) -> str:
    lines: list[str] = [
        f"// {BANNER}",
        "",
        "import AppKit",
        "import SwiftUI",
        "",
        "enum DesignTokens {",
        "    struct ColorPair {",
        "        let light: Int",
        "        let dark: Int",
        "        var lightAlpha = 1.0",
        "        var darkAlpha = 1.0",
        "    }",
        "",
        "    enum Colors {",
    ]
    for name, pair in data["colors"].items():
        light = int(pair["light"])
        dark = int(pair["dark"])
        lines.append(
            f"        static let {camel(name)} = ColorPair(light: 0x{light:06X}, dark: 0x{dark:06X})"
        )
    lines.extend(["    }", "", "    enum Space {"])
    for name, value in data["space"].items():
        lines.append(f"        static let {camel(name)}: CGFloat = {fmt_float_swift(value)}")

    lines.extend(["    }", "", "    enum Radius {"])
    for name, value in data["radius"].items():
        lines.append(f"        static let {camel(name)}: CGFloat = {fmt_float_swift(value)}")

    lines.extend(["    }", "", "    enum TypeSize {"])
    for name, value in data["type_size"].items():
        lines.append(f"        static let {camel(name)}: CGFloat = {fmt_float_swift(value)}")

    lines.extend(["    }", "", "    enum TypeWeight {"])
    for name, value in data["type_weight"].items():
        w = swift_font_weight(int(value))
        lines.append(f"        static let {camel(name)}: Font.Weight = {w}")
    lines.append("")
    lines.append("        enum AppKit {")
    for name, value in data["type_weight"].items():
        w = swift_font_weight(int(value))
        lines.append(f"            static let {camel(name)}: NSFont.Weight = {w}")
    lines.append("        }")

    lines.extend(["    }", "", "    enum DurationMs {"])
    for name, value in data["duration_ms"].items():
        lines.append(f"        static let {camel(name)}: Int = {int(value)}")
    lines.extend(["    }", "", "    enum DurationSeconds {"])
    for name, value in data["duration_ms"].items():
        lines.append(
            f"        static let {camel(name)}: Double = {fmt_seconds_swift(int(value))}"
        )

    lines.extend(["    }", "", "    enum Motion {"])
    for name, value in data["motion"].items():
        lines.append(f"        static let {camel(name)}: Double = {fmt_float_swift(value)}")

    lines.extend(["    }", "", "    enum Bar {"])
    for name, value in data["bar"].items():
        lines.append(f"        static let {camel(name)}: CGFloat = {fmt_float_swift(value)}")

    lines.extend(["    }", "", "    enum Layout {"])
    for name, value in data["layout"].items():
        lines.append(f"        static let {camel(name)}: CGFloat = {fmt_float_swift(value)}")

    lines.extend(["    }", "", "    enum MacGlass {"])
    for name, value in data["mac_glass"].items():
        if isinstance(value, dict):
            alpha = "".join(
                f", {side}Alpha: {value[side + '_alpha']:g}"
                for side in ("light", "dark")
                if side + "_alpha" in value
            )
            lines.append(
                f"        static let {camel(name)} = ColorPair(light: 0x{value['light']:06X}, dark: 0x{value['dark']:06X}{alpha})"
            )
        else:
            lines.append(f"        static let {camel(name)}: CGFloat = {fmt_float_swift(value)}")

    lines.extend(["    }", "}", ""])
    return "\n".join(lines)


def render_ios(data: dict) -> str:
    """The tokens of the iPhone app: the shared palette and spacing, and its own sizes."""

    def alpha(value: float) -> str:
        return f"{float(value):g}"

    def numbers(name: str, table: dict, swift_type: str) -> list[str]:
        lines = [f"    enum {name} {{"]
        lines += [f"        static let {camel(k)}: {swift_type} = {fmt_float_swift(v)}" for k, v in table.items()]
        return [*lines, "    }", ""]

    lines = [
        f"// {BANNER}",
        "",
        "import CoreGraphics",
        "",
        "/// Not the main actor’s: SwiftUI also draws on a thread of its own.",
        "nonisolated enum Tokens {",
        "    struct ColorPair: Sendable {",
        "        let light: Int",
        "        let dark: Int",
        "        var lightAlpha = 1.0",
        "        var darkAlpha = 1.0",
        "    }",
        "",
        "    enum Colors {",
    ]
    for name, pair in data["colors"].items():
        if name in ("close", "minimize", "zoom"):
            continue  # Desktop window buttons.
        lines.append(
            f"        static let {camel(name)} = ColorPair(light: 0x{pair['light']:06X}, dark: 0x{pair['dark']:06X})"
        )
    for name, pair in data["ios_colors"].items():
        extra = "".join(
            f", {side}Alpha: {alpha(pair[f'{side}_alpha'])}"
            for side in ("light", "dark")
            if f"{side}_alpha" in pair
        )
        lines.append(
            f"        static let {camel(name)} = ColorPair(light: 0x{pair['light']:06X}, dark: 0x{pair['dark']:06X}{extra})"
        )
    lines += ["    }", ""]
    lines += numbers("Space", data["space"], "CGFloat")
    lines += numbers("Radius", data["radius"], "CGFloat")
    lines += numbers("Wave", {k: v for k, v in data["bar"].items() if k.startswith("waveform_")}, "CGFloat")
    lines += numbers("Size", data["ios"], "CGFloat")
    shared = {name: data["duration_ms"][name] for name in ("change", "pointer", "processing_delay", "confirmation")}
    seconds = {name: ms / 1000 for name, ms in (shared | data["ios_duration_ms"]).items()}
    lines += numbers("Seconds", seconds, "Double")
    lines += numbers("Motion", data["motion"], "Double")
    return "\n".join([*lines[:-1], "}", ""])


def render_ios_accent(data: dict) -> str:
    """`accent` as the accent colour of the iPhone app, for what iOS draws by itself."""

    def entry(hex_value: int, appearances: list[dict]) -> dict:
        parts = zip(("red", "green", "blue"), hex_value.to_bytes(3, "big"))
        components = {name: f"0x{part:02X}" for name, part in parts} | {"alpha": "1.000"}
        return {
            **({"appearances": appearances} if appearances else {}),
            "color": {"color-space": "srgb", "components": components},
            "idiom": "universal",
        }

    accent = data["colors"]["accent"]
    dark = [{"appearance": "luminosity", "value": "dark"}]
    content = {
        "colors": [entry(accent["light"], []), entry(accent["dark"], dark)],
        "info": {"author": "xcode", "version": 1},
    }
    return json.dumps(content, indent=2) + "\n"


def render_rust(data: dict) -> str:
    lines: list[str] = [
        f"// {BANNER}",
        "",
        "use super::ColorPair;",
        "",
        "pub mod colors {",
        "    use super::ColorPair;",
        "",
    ]
    for name, pair in data["colors"].items():
        light = int(pair["light"])
        dark = int(pair["dark"])
        lines.append(
            f"    pub const {shout(name)}: ColorPair = ColorPair::new(0x{light:06X}, 0x{dark:06X});"
        )
    lines.extend(["}", "", "pub mod space {"])
    for name, value in data["space"].items():
        lines.append(f"    pub const {shout(name)}: f32 = {fmt_float_rust(value)};")

    lines.extend(["}", "", "pub mod radius {"])
    for name, value in data["radius"].items():
        lines.append(f"    pub const {shout(name)}: f32 = {fmt_float_rust(value)};")

    lines.extend(["}", "", "pub mod type_size {"])
    for name, value in data["type_size"].items():
        lines.append(f"    pub const {shout(name)}: f32 = {fmt_float_rust(value)};")

    lines.extend(["}", "", "pub mod type_weight {"])
    for name, value in data["type_weight"].items():
        lines.append(f"    pub const {shout(name)}: u16 = {int(value)};")

    lines.extend(["}", "", "pub mod duration_ms {"])
    for name, value in data["duration_ms"].items():
        lines.append(f"    pub const {shout(name)}: u64 = {int(value)};")

    lines.extend(["}", "", "pub mod motion {"])
    for name, value in data["motion"].items():
        lines.append(f"    pub const {shout(name)}: f64 = {fmt_float_rust(value)};")

    lines.extend(["}", "", "pub mod bar {"])
    for name, value in data["bar"].items():
        lines.append(f"    pub const {shout(name)}: f32 = {fmt_float_rust(value)};")

    lines.extend(["}", "", "pub mod layout {"])
    for name, value in data["layout"].items():
        lines.append(f"    pub const {shout(name)}: f32 = {fmt_float_rust(value)};")

    lines.extend(["}", ""])
    return "\n".join(lines)


def render_blood(data: dict) -> str:
    lines = [f"// {BANNER}", "", "namespace onset.core.tokens.colors", ""]
    for name, pair in data["colors"].items():
        light, dark = int(pair["light"]), int(pair["dark"])
        lines.append(
            f"pub const {shout(name)}: onset.core.tokens.ColorPair = "
            f"onset.core.tokens.ColorPair {{ light: 0x{light:06x}, dark: 0x{dark:06x} }}"
        )
    kinds = {"type_weight": "u16", "duration_ms": "u64", "motion": "f64"}
    for table in ["space", "radius", "type_size", "type_weight", "duration_ms", "motion", "bar", "layout"]:
        kind = kinds.get(table, "f32")
        lines.extend(["", f"namespace onset.core.tokens.{table}", ""])
        for name, value in data[table].items():
            number = str(int(value)) if kind.startswith("u") else fmt_float_rust(value)
            lines.append(f"pub const {shout(name)}: {kind} = {number}")
    lines.append("")
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description="Generate or verify design token files.")
    parser.add_argument(
        "--check",
        action="store_true",
        help="Generate into a temporary directory and fail if checked-in files differ.",
    )
    args = parser.parse_args()

    with TOKENS_PATH.open("rb") as fh:
        data = tomllib.load(fh)

    swift_content = render_swift(data)
    rust_content = render_rust(data)
    outputs = [
        (IOS_OUT, render_ios(data), "Tokens.ios.generated.swift"),
        (IOS_ACCENT_OUT, render_ios_accent(data), "AccentColor.json"),
        (SWIFT_OUT, swift_content, "Tokens.generated.swift"),
        (RUST_OUT, rust_content, "tokens_generated.rs"),
        (BLOOD_OUT, render_blood(data), "tokens_generated.blood"),
    ]

    if args.check:
        stale = []
        with tempfile.TemporaryDirectory(prefix="onset-tokens-check-") as tmp:
            tmp_dir = pathlib.Path(tmp)
            for target, content, tmp_name in outputs:
                generated = tmp_dir / tmp_name
                generated.write_text(content, encoding="utf-8")
                expected = generated.read_text(encoding="utf-8")
                if not target.is_file():
                    stale.append((target, f"missing generated file: {target.relative_to(REPO_ROOT)}"))
                    continue
                actual = target.read_text(encoding="utf-8")
                if actual != expected:
                    diff = "".join(
                        difflib.unified_diff(
                            actual.splitlines(keepends=True),
                            expected.splitlines(keepends=True),
                            fromfile=str(target.relative_to(REPO_ROOT)),
                            tofile=f"generated/{tmp_name}",
                            n=2,
                        )
                    )
                    stale.append((target, diff))
        if stale:
            sys.stderr.write(
                "design tokens are stale; run `python3 scripts/generate-tokens.py` (or `make tokens`):\n"
            )
            for target, diff in stale:
                sys.stderr.write(f"\n--- {target.relative_to(REPO_ROOT)} ---\n{diff}\n")
            return 1
        print("tokens: up to date")
        return 0

    for target, content, _ in outputs:
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(content, encoding="utf-8")
    print("tokens: wrote " + ", ".join(str(target.relative_to(REPO_ROOT)) for target, _, _ in outputs))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
