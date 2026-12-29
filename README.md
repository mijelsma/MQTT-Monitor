# MQTT Monitor

MQTT Monitor is a native desktop client for exploring MQTT traffic. It is built in **Rust**, with a [GPUI Kit](https://gpui-kit.com/) desktop interface and an asynchronous MQTT engine.

Connect to your brokers, follow messages as they arrive, inspect payloads and history, and publish messages from one workspace.

## Features

- Connect to multiple brokers and organize saved profiles into groups.
- Use MQTT 3.1.1 or MQTT 5, multiple subscriptions, and configurable QoS.
- Authenticate with a username and password, or configure TLS with a custom CA and client certificate.
- Browse and search a live topic tree, inspect JSON and other payloads, and keep configurable message history per subscription.
- Publish messages, save shortcuts, use variables, and chart numeric values.
- Choose light or dark mode, theme colors, panel layout, and connection behavior at startup.
- Import broker profiles, charts, global shortcuts, and variables from the earlier Flutter app on macOS.

## Performance

An earlier Rust/GPUI measurement build processed the following message rates on an Apple M1 Pro with 16 GiB RAM:

| Payload size | Live messages processed per second |
| --- | ---: |
| 256 B | 1,466,485 |
| 32 KiB | 120,791 |
| 1 MiB | 4,244 |

These are medians of two short runs per payload size, using MQTT 5 with QoS 1 over a direct local TCP connection. The real monitor window was open with 2,050 topic-tree rows expanded. All frames sent in these runs were acknowledged and processed. The source, connection, payload size, history settings, and hardware affect the result. These measurements predate later changes to broker connections and history, so they are not a benchmark of the current release.

## Build from source

Install [Rust 1.100 or later](https://rustup.rs/), clone the repository, and run:

```sh
git clone https://github.com/mijelsma/MQTT-Monitor.git
cd MQTT-Monitor
cargo run --locked --manifest-path desktop/Cargo.toml
```

For an optimized build:

```sh
cargo build --locked --release --manifest-path desktop/Cargo.toml
```

On macOS 15 or later, `dev/build-desktop.sh` builds a local app bundle at `target/gpui/macos/MQTT Monitor GPUI.app`. The desktop application has been developed and measured on macOS; other platforms have not received the same release validation.

### iPadOS preview (GPUI)

The iPad app runs the same Rust workspace as the desktop app. It uses UIKit and Metal through GPUI, with a separate bundle ID and settings. The SwiftUI prototype still builds independently with `dev/build-apple.sh`.

On an Apple silicon Mac with Xcode and the iOS SDK installed, run the following from the repository root.

```sh
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
open apple/MQTTMonitorGPUI.xcodeproj
```

Select an iPad simulator or a paired iPad running iPadOS 17 or later and choose **Product → Run**. For a physical device, select your development team under **Signing & Capabilities** first. Xcode runs `dev/build-ipad.sh` to build the Rust executable and handles packaging and signing.

The default broker is `127.0.0.1:1884`. On a real iPad, edit the profile under **Settings → Brokers** to use the broker’s reachable host and port. Allow local network access for LAN brokers. Passwords use Keychain. TLS server verification uses the iPad trust store. Custom CA and client certificate file selection are unavailable in this preview.

Below 680 points of available width, tap a leaf topic to open the inspector and use **Topics** to return. The iPad bundle includes [Noto Sans](desktop/fonts/NotoSans-LICENSE) and [Fira Mono](desktop/fonts/FiraMono-LICENSE) under the SIL Open Font License.

## Issues and support

Found a bug or have a feature request? [Open an issue](https://github.com/mijelsma/MQTT-Monitor/issues) and include your operating system, the steps to reproduce it, and any relevant error messages.

If MQTT Monitor is useful to you, you can [support its development on Ko-fi](https://ko-fi.com/micheljelsma).

## License

MQTT Monitor is licensed under the [GNU Affero General Public License v3.0](LICENSE).
