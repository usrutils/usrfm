#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Arne K.
# SPDX-License-Identifier: EUPL-1.2
#
# Makes the .deb and .rpm from a built usrfm.
#
# Usage: packages.sh NFPM BINARY ARCH OUT_DIR
#   ARCH is x86_64 or aarch64.

set -euo pipefail

if [[ $# -ne 4 ]]; then
    echo "Usage: packages.sh NFPM BINARY ARCH OUT_DIR" >&2
    exit 2
fi
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
nfpm=$(realpath -- "$1")
binary=$(realpath -- "$2")
arch=$3
mkdir -p -- "$4"
out=$(cd -- "$4" && pwd)
version=$("$root/tools/release-version")

case $arch in
x86_64) NFPM_ARCH=amd64 ;;
aarch64) NFPM_ARCH=arm64 ;;
*)
    echo "packages.sh: unknown processor $arch" >&2
    exit 2
    ;;
esac
# nfpm calls the processors by their Go names and translates them for each format.
export NFPM_ARCH
VERSION=$("$root/tools/release-version" --package)
export VERSION

work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
install -m 755 "$binary" "$work/usrfm"
export BINARY=$work/usrfm

# The paths in nfpm.yaml start at the root of the source.
cd "$root"
for format in deb rpm; do
    "$nfpm" package --config packaging/nfpm.yaml --packager "$format" \
        --target "$out/usrfm-$version-linux-$arch.$format"
done
