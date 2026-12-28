#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Arne K.
# SPDX-License-Identifier: EUPL-1.2
#
# Downloads nfpm, which makes the packages for Linux, and checks it against the checksums here.
#
# Usage: get-nfpm.sh DIR

set -euo pipefail

dir=${1:?Usage: get-nfpm.sh DIR}
version=2.49.2
case $(uname -m) in
x86_64)
    arch=x86_64
    sum=494554fc9105c0bcea5c5e8e6cb9b4ac155ff5b22f27501c9e9e8d8803ca1c15
    ;;
aarch64)
    arch=arm64
    sum=c8fbda66464c76d0dff238ac6edbca5d818c14b333a10611f7dd9a492b7cefde
    ;;
*)
    echo "get-nfpm.sh: unknown processor $(uname -m)" >&2
    exit 1
    ;;
esac

archive=$dir/nfpm.tar.gz
curl -fsSL --proto '=https' -o "$archive" \
    "https://github.com/goreleaser/nfpm/releases/download/v$version/nfpm_${version}_Linux_$arch.tar.gz"
echo "$sum  $archive" | sha256sum -c -
tar -xzf "$archive" -C "$dir" nfpm
