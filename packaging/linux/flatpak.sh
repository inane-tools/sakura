#!/bin/sh
# Packs a finished release build as Cherry-VERSION-x86_64.flatpak in the current folder. Its runtime has WebKit, GStreamer and,
# through an extension that comes with it, the decoders for music videos. Install it first:
# flatpak install --user flathub org.gnome.Platform//51
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -n 1 | sed 's/\.0-rc/-rc/') # as releases are named
id=dev.muimi.cherry
runtime=51
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# Nothing is compiled here, so the runtime stands in for its much larger SDK.
flatpak build-init "$work/app" "$id" org.gnome.Platform org.gnome.Platform "$runtime"
files="$work/app/files"
install -D -m 755 -t "$files/bin" "$root/target/release/cherry" "$root/target/release/cherry-sign-in"
install -D -m 644 -t "$files/share/applications" "$root/packaging/linux/$id.desktop"
install -D -m 644 -t "$files/share/metainfo" "$root/packaging/linux/$id.metainfo.xml"
install -D -m 644 "$root/assets/brand/logo.png" "$files/share/icons/hicolor/512x512/apps/$id.png"
install -D -m 644 -t "$files/share/licenses/$id" "$root/LICENSE" "$root/assets/licences.txt"
# In this order: the network and drawing, sound, the keyring for the sign-in, the media panel, the tray (whose name has a
# number in it, so it can't be given in full), Discord, and
# the settings of KDE that the window's frame follows, and those of the Electron app, to import them.
flatpak build-finish "$work/app" --command=cherry \
    --share=network --share=ipc --socket=wayland --socket=fallback-x11 --device=dri \
    --socket=pulseaudio \
    --talk-name=org.freedesktop.secrets \
    --own-name=org.mpris.MediaPlayer2.cherry \
    --talk-name=org.kde.StatusNotifierWatcher --own-name='org.kde.*' \
    --filesystem=xdg-run/discord-ipc-0 --filesystem=xdg-run/app/com.discordapp.Discord:create \
    --filesystem=xdg-config/kdeglobals:ro --filesystem=xdg-config/kwinrc:ro --filesystem=xdg-config/kdedefaults:ro \
    --filesystem=xdg-config/cherry-electron:ro --filesystem=~/.var/app/tools.inane.cherry.electron/config/cherry-electron:ro
flatpak build-export "$work/repo" "$work/app" stable
flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo "$work/repo" "Cherry-$version-x86_64.flatpak" "$id" stable
echo "Cherry-$version-x86_64.flatpak"
