#!/usr/bin/env python3
"""Regenerate the Dock icon, status templates and app mark from the two Paper SVGs.

Requires librsvg (brew install librsvg) and macOS iconutil only at design time.
"""
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
from pathlib import Path

resources = Path(__file__).resolve().parent.parent / "Resources"
art = Path(__file__).resolve().parent


def shape(source):
    master = ET.parse(source).getroot()
    assert master.get("viewBox") == "0 0 32 32"
    return master.find("{*}path").attrib["d"]


path = shape(sys.argv[1] if len(sys.argv) > 1 else art / "pitch.svg")
small = shape(sys.argv[2] if len(sys.argv) > 2 else art / "pitch-16.svg")


def render(content, grid, size, output, extra=0):
    width = size * (grid + extra) // grid
    svg = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {grid + extra} {grid}">{content}</svg>'
    subprocess.run(["rsvg-convert", "-w", str(width), "-h", str(size), "-o", output],
                   check=True, input=svg.encode())


plate = f"""
<defs>
  <linearGradient id="face" x2="20%" y2="100%">
    <stop stop-color="#25282D"/><stop offset=".48" stop-color="#111215"/><stop offset="1" stop-color="#060709"/>
  </linearGradient>
  <linearGradient id="rim" x2="0%" y2="100%">
    <stop stop-color="#74777D"/><stop offset=".3" stop-color="#34373C"/><stop offset="1" stop-color="#101113"/>
  </linearGradient>
</defs>
<path d="M256 47C333 47 371 47 402 62C422 72 440 90 450 110C465 141 465 179 465 256C465 333 465 371 450 402C440 422 422 440 402 450C371 465 333 465 256 465C179 465 141 465 110 450C90 440 72 422 62 402C47 371 47 333 47 256C47 179 47 141 62 110C72 90 90 72 110 62C141 47 179 47 256 47Z"
 fill="url(#face)" stroke="url(#rim)" stroke-width="3"/>
<path d="{path}" fill="#FAFAFA" transform="translate(120 122) scale(8.625)"/>
"""
# A separate six-point lane keeps the three blades intact at 1x and 2x.
templates = {
    "Idle": "",
    "Listening": '<circle cx="40" cy="16" r="4"/>',
    "Processing": '<path d="M36 10h8v4h-8z M36 18h8v4h-8z"/>',
    "Error": '<path d="M38 6h4v12h-4z M38 22h4v4h-4z"/>',
}
readme_icon = resources.parents[2] / "assets" / "icon.svg"
readme_icon.write_text(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512">{plate}</svg>\n')
resources.mkdir(exist_ok=True)
with tempfile.TemporaryDirectory() as temp:
    iconset = Path(temp) / "Onset.iconset"
    iconset.mkdir()
    for scale, suffix in [(1, ""), (2, "@2x")]:
        for size in [16, 32, 128, 256, 512]:
            render(plate, 512, size * scale, iconset / f"icon_{size}x{size}{suffix}.png")
        render(f'<path d="{path}"/>', 32, 64 * scale, resources / f"Mark{suffix}.png")
        for state, badge in templates.items():
            render(f'<path d="{small}"/>' + badge, 32, 16 * scale,
                   resources / f"{state}Template{suffix}.png", extra=12 if badge else 0)
    subprocess.run(["iconutil", "-c", "icns", iconset, "-o", resources / "Onset.icns"], check=True)
