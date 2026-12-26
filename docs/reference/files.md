<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: CC-BY-NC-4.0
-->

# Files and privacy

## Where usrfm keeps its files

`usrfm --paths` shows them for your computer.

| | Linux | macOS | Windows |
|---|---|---|---|
| Settings | `~/.config/usrutils/usrfm` | `~/Library/Application Support/usrutils/usrfm` | `%APPDATA%\usrutils\usrfm` |
| State | `~/.local/state/usrutils/usrfm` | `~/Library/Application Support/usrutils/usrfm` | `%LOCALAPPDATA%\usrutils\usrfm` |
| Cache | `~/.cache/usrutils/usrfm` | `~/Library/Caches/usrutils/usrfm` | `%LOCALAPPDATA%\usrutils\usrfm\cache` |

In the settings folder:

| | |
|---|---|
| `settings.toml` | The [settings](settings.md) |
| `context-menu/` | The [right-click menu](../customize/context-menu.md) |
| `sidebar/` | Your part of the [sidebar](../customize/sidebar.md) |
| `plugins/` | Your [plugins](../customize/plugins.md) |
| `overrides.db` | The view and order of single folders |

Copy this folder to another computer to have the same usrfm there.

In the state folder, `state.db` has the last 50 folders and files you opened, and `crashes/` has the [crash reports](crash-reports.md). They are apart from the settings, so sharing your settings does not share what you opened.

The cache has thumbnails. It stays below 512 MiB, and you can delete it at any time.

## What goes over the network

usrfm has no telemetry, no account and no check for updates. It connects to the internet only when you send or receive a file with [Wormhole](../guide/wormhole.md).

Plugins are programs of their own and can do what they want. usrfm runs none until you switch it on.

This website loads nothing from other servers. It sets no cookies and counts no visitors. Your choice of light or dark stays in your browser.
