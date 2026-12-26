#!/usr/bin/env python3
"""Generate docs/PARITY.md from docs/parity.toml and validate cross-platform parity coverage.

Usage:
  python3 scripts/parity.py --generate   # regenerate docs/PARITY.md from docs/parity.toml
  python3 scripts/parity.py --check      # verify coverage, schema, and docs/PARITY.md freshness
"""

from __future__ import annotations

import argparse
import difflib
import pathlib
import re
import sys
import tempfile
import tomllib

REPO_ROOT = pathlib.Path(__file__).resolve().parent.parent
PARITY_TOML = REPO_ROOT / "docs" / "parity.toml"
PARITY_MD = REPO_ROOT / "docs" / "PARITY.md"
SETTINGS_SCHEMA_RS = REPO_ROOT / "crates" / "inflect-core" / "src" / "settings_schema.rs"
MODE_RS = REPO_ROOT / "crates" / "inflect-core" / "src" / "mode.rs"
STYLE_RS = REPO_ROOT / "crates" / "inflect-core" / "src" / "style.rs"

VALID_STATUSES = {
    "done": "done",
    "partial": "partial",
    "not-started": "not started",
    "shared": "shared",
    "not-applicable": "not applicable",
}

BANNER = "<!-- Generated from docs/parity.toml. Do not edit directly; edit docs/parity.toml and run `make parity-gen`. -->"


def parse_described_settings(src: str) -> list[str]:
    start = src.find("pub fn setting_descriptors()")
    if start < 0:
        raise ValueError("could not find `pub fn setting_descriptors()` in settings_schema.rs")
    end = src.find("pub fn setting_descriptor(", start)
    block = src[start:end if end > 0 else len(src)]
    return re.findall(r'SettingDescriptor\s*\{\s*id:\s*"([^"]+)"', block)


def parse_iphone_settings(src: str) -> list[str]:
    """The settings only the iPhone has. `Settings` has no field for them."""
    match = re.search(r"pub const IOS_SETTINGS: &\[IosSetting\] = &\[(.*?)\n\];", src, re.DOTALL)
    if not match:
        raise ValueError("could not find `pub const IOS_SETTINGS` in settings_schema.rs")
    return re.findall(r'id:\s*"([^"]+)"', match.group(1))


def parse_built_in_modes(src: str) -> list[str]:
    match = re.search(r"pub enum ModeKind\s*\{(.*?)\n\}", src, re.DOTALL)
    if not match:
        raise ValueError("could not find `pub enum ModeKind` in mode.rs")
    body = match.group(1)
    # Strip line comments and nested struct-variant braces like `Custom { ... }`.
    cleaned = re.sub(r"//.*", "", body)
    cleaned = re.sub(r"\{[^}]*\}", "", cleaned)
    modes: list[str] = []
    for raw in cleaned.split(","):
        variant = raw.strip()
        if not variant or variant == "Custom":
            continue
        if re.fullmatch(r"[A-Z][A-Za-z0-9]*", variant):
            modes.append(variant.lower())
    return modes


def parse_style_groups(src: str) -> list[str]:
    start = src.find("const BUILT_IN_RULES:")
    if start < 0:
        raise ValueError("could not find `const BUILT_IN_RULES` in style.rs")
    end = src.find("];", start)
    block = src[start:end if end > 0 else len(src)]
    return re.findall(r'BuiltInRule\s*\{\s*id:\s*"([^"]+)"', block)


def format_status_cell(entry: dict) -> str:
    status = entry["status"]
    display = VALID_STATUSES[status]
    note = entry.get("note", "").strip()
    if not note:
        return display
    if note.startswith((",", ".")):
        return f"{display}{note}"
    if note.startswith("(") or note.startswith("under Wine"):
        return f"{display} {note}"
    return f"{display}: {note}"


def platform_label(data: dict, platform_id: str) -> str:
    labels = data.get("platform_labels", {})
    return labels.get(platform_id, platform_id.replace("-", " ").title())


def render_markdown(data: dict) -> str:
    platforms: list[str] = list(data["platforms"])
    sections = data["sections"]
    groups = data["groups"]
    features = data["features"]

    by_group: dict[str, list[dict]] = {g["id"]: [] for g in groups}
    for feat in features:
        by_group.setdefault(feat["group"], []).append(feat)

    lines: list[str] = [
        BANNER,
        "",
        f"# {data['title']}",
        "",
        data["intro"].strip(),
        "",
        "## How to read it",
        "",
        sections["how_to_read"].strip(),
        "",
        "## How to keep it true",
        "",
        sections["how_to_keep_true"].strip(),
    ]

    headers = ["Feature"]
    for p in platforms:
        label = platform_label(data, p)
        headers.append(label)
        headers.append(f"Checked how ({label})")
    header_line = "| " + " | ".join(headers) + " |"
    sep_line = "|" + "|".join(["---"] * len(headers)) + "|"

    for group in groups:
        lines.extend(["", f"## {group['title']}", "", header_line, sep_line])
        for feat in by_group.get(group["id"], []):
            cells = [feat["title"]]
            for p in platforms:
                p_entry = feat[p]
                cells.append(format_status_cell(p_entry))
                cells.append(p_entry.get("checked", "").strip())
            # Match markdown table formatting cleanly (blank cells keep surrounding spaces minimal).
            rendered = "| " + " | ".join(cells) + " |"
            rendered = rendered.replace("|  |", "| |")
            lines.append(rendered)

    lines.append("")
    return "\n".join(lines)


