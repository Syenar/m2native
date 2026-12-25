#!/usr/bin/env bash
# Build m2native.app from a release build and zip it:
#
#   packaging/macos/bundle.sh TARGET VERSION OUT_DIR
#
# The bundle opens m2launch's window (Contents/MacOS/m2launch, which finds
# m2 and the tools next to it); README.md and LICENSE go to Resources, with
# the icon drawn by make_icon.py. Signed ad hoc only (`codesign --sign -`):
# no certificate, so Gatekeeper still asks on first open (right-click, Open).
# The zip is m2native-TARGET-app.zip, beside the updater's tar.gz, which
# stays the archive release installs update from. A bundle has no release
# manifest, so the updater leaves it alone (download a newer one instead).
set -euo pipefail
target=$1
version=$2
out=$3
here=$(cd "$(dirname "$0")" && pwd)
bin="target/$target/release"
work=$(mktemp -d)
app="$work/m2native.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
for p in m2launch m2 m2tool m2view m2net m2relay; do
  cp "$bin/$p" "$app/Contents/MacOS/"
done
cp README.md LICENSE "$app/Contents/Resources/"
sed "s/@VERSION@/$version/g" "$here/Info.plist" > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
printf 'APPL????' > "$app/Contents/PkgInfo"

# The icon: one 1024 drawing scaled to every size an .iconset holds.
python3 "$here/make_icon.py" "$work/icon.png" 1024
set_dir="$work/m2native.iconset"
mkdir -p "$set_dir"
for s in 16 32 128 256 512; do
  sips -z $s $s "$work/icon.png" --out "$set_dir/icon_${s}x${s}.png" >/dev/null
  d=$((s * 2))
  sips -z $d $d "$work/icon.png" --out "$set_dir/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$set_dir" -o "$app/Contents/Resources/m2native.icns"

# Ad-hoc signatures: the helpers first, then the bundle (its main program).
for p in m2 m2tool m2view m2net m2relay; do
  codesign --force --sign - --timestamp=none "$app/Contents/MacOS/$p"
done
codesign --force --sign - --timestamp=none "$app"
codesign --verify --deep --strict --verbose=2 "$app"

mkdir -p "$out"
zip="$out/m2native-$target-app.zip"
ditto -c -k --sequesterRsrc --keepParent "$app" "$zip"
rm -rf "$work"
ls -l "$zip"
