<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: CC-BY-NC-4.0
-->

# Memory and start time

Most of a start goes into setting up the graphics card. usrfm can stay running after its last window, so that the next window skips this. The switch is **Keep usrfm ready** in **Settings > Start**. It is there on Linux and on by default.

| | Kept ready | Started again |
|---|---|---|
| First picture after | about 0.04 s | about 0.53 s |
| Memory without a window | about 110 to 130 MB, and 35 MB on the graphics card | none |
| Processor without a window | none measurable | none |

With one window open, usrfm uses about 130 MB, and 71 MB on the graphics card.

These are measurements on one PC, with KDE Plasma, Wayland and an NVIDIA RTX 3060. Yours will differ.

On Wayland, usrfm keeps one finished window that is not on the screen. Opening a window only fills and shows it. On X11 it has to make the window first, which takes longer.

## The first window after login

usrfm ends when you log out, so the first window after you log in takes the longer time. **Get ready at login** in **Settings > Start** starts usrfm in the background when you log in. The first window then takes about 0.08 s.

This switch is off by default. It adds an entry to `~/.config/autostart`, which runs `usrfm --background`.

## Switch it off

Use the switches, or the [settings file](settings.md):

```toml
[start]
keep_ready = false
at_login = false
```
