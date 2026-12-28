#!/usr/bin/env python3
"""Regenerate the Dock icon with its blood moon, status templates and app mark from the two Paper SVGs.

Requires librsvg (brew install librsvg), macOS iconutil and Xcode's actool only at design time.
"""
import json
import math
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


TILE = ("M256 47C333 47 371 47 402 62C422 72 440 90 450 110C465 141 465 179 465 256C465 333 465 371 450 402"
        "C440 422 422 440 402 450C371 465 333 465 256 465C179 465 141 465 110 450C90 440 72 422 62 402"
        "C47 371 47 333 47 256C47 179 47 141 62 110C72 90 90 72 110 62C141 47 179 47 256 47Z")
# Middle and radius of each crater in parts of the moon's radius, as in Inflect/Dither.swift.
CRATERS = [(-.38, -.52, .17), (.12, -.70, .10), (-.05, -.30, .13), (.42, -.42, .20), (-.62, -.12, .12), (.02, .10, .22),
           (.55, .05, .10), (-.35, .28, .15), (.30, .45, .16), (-.12, -.86, .06), (.66, -.62, .07), (-.70, -.48, .07)]


def threshold(column, row):
    value = 0
    for bit in range(3):
        across, down = column >> bit & 1, row >> bit & 1
        value |= ((across ^ down) << 1 | down) << (2 * (2 - bit))
    return (value + .5) / 64


def moon(x, y):
    """How red a point is, with a glow outside the moon."""
    away = math.hypot(x, y)
    if away > 1:
        return .22 * math.exp(-7 * (away - 1))
    light = -.42 * x - .62 * y + .66 * math.sqrt(1 - away * away)
    tone = .12 + .86 * min(max(light, 0), 1)
    for left, top, radius in CRATERS:
        across, down = (x - left) / radius, (y - top) / radius
        reach = math.hypot(across, down)
        if reach < 1:
            tone += .20 * (across + down) * reach - .24 * (1 - reach * reach)
    return min(max(tone, 0), 1)


def rising(cell=4, middle=(256, 502), radius=266, size=512):
    """The moon in two reds as runs of square cells."""
    inks = ["", ""]
    for row in range(size // cell):
        run = None
        for column in range(size // cell + 1):
            level = 0
            if column < size // cell:
                tone = 2 * moon(((column + .5) * cell - middle[0]) / radius, ((row + .5) * cell - middle[1]) / radius)
                level = min(int(tone) + (tone % 1 > threshold(column & 7, row & 7)), 2)
            if run and run[0] != level:
                inks[run[0] - 1] += f"M{run[1] * cell} {row * cell}h{(column - run[1]) * cell}v{cell}H{run[1] * cell}Z"
                run = None
            if level and not run:
                run = (level, column)
    return inks


shade, blood = rising()
plate = f"""
<defs>
  <linearGradient id="face" x2="20%" y2="100%">
    <stop stop-color="#241012"/><stop offset=".48" stop-color="#110B0C"/><stop offset="1" stop-color="#070506"/>
  </linearGradient>
  <linearGradient id="rim" x2="0%" y2="100%">
    <stop stop-color="#8A3A42"/><stop offset=".3" stop-color="#3C2023"/><stop offset="1" stop-color="#140C0D"/>
  </linearGradient>
  <clipPath id="tile"><path d="{TILE}"/></clipPath>
  <filter id="soft" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="7"/></filter>
</defs>
<path d="{TILE}" fill="url(#face)"/>
<g clip-path="url(#tile)" shape-rendering="crispEdges"><path d="{shade}" fill="#7A0E1E"/><path d="{blood}" fill="#DC1F3A"/></g>
<path d="{TILE}" fill="none" stroke="url(#rim)" stroke-width="3"/>
<g transform="translate(120 122)" filter="url(#soft)" opacity=".75"><path d="{path}" fill="#080405" transform="scale(8.625)"/></g>
<path d="{path}" fill="#FBF6F3" transform="translate(120 122) scale(8.625)"/>
"""
# A separate six-point lane keeps the three blades intact at 1x and 2x.
templates = {
    "Idle": "",
    "Listening": '<circle cx="40" cy="16" r="4"/>',
    "Processing": '<path d="M36 10h8v4h-8z M36 18h8v4h-8z"/>',
    "Error": '<path d="M38 6h4v12h-4z M38 22h4v4h-4z"/>',
}
readme_icon = resources.parents[2] / "assets" / "icon-blood.svg"
readme_icon.write_text(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512">{plate}</svg>\n')
resources.mkdir(exist_ok=True)

# The icon since macOS 26: the system cuts the shape and lights the logo as glass. The moon fills the square,
# in the same place behind the logo as on the tile above, which is 418 of 512 wide.
zoom = 1024 / 418
shade, blood = rising(8, ((256 - 47) * zoom, (502 - 47) * zoom), 266 * zoom, 1024)
layered = art / "Onset.icon"
(layered / "Assets").mkdir(parents=True, exist_ok=True)


def layer(name, content):
    (layered / "Assets" / f"{name}.svg").write_text(
        f'<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">{content}</svg>\n')
    return {"image-name": f"{name}.svg", "name": name}


logo = f'<path d="{path}" fill="#FBF6F3" transform="translate({73 * zoom:.1f} {75 * zoom:.1f}) scale({8.625 * zoom:.3f})"/>'
moon_dots = f'<path d="{shade}" fill="#7A0E1E"/><path d="{blood}" fill="#DC1F3A"/>'
(layered / "icon.json").write_text(json.dumps({
    "fill": {"linear-gradient": ["srgb:0.17000,0.07000,0.08000,1.00000", "srgb:0.02700,0.01600,0.02000,1.00000"]},
    "groups": [
        {"layers": [layer("logo", logo) | {"glass": True}], "shadow": {"kind": "neutral", "opacity": 0.6},
         "specular": True, "translucency": {"enabled": False, "value": 0.5}},
        {"layers": [layer("moon", moon_dots) | {"glass": False}], "shadow": {"kind": "none", "opacity": 0},
         "specular": False, "translucency": {"enabled": False, "value": 0.5}},
    ],
    "supported-platforms": {"squares": ["macOS"]},
}, indent=2) + "\n")
with tempfile.TemporaryDirectory() as temp:
    subprocess.run(["xcrun", "actool", layered, "--compile", temp, "--app-icon", "Onset", "--platform", "macosx",
                    "--minimum-deployment-target", "14.0", "--output-partial-info-plist", f"{temp}/icon.plist"],
                   check=True, stdout=subprocess.DEVNULL)
    (resources / "Assets.car").write_bytes((Path(temp) / "Assets.car").read_bytes())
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
