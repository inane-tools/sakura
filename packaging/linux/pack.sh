#!/bin/sh
# Packs a finished release build as Sakura-VERSION-linux-x86_64.tar.gz in the current folder. Its folders are laid out
# like ~/.local, where its install.sh puts them.
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -n 1 | sed 's/\.0-rc/-rc/') # as releases are named
name="Sakura-$version-linux-x86_64"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
install -D -m 755 -t "$work/$name/bin" "$root/target/release/sakura" "$root/target/release/sakura-sign-in"
install -D -m 644 -t "$work/$name/share/applications" "$root/packaging/linux/tools.inane.sakura.desktop"
install -D -m 644 "$root/assets/brand/logo.png" "$work/$name/share/icons/hicolor/512x512/apps/tools.inane.sakura.png"
install -D -m 644 -t "$work/$name/share/licenses/sakura" "$root/LICENSE" "$root/assets/licences.txt"
install -m 755 -t "$work/$name" "$root/packaging/linux/install.sh"
tar -czf "$name.tar.gz" -C "$work" "$name"
echo "$name.tar.gz"
