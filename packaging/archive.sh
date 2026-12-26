#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Arne K.
# SPDX-License-Identifier: EUPL-1.2
#
# Packs a built usrfm with its licenses for a release.
#
# Usage: archive.sh BINARY SYSTEM ARCH OUT_DIR
#   SYSTEM is linux, macos or windows, ARCH is x86_64 or aarch64.
#
# Makes usrfm-VERSION-SYSTEM-ARCH.tar.gz, on Windows .zip, and next to it:
#   Linux    -portable.tar.gz
#   macOS    .dmg and -portable.zip
#   Windows  -setup.exe and -portable.zip
#
# The portable ones have a folder usrfm-data next to the program, and usrfm then keeps its files
# there.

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

# Turns the finished folder into the portable one.
portable() {
    mv "$dir" "$dir-portable"
    mkdir "$dir-portable/usrfm-data"
    cat >"$dir-portable/usrfm-data/About this folder.txt" <<'END'
usrfm keeps its settings and everything else in this folder, because it is next to the program.
Take both to another computer to have the same usrfm there.

Without this folder, usrfm uses the usual places of the system. Passwords of servers are never in
here. They are in the password store of each computer.
END
}
# The same files give the same archive.
time=${SOURCE_DATE_EPOCH:-$(date +%s)}
linux_tar() {
    tar -C "$work" --sort=name --owner=0 --group=0 --numeric-owner --mode=u=rwX,go=rX \
        --mtime="@$time" -cf - "$1" | gzip -n -9 >"$out/$1.tar.gz"
}

case $system in
linux)
    install -m 755 "$binary" "$dir/usrfm"
    install -m 644 "$root/assets/linux/$id.desktop" "$dir/$id.desktop"
    install -m 644 "$root/assets/logo/usrfm-icon-dark.svg" "$dir/$id.svg"
    linux_tar "$name"
    portable
    linux_tar "$name-portable"
    ;;
macos)
    "$root/packaging/macos/app.sh" "$binary" "$dir/usrfm.app"
    tar -C "$work" -czf "$out/$name.tar.gz" "$name"
    "$root/packaging/macos/dmg.sh" "$dir/usrfm.app" "$out/$name.dmg"
    portable
    # ditto keeps the signature and the permissions.
    ditto -c -k --keepParent "$dir-portable" "$out/$name-portable.zip"
    ;;
windows)
    cp "$binary" "$dir/usrfm.exe"
    (cd "$work" && 7z a -tzip -bd "$name.zip" "$name" >/dev/null)
    mv "$work/$name.zip" "$out/$name.zip"
    number=$("$root/tools/release-version" --number)
    if [[ $number != *.* ]]; then
        number+=.0
    fi
    # Without this, Git Bash takes /DVersion for a path.
    MSYS_NO_PATHCONV=1 "${ISCC:-/c/Program Files (x86)/Inno Setup 6/ISCC.exe}" /Qp \
        "/DVersion=$version" "/DNumber=$number.0.0" \
        "/DSource=$(cygpath -w "$dir")" "/DOut=$(cygpath -w "$out")" \
        "$(cygpath -w "$root/packaging/windows/usrfm.iss")"
    portable
    (cd "$work" && 7z a -tzip -bd "$name-portable.zip" "$name-portable" >/dev/null)
    mv "$work/$name-portable.zip" "$out/"
    ;;
*)
    echo "archive.sh: unknown system $system" >&2
    exit 2
    ;;
esac
