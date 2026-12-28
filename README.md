<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: EUPL-1.2
-->

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/usrfm-lockup-on-dark.svg">
    <img alt="usrfm" src="assets/logo/usrfm-lockup-on-light.svg" width="370">
  </picture>
</p>

<p align="center">Cross-Platform File Manager with some good looks, and speed.</p>

<p align="center">
  <a href="https://fm.usrutils.org">Website</a> ·
  <a href="https://github.com/usrutils/usrfm/releases">Downloads</a> ·
  <a href="https://fm.usrutils.org/guide/first-steps/">First steps</a> ·
  <a href="https://fm.usrutils.org/plugins/">Plugins</a>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/img/window-dark-1156.png">
  <img alt="A folder of pictures in usrfm, with the right-click menu open and a preview of the selected picture on the right" src="docs/assets/img/window-light-1156.png">
</picture>

Windows has Explorer, macOS has Finder, and Linux has a different file manager on every desktop. usrfm looks and works the same on all of them, and on Linux a new window opens in about 0.04 seconds.

## Install

**Linux and macOS**

```sh
curl -fsSL https://github.com/usrutils/usrfm/raw/main/packaging/install.sh | sh
```

**Or download a file** from the [newest release](https://github.com/usrutils/usrfm/releases):

| System | Installer | Portable |
|---|---|---|
| Linux | `.deb`, `.rpm`, or `.pkg.tar.zst` for Arch | `linux-…-portable.tar.gz` |
| Windows | `windows-x86_64-setup.exe` | `windows-x86_64-portable.zip` |
| macOS | `.dmg`: `aarch64` for Apple processors, `x86_64` for Intel | `macos-…-portable.zip` |

The portable versions keep their settings next to the program, so you can take them along on a USB stick.

Most testing so far was on Linux. The files for Windows and macOS are not signed, so both systems ask before the first start.

## What it does

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/img/preview-code-dark-1156.png">
  <img alt="A folder with source code. The pane on the right shows the selected file with colors" src="docs/assets/img/preview-code-light-1156.png">
</picture>

**Look at files without opening them.** <kbd>Space</kbd> shows images, code, Markdown and text in large, or keep a preview next to the list. There are four views: details, list, grid and gallery.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/img/server-dark-1156.png">
  <img alt="A folder on a server. The sidebar has a category with three servers" src="docs/assets/img/server-light-1156.png">
</picture>

**Servers in the sidebar.** SFTP, FTP and S3 storage open like your own folders. Passwords stay in the password store of your system.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/img/settings-icons-dark-1156.png">
  <img alt="The settings page with the icon packs" src="docs/assets/img/settings-icons-light-1156.png">
</picture>

**Make it yours.** Choose from 16 icon packs, build your own right-click menu, sort the sidebar, and pick the shortcuts of usrfm, Windows, macOS or Vim. All of it is on a settings page, and in plain files that you can copy to another computer.

Also in there:

- **Tabs:** a middle click opens a folder in a new one, and <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> brings a closed one back
- **Archives:** extract zip, 7z, rar and tar files, and make zip, 7z and tar files, with a password if you like
- **Search:** <kbd>Ctrl</kbd>+<kbd>F</kbd> filters the open folder while you type, or finds names in everything below it
- **Cloud folders:** finds the folders of Nextcloud, Dropbox, OneDrive and others, and shows them in the sidebar
- **Undo:** <kbd>Ctrl</kbd>+<kbd>Z</kbd> takes back copying, moving, renaming and deleting
- **Magic Wormhole:** send files to another device with a code or a QR code
- **Properties:** checksums, permissions and what the first bytes say a file really is
- **Plugins:** programs in any language that add actions, columns and previews
- **No telemetry:** no account, no check for updates, no ads

## Documentation

| | |
|---|---|
| [First steps](https://fm.usrutils.org/guide/first-steps/) | The window and the most important keys |
| [Settings file](https://fm.usrutils.org/reference/settings/) | Every setting in `settings.toml` |
| [Right-click menu](https://fm.usrutils.org/customize/context-menu/) and [sidebar](https://fm.usrutils.org/customize/sidebar/) | Your own entries |
| [Write a plugin](https://fm.usrutils.org/plugins/) | Add actions, columns and previews in any language |
| [Make an icon pack](https://fm.usrutils.org/icon-packs/) | From SVG files, Iconify or a Linux icon theme |
| [Command line](https://fm.usrutils.org/reference/command-line/) | `usrfm --help` in more words |
| [Files and privacy](https://fm.usrutils.org/reference/files/) | What usrfm writes, and where |
| [Memory and start time](https://fm.usrutils.org/reference/memory/) | What the quick start costs, and how to turn it off |
| [Versions](https://fm.usrutils.org/versions/) | Why it is called `2.2-rw` |

## Planned

- A split view
- A queue for transfers that you can pause
- Opening archives like folders
- An own icon for one folder
- A command palette

## Build it yourself

You need the current stable [Rust](https://rustup.rs) and the [system packages for GPUI](https://gpui.rs/get-started).

```sh
git clone https://github.com/usrutils/usrfm
cd usrfm
cargo run --release
```

On Linux, `tools/install-linux.sh` builds usrfm and adds it to your app menu. usrfm is written in [Rust](https://www.rust-lang.org) with [GPUI](https://gpui.rs), the UI framework from the makers of the Zed editor.

Contributions need a sign-off (`git commit -s`) under the [Developer Certificate of Origin](DCO.md).

## License

usrfm is licensed under the [European Union Public Licence v1.2](LICENSE) (EUPL-1.2), also available [in German](LICENSE.de).

The usrfm name and the logo files are **not** covered by the EUPL: all rights reserved, see [LicenseRef-usrfm-Brand](LICENSES/LicenseRef-usrfm-Brand.txt). Forks must use their own name and logo. The icon packs, the fonts Hack and DejaVu Sans, and the part of GPUI in [`vendor/`](vendor) keep their own licenses, listed in [REUSE.toml](REUSE.toml).

usrfm is part of [usrutils](https://github.com/usrutils).
