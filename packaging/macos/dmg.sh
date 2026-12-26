#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Arne K.
# SPDX-License-Identifier: EUPL-1.2
#
# Makes the disk image with usrfm.app next to a link to Applications. Runs on macOS only.
#
# Usage: dmg.sh APP OUT.dmg

set -euo pipefail

if [[ $# -ne 2 ]]; then
    echo "Usage: dmg.sh APP OUT.dmg" >&2
    exit 2
fi
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
app=$1
out=$2
volume=usrfm
work=$(mktemp -d)
mounted=
clean_up() {
    if [[ -n $mounted ]]; then
        hdiutil detach "$mounted" -force -quiet || true
    fi
    rm -rf -- "$work"
}
trap clean_up EXIT

mkdir -p "$work/files/.background"
ditto "$app" "$work/files/usrfm.app"
ln -s /Applications "$work/files/Applications"
cp "$root/assets/logo/usrfm.icns" "$work/files/.VolumeIcon.icns"
# One file with both sizes, for normal and for Retina screens.
tiffutil -cathidpicheck "$root/packaging/macos/dmg.png" "$root/packaging/macos/dmg@2x.png" \
    -out "$work/files/.background/usrfm.tiff"

hdiutil create -quiet -volname "$volume" -srcfolder "$work/files" -fs HFS+ -format UDRW "$work/usrfm.dmg"
mounted=$(hdiutil attach "$work/usrfm.dmg" -readwrite -noverify -noautoopen | grep -Eo '/Volumes/.*$' | head -n 1)
name=$(basename "$mounted")

# Finder writes down how the window looks. It is not always awake yet on a fresh machine.
arrange() {
    osascript - "$name" <<'SCRIPT'
on run arguments
    tell application "Finder"
        tell disk (item 1 of arguments)
            open
            set current view of container window to icon view
            set toolbar visible of container window to false
            set statusbar visible of container window to false
            set the bounds of container window to {200, 120, 860, 568}
            set options to the icon view options of container window
            set arrangement of options to not arranged
            set icon size of options to 112
            set text size of options to 13
            set background picture of options to file ".background:usrfm.tiff"
            set position of item "usrfm.app" of container window to {170, 220}
            set position of item "Applications" of container window to {490, 220}
            update without registering applications
            delay 2
            close
        end tell
    end tell
end run
SCRIPT
}
done=
for _ in 1 2 3; do
    if arrange; then
        done=yes
        break
    fi
    sleep 5
done
if [[ -z $done ]]; then
    echo "dmg.sh: Finder did not arrange the window, so it has no background" >&2
fi

if command -v SetFile >/dev/null; then
    SetFile -a C "$mounted"
fi
rm -rf -- "$mounted/.fseventsd" "$mounted/.Trashes"
sync
for _ in 1 2 3 4 5; do
    if hdiutil detach "$mounted" -quiet; then
        mounted=
        break
    fi
    sleep 3
done
[[ -z $mounted ]] || hdiutil detach "$mounted" -force -quiet
mounted=

rm -f -- "$out"
hdiutil convert "$work/usrfm.dmg" -quiet -format UDZO -imagekey zlib-level=9 -o "$out"
codesign --force --sign - "$out"
hdiutil verify -quiet "$out"
