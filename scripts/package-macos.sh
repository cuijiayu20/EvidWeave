#!/bin/sh
# Build a standalone macOS application for the current architecture.
set -eu
cd "$(dirname "$0")/.."
profile=${1:-release}
case "$profile" in
    debug) cargo build --locked -p rc-app -p rc-cli ;;
    release) cargo build --locked -p rc-app -p rc-cli --release ;;
    *) echo 'usage: scripts/package-macos.sh [release|debug]' >&2; exit 2 ;;
esac
build_dir="${CARGO_TARGET_DIR:-target}/$profile"
bundle="$build_dir/EvidWeave.app"
mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources"
install -m 755 "$build_dir/rc-app" "$bundle/Contents/MacOS/EvidWeave"
install -m 755 "$build_dir/rc-cli" "$bundle/Contents/MacOS/rc-cli"
strip -x "$bundle/Contents/MacOS/EvidWeave" "$bundle/Contents/MacOS/rc-cli"
mkdir -p "$bundle/Contents/Resources/python/rc"
cp python/rc/__init__.py python/rc/recorder.py "$bundle/Contents/Resources/python/rc/"
mkdir -p "$bundle/Contents/Resources/skills"
cp -R skills/evidweave-cli "$bundle/Contents/Resources/skills/"
cp crates/rc-app/assets/ResearchCanvas.icns "$bundle/Contents/Resources/"
cp crates/rc-app/assets/Info.plist "$bundle/Contents/Info.plist"
codesign --force --sign - "$bundle/Contents/MacOS/rc-cli"
codesign --force --sign - "$bundle"
printf '%s\n' "$bundle"
