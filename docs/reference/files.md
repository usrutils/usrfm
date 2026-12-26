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

A [portable usrfm](../guide/install.md#portable) keeps all of it in the folder `usrfm-data` next to the program.

In the settings folder:

| | |
|---|---|
| `settings.toml` | The [settings](settings.md) |
| `context-menu/` | The [right-click menu](../customize/context-menu.md) |
| `sidebar/` | Your part of the [sidebar](../customize/sidebar.md) |
| `plugins/` | Your [plugins](../plugins.md) |
| `overrides.db` | The view and order of single folders |
| `known_hosts` | The keys of SSH servers that you accepted |

Copy this folder to another computer to have the same usrfm there. Passwords of servers are not in it, they are in the password store of your system.

In the state folder, `state.db` has the last 50 folders and files you opened, and `crashes/` has the [crash reports](crash-reports.md). They are apart from the settings, so sharing your settings does not share what you opened.

The cache has thumbnails, which stay below 512 MiB, and copies of files that you opened from a server. usrfm deletes those copies after 30 days. You can delete the cache at any time, but first upload the changes to files from servers.

## What goes over the network

usrfm has no telemetry, no account and no check for updates. It connects to other computers for two things:

- **Wormhole:** when you [send or receive a file](../guide/wormhole.md).
- **Servers:** when you open a [server](../guide/servers.md) that you have added to the sidebar or typed into the path bar. While it is open, usrfm keeps the connection. Your files and passwords go to that server and nowhere else.

Plugins are programs of their own and can do what they want. usrfm runs none until you switch it on.

This website loads nothing from other servers. It sets no cookies and counts no visitors. Your choice of light or dark stays in your browser.
