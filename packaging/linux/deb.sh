#!/usr/bin/env bash
# dist/waypoint_<version>_amd64.deb from target/release/waypoint.
set -euo pipefail
cd "$(dirname "$0")/../.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
bin=target/release/waypoint
[ -x "$bin" ] || { echo "error: $bin missing (cargo build --release first)" >&2; exit 1; }

stage="dist/stage-deb"
rm -rf "$stage"
mkdir -p "$stage/DEBIAN"
install -Dm755 "$bin" "$stage/usr/bin/waypoint"
install -Dm644 packaging/linux/waypoint.desktop "$stage/usr/share/applications/waypoint.desktop"
install -Dm644 packaging/linux/waypoint-128.png "$stage/usr/share/icons/hicolor/128x128/apps/waypoint.png"
install -Dm644 assets/icon-256.png "$stage/usr/share/icons/hicolor/256x256/apps/waypoint.png"
install -Dm644 LICENSE "$stage/usr/share/doc/waypoint/copyright"
install -Dm644 NOTICE "$stage/usr/share/doc/waypoint/NOTICE"
install -Dm644 THIRD_PARTY_NOTICES.md "$stage/usr/share/doc/waypoint/THIRD_PARTY_NOTICES.md"

cat > "$stage/DEBIAN/control" <<CTL
Package: waypoint
Version: $version
Section: web
Priority: optional
Architecture: amd64
Maintainer: PowerNapps <noreply@github.com>
Homepage: https://github.com/nappsllc/waypoint
Depends: libx11-6, libxrandr2, xdg-utils
Installed-Size: $(du -sk "$stage/usr" | cut -f1)
Description: open every link in the right browser and profile
 Waypoint registers as the default browser and sends each link to a
 browser profile by rules (the site, or the app the link came from), or
 asks with a small picker. Sign-in chains stay in one profile.
CTL

# The menu and the "Default applications" lists pick up the new entry.
cat > "$stage/DEBIAN/postinst" <<'SH'
#!/bin/sh
set -e
command -v update-desktop-database >/dev/null && update-desktop-database -q /usr/share/applications || true
SH
cp "$stage/DEBIAN/postinst" "$stage/DEBIAN/postrm"
chmod 755 "$stage/DEBIAN/postinst" "$stage/DEBIAN/postrm"

mkdir -p dist
dpkg-deb --build --root-owner-group "$stage" "dist/waypoint_${version}_amd64.deb"
echo "wrote dist/waypoint_${version}_amd64.deb"
