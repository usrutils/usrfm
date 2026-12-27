#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Arne K.
# SPDX-License-Identifier: EUPL-1.2
"""Writes assets/icons/<pack>.json with only the icons usrfm needs.

Usage: bundle-icons.py DIR
DIR holds one unpacked @iconify-json npm package per pack: DIR/<pack>/package/icons.json
and one with logos: DIR/simple-icons/package/icons.json. They go to brands.json for all packs.
"""

import json
import sys
from pathlib import Path

ICONS = Path(__file__).resolve().parent.parent / "assets" / "icons"
# Which file names count as which icon. usrfm uses the same list for custom packs.
ROLES = json.loads((ICONS / "names.json").read_text(encoding="utf-8"))

# Logos of cloud services, as they are called in Simple Icons.
BRANDS = {
    "nextcloud": "nextcloud", "owncloud": "owncloud", "dropbox": "dropbox",
    "google-drive": "googledrive", "onedrive": "microsoftonedrive", "icloud": "icloud",
    "box-cloud": "box", "mega": "mega", "proton-drive": "protondrive", "seafile": "seafile",
}

# file name: name, author, license, website, styles (name, pattern), names used before ROLES
PACKS = {
    "ph": ("Phosphor", "Phosphor Icons", "MIT", "https://phosphoricons.com",
        [("Thin", "*-thin"), ("Light", "*-light"), ("Regular", "*"), ("Bold", "*-bold"),
         ("Filled", "*-fill"), ("Duotone", "*-duotone")], {}),
    "tabler": ("Tabler", "Paweł Kuna", "MIT", "https://tabler.io/icons",
        [("Line", "*")], {"pictures": "photo", "videos": "movie"}),
    "lucide": ("Lucide", "Lucide Contributors", "ISC", "https://lucide.dev",
        [("Line", "*")], {"refresh": "rotate-cw"}),
    "hugeicons": ("Hugeicons", "Hugeicons", "MIT", "https://hugeicons.com",
        [("Line", "*")],
        {"home": "home-01", "documents": "file-02", "text": "file-02", "downloads": "download-04",
         "pictures": "image-01", "music": "music-note-01", "videos": "film-01", "usb": "usb-memory-01",
         "folder": "folder-01", "file": "file-01", "back": "arrow-left-01 arrow-left-02",
         "forward": "arrow-right-01 arrow-right-02", "up": "arrow-up-01 arrow-up-02",
         "check": "tick-02", "chevron": "arrow-right-01", "settings": "settings-01",
         "hidden": "view-off-slash view-off", "visible": "view eye",
         "copy": "copy-01", "terminal": "computer-terminal-01", "window": "browser", "menu": "menu-01"}),
    "iconaut": ("Iconaut", "Iconaut", "MIT", "https://www.iconaut.design/icons",
        [("Line", "*"), ("Duotone", "*-duotone"), ("Filled", "*-solid")], {}),
    "iconmind": ("IconMind", "IconMind", "MIT", "https://iconmind.dev",
        [("Thin", "*-outline-thin"), ("Regular", "*-outline-regular"), ("Bold", "*-outline-bold"),
         ("Thin duotone", "*-duotone-thin"), ("Duotone", "*-duotone-regular"),
         ("Bold duotone", "*-duotone-bold")], {}),
    "fluent": ("Fluent UI", "Microsoft Corporation", "MIT",
        "https://github.com/microsoft/fluentui-system-icons",
        [("Line", "*-20-regular"), ("Filled", "*-20-filled")], {"music": "music-note-2", "terminal": "window-console"}),
    "mingcute": ("MingCute", "MingCute Design", "Apache-2.0", "https://www.mingcute.com",
        [("Line", "*-line"), ("Filled", "*-fill")],
        {"home": "home-3", "downloads": "download-2", "pictures": "pic", "music": "music-2",
         "usb": "usb-flash-disk", "refresh": "refresh-1", "settings": "settings-3"}),
    "ri": ("Remix Icon", "Remix Design", "Apache-2.0", "https://remixicon.com",
        [("Line", "*-line"), ("Filled", "*-fill")],
        {"home": "home-5", "downloads": "download-2", "music": "music-2", "disk": "hard-drive-2",
         "folder": "folder-3", "settings": "settings-3"}),
    "boxicons": ("Boxicons", "Boxicons", "MIT", "https://boxicons.com",
        [("Line", "*"), ("Filled", "*-filled")], {"downloads": "arrow-big-down-line"}),
    "majesticons": ("Majesticons", "Gerrit Halfmann", "MIT", "https://majesticons.com",
        [("Line", "*-line"), ("Filled", "*")], {"downloads": "inbox-in", "music": "music-note"}),
    "icon-park-twotone": ("IconPark", "ByteDance", "Apache-2.0", "https://iconpark.oceanengine.com",
        [("Two-tone", "*")],
        {"folder": "folder-close", "desktop": "computer", "downloads": "download-three",
         "file": "file-text", "usb": "usb-memory-stick", "hidden": "preview-close",
         "visible": "preview-open", "settings": "setting-two setting", "menu": "hamburger-one",
         "cloud": "cloudy", "heart": "like"}),
    "proicons": ("ProIcons", "ProCode", "MIT", "https://proicons.com", [("Line", "*")], {}),
    "material-symbols-light": ("Material Symbols Light", "Google", "Apache-2.0",
        "https://fonts.google.com/icons",
        [("Line", "*-outline-rounded"), ("Filled", "*-rounded")],
        {"documents": "description", "text": "description", "file": "draft", "code": "code-blocks",
         "home": "home", "desktop": "desktop-windows"}),
    "qlementine-icons": ("Qlementine", "Olivier Cléro", "MIT",
        "https://github.com/oclero/qlementine-icons",
        [("Line", "*-16")], {"code": "file-script", "disk": "hdd", "usb": "usb-key", "music": "music-score", "menu": "menu-burger",
         "hidden": "eye-crossed"}),
    "pixelarticons": ("Pixelarticons", "Gerrit Halfmann", "MIT", "https://pixelarticons.com",
        [("Pixel", "*")], {"documents": "file-alt", "text": "file-alt", "disk": "server", "window": "app-windows",
         "school": "teach"}),
}


