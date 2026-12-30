#!/bin/bash
set -euo pipefail

cd "$(dirname "$0")/.."
if ! command -v cargo >/dev/null; then
    export PATH="$HOME/.cargo/bin:$PATH"
fi

profile=${1:-dev}
case "$profile" in
    dev) output=debug ;;
    performance|release) output="$profile" ;;
    *) echo "Usage: $0 [dev|performance|release]" >&2; exit 2 ;;
esac

target_dir=${CARGO_TARGET_DIR:-"$PWD/target"}
cargo build --locked --profile "$profile" --manifest-path desktop/Cargo.toml

binary="$target_dir/$output/mqtt-monitor-desktop"
if [[ "$(uname -s)" != Darwin ]]; then
    echo "Built $binary"
    exit 0
fi

app="$target_dir/$output/macos/MQTT Monitor.app"
resources="$app/Contents/Resources"
mkdir -p "$app/Contents/MacOS" "$resources"
cp "$binary" "$app/Contents/MacOS/MQTT Monitor"
cp apple/MQTTMonitor/AppIcon.icns "$resources/AppIcon.icns"
cp apple/macos.plist "$app/Contents/Info.plist"
plutil -replace CFBundleIdentifier -string com.micheljelsma.mqttmonitor.dev "$app/Contents/Info.plist"
plutil -replace LSMinimumSystemVersion -string '15.0' "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
echo "Built $app"
