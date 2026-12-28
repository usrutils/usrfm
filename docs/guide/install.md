<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: CC-BY-NC-4.0
-->

# Install usrfm

All files are on the [releases page](https://github.com/usrutils/usrfm/releases) on GitHub. If you want to look first, take a [portable version](#portable).

## Linux

This downloads usrfm, compares its checksum and installs it for your user, without root rights:

```sh
curl -fsSL https://github.com/usrutils/usrfm/raw/main/packaging/install.sh | sh
```

Run it again to update. It writes three files:

| File | What it is |
|---|---|
| `~/.local/bin/usrfm` | The program |
| `~/.local/share/applications/org.usrutils.usrfm.desktop` | The entry in your app menu |
| `~/.local/share/icons/hicolor/scalable/apps/org.usrutils.usrfm.svg` | The icon |

There are also packages for the whole system. Install the downloaded file like this:

| System | Command |
|---|---|
| Debian, Ubuntu | `sudo apt install ./FILE.deb` |
| Fedora | `sudo dnf install ./FILE.rpm` |
| Arch, CachyOS, Manjaro | `sudo pacman -U ./FILE.pkg.tar.zst` |

They do not update by themselves. To update, install the newer file.

usrfm needs glibc 2.35 or newer: Ubuntu 22.04, Debian 12, Fedora 36 or later. There are builds for x86_64 and aarch64.

### Default file manager

The script keeps the default file manager you had. To open folders from other programs with usrfm, choose **Settings > Opening files > Make usrfm the default**, or run:

```sh
xdg-mime default org.usrutils.usrfm.desktop inode/directory
```

## Windows

Download `usrfm-…-windows-x86_64-setup.exe` and open it. It installs usrfm for your user, without administrator rights. If you want, it also adds "Open in usrfm" to the right-click menu of folders and the command `usrfm` to your terminal.

The file is not signed, so Windows may say that it protected your PC. Choose **More info** and then **Run anyway**.

## macOS

Download the `.dmg`, open it, and drag usrfm into Applications. Take `aarch64` for a Mac with an Apple processor and `x86_64` for one with an Intel processor. usrfm needs macOS 12 or newer.

The app is not signed by a developer that Apple knows, so macOS blocks the first start. Open **System Settings > Privacy & Security**, scroll down to the message about usrfm and click **Open Anyway**.

The script for Linux works on a Mac too, and macOS does not block what it installs.

Most testing so far was on Linux. If something is wrong on Windows or macOS, please [write an issue](https://github.com/usrutils/usrfm/issues).

## Portable

The files with `portable` in their name need no installation. Unpack one and start usrfm from its folder. Its settings and everything else it writes go into the folder `usrfm-data` next to it, so you can move both to another computer.

Passwords of servers are the exception. They are in the password store of each computer.

A folder with the name `usrfm-data` next to any other usrfm makes that one portable too. On macOS it belongs next to `usrfm.app`. macOS only finds it after you have moved the app once in Finder.

## Extra programs

These are optional:

| Program | For |
|---|---|
| 7-Zip or unrar | Extracting rar files |
| Git | The Git column |
| `pkexec` | "Open as root" on Linux |

## Build it from source

You need [Rust](https://rustup.rs), Git, and the [system packages for GPUI](https://gpui.rs/get-started), the UI framework that usrfm uses.

```sh
git clone https://github.com/usrutils/usrfm
cd usrfm
cargo run --release
```

On Linux, `tools/install-linux.sh` builds usrfm and installs it to the same places as the script above. The first build takes a while because it also compiles GPUI.

## Remove

- **Script:** `curl -fsSL https://github.com/usrutils/usrfm/raw/main/packaging/install.sh | sh -s -- --uninstall`
- **Windows:** like every other program, in the Windows settings under **Apps**
- **macOS:** move usrfm from Applications to the trash
- **Packages:** `sudo apt remove usrfm`, `sudo dnf remove usrfm` or `sudo pacman -R usrfm`

Your settings stay. [Files and privacy](../reference/files.md) lists the folders with them and with the cache.
