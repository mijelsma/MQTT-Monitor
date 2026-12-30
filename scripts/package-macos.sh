#!/bin/bash
set -euo pipefail
out="$RUNNER_TEMP/package"
app="$out/MQTT Monitor.app"
dmg="$RUNNER_TEMP/MQTT-Monitor.dmg"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create target/{aarch64,x86_64}-apple-darwin/release/mqtt-monitor-desktop -output "$app/Contents/MacOS/MQTT Monitor"
lipo "$app/Contents/MacOS/MQTT Monitor" -verify_arch arm64 x86_64
cp apple/MQTTMonitor/AppIcon.icns "$app/Contents/Resources/AppIcon.icns"
plist="$app/Contents/Info.plist"
cp apple/macos.plist "$plist"
plutil -replace CFBundleIdentifier -string com.micheljelsma.mqttmonitor "$plist"
plutil -replace LSMinimumSystemVersion -string 15.0 "$plist"
plutil -replace CFBundleShortVersionString -string "${MQTT_RELEASE_VERSION%%-*}" "$plist"
plutil -replace CFBundleVersion -string "$MQTT_BUILD_NUMBER" "$plist"
if [[ "$GITHUB_REF_TYPE" == branch ]]; then
  # Exercise the universal bundle and DMG layout without using Apple credentials.
  codesign --force --sign - "$app"
  codesign --verify --deep --strict "$app"
  ln -s /Applications "$out/Applications"
  hdiutil create -volname "MQTT Monitor" -srcfolder "$out" -format UDZO "$dmg"
  python3 scripts/release.py macos "$dmg"
  exit 0
fi
codesign --force --options runtime --timestamp --sign "$MACOS_DEVELOPER_ID_APPLICATION" "$app"
codesign --verify --deep --strict "$app"
notarize() {
  xcrun notarytool submit "$1" --keychain-profile "$MACOS_NOTARY_PROFILE" --keychain "$MACOS_KEYCHAIN" --wait
}
ditto -c -k --keepParent "$app" "$RUNNER_TEMP/app.zip"
notarize "$RUNNER_TEMP/app.zip"
xcrun stapler staple "$app"
spctl --assess --type execute "$app"
ln -s /Applications "$out/Applications"
hdiutil create -volname "MQTT Monitor" -srcfolder "$out" -format UDZO "$dmg"
codesign --timestamp --sign "$MACOS_DEVELOPER_ID_APPLICATION" "$dmg"
notarize "$dmg"
xcrun stapler staple "$dmg"
xcrun stapler validate "$dmg"
python3 scripts/release.py macos "$dmg"
