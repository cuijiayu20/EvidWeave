#!/bin/sh
# Run after package-macos.sh release on an Apple Silicon Mac.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -n1)
bundle="${CARGO_TARGET_DIR:-target}/release/EvidWeave.app"
out="$PWD/EvidWeave-$version-macOS-arm64.dmg"
[ "$(uname -m)" = arm64 ] && [ -n "$version" ] && [ -d "$bundle" ] || exit 1

# Use a private staging folder and verify the finished disk image read-only.
stage=$(mktemp -d)
cleanup() {
    if [ -d "$stage/mount/EvidWeave.app" ]; then
        hdiutil detach "$stage/mount" -quiet || return
    fi
    rm -rf "$stage"
}
trap cleanup EXIT
mkdir "$stage/disk" "$stage/mount"
ditto "$bundle" "$stage/disk/EvidWeave.app"
ln -s /Applications "$stage/disk/Applications"
hdiutil create -ov -format UDZO -fs HFS+ -volname "研脉 $version" -srcfolder "$stage/disk" "$out"
hdiutil verify "$out"
hdiutil attach -readonly -nobrowse -mountpoint "$stage/mount" "$out"
app="$stage/mount/EvidWeave.app"
[ "$(readlink "$stage/mount/Applications")" = /Applications ]
[ "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist")" = "$version" ]
test -f "$app/Contents/Resources/python/rc/recorder.py"
codesign --verify --strict "$app"
[ "$("$app/Contents/MacOS/rc-cli" --version)" = "rc-cli $version" ]
echo "Verified macOS $version DMG: app, Applications link, signature and CLI."
