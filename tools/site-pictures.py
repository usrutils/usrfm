#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Arne K.
# SPDX-License-Identifier: EUPL-1.2
"""Makes the pictures of the website in all formats, and writes them into the pages.

    tools/site-pictures.py convert FOLDER [PART OF A NAME]
                                            PNG files, NAME-dark.png and NAME-light.png
    tools/site-pictures.py pages            fills the picture blocks in docs/**/*.md

Browsers take the first format they know: JPEG XL, AVIF, WebP, then PNG. Screenshots are
twice as large as shown, so text stays sharp. Needs cjxl, avifenc and Pillow with WebP.

A block in a page looks like this, and `pages` writes what is between the comments:

    <!-- picture: NAME | description for people who cannot see it -->
    <!-- /picture -->
"""

import html
import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image, ImageDraw

DOCS = Path(__file__).resolve().parent.parent / "docs"
OUT = DOCS / "assets" / "img"
SIZES = OUT / "sizes.json"
FORMATS = [("jxl", "image/jxl"), ("avif", "image/avif"), ("webp", "image/webp"), ("png", "image/png")]


# The window has round corners. In a screenshot they are filled with the black behind it.
RADIUS = 28
WINDOW = (2312, 1512)

# Parts of a window as pictures of their own: name = (window, x, y, width, height), in the
# pixels of the screenshot.
CROPS = {
    "part-menu": ("window", 986, 216, 616, 1074),
    "part-menu-end": ("window", 986, 850, 616, 440),
    "part-sidebar": ("window", 14, 196, 432, 470),
    "part-keys": ("settings-vim", 836, 116, 1454, 1000),
    "part-icons": ("pixel-icons", 4, 108, 1240, 720),
    "part-search": ("search", 452, 6, 1848, 410),
    "part-my-pc": ("my-pc", 462, 110, 1848, 850),
    "part-properties": ("properties", 646, 84, 1020, 1342),
    "part-compress": ("compress", 684, 249, 944, 1013),
    "part-receive": ("receive", 704, 552, 904, 408),
    "part-server": ("server", 14, 100, 1500, 900),
    "part-server-form": ("server-form", 604, 232, 1104, 1048),
    "part-plugins": ("plugins", 836, 116, 1454, 1080),
    "part-menu-editor": ("settings-menu", 836, 116, 1454, 1010),
    "part-code": ("preview-code", 120, 62, 1300, 960),
    "part-markdown": ("preview-markdown", 120, 62, 1300, 780),
    "part-icon-settings": ("settings-icons", 836, 116, 1454, 1080),
}


def run(*command):
    subprocess.run([str(part) for part in command], check=True, capture_output=True)


