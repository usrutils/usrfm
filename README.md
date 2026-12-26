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
> usrfm has just been started. Right now it opens a window, lists a folder and lets you move between folders. Everything under "Planned" is still to be built.

## Why

Windows has Explorer, macOS has Finder, and Linux has a different file manager on every desktop. Each has its own layout, shortcuts and quirks, so switching computers means relearning how to rename a file or go up a folder.

usrfm works the same way on Linux, macOS and Windows. If you prefer the shortcuts of the system you are on, you can switch to a native keymap.

## Planned

The first usable version should have:

- **Window:** a sidebar, tabs and a split view, laid out like Windows Explorer with less clutter
- **Sidebar:** your user folders and devices, plus folders you pin and sort into your own categories. Entries can be reordered and hidden
- **My PC:** all disks on one page, with used and free space
- **File operations:** copy, move, rename and trash, with undo for move, rename and trash
- **Transfers:** a queue you can pause, which asks before it overwrites anything
- **Previews:** images, text and code in a side panel
- **Archives:** open zip and tar files like folders, pack and unpack them
- **Search:** through the system's own index where there is one, otherwise by walking the folders
- **Mouse and keyboard:** every action works with either, and a command palette lists them all

## Build

You need the current stable [Rust](https://rustup.rs) and the [system packages for GPUI](https://gpui.rs/get-started).

```sh
git clone https://github.com/usrutils/usrfm
cd usrfm
cargo run            # opens your home folder
cargo run -- /etc    # opens another folder
```

The first build takes a while because it compiles GPUI. So far usrfm has only been built on Linux.

Double-click a folder to open it. <kbd>Alt</kbd>+<kbd>Up</kbd> goes to the parent folder.

## Built with

[Rust](https://www.rust-lang.org) and [GPUI](https://gpui.rs), the GPU-accelerated UI framework from the makers of the Zed editor.

## License

usrfm is licensed under the [European Union Public Licence v1.2](LICENSE) (EUPL-1.2). A German version is available in [LICENSE.de](LICENSE.de); all official language versions of the EUPL are equally valid. Files carry [SPDX](https://spdx.dev) identifiers following the [REUSE](https://reuse.software) specification.

The usrfm name, logo and other files in [`assets/`](assets) are **not** covered by the EUPL: all rights reserved, see [LICENSES/LicenseRef-usrfm-Brand.txt](LICENSES/LicenseRef-usrfm-Brand.txt). Forks must use their own name and logo.

Contributions need a sign-off (`git commit -s`) under the [Developer Certificate of Origin](DCO.md).

usrfm is part of [usrutils](https://github.com/usrutils).
