#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Arne K.
# SPDX-License-Identifier: EUPL-1.2
"""Makes assets/logo/usrfm.icns from the logo. Run it again when the logo changes.

Needs rsvg-convert. macOS wants a rounded square with a margin: 824 of 1024 pixels.
"""

import re
import struct
import subprocess
from pathlib import Path

LOGO = Path(__file__).resolve().parent.parent / "assets/logo"

# The types of an icns file that hold a PNG, with their size in pixels. Those for 16 and 32 pixels
# on old screens are left out: some versions of macOS show them wrongly when they are a PNG.
TYPES = {
    b"ic11": 32,
    b"ic12": 64,
    b"ic07": 128,
    b"ic13": 256,
    b"ic08": 256,
    b"ic14": 512,
    b"ic09": 512,
    b"ic10": 1024,
}


def main():
    source = (LOGO / "usrfm-icon-dark.svg").read_text()
    drawing = re.search(r"<svg[^>]*>(.*)</svg>", source, re.S).group(1)
    svg = f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">
<clipPath id="c"><rect x="100" y="100" width="824" height="824" rx="185"/></clipPath>
<g clip-path="url(#c)"><g transform="translate(100 100) scale({824 / 256})">{drawing}</g></g>
</svg>"""
    parts = b""
    for kind, size in TYPES.items():
        command = ["rsvg-convert", "-w", str(size), "-h", str(size)]
        png = subprocess.run(command, input=svg.encode(), capture_output=True, check=True).stdout
        parts += kind + struct.pack(">I", len(png) + 8) + png
    icns = b"icns" + struct.pack(">I", len(parts) + 8) + parts
    (LOGO / "usrfm.icns").write_bytes(icns)


if __name__ == "__main__":
    main()
