#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Arne K.
# SPDX-License-Identifier: EUPL-1.2
"""Draws the icon and the pictures of the installers from the logo files.

Needs rsvg-convert and Pillow. Run it again after a change to assets/logo, and commit the results.
The logo in packaging/install.sh is made by --shell.
"""

import io
import random
import subprocess
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
LOGO = ROOT / "assets/logo"
FONTS = ROOT / "assets/fonts"
BLACK, WHITE, GREEN = (12, 12, 12), (232, 232, 232), (63, 209, 95)
# The green of the logo on light backgrounds.
DARK_GREEN = (0, 122, 43)


def svg(name, width):
    command = ["rsvg-convert", "-w", str(width), str(LOGO / name)]
    data = subprocess.run(command, check=True, capture_output=True).stdout
    return Image.open(io.BytesIO(data)).convert("RGBA")


def blend(color, back, amount):
    return tuple(round(b + (c - b) * amount) for c, b in zip(color, back))


def pixels(image, size, back, spots):
    """Scatters squares of the logo grid. `spots` says how likely and how strong one is at x, y."""
    draw = ImageDraw.Draw(image)
    dice = random.Random(7)
    for y in range(0, image.height, size):
        for x in range(0, image.width, size):
            chance = spots(x / image.width, y / image.height)
            if dice.random() < chance:
                strength = chance * dice.uniform(0.25, 0.9)
                box = [x, y, x + size - 1, y + size - 1]
                draw.rectangle(box, fill=blend(GREEN, back, min(strength, 1)))


def font(name, size):
    return ImageFont.truetype(str(FONTS / name), size)


def icon():
    sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
    images = [svg("usrfm-icon-dark.svg", size) for size in sizes]
    images[-1].save(
        ROOT / "assets/windows/usrfm.ico",
        sizes=[(size, size) for size in sizes],
        append_images=images[:-1],
        bitmap_format="bmp",  # Not every resource compiler reads small PNG icons.
    )


def windows():
    out = ROOT / "packaging/windows"
    # Left side of the first and the last page, at 250 %.
    side = Image.new("RGB", (534, 1022), BLACK)
    pixels(side, 32, BLACK, lambda x, y: max(0, y - 0.5) * 1.5)
    mark = svg("usrfm-icon-dark.svg", 384)
    side.paste(mark, (75, 224), mark)
    side.save(out / "side.png", optimize=True)
    # Upper right corner of the other pages.
    svg("usrfm-icon-dark.svg", 160).save(out / "corner.png", optimize=True)


def macos():
    out = ROOT / "packaging/macos"
    # Finder writes the names of the icons in black, so this one is light.
    for scale, name in [(1, "dmg.png"), (2, "dmg@2x.png")]:
        image = Image.new("RGB", (660 * scale, 420 * scale), WHITE)
        pixels(image, 20 * scale, WHITE, lambda x, y: max(0, y - 0.72) * 1.3)
        logo = svg("usrfm-lockup-on-light.svg", 222 * scale)
        image.paste(logo, ((image.width - logo.width) // 2, 40 * scale), logo)
        draw = ImageDraw.Draw(image)
        # An arrow in the pixels of the logo, between the two icons.
        cell = 8 * scale
        left, top = 330 * scale - 5 * cell, 222 * scale - 4 * cell
        arrow = ["....#....", "....##...", "#######..", "########.", "#######..", "....##...", "....#...."]
        for row, line in enumerate(arrow):
            for column, sign in enumerate(line):
                if sign == "#":
                    x, y = left + column * cell, top + row * cell
                    draw.rectangle([x, y, x + cell - 1, y + cell - 1], fill=DARK_GREEN)
        text = "Drag usrfm into Applications"
        face = font("Hack-Regular.ttf", 13 * scale)
        width = draw.textlength(text, font=face)
        place = ((image.width - width) / 2, 326 * scale)
        draw.text(place, text, font=face, fill=BLACK)
        image.save(out / name, dpi=(72 * scale, 72 * scale), optimize=True)


def shell():
    """The logo in half blocks, two pixels in each character. G and W stand for the colors."""
    image = svg("usrfm-lockup-on-dark.svg", 37 * 8)
    kind = lambda p: "" if p[3] < 128 else ("G" if p[1] > p[0] + 60 else "W")
    rows = [[kind(image.getpixel((x * 8 + 4, y * 8 + 4))) for x in range(37)] for y in range(10)]
    for top, bottom in zip(rows[::2], rows[1::2]):
        line, now = "", None
        for a, b in zip(top, bottom):
            if a and b and a != b:
                sys.exit("two colors in one character")
            color = a or b or now
            if color != now:
                line, now = line + f"@{color}@", color
            line += " " if not (a or b) else "█" if a and b else "▀" if a else "▄"
        print(line.rstrip())


if __name__ == "__main__":
    if sys.argv[1:] == ["--shell"]:
        shell()
    else:
        icon()
        windows()
        macos()
