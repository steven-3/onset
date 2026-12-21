#!/usr/bin/env python3
"""Regenerate Onset.ico and the setup side picture from the Mac artwork.

Design time only: the build uses the committed files. Needs rsvg-convert (brew install librsvg)
and Pillow. Run from anywhere:

    python3 apps/windows/installer/make-icon.py

Sizes from 32 px up are the Mac Dock icon (the plate from apps/macos/Artwork/generate.py with
pitch.svg). Sizes up to 24 px use pitch-16.svg on a plate that fills the square, so the mark
keeps some pixels.
"""
import io
import struct
import subprocess
import xml.etree.ElementTree as ET
from pathlib import Path

from PIL import Image

here = Path(__file__).resolve().parent
art = here.parents[2] / "apps" / "macos" / "Artwork"


def shape(source):
    master = ET.parse(source).getroot()
    assert master.get("viewBox") == "0 0 32 32"
    return master.find("{*}path").attrib["d"]


path = shape(art / "pitch.svg")
small = shape(art / "pitch-16.svg")


def render(svg, width, height):
    png = subprocess.run(
        ["rsvg-convert", "-w", str(width), "-h", str(height)], check=True, input=svg.encode(), capture_output=True
    ).stdout
    return Image.open(io.BytesIO(png)).convert("RGBA")


# The Dock icon plate from apps/macos/Artwork/generate.py.
plate = f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512">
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
</svg>"""


def small_icon(size):
    # The mark takes about two thirds of the square, on whole pixels, centred.
    mark = round(size * 2 / 3 / 2) * 2
    offset = (size - mark) // 2
    svg = f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size} {size}">
<rect width="{size}" height="{size}" rx="{size * 0.22:.2f}" fill="#16181C"/>
<path d="{small}" fill="#FAFAFA" transform="translate({offset} {offset}) scale({mark / 32})"/>
</svg>"""
    return render(svg, size, size)


def dib(image):
    """One 32-bit icon image: BITMAPINFOHEADER, bottom-up BGRA rows, then the 1-bit mask."""
    size = image.width
    header = struct.pack("<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, 0, 0, 0, 0, 0)
    pixels = image.load()
    colour = bytearray()
    mask = bytearray()
    stride = (size + 31) // 32 * 4
    for y in reversed(range(size)):
        row = bytearray(stride)
        for x in range(size):
            r, g, b, a = pixels[x, y]
            colour += bytes((b, g, r, a))
            if a == 0:
                row[x // 8] |= 0x80 >> (x % 8)
        mask += row
    return header + bytes(colour) + bytes(mask)


def write_ico(images, output):
    # Windows reads BMP images below 256 px everywhere; the 256 px image is PNG to stay small.
    blobs = []
    for image in images:
        if image.width >= 256:
            buffer = io.BytesIO()
            image.save(buffer, "PNG", optimize=True)
            blobs.append(buffer.getvalue())
        else:
            blobs.append(dib(image))
    offset = 6 + 16 * len(images)
    directory = struct.pack("<HHH", 0, 1, len(images))
    for image, blob in zip(images, blobs):
        side = 0 if image.width >= 256 else image.width
        directory += struct.pack("<BBBBHHII", side, side, 0, 0, 1, 32, len(blob), offset)
        offset += len(blob)
    output.write_bytes(directory + b"".join(blobs))


images = [small_icon(size) for size in (16, 20, 24)]
images += [render(plate, size, size) for size in (32, 40, 48, 64, 256)]
write_ico(images, here / "Onset.ico")

# The picture on the left of the first and last setup pages, 164 x 314 like NSIS's own.
side = f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 164 314">
<defs><linearGradient id="face" x2="20%" y2="100%">
  <stop stop-color="#25282D"/><stop offset=".48" stop-color="#111215"/><stop offset="1" stop-color="#060709"/>
</linearGradient></defs>
<rect width="164" height="314" fill="url(#face)"/>
<path d="{path}" fill="#FAFAFA" transform="translate(58 64) scale(1.5)"/>
</svg>"""
render(side, 164, 314).convert("RGB").save(here / "side.bmp", "BMP")
