#!/bin/bash
set -euo pipefail

cd "$(dirname "$0")/.."
if ! command -v cargo >/dev/null; then
    export PATH="$HOME/.cargo/bin:$PATH"
fi

platform=${1:-macos}
bindings="$PWD/target/apple-bindings"
source_dir="$PWD/apple/MQTTMonitor"
case "$platform" in
    macos)
        sdk=macosx
        rust_target=$(rustc -vV | sed -n 's/^host: //p')
        swift_target="${rust_target%%-*}-apple-macosx14.0"
        ;;
    ios-simulator)
        sdk=iphonesimulator
        rust_target=aarch64-apple-ios-sim
        swift_target=arm64-apple-ios17.0-simulator
        ;;
    *)
        echo 'Usage: dev/build-apple.sh [macos|ios-simulator]' >&2
        exit 2
        ;;
esac

cargo build --locked --release --lib --features apple
mkdir -p "$bindings"
cargo run --locked --features bindgen --bin generate-swift-bindings -- \
    generate --language swift --no-format --out-dir "$bindings" "$PWD/target/release/libmqtt_monitor.dylib"

rust_library="$PWD/target/release/libmqtt_monitor.a"
if [[ "$platform" == ios-simulator ]]; then
    cargo build --locked --release --lib --features apple --target "$rust_target"
    rust_library="$PWD/target/$rust_target/release/libmqtt_monitor.a"
fi

app="$PWD/target/apple/$platform/MQTT Monitor.app"
if [[ "$platform" == macos ]]; then
    executable_dir="$app/Contents/MacOS"
    info_dir="$app/Contents"
    mkdir -p "$app/Contents/Resources"
    cp "$source_dir/AppIcon.icns" "$app/Contents/Resources/AppIcon.icns"
else
    executable_dir="$app"
    info_dir="$app"
fi
mkdir -p "$executable_dir"
cp "apple/$platform.plist" "$info_dir/Info.plist"

xcrun --sdk "$sdk" swiftc \
    -O -swift-version 6 -target "$swift_target" -sdk "$(xcrun --sdk "$sdk" --show-sdk-path)" \
    -module-name MQTTMonitor -I "$bindings" -Xcc "-fmodule-map-file=$bindings/mqtt_monitorFFI.modulemap" -Xlinker -dead_strip \
    "$source_dir"/*.swift "$bindings/mqtt_monitor.swift" "$rust_library" \
    -o "$executable_dir/MQTT Monitor"

codesign --force --sign - "$app"
echo "Built $app"
