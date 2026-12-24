#!/bin/sh
# Installs or updates the Sakura beside this file, for this user only: in ~/.local, or in the folder given.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
to=${1:-$HOME/.local}
mkdir -p "$to"
to=$(cd "$to" && pwd)
# Each file takes the old one's place only once it is there in full, so an open Sakura isn't disturbed.
put() {
    mkdir -p "$(dirname "$to/$1")"
    cp "$here/$1" "$to/$1.new"
    mv -f "$to/$1.new" "$to/$1"
}
put bin/sakura-sign-in
put bin/sakura
put share/icons/hicolor/512x512/apps/tools.inane.sakura.png
put share/licenses/sakura/LICENSE
put share/licenses/sakura/licences.txt
# Menus don't all look for programs in ~/.local/bin, so the entry says where this one is.
entry=share/applications/tools.inane.sakura.desktop
mkdir -p "$to/share/applications"
awk -v at="$to/bin/sakura" '/^Exec=/ { print "Exec=\"" at "\""; next } { print }' "$here/$entry" > "$to/$entry.new"
mv -f "$to/$entry.new" "$to/$entry"
echo "Sakura is installed in $to. Open it from the menu, or with $to/bin/sakura"
