<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: EUPL-1.2
-->

Write here what is new.

## Files

| System | File |
|---|---|
| Debian 12, Ubuntu 22.04 and newer | `.deb` |
| Fedora | `.rpm` |
| Other Linux with glibc 2.35 or newer | `usrfm-@VERSION@-linux-….tar.gz` |
| macOS 12 and newer | `.app.zip`: aarch64 for Apple processors, x86_64 for Intel |
| Windows | `usrfm-@VERSION@-windows-x86_64.zip` |

usrfm is tested on Linux. Nobody has tried the files for macOS and Windows yet. They are not signed by a developer that Apple or Microsoft know, so both systems warn before the first start.

`SHA256SUMS` has the checksum of every file. In the folder with your download, run `sha256sum -c --ignore-missing SHA256SUMS`.

[What the letters in the version mean](https://github.com/usrutils/usrfm/blob/main/docs/versions.md)
