#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Arne K.
# SPDX-License-Identifier: EUPL-1.2
#
# Takes pictures of the disk image and of usrfm on a build machine, because nobody looks at it.
#
# Usage: pictures.sh DIST_DIR OUT_DIR

set -euo pipefail

dist=$1 out=$2
mkdir -p "$out"
work=$(mktemp -d)

mounted=$(hdiutil attach "$dist"/*.dmg -noautoopen | grep -Eo '/Volumes/.*$' | head -n 1)
open "$mounted"
sleep 6
screencapture -x "$out/dmg.png"
osascript -e 'tell application "Finder" to close every window' || true

ditto "$mounted/usrfm.app" "$work/usrfm.app"
hdiutil detach "$mounted" -quiet || true
for page in "$HOME" --settings; do
    "$work/usrfm.app/Contents/MacOS/usrfm" "$page" >"$out/log-$(basename -- "$page").txt" 2>&1 &
    program=$!
    sleep 10
    screencapture -x "$out/usrfm-$(basename -- "$page").png"
    if ! kill "$program"; then
        echo "usrfm has ended by itself" >&2
    fi
done
