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
> usrfm is at an early stage. Copying, moving and deleting works and is tested, but few people have used it, so keep a backup. Everything under "Planned" is still to be built.

## Why

Windows has Explorer, macOS has Finder, and Linux has a different file manager on every desktop. Each has its own layout, shortcuts and quirks, so switching computers means relearning how to rename a file or go up a folder.

usrfm works the same way on Linux, macOS and Windows. If you prefer the shortcuts of the system you are on, you can switch to a native keymap.

## What works

- **My PC:** the time, processor and memory use, a card for each disk with its percentage, your own and pinned folders, and the folders and files you opened last. Each part can be hidden
- **Views:** details, list, grid and gallery, with thumbnails for images and SVG files. Folders open in place with the arrow in front of them. There are 12 columns to show, move and resize, and usrfm can add up folder sizes. Every folder remembers its view
- **Previews:** <kbd>Space</kbd> shows the selected file in large, and a pane beside the files can stay open. Works for images, text, code with colors, Markdown and folders
- **File operations:** copy, cut, paste, drag, rename, trash and undo. usrfm asks before it replaces a file and checks files moved to another disk before it removes the originals
- **Refresh:** the list follows changes made by other programs
- **Archives:** extract zip, 7z, rar (with 7-Zip or unrar installed) and tar files; make zip, 7z and tar files with a password (zip, 7z), level and dictionary size
- **New files:** folder, text, Markdown, and empty documents, spreadsheets and presentations for LibreOffice or Microsoft Office
- **Search:** <kbd>Ctrl</kbd>+<kbd>F</kbd> turns the top bar into a search bar that filters the open folder while you type, or finds names in everything below it. Typing without <kbd>Ctrl</kbd>+<kbd>F</kbd> jumps to a name
- **Selecting:** drag a box, or use <kbd>Ctrl</kbd> and <kbd>Shift</kbd> with the mouse or the arrow keys
- **Address bar:** click it to type or paste a path, or copy the path with its button. `~`, `$HOME`, `${NAME}` and on Windows `%APPDATA%` work too
- **Sidebar:** sections collapse, and sections and entries can be dragged into another order or hidden
- **Own places:** add folders and drives to the sidebar and sort them into your own categories
- **Servers:** SFTP, FTP and S3 storage in the sidebar, with copy, move, rename and delete. Files open as a copy, and usrfm offers to upload your changes. Passwords are kept in the password store of the system
- **Right-click menu:** open in a terminal or as root (Linux), copy absolute or relative paths, and your own entries
- **Properties:** permissions, file signature, checksums, image and text facts, and the disk, with export as JSON
- **Magic Wormhole:** send files to another device with a code or QR code, and receive them
- **Icons:** 16 icon packs, or your own as SVG files, `pack.toml`, Iconify JSON or a Linux icon theme. [docs/icon-packs.md](docs/icon-packs.md) describes the formats. Single icons can be replaced too
- **Plugins:** programs in any language that add actions, columns and previews. [docs/plugins.md](docs/plugins.md) describes them
- **File types:** "Image", "PNG image" or "PNG file", and your own names for other extensions
- **Settings:** on a page that shows every change at once, or in a TOML file
- **Quick start (Linux):** usrfm stays running after its last window, so the next one opens at once

## Memory and start time

"Keep usrfm ready" in Settings > Start is on by default. Without it, usrfm ends with its last window and has to set up the graphics driver again at every start. Measured on Linux with KDE Plasma, Wayland and an NVIDIA RTX 3060:

| | Kept ready | Started again |
|---|---|---|
| First picture after | about 0.04 s | about 0.53 s |
| Memory without a window | about 110 to 130 MB, and 35 MB on the graphics card | none |
| Processor without a window | none measurable | none |

On Wayland, usrfm keeps one finished window that is not on the screen, and opening a window only fills and shows it. On X11 it has to make the window first, which takes longer. With one window open, usrfm uses about 130 MB, and 71 MB on the graphics card. usrfm ends when you log out.

The first start after you log in takes the longer time. "Get ready at login" in the same place starts usrfm in the background when you log in, and then the first window takes about 0.08 s. It is off by default and adds an entry to `~/.config/autostart`.

To turn it off, use the switch or `settings.toml`:

```toml
[start]
keep_ready = false
at_login = false
```

## Keys

These are the most important ones. The keymap page lists all of them, records new ones and has presets for usrfm, Windows, macOS and Vim. On a Mac, usrfm uses <kbd>Cmd</kbd> in place of <kbd>Ctrl</kbd>.

| Key | Action |
|---|---|
| <kbd>Enter</kbd> | Open |
| <kbd>Space</kbd> | Preview |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> | Show or hide the preview pane |
| <kbd>Alt</kbd>+<kbd>↑</kbd> or <kbd>Backspace</kbd> | Parent folder |
| <kbd>Alt</kbd>+<kbd>←</kbd> <kbd>→</kbd> | Back, forward |
| <kbd>Ctrl</kbd>+<kbd>C</kbd> <kbd>X</kbd> <kbd>V</kbd> | Copy, cut, paste |
| <kbd>F2</kbd> | Rename |
| <kbd>Delete</kbd> | Move to trash |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> | Undo |
| <kbd>Ctrl</kbd>+<kbd>L</kbd> | Edit the address |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> | Search |
| <kbd>Ctrl</kbd>+<kbd>1</kbd> to <kbd>4</kbd> | Details, list, grid, gallery |
| <kbd>Ctrl</kbd>+<kbd>H</kbd> | Show or hide hidden files |
| <kbd>Alt</kbd>+<kbd>Enter</kbd> | Properties |
| <kbd>Ctrl</kbd>+<kbd>,</kbd> | Settings |

