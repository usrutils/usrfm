<!-- SPDX-FileCopyrightText: 2026 Arne K. -->
<!-- SPDX-License-Identifier: EUPL-1.2 -->

# Changed crates

`gpui_platform_linux` is version 0.3.0 from crates.io with one small change, [gpui_platform_linux.patch](gpui_platform_linux.patch). A window that is made with `show: false` waits on Wayland until `activate_window` is called. usrfm uses this to keep one complete window ready, so the next one opens at once.

To update it, copy the new version here without its `Cargo.lock`, `Cargo.toml.orig` and hidden files, apply the patch, and change the version in `Cargo.toml` if needed. When GPUI can do this itself, this folder and `[patch.crates-io]` in `Cargo.toml` can go.