def load(path):
    data = json.loads(path.read_text(encoding="utf-8"))
    aliases = data.get("aliases", {})

    def svg(name):
        while name not in data["icons"]:
            alias = aliases.get(name)
            if not alias or set(alias) - {"parent", "hidden"}:
                return None
            name = alias["parent"]
        icon = data["icons"][name]
        get = lambda key, default: icon.get(key, data.get(key, default))
        box = f"{get('left', 0)} {get('top', 0)} {get('width', 16)} {get('height', 16)}"
        body = icon["body"].replace("currentColor", "#000")
        return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{box}">{body}</svg>'

    return svg


def main():
    source = Path(sys.argv[1])
    svg = load(source / "simple-icons" / "package" / "icons.json")
    brands = {role: svg(name) for role, name in BRANDS.items()}
    text = json.dumps(brands, ensure_ascii=False, indent=1) + "\n"
    (ICONS / "brands.json").write_text(text, encoding="utf-8")
    for pack, (name, author, license, url, styles, special) in PACKS.items():
        svg = load(source / pack / "package" / "icons.json")
        out = {"name": name, "author": author, "license": license, "url": url, "styles": []}
        for style, pattern in styles:
            icons = {}
            for role, names in ROLES.items():
                if role in BRANDS:
                    continue
                names = special.get(role, "").split() + names
                # Missing in this style: take the icon from another style of the pack.
                patterns = [pattern] + [p for _, p in styles if p != pattern]
                found = ((p, n, svg(p.replace("*", n))) for p in patterns for n in names)
                match = next((f for f in found if f[2]), None)
                if not match:
                    print(f"{name}, {style}: no icon for {role}", file=sys.stderr)
                    continue
                if match[0] != pattern:
                    print(f"{name}, {style}: {role} uses another style", file=sys.stderr)
                icons[role] = match[2]
            out["styles"].append({"name": style, "icons": icons})
        text = json.dumps(out, ensure_ascii=False, indent=1) + "\n"
        (ICONS / f"{pack}.json").write_text(text, encoding="utf-8")


if __name__ == "__main__":
    main()
