#!/bin/bash
# Invoked by the iPad app target. Xcode handles the bundle, signing and installation.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

case "$PLATFORM_NAME" in
    iphonesimulator) target=aarch64-apple-ios-sim ;;
    iphoneos) target=aarch64-apple-ios ;;
    *) echo "error: Unsupported platform $PLATFORM_NAME" >&2; exit 1 ;;
esac
case "$CONFIGURATION" in
    Debug) profile=dev; output=debug ;;
    Release) profile=release; output=release ;;
    *) echo "error: Unknown configuration $CONFIGURATION" >&2; exit 1 ;;
esac

# Let Cargo select the macOS SDK for build scripts and the iOS SDK for the app.
unset SDKROOT
export CARGO_TARGET_DIR="$PWD/desktop/target"
export CARGO_PROFILE_DEV_DEBUG=0
cargo build --locked --manifest-path desktop/Cargo.toml --target "$target" --profile "$profile"
install -m 755 "$CARGO_TARGET_DIR/$target/$output/mqtt-monitor-desktop" "$TARGET_BUILD_DIR/$EXECUTABLE_PATH"
