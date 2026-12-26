#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Arne K.
# SPDX-License-Identifier: EUPL-1.2
#
# Packs a built usrfm with its licenses for a release.
#
# Usage: archive.sh BINARY SYSTEM ARCH OUT_DIR
#   SYSTEM is linux, macos or windows, ARCH is x86_64 or aarch64.
#
# Makes usrfm-VERSION-SYSTEM-ARCH.tar.gz, on Windows .zip. On macOS there is also .app.zip with
# only the app in it.

set -euo pipefail

if [[ $# -ne 4 ]]; then
    echo "Usage: archive.sh BINARY SYSTEM ARCH OUT_DIR" >&2
    exit 2
fi
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
binary=$1 system=$2 arch=$3
mkdir -p -- "$4"
out=$(cd -- "$4" && pwd)
id=org.usrutils.usrfm
version=$("$root/tools/release-version")
name=usrfm-$version-$system-$arch

work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
dir=$work/$name
mkdir -p "$dir"
cp -R "$root/LICENSE" "$root/LICENSE.de" "$root/LICENSES" "$root/README.md" "$root/REUSE.toml" "$dir/"

case $system in
linux)
    install -m 755 "$binary" "$dir/usrfm"
    install -m 644 "$root/assets/linux/$id.desktop" "$dir/$id.desktop"
    install -m 644 "$root/assets/logo/usrfm-icon-dark.svg" "$dir/$id.svg"
    # The same files give the same archive.
    time=${SOURCE_DATE_EPOCH:-$(date +%s)}
    tar -C "$work" --sort=name --owner=0 --group=0 --numeric-owner --mode=u=rwX,go=rX \
        --mtime="@$time" -cf - "$name" | gzip -n -9 >"$out/$name.tar.gz"
    ;;
macos)
    "$root/packaging/macos/app.sh" "$binary" "$dir/usrfm.app"
    tar -C "$work" -czf "$out/$name.tar.gz" "$name"
    # ditto keeps the signature and the permissions.
    ditto -c -k --keepParent "$dir/usrfm.app" "$out/$name.app.zip"
    ;;
windows)
    cp "$binary" "$dir/usrfm.exe"
    (cd "$work" && 7z a -tzip -bd "$name.zip" "$name" >/dev/null)
    mv "$work/$name.zip" "$out/$name.zip"
    ;;
*)
    echo "archive.sh: unknown system $system" >&2
    exit 2
    ;;
esac
