#!/usr/bin/env bash
# Package dist/Waypoint.app (from bundle.sh, signed by CI before this runs):
#   dist/waypoint-<version>-macos-universal.zip
#   dist/waypoint-<version>-macos-universal.dmg   (drag-to-Applications layout)
set -euo pipefail
cd "$(dirname "$0")/../.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
app="dist/Waypoint.app"
[ -d "$app" ] || { echo "error: $app missing (run packaging/macos/bundle.sh first)" >&2; exit 1; }

(cd dist && ditto -c -k --keepParent Waypoint.app "waypoint-$version-macos-universal.zip")

staging="dist/dmg-staging"
rm -rf "$staging"
mkdir -p "$staging"
cp -R "$app" "$staging/"
ln -s /Applications "$staging/Applications"
hdiutil create -volname "Waypoint $version" -srcfolder "$staging" -ov -format UDZO \
  "dist/waypoint-$version-macos-universal.dmg"
rm -rf "$staging"
echo "wrote dist/waypoint-$version-macos-universal.zip and .dmg"
