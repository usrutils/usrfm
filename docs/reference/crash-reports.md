<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: CC-BY-NC-4.0
-->

# Crash reports

When usrfm crashes, it writes a text file into the folder `crashes`. It sends nothing. The newest 20 reports are kept.

**Settings > About** opens the folder. On Linux it is `~/.local/state/usrutils/usrfm/crashes`.

A report has

- the message of the crash and the place in the code
- the time
- the version of usrfm and your system, desktop, graphics card and driver
- the size of the window, the theme and the icon pack
- the functions that were running

The message can have the name of a file in it. Read the report before you attach it to an [issue](https://github.com/usrutils/usrfm/issues).

If something is wrong but nothing crashed, **Copy** in **Settings > About** copies the same facts about your system for the issue.