## In a terminal

```sh
usrfm ~/Downloads        # open a folder
usrfm notes.txt          # open its folder with the file selected
usrfm --settings
usrfm --background       # wait without a window, for a start at login
usrfm --paths            # where usrfm keeps its files
usrfm --help             # also --version
```

## Sidebar

Add your own folders and categories by right-clicking in the sidebar, in the settings under **Sidebar**, or by hand. They are files in the `sidebar` folder next to `settings.toml`: a folder in there is a category, a `.toml` file is an entry, and a number at the start of a name sets the order.

```toml
name = "Projects"
path = "~/Projects"
icon = "code"    # optional
color = "blue"   # optional
```

A server has a `url` in place of the `path`. Its password never goes into the file: usrfm asks for it and keeps it in the password store of the system.

```toml
name = "Home server"
url = "sftp://me@example.com/srv"
sign-in = "key"               # "password", "key" or "agent"
key-file = "~/.ssh/id_ed25519"
```

S3 storage is `url = "s3://bucket@host"` with `endpoint`, `region`, `access-key` and `path-style`.

## Right-click menu

You can change the menu in the settings under **Right-click menu**, or by hand. Every entry is a file in the `context-menu` folder next to `settings.toml`, including the standard ones. A folder in there becomes a submenu, and a number at the start of a name sets the order. This one resizes images with ImageMagick:

```toml
# context-menu/Images/10-resize.toml
name = "Resize to 50 %"
command = ["magick", "mogrify", "-resize", "50%", "{paths}"]
show_for = "files"
extensions = ["png", "jpg"]
```

`{path}` is the first selected item, `{paths}` all of them, and `{dir}` the open folder.

## Where usrfm keeps its files

| | Linux | macOS | Windows |
|---|---|---|---|
| Settings and menu | `~/.config/usrutils/usrfm` | `~/Library/Application Support/usrutils/usrfm` | `%APPDATA%\usrutils\usrfm` |
| `state.db` (recent folders) | `~/.local/state/usrutils/usrfm` | `~/Library/Application Support/usrutils/usrfm` | `%LOCALAPPDATA%\usrutils\usrfm` |
| Cache | `~/.cache/usrutils/usrfm` | `~/Library/Caches/usrutils/usrfm` | `%LOCALAPPDATA%\usrutils\usrfm\cache` |

usrfm reads the settings again when you switch back to its window. The views of single folders are in `overrides.db` next to them. The cache holds thumbnails as files named by UUIDv7, with `cache.db` as the index.

When usrfm crashes, it writes a report to the `crashes` folder next to `state.db`. It sends nothing. **Settings > About** opens that folder and copies the details of your system for a bug report.

## Planned

The first usable version should have:

- **Window:** tabs and a split view
- **Folder icons:** an own icon for one folder
- **Transfers:** a queue you can pause
- **Archives:** open zip and tar files like folders, pack and unpack them
- **Mouse and keyboard:** every action works with either, and a command palette lists them all

## Build

You need the current stable [Rust](https://rustup.rs) and the [system packages for GPUI](https://gpui.rs/get-started).

```sh
git clone https://github.com/usrutils/usrfm
cd usrfm
cargo run            # opens My PC
cargo run -- /etc    # opens another folder
```

On Linux, `tools/install-linux.sh` builds usrfm and adds it to your app menu. It does not change your default file manager.

The first build takes a while because it compiles GPUI. So far usrfm has only been built on Linux.

## Built with

[Rust](https://www.rust-lang.org) and [GPUI](https://gpui.rs), the GPU-accelerated UI framework from the makers of the Zed editor.

## Versions

A version looks like `13.1-rwx`: release 13 with its first fix, and the letters say how far to trust it, like the permissions of a file. [docs/versions.md](docs/versions.md) explains them.

## License

usrfm is licensed under the [European Union Public Licence v1.2](LICENSE) (EUPL-1.2). A German version is available in [LICENSE.de](LICENSE.de); all official language versions of the EUPL are equally valid. Files carry [SPDX](https://spdx.dev) identifiers following the [REUSE](https://reuse.software) specification.

The usrfm name and the logo files in [`assets/logo/`](assets/logo) are **not** covered by the EUPL: all rights reserved, see [LICENSES/LicenseRef-usrfm-Brand.txt](LICENSES/LicenseRef-usrfm-Brand.txt). Forks must use their own name and logo.

The icons in [`assets/icons/`](assets/icons) belong to their authors and keep their own licenses (MIT, ISC or Apache-2.0), listed in [REUSE.toml](REUSE.toml). So do the fonts Hack and DejaVu Sans in [`assets/fonts/`](assets/fonts). The part of GPUI in [`vendor/`](vendor) is Apache-2.0.

Contributions need a sign-off (`git commit -s`) under the [Developer Certificate of Origin](DCO.md).

usrfm is part of [usrutils](https://github.com/usrutils).
