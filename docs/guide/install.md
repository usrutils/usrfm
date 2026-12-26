<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: CC-BY-NC-4.0
-->

# Install usrfm

There is no finished download yet, so you build usrfm from its source code. You need [Rust](https://rustup.rs), Git, and the [system packages for GPUI](https://gpui.rs/get-started), the UI framework that usrfm uses.

## Linux

```sh
git clone https://github.com/usrutils/usrfm
cd usrfm
tools/install-linux.sh
```

The script builds usrfm and installs it for your user, without root rights:

| File | What it is |
|---|---|
| `~/.local/bin/usrfm` | The program |
| `~/.local/share/applications/org.usrutils.usrfm.desktop` | The entry in your app menu |
| `~/.local/share/icons/hicolor/scalable/apps/org.usrutils.usrfm.svg` | The icon |

The first build takes a while because it also compiles GPUI. If `~/.local/bin` is not in your `PATH`, the script tells you.

Another place works too, and so does a program that you have built already:

```sh
PREFIX=/opt/usrfm tools/install-linux.sh
tools/install-linux.sh target/release/usrfm
```

### Default file manager

The script keeps the default file manager you had. To open folders from other programs with usrfm:

```sh
xdg-mime default org.usrutils.usrfm.desktop inode/directory
```

### Coming with the first release

None of these work yet. They are planned for the first release:

| For | Command |
|---|---|
| Arch Linux | `paru -S usrfm-bin` |
| Debian, Ubuntu, Fedora | A `.deb` and an `.rpm` file to download |
| Other Linux systems | A script that downloads the program and checks it |
| Nix | `nix run github:usrutils/usrfm` |

Programs from a release need glibc 2.35 or newer: Ubuntu 22.04, Debian 12, Fedora 36 or later.

## macOS and Windows

usrfm has code for both systems, but nobody has built it there yet. If you want to try:

```sh
git clone https://github.com/usrutils/usrfm
cd usrfm
cargo run --release
```

Please [write an issue](https://github.com/usrutils/usrfm/issues) about how it went.

## Before you use it every day

Copying, moving and deleting are tested, but few people have used usrfm so far. Keep a backup of your files. The letters at the end of a [version](../versions.md) say how far you can trust it.

These extra programs are optional:

| Program | For |
|---|---|
| 7-Zip or unrar | Extracting rar files |
| Git | The Git column |
| `pkexec` | "Open as root" on Linux |

## Update

```sh
cd usrfm
git pull
tools/install-linux.sh
```

Your settings stay as they are.

## Remove

Delete the three files from the table above. [Files and privacy](../reference/files.md) lists the folders with your settings and the cache.
