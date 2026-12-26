#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Arne K.
# SPDX-License-Identifier: EUPL-1.2
#
# Makes usrfm.app from a built usrfm. Runs on macOS only, because it signs the app.
#
# The signature is ad hoc: it has no owner, but Apple processors start nothing without one.
#
# Usage: app.sh BINARY OUT.app

set -euo pipefail

if [[ $# -ne 2 ]]; then
    echo "Usage: app.sh BINARY OUT.app" >&2
    exit 2
fi
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
app=$2
version=$("$root/tools/release-version")
number=$("$root/tools/release-version" --number)

rm -rf -- "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$1" "$app/Contents/MacOS/usrfm"
chmod 755 "$app/Contents/MacOS/usrfm"
cp "$root/assets/logo/usrfm.icns" "$app/Contents/Resources/usrfm.icns"
cp "$root/LICENSE" "$app/Contents/Resources/LICENSE"
sed -e "s/@VERSION@/$version/" -e "s/@NUMBER@/$number/" "$root/packaging/macos/Info.plist" >"$app/Contents/Info.plist"

plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - --identifier org.usrutils.usrfm "$app"
codesign --verify --strict --verbose=2 "$app"
