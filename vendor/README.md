<!-- SPDX-FileCopyrightText: 2026 Arne K. -->
<!-- SPDX-License-Identifier: EUPL-1.2 -->

# Changed crates

`gpui_platform_linux` is version 0.3.0 from crates.io with three small changes, [gpui_platform_linux.patch](gpui_platform_linux.patch).

A window that is made with `show: false` waits on Wayland until `activate_window` is called. usrfm uses this to keep one complete window ready, so the next one opens at once.

Files from another program can be moved and not only copied. The compositor does not report the keys during such a drag, but it chooses an action from them. The patch turns that into an event about the Ctrl key. It never reports "move" to the other program as the result, because that program could then delete its files.

Files that another program copied can be pasted, on Wayland and X11. Before, only text and pictures were read from the clipboard. Copied files are also offered to other programs as files. For pictures, the name that KDE programs suggest comes along.

`gpui_platform_windows` is version 0.3.0 with four changes, [gpui_platform_windows.patch](gpui_platform_windows.patch).

- `start_window_move` moves the window. Before, it did nothing on Windows.
- `zoom` restores a maximized window. Before, it could only maximize.
- Dragged files can leave the window and go to other programs. The other program can move them, but usrfm never deletes anything after a drag.
- <kbd>Ctrl</kbd> is reported during a drag, so it can switch between copying and moving. Windows does not draw its own picture over the window that the files come from.

To update one of them, copy the new version here without its `Cargo.lock`, `Cargo.toml.orig` and hidden files, apply its patch, and change the version in `Cargo.toml` if needed. When GPUI can do this itself, its folder and its line under `[patch.crates-io]` in `Cargo.toml` can go.
