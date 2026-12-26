#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Arne K.
# SPDX-License-Identifier: EUPL-1.2
#
# Installs usrfm for the current user, or into PREFIX.
#
# Usage: [PREFIX=DIR] install-linux.sh [BINARY]
# Builds usrfm if no BINARY is given.

set -euo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
id=org.usrutils.usrfm

if [[ $# -gt 0 ]]; then
    binary=$1
else
    cargo build --release --locked --manifest-path "$root/Cargo.toml"
    binary=${CARGO_TARGET_DIR:-$root/target}/release/usrfm
fi
if [[ ! -f $binary ]]; then
    echo "install-linux.sh: no such file: $binary" >&2
    exit 1
fi

prefix=${PREFIX:-$HOME/.local}
mkdir -p -- "$prefix"
prefix=$(cd -- "$prefix" && pwd)
apps=$prefix/share/applications
icons=$prefix/share/icons/hicolor

# xdg-mime overlooks usrfm when its entry has quotes, as those of 1-rw and 2-rw had.
is_chosen() {
    awk -v line="inode/directory=$id.desktop" '
        /^\[/ { inside = $0 == "[Default Applications]" }
        inside && index($0, line) == 1 { found = 1 }
        END { exit !found }
    ' "${XDG_CONFIG_HOME:-$HOME/.config}/mimeapps.list" 2>/dev/null
}

default_file_manager() {
    if is_chosen; then
        echo "$id.desktop"
    elif command -v xdg-mime >/dev/null; then
        xdg-mime query default inode/directory 2>/dev/null || true
    fi
}
default=$(default_file_manager)

install -D -m 755 -- "$binary" "$prefix/bin/usrfm"
install -D -m 644 -- "$root/assets/logo/usrfm-icon-dark.svg" "$icons/scalable/apps/$id.svg"

# The desktop entry format unescapes this twice: once as a string, once as a quoted argument.
# A literal % is written as %%.
command=
path=$prefix/bin/usrfm
# These are backslashes, not escaped quotes.
# shellcheck disable=SC1003
for ((i = 0; i < ${#path}; i++)); do
    char=${path:i:1}
    case $char in
        \\) command+='\\\\' ;;
        '"' | '`' | '$') command+='\\'$char ;;
        %) command+=%% ;;
        *) command+=$char ;;
    esac
done
# xdg-mime does not understand quotes, so they are only there when they have to be.
if [[ $path == *[!A-Za-z0-9/._+-]* ]]; then
    command="\"$command\""
fi
mkdir -p -- "$apps"
while IFS= read -r line; do
    if [[ $line == Exec=* ]]; then
        line="Exec=$command %f"
    fi
    printf '%s\n' "$line"
done <"$root/assets/linux/$id.desktop" >"$apps/$id.desktop"
chmod 644 -- "$apps/$id.desktop"

if command -v update-desktop-database >/dev/null; then
    update-desktop-database -q "$apps" || true
fi
if command -v gtk-update-icon-cache >/dev/null; then
    gtk-update-icon-cache -q -t -f "$icons" || true
fi

# Without a choice by the user, the desktop takes the first app that can open folders, and that
# can now be usrfm. Write down the app that was used so far.
if [[ -n $default && $default != "$id.desktop" && $(default_file_manager) != "$default" ]]; then
    # xdg-mime does not create the folder of its settings.
    mkdir -p -- "${XDG_CONFIG_HOME:-$HOME/.config}"
    xdg-mime default "$default" inode/directory || true
    if [[ $(default_file_manager) == "$default" ]]; then
        echo "Kept $default as the default file manager."
    else
        echo "usrfm may now be the default file manager. To change it back, run:" >&2
        echo "  xdg-mime default $default inode/directory" >&2
    fi
fi

echo "Installed usrfm into $prefix"
if [[ :$PATH: != *":$prefix/bin:"* ]]; then
    echo "$prefix/bin is not in PATH, so the command usrfm works only with its full path."
fi
