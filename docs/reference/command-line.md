<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: CC-BY-NC-4.0
-->

# Command line

```text
usrfm [OPTION] [PATH]
```

| | |
|---|---|
| `usrfm` | Opens what **Settings > Start** says |
| `usrfm ~/Downloads` | Opens a folder |
| `usrfm notes.txt` | Opens the folder of the file and selects the file |
| `usrfm sftp://mia@example.com/srv` | Opens a folder on a [server](../guide/servers.md) |
| `usrfm --settings` | Opens the settings |
| `usrfm --background` | Linux only: waits without a window, so the first one opens at once |
| `usrfm --paths` | Shows where usrfm keeps its files |
| `usrfm --version`, `-V` | Shows the [version](../versions.md) and the exact build |
| `usrfm --help`, `-h` | Shows the help |

Put `--` before a path that starts with a dash: `usrfm -- -old-files`.

usrfm takes one path and one option at a time. If the path does not exist, it ends with 1. If it does not understand an option, it ends with 2.
