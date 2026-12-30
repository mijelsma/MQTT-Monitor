#!/usr/bin/env bash
# Run from the repository root after building the Linux x86_64 release.
set -euo pipefail

version="${MQTT_RELEASE_VERSION:?Set MQTT_RELEASE_VERSION}"
test "$(dpkg --print-architecture)" = amd64
out="$PWD/dist/github-release"
prefix="mqtt-monitor-$version-linux"
app_id=com.micheljelsma.mqttmonitor
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
pkg="$work/package"
mkdir -p "$out" "$pkg/DEBIAN" "$pkg/usr/share/applications" "$work/debian"

install -Dm755 target/release/mqtt-monitor-desktop "$pkg/usr/bin/mqtt_monitor"
strip --strip-unneeded "$pkg/usr/bin/mqtt_monitor"
install -Dm644 LICENSE "$pkg/usr/share/doc/mqtt-monitor/copyright"
install -Dm644 apple/GPUI.xcassets/AppIcon.appiconset/AppIcon.png \
    "$pkg/usr/share/icons/hicolor/1024x1024/apps/$app_id.png"

desktop="$pkg/usr/share/applications/$app_id.desktop"
cat > "$desktop" <<EOF
[Desktop Entry]
Type=Application
Name=MQTT Monitor
Comment=Explore MQTT topics, messages and device logs
Exec=/usr/bin/mqtt_monitor
Icon=$app_id
StartupWMClass=$app_id
Terminal=false
Categories=Network;
EOF
desktop-file-validate "$desktop"

# Include linked libraries as well as graphics backends loaded at runtime.
cat > "$work/debian/control" <<'EOF'
Source: mqtt-monitor
Section: net
Priority: optional
Maintainer: Michel Jelsma <mijelsma@users.noreply.github.com>

Package: mqtt-monitor
Architecture: amd64
Description: MQTT desktop client for inspecting messages and device logs
EOF
deps=$(cd "$work" && dpkg-shlibdeps -O -e"package/usr/bin/mqtt_monitor")
[[ "$deps" == shlibs:Depends=* ]]
# Debian sorts ~rc.1 before the final version.
cat > "$pkg/DEBIAN/control" <<EOF
Package: mqtt-monitor
Version: ${version/-/~}
Architecture: amd64
Section: net
Priority: optional
Maintainer: Michel Jelsma <mijelsma@users.noreply.github.com>
Homepage: https://github.com/mijelsma/MQTT-Monitor
Depends: ${deps#shlibs:Depends=}, libvulkan1, libegl1, libwayland-client0, libwayland-cursor0, libxcb1, fonts-dejavu-core
Recommends: xdg-desktop-portal
Description: MQTT desktop client for inspecting messages and device logs
EOF
dpkg-deb --root-owner-group --build "$pkg" "$out/$prefix-amd64.deb"
dpkg-deb --info "$out/$prefix-amd64.deb"
dpkg-deb --extract "$out/$prefix-amd64.deb" "$work/check"
test -x "$work/check/usr/bin/mqtt_monitor"

# Keep the executable at the root of the ZIP, as in the 1.x Linux downloads.
zip -qj "$work/download.zip" "$pkg/usr/bin/mqtt_monitor" LICENSE
mv "$work/download.zip" "$out/$prefix.zip"
unzip -q "$out/$prefix.zip" -d "$work/portable"
test -x "$work/portable/mqtt_monitor"
cmp "$work/check/usr/bin/mqtt_monitor" "$work/portable/mqtt_monitor"
cd "$out"
sha256sum "$prefix-amd64.deb" "$prefix.zip" > "$prefix.sha256"
