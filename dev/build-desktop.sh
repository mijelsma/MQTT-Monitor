#!/bin/bash
set -euo pipefail

cd "$(dirname "$0")/.."
if ! command -v cargo >/dev/null; then
    export PATH="$HOME/.cargo/bin:$PATH"
fi

export CARGO_TARGET_DIR="$PWD/target/gpui"
cargo build --locked --release --manifest-path desktop/Cargo.toml

binary="$CARGO_TARGET_DIR/release/mqtt-monitor-desktop"
if [[ "$(uname -s)" != Darwin ]]; then
    echo "Built $binary"
    exit 0
fi

app="$CARGO_TARGET_DIR/macos/MQTT Monitor GPUI.app"
resources="$app/Contents/Resources"
mkdir -p "$app/Contents/MacOS" "$resources"
cp "$binary" "$app/Contents/MacOS/MQTT Monitor GPUI"
cp apple/MQTTMonitor/AppIcon.icns "$resources/AppIcon.icns"
cp apple/macos.plist "$app/Contents/Info.plist"
plutil -replace CFBundleIdentifier -string com.micheljelsma.mqttmonitor.gpui "$app/Contents/Info.plist"
plutil -replace CFBundleName -string 'MQTT Monitor GPUI' "$app/Contents/Info.plist"
plutil -replace CFBundleExecutable -string 'MQTT Monitor GPUI' "$app/Contents/Info.plist"
plutil -replace LSMinimumSystemVersion -string '15.0' "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
echo "Built $app"
