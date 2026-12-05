#!/usr/bin/env bash
# Makes the package for macOS from the programs already built for Apple
# silicon and Intel: Woop.app, signed for this machine only (no developer
# identity), in a zip.
#
#   packaging/macos.sh 0.1.0 target/aarch64-apple-darwin/release/woop \
#     target/x86_64-apple-darwin/release/woop dist
set -euo pipefail
version=$1 arm=$2 intel=$3 out=$4
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
app="$work/Woop.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create -output "$app/Contents/MacOS/woop" "$arm" "$intel"
sed "s/@VERSION@/$version/g" "$root/packaging/Info.plist" > "$app/Contents/Info.plist"

# The icon in each size macOS asks for.
icons="$work/woop.iconset"
mkdir "$icons"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" "$root/crates/woop-app/icons/woop-512.png" \
    --out "$icons/icon_${size}x${size}.png" > /dev/null
  double=$((size * 2))
  if [ "$double" -le 512 ]; then
    sips -z "$double" "$double" "$root/crates/woop-app/icons/woop-512.png" \
      --out "$icons/icon_${size}x${size}@2x.png" > /dev/null
  fi
done
iconutil -c icns -o "$app/Contents/Resources/woop.icns" "$icons"
cp "$root/LICENSE" "$app/Contents/Resources/LICENSE.txt"
cp "$root/crates/woop-app/fonts/Inter-LICENSE.txt" "$app/Contents/Resources/"
cp "$root/crates/woop-app/fonts/JetBrainsMono-LICENSE.txt" "$app/Contents/Resources/"

# Apple silicon runs nothing unsigned; without an identity, this signature
# only proves that the bundle is whole.
codesign --force --deep --sign - "$app"
codesign --verify --deep --strict "$app"

mkdir -p "$out"
zip="$(cd "$out" && pwd)/woop-$version-macos-universal.zip"
rm -f "$zip"
ditto -c -k --keepParent "$app" "$zip"
echo "$zip"
