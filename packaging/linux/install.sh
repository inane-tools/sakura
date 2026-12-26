#!/bin/sh
# Installs or updates the Cherry beside this file, for this user only: in ~/.local, or in the folder given.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
to=${1:-$HOME/.local}
mkdir -p "$to"
to=$(cd "$to" && pwd)
# Each file takes the old one's place only once it is there in full, so an open Cherry isn't disturbed.
put() {
    mkdir -p "$(dirname "$to/$1")"
    cp "$here/$1" "$to/$1.new"
    mv -f "$to/$1.new" "$to/$1"
}
put bin/cherry-sign-in
put bin/cherry
put share/icons/hicolor/512x512/apps/dev.muimi.cherry.png
put share/licenses/cherry/LICENSE
put share/licenses/cherry/licences.txt
# Menus don't all look for programs in ~/.local/bin, so the entry says where this one is.
entry=share/applications/dev.muimi.cherry.desktop
mkdir -p "$to/share/applications"
awk -v at="$to/bin/cherry" '/^Exec=/ { print "Exec=\"" at "\""; next } { print }' "$here/$entry" > "$to/$entry.new"
mv -f "$to/$entry.new" "$to/$entry"
# What a release candidate, called Sakura, left. Its settings are taken over at the first start.
rm -f "$to/bin/sakura" "$to/bin/sakura-sign-in" "$to/share/applications/tools.inane.sakura.desktop" \
    "$to/share/icons/hicolor/512x512/apps/tools.inane.sakura.png" "$to/share/licenses/sakura/LICENSE" "$to/share/licenses/sakura/licences.txt"
echo "Cherry is installed in $to. Open it from the menu, or with $to/bin/cherry"
