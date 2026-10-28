#!/bin/sh
# Build Waypoint.app from a release binary, with Cargo.toml's version.
# usage: packaging/macos/bundle.sh [path/to/waypoint] [out dir]
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
bin=${1:-$root/target/release/waypoint}
out=${2:-$root/target}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -n1)
app="$out/Waypoint.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
sed "s|<string>0\.1\.0</string>|<string>$version</string>|g" "$here/Info.plist" > "$app/Contents/Info.plist"
cp "$bin" "$app/Contents/MacOS/waypoint"
cp "$root/assets/icon.icns" "$app/Contents/Resources/icon.icns"
# Ad-hoc signature so Launch Services accepts it as a URL handler (CI
# replaces it with a Developer ID signature when one is configured).
codesign --force --sign - "$app" 2>/dev/null || true
echo "$app"
