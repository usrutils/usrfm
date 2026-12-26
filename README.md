<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: EUPL-1.2
-->

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/logo/usrfm-lockup-on-dark.svg">
  <img alt="usrfm" src="assets/logo/usrfm-lockup-on-light.svg" width="370">
</picture>

Cross-Platform File Manager with some good looks, and speed.

[fm.usrutils.org](https://fm.usrutils.org)

> [!WARNING]
> usrfm is at an early stage. You can browse and open files, but not copy, move, rename or delete them yet. Everything under "Planned" is still to be built.

## Why

Windows has Explorer, macOS has Finder, and Linux has a different file manager on every desktop. Each has its own layout, shortcuts and quirks, so switching computers means relearning how to rename a file or go up a folder.

usrfm works the same way on Linux, macOS and Windows. If you prefer the shortcuts of the system you are on, you can switch to a native keymap.

## What works

- **My PC:** mounted disks with used and free space, your user folders and recently opened folders
- **Browsing:** sidebar, clickable path, back and forward, hidden files, and files opened in their default program
- **Icons:** 16 icon packs to choose from, with style, size, line thickness and fill strength where the pack supports it. You can also use a folder with your own SVG files
- **Settings:** on a page in the app or in a TOML file. Both change the same file

| Key | Action |
|---|---|
| <kbd>↑</kbd> <kbd>↓</kbd> <kbd>Home</kbd> <kbd>End</kbd> | Select |
| <kbd>Enter</kbd> | Open |
| <kbd>Alt</kbd>+<kbd>↑</kbd> or <kbd>Backspace</kbd> | Parent folder |
| <kbd>Alt</kbd>+<kbd>←</kbd> <kbd>→</kbd> | Back, forward |
| <kbd>Ctrl</kbd>+<kbd>H</kbd> | Show or hide hidden files |
| <kbd>F5</kbd> | Refresh |
| <kbd>Ctrl</kbd>+<kbd>,</kbd> | Settings (<kbd>Cmd</kbd>+<kbd>,</kbd> on macOS) |

## Settings

```toml
show_hidden = false
recent = true          # remember recently opened folders

[icons]
pack = "ph"            # file name in assets/icons, or "custom"
style = "Bold"
size = 20
# thickness = 1.5      # packs drawn with lines
# fill = 0.3           # packs with a second tone
# custom = "/home/me/icons"
```

usrfm reads the file again when you switch back to its window. An own icon pack is a folder with SVG files named like `folder.svg` or `home.svg`; [names.json](assets/icons/names.json) lists every name usrfm looks for. Missing icons come from Phosphor.

| | Linux | macOS | Windows |
|---|---|---|---|
| `settings.toml` | `~/.config/usrutils/usrfm` | `~/Library/Application Support/usrutils/usrfm` | `%APPDATA%\usrutils\usrfm` |
| `state.db` (recent folders) | `~/.local/state/usrutils/usrfm` | `~/Library/Application Support/usrutils/usrfm` | `%LOCALAPPDATA%\usrutils\usrfm` |

## Planned

The first usable version should have:

- **Window:** tabs and a split view
- **Sidebar:** folders you pin and sort into your own categories. Entries can be reordered and hidden
- **Folder overrides:** a view or icon for one folder, stored in `overrides.db` next to the settings
- **File operations:** copy, move, rename and trash, with undo for move, rename and trash
- **Transfers:** a queue you can pause, which asks before it overwrites anything
- **Previews:** images, text and code in a side panel. Thumbnails go to the cache folder of your system, as files named by UUIDv7 with a `cache.db` index
- **Archives:** open zip and tar files like folders, pack and unpack them
- **Search:** through the system's own index where there is one, otherwise by walking the folders
- **Mouse and keyboard:** every action works with either, and a command palette lists them all

## Build

You need the current stable [Rust](https://rustup.rs) and the [system packages for GPUI](https://gpui.rs/get-started).

```sh
git clone https://github.com/usrutils/usrfm
cd usrfm
cargo run            # opens My PC
cargo run -- /etc    # opens another folder
```

The first build takes a while because it compiles GPUI. So far usrfm has only been built on Linux.

## Built with

[Rust](https://www.rust-lang.org) and [GPUI](https://gpui.rs), the GPU-accelerated UI framework from the makers of the Zed editor.

## License

usrfm is licensed under the [European Union Public Licence v1.2](LICENSE) (EUPL-1.2). A German version is available in [LICENSE.de](LICENSE.de); all official language versions of the EUPL are equally valid. Files carry [SPDX](https://spdx.dev) identifiers following the [REUSE](https://reuse.software) specification.

The usrfm name and the logo files in [`assets/logo/`](assets/logo) are **not** covered by the EUPL: all rights reserved, see [LICENSES/LicenseRef-usrfm-Brand.txt](LICENSES/LicenseRef-usrfm-Brand.txt). Forks must use their own name and logo.

The icons in [`assets/icons/`](assets/icons) belong to their authors and keep their own licenses (MIT, ISC or Apache-2.0), listed in [REUSE.toml](REUSE.toml).

Contributions need a sign-off (`git commit -s`) under the [Developer Certificate of Origin](DCO.md).

usrfm is part of [usrutils](https://github.com/usrutils).
