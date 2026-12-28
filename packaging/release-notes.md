<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: EUPL-1.2
-->

<!-- Write here what is new. -->

## Download

| System | Installer | Portable |
|---|---|---|
| **Windows** 10 and 11 | [Setup](https://github.com/usrutils/usrfm/releases/download/@VERSION@/usrfm-@VERSION@-windows-x86_64-setup.exe) | [.zip](https://github.com/usrutils/usrfm/releases/download/@VERSION@/usrfm-@VERSION@-windows-x86_64-portable.zip) |
| **macOS** 12 and newer, Apple processor | [.dmg](https://github.com/usrutils/usrfm/releases/download/@VERSION@/usrfm-@VERSION@-macos-aarch64.dmg) | [.zip](https://github.com/usrutils/usrfm/releases/download/@VERSION@/usrfm-@VERSION@-macos-aarch64-portable.zip) |
| **macOS** 12 and newer, Intel | [.dmg](https://github.com/usrutils/usrfm/releases/download/@VERSION@/usrfm-@VERSION@-macos-x86_64.dmg) | [.zip](https://github.com/usrutils/usrfm/releases/download/@VERSION@/usrfm-@VERSION@-macos-x86_64-portable.zip) |
| **Linux**, x86_64 | [.deb](https://github.com/usrutils/usrfm/releases/download/@VERSION@/usrfm-@VERSION@-linux-x86_64.deb), [.rpm](https://github.com/usrutils/usrfm/releases/download/@VERSION@/usrfm-@VERSION@-linux-x86_64.rpm), [.pkg.tar.zst](https://github.com/usrutils/usrfm/releases/download/@VERSION@/usrfm-@VERSION@-linux-x86_64.pkg.tar.zst) | [.tar.gz](https://github.com/usrutils/usrfm/releases/download/@VERSION@/usrfm-@VERSION@-linux-x86_64-portable.tar.gz) |
| **Linux**, aarch64 | [.deb](https://github.com/usrutils/usrfm/releases/download/@VERSION@/usrfm-@VERSION@-linux-aarch64.deb), [.rpm](https://github.com/usrutils/usrfm/releases/download/@VERSION@/usrfm-@VERSION@-linux-aarch64.rpm), [.pkg.tar.zst](https://github.com/usrutils/usrfm/releases/download/@VERSION@/usrfm-@VERSION@-linux-aarch64.pkg.tar.zst) | [.tar.gz](https://github.com/usrutils/usrfm/releases/download/@VERSION@/usrfm-@VERSION@-linux-aarch64-portable.tar.gz) |

On Linux and macOS this works too:

```sh
curl -fsSL https://github.com/usrutils/usrfm/raw/main/packaging/install.sh | sh
```

Most testing so far was on Linux, which needs glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36). The files for Windows and macOS are not signed, so both systems block the first start. [This is how to open them](https://fm.usrutils.org/guide/install/).

`SHA256SUMS` has the checksum of every file. [What the letters in the version mean](https://github.com/usrutils/usrfm/blob/main/docs/versions.md).
