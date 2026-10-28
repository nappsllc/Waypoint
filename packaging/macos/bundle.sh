#!/bin/sh
# Build Waypoint.app from a release binary.
# usage: packaging/macos/bundle.sh [path/to/waypoint] [out dir]
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
bin=${1:-$root/target/release/waypoint}
out=${2:-$root/target}
app="$out/Waypoint.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$here/Info.plist" "$app/Contents/Info.plist"
cp "$bin" "$app/Contents/MacOS/waypoint"
cp "$root/assets/icon.icns" "$app/Contents/Resources/icon.icns"
# Ad-hoc signature so Launch Services accepts it as a URL handler.
codesign --force --sign - "$app" 2>/dev/null || true
echo "$app"
