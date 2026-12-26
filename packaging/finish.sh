#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Arne K.
# SPDX-License-Identifier: EUPL-1.2
#
# Adds the source, the install scripts and SHA256SUMS to the files of a release.
#
# Usage: finish.sh DIST_DIR

set -euo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
dist=$(cd -- "${1:?Usage: finish.sh DIST_DIR}" && pwd)
version=$("$root/tools/release-version")

# Our own archive, because GitHub does not promise that its archives keep their checksum. The AUR
# package builds from it. Git writes the commit into it.
git -C "$root" archive --format=tar --prefix="usrfm-$version/" HEAD |
    gzip -n -9 >"$dist/usrfm-$version-source.tar.gz"
cp "$root/packaging/install.sh" "$root/packaging/install.ps1" "$dist/"

cd "$dist"
rm -f SHA256SUMS
sums=$(sha256sum -- *)
printf '%s\n' "$sums" | tee SHA256SUMS
