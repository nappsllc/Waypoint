#!/usr/bin/env bash
# dist/waypoint-<version>-linux-x86_64.tar.gz: the binary, a desktop entry,
# the icon and an install hint.
set -euo pipefail
cd "$(dirname "$0")/../.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
bin=target/release/waypoint
[ -x "$bin" ] || { echo "error: $bin missing (cargo build --release first)" >&2; exit 1; }

stage="dist/stage-linux/waypoint-$version"
rm -rf dist/stage-linux
mkdir -p "$stage"
cp "$bin" "$stage/waypoint"
cp packaging/linux/waypoint.desktop "$stage/"
cp assets/icon-256.png "$stage/waypoint.png"
cp LICENSE NOTICE THIRD_PARTY_NOTICES.md "$stage/"
cat > "$stage/INSTALL.txt" <<TXT
Waypoint $version (Linux x86_64, X11)

1. Put the binary on your PATH:
       install -Dm755 waypoint ~/.local/bin/waypoint
2. Make it the default browser (writes ~/.local/share/applications/waypoint.desktop):
       waypoint --register
   "waypoint --unregister" gives the default back to the previous browser.

Run "waypoint" with no arguments for Settings.
Needs libX11 and libXrandr (present on every X11 desktop) and xdg-utils.
TXT

mkdir -p dist
tar -C dist/stage-linux -czf "dist/waypoint-$version-linux-x86_64.tar.gz" "waypoint-$version"
echo "wrote dist/waypoint-$version-linux-x86_64.tar.gz"