def validate(data: dict, parity_md_path: pathlib.Path, check_freshness: bool) -> tuple[list[str], list[str]]:
    errors: list[str] = []
    platforms: list[str] = list(data.get("platforms", []))
    if not platforms:
        errors.append("parity.toml must declare at least one platform in `platforms`")

    group_ids = {g["id"] for g in data.get("groups", [])}
    seen_ids: set[str] = set()
    covered_settings: set[str] = set()
    covered_modes: set[str] = set()
    covered_style_groups: set[str] = set()

    for feat in data.get("features", []):
        fid = feat.get("id", "<missing>")
        if fid in seen_ids:
            errors.append(f"duplicate feature id in parity.toml: {fid}")
        seen_ids.add(fid)

        if feat.get("group") not in group_ids:
            errors.append(f"feature `{fid}` references unknown group `{feat.get('group')}`")

        for p in platforms:
            if p not in feat:
                errors.append(f"feature `{fid}` is missing status entry for platform `{p}`")
                continue
            p_entry = feat[p]
            status = p_entry.get("status")
            if status not in VALID_STATUSES:
                errors.append(
                    f"feature `{fid}` platform `{p}` has invalid status `{status}` "
                    f"(expected one of {sorted(VALID_STATUSES)})"
                )
            if status == "done" and p in data.get("never_run", []):
                errors.append(f"feature `{fid}` platform `{p}` cannot be `done`: nothing has run there yet")

        covered_settings.update(feat.get("settings", []))
        covered_modes.update(feat.get("modes", []))
        covered_style_groups.update(feat.get("style_groups", []))

    schema = SETTINGS_SCHEMA_RS.read_text(encoding="utf-8")
    expected_settings = set(parse_described_settings(schema) + parse_iphone_settings(schema))
    expected_modes = set(parse_built_in_modes(MODE_RS.read_text(encoding="utf-8")))
    expected_style_groups = set(parse_style_groups(STYLE_RS.read_text(encoding="utf-8")))

    missing_settings = sorted(expected_settings - covered_settings)
    extra_settings = sorted(covered_settings - expected_settings)
    if missing_settings:
        errors.append(f"described settings missing from docs/parity.toml: {missing_settings}")
    if extra_settings:
        errors.append(f"unknown settings referenced in docs/parity.toml: {extra_settings}")

    missing_modes = sorted(expected_modes - covered_modes)
    extra_modes = sorted(covered_modes - expected_modes)
    if missing_modes:
        errors.append(f"built-in modes missing from docs/parity.toml: {missing_modes}")
    if extra_modes:
        errors.append(f"unknown modes referenced in docs/parity.toml: {extra_modes}")

    missing_styles = sorted(expected_style_groups - covered_style_groups)
    extra_styles = sorted(covered_style_groups - expected_style_groups)
    if missing_styles:
        errors.append(f"built-in app style groups missing from docs/parity.toml: {missing_styles}")
    if extra_styles:
        errors.append(f"unknown app style groups referenced in docs/parity.toml: {extra_styles}")

    if check_freshness and not errors:
        generated_md = render_markdown(data)
        with tempfile.TemporaryDirectory(prefix="onset-parity-check-") as tmp:
            tmp_md = pathlib.Path(tmp) / "PARITY.md"
            tmp_md.write_text(generated_md, encoding="utf-8")
            expected = tmp_md.read_text(encoding="utf-8")
            if not parity_md_path.is_file():
                errors.append(f"missing generated file: {parity_md_path}")
            else:
                actual = parity_md_path.read_text(encoding="utf-8")
                if actual != expected:
                    diff = "".join(
                        difflib.unified_diff(
                            actual.splitlines(keepends=True),
                            expected.splitlines(keepends=True),
                            fromfile=str(parity_md_path),
                            tofile="generated/PARITY.md",
                            n=2,
                        )
                    )
                    errors.append(
                        "docs/PARITY.md is stale; run `make parity-gen` (or `python3 scripts/parity.py --generate`):\n"
                        + diff
                    )

    # Gap report (informational, never fails the check): entries done on one platform and not done on another.
    gaps: list[str] = []
    if not errors:
        for p in platforms:
            label = platform_label(data, p)
            p_gaps = []
            for feat in data.get("features", []):
                statuses = {plat: feat[plat]["status"] for plat in platforms}
                if any(s == "done" for plat, s in statuses.items() if plat != p):
                    mine = statuses[p]
                    if mine not in ("done", "shared", "not-applicable"):
                        p_gaps.append(f"  - [{mine}] {feat['id']}: {feat['title']}")
            if p_gaps:
                gaps.append(f"{label} to-do ({len(p_gaps)}):")
                gaps.extend(p_gaps)

    return errors, gaps


def main() -> int:
    parser = argparse.ArgumentParser(description="Generate and check cross-platform feature parity.")
    parser.add_argument("--toml", type=pathlib.Path, default=PARITY_TOML, help="Path to parity.toml")
    parser.add_argument("--out", type=pathlib.Path, default=PARITY_MD, help="Path to PARITY.md")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--generate", action="store_true", help="Write PARITY.md from parity.toml")
    mode.add_argument("--check", action="store_true", help="Validate parity.toml and verify PARITY.md is fresh")
    args = parser.parse_args()

    with args.toml.open("rb") as fh:
        data = tomllib.load(fh)

    if args.generate:
        errors, _ = validate(data, args.out, check_freshness=False)
        if errors:
            for err in errors:
                sys.stderr.write(f"parity error: {err}\n")
            return 1
        args.out.write_text(render_markdown(data), encoding="utf-8")
        print(f"parity: wrote {args.out}")
        return 0

    errors, gaps = validate(data, args.out, check_freshness=True)
    if errors:
        for err in errors:
            sys.stderr.write(f"parity error: {err}\n")
        return 1

    print(
        f"parity: ok ({len(data['features'])} features, {len(data['platforms'])} platforms: "
        + ", ".join(data["platforms"])
        + ")"
    )
    if gaps:
        print("\n".join(gaps))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