def cut_corners(image):
    """Real transparency outside the window. The border has one color, so the soft pixels at the
    corners get exactly that color and only their alpha says how much of them is covered."""
    image = image.convert("RGBA")
    width, height = image.size
    times = 8
    corner = Image.new("L", (RADIUS * times, RADIUS * times), 0)
    ImageDraw.Draw(corner).ellipse((0, 0, 2 * RADIUS * times - 1, 2 * RADIUS * times - 1), fill=255)
    corner = corner.resize((RADIUS, RADIUS), Image.BOX)
    mask = Image.new("L", image.size, 255)
    mask.paste(corner, (0, 0))
    mask.paste(corner.transpose(Image.FLIP_LEFT_RIGHT), (width - RADIUS, 0))
    mask.paste(corner.transpose(Image.FLIP_TOP_BOTTOM), (0, height - RADIUS))
    mask.paste(corner.transpose(Image.ROTATE_180), (width - RADIUS, height - RADIUS))
    border = Image.new("RGBA", image.size, image.getpixel((0, height // 2)))
    inside = mask.point(lambda alpha: 255 if alpha == 255 else 0)
    clean = Image.composite(image, border, inside)
    clean.putalpha(mask)
    return clean


def empty_plate(image):
    """The window without what is in it, for the 3D scene: only the title bar stays."""
    image = image.copy()
    image.paste(image.getpixel((8, 800)), (2, 106, image.width - 2, image.height - RADIUS))
    return image


def shrink(image, width):
    """Smaller, without a dark seam at transparent corners."""
    size = (width, round(image.height * width / image.width))
    if image.mode == "RGBA":
        return image.convert("RGBa").resize(size, Image.LANCZOS).convert("RGBA")
    return image.resize(size, Image.LANCZOS)


def sources(folder):
    """All pictures: whole windows without their corners, then the parts of them."""
    for path in sorted(Path(folder).glob("*.png")):
        image = Image.open(path)
        image = cut_corners(image) if image.size == WINDOW else image
        yield path.stem, image
        if path.stem.startswith("plain-"):
            yield path.stem.replace("plain", "plate"), empty_plate(image)
    for name, (window, x, y, width, height) in CROPS.items():
        for theme in ["dark", "light"]:
            path = Path(folder) / f"{window}-{theme}.png"
            if path.exists():
                yield f"{name}-{theme}", Image.open(path).convert("RGB").crop((x, y, x + width, y + height))


def convert(folder, only=""):
    OUT.mkdir(parents=True, exist_ok=True)
    known = json.loads(SIZES.read_text()) if SIZES.exists() else {}
    for stem, image in sources(folder):
        if only not in stem:
            continue
        # Never shown larger than half their size: these are pictures for sharp screens.
        widths = [image.width, round(image.width / 2)]
        report = []
        for width in widths:
            small = image
            if width != image.width:
                small = shrink(image, width)
            name = OUT / f"{stem}-{width}"
            with tempfile.TemporaryDirectory() as temporary:
                png = Path(temporary) / "in.png"
                small.save(png)
                run("cjxl", png, f"{name}.jxl", "-d", "1.2", "-e", "6", "--num_threads", "4")
                run("avifenc", "-q", "76", "-s", "6", "-j", "4", "-y", "444", png, f"{name}.avif")
            small.save(f"{name}.webp", quality=88, method=6)
            if width == widths[-1]:
                # The last resort for very old browsers: only the small size.
                flat = small if small.mode == "RGBA" else small.quantize(256)
                flat.save(f"{name}.png", optimize=True)
            report += [f"{width} {end} {Path(f'{name}.{end}').stat().st_size // 1000} kB"
                       for end, _ in FORMATS if Path(f"{name}.{end}").exists()]
        known[stem] = [[width, round(image.height * width / image.width)] for width in widths]
        print(stem, ", ".join(report))
    SIZES.write_text(json.dumps(known, indent=1, sort_keys=True) + "\n")


def picture(name, alt, up, sizes_attribute="(min-width: 60em) 48rem, 95vw"):
    """One <picture> for each theme. The style sheet shows the right one, and docs/javascripts/site.js
    loads it at once, wherever it is on the page."""
    known = json.loads(SIZES.read_text())
    parts = []
    for theme in ["dark", "light"]:
        stem = f"{name}-{theme}"
        widths = known[stem]
        lines = [f'<picture class="only-{theme}">']
        for end, mime in FORMATS[:-1]:
            files = ", ".join(f"{up}assets/img/{stem}-{w}.{end} {w}w" for w, _ in reversed(widths))
            lines.append(f'<source type="{mime}" srcset="{files}" sizes="{sizes_attribute}">')
        width, height = widths[-1]
        lines.append(f'<img src="{up}assets/img/{stem}-{width}.png" alt="{html.escape(alt)}" '
                     f'width="{width}" height="{height}" decoding="async" loading="lazy"></picture>')
        parts.append("".join(lines))
    return '<div class="shot">' + "".join(parts) + "</div>"


def pages():
    block = re.compile(r"<!-- picture: ([\w-]+) \| (.*?) -->.*?<!-- /picture -->", re.S)
    for page in sorted(DOCS.rglob("*.md")):
        text = page.read_text()
        # index.md is the folder itself, every other page gets a folder of its own.
        depth = len(page.relative_to(DOCS).parts) - 1  # Zensical and GitHub both start at the file
        new = block.sub(
            lambda m: f"<!-- picture: {m[1]} | {m[2]} -->\n{picture(m[1], m[2], '../' * depth)}\n<!-- /picture -->", text)
        if new != text:
            page.write_text(new)
            print(page.relative_to(DOCS))


if __name__ == "__main__":
    match sys.argv[1:]:
        case ["convert", folder]:
            convert(folder)
        case ["convert", folder, only]:
            convert(folder, only)
        case ["pages"]:
            pages()
        case _:
            sys.exit(__doc__)
