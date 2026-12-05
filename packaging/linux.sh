#!/usr/bin/env bash
# Makes the package for Linux from a program already built: a tar.gz with
# the program, its icon, its entry for the menu of applications and an
# installer for the current user.
#
#   packaging/linux.sh 0.1.0 target/release/woop dist
set -euo pipefail
version=$1 program=$2 out=$3
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
name="woop-$version-linux-x86_64"
dir="$work/$name"
mkdir -p "$dir"
install -m 755 "$program" "$dir/woop"
install -m 644 "$root/crates/woop-app/icons/woop-512.png" "$dir/woop.png"
install -m 644 "$root/packaging/woop.desktop" "$dir/woop.desktop"
install -m 755 "$root/packaging/linux-install.sh" "$dir/install.sh"
install -m 644 "$root/LICENSE" "$dir/LICENSE.txt"
install -m 644 "$root/crates/woop-app/fonts/Inter-LICENSE.txt" "$dir/Inter-LICENSE.txt"
install -m 644 "$root/crates/woop-app/fonts/JetBrainsMono-LICENSE.txt" "$dir/JetBrainsMono-LICENSE.txt"
mkdir -p "$out"
archive="$(cd "$out" && pwd)/$name.tar.gz"
# Owned by root, as numbers, so that unpacking as root gives no one else
# the files.
tar -C "$work" --owner=0 --group=0 --numeric-owner -czf "$archive" "$name"
echo "$archive"
