# Development

## Desktop

Install [Rust 1.100 or later](https://rustup.rs/) and the native build tools for your platform. On macOS, use Xcode with the Metal toolchain. On Windows, install the Visual Studio C++ desktop workload and Windows SDK.

On Linux, use the [Ubuntu packages listed in the Linux build job](../.github/workflows/release.yml) and a desktop session with X11 or Wayland. See [Linux packaging](../scripts/RELEASING.md#linux-packages) for download formats and checks.

Run the desktop client from the repository root.

```sh
cargo run --locked --manifest-path desktop/Cargo.toml
```

Local and installed desktop builds share the same [settings file](../README.md#settings-and-privacy). Use a separate OS account if you need an isolated profile for migration tests. Development builds have no installer or automatic updates.

For quick type checks, run `cargo check --locked --manifest-path desktop/Cargo.toml`. For a macOS app bundle, choose a profile below. The default is `dev`.

| Command | Use | Bundle under `target/` |
| --- | --- | --- |
| `dev/build-desktop.sh` | Incremental development | `debug/macos/MQTT Monitor.app` |
| `dev/build-desktop.sh performance` | Release optimizations with source line information for profiling | `performance/macos/MQTT Monitor.app` |
| `dev/build-desktop.sh release` | Release with Cargo’s standard optimizations | `release/macos/MQTT Monitor.app` |

To build and open the default bundle on macOS, run

```sh
dev/build-desktop.sh
open "target/debug/macos/MQTT Monitor.app"
```

For the executable alone, use `cargo build --locked --manifest-path desktop/Cargo.toml --profile performance` or replace `--profile performance` with `--release`. The app bundle requires macOS 15 or later. Other desktop platforms have received less testing.

Run Cargo from this repository so it reads `.cargo/config.toml`. The core, desktop app and Xcode use the same `target/` directory. Cargo stores separate artifacts per profile and platform, so the first build of each will still compile dependencies. Development builds retain file and line information for the app and MQTT core. To debug a dependency, override the dependency in Cargo’s profile settings.

The default limit is six parallel jobs. Override it for one invocation with `CARGO_BUILD_JOBS=4 dev/build-desktop.sh`. To inspect build times, add `--timings` to a Cargo build and open `target/cargo-timings/cargo-timing.html`.

## Tests

Run the following from the repository root. The release script tests require Python 3.11 or later and OpenSSL 3.

```sh
cargo test --locked --lib
cargo test --locked --manifest-path desktop/Cargo.toml
python3 -m unittest discover -s scripts
```

See [desktop releases](../scripts/RELEASING.md) for signing, packaging and upgrade checks.

### Local broker tests

Start two Mosquitto instances in separate terminals using `mosquitto -c dev/mosquitto.conf` and `mosquitto -c dev/mosquitto-perf.conf`. Use disposable local brokers on ports 1883 and 1884. The tests publish messages.

```sh
cargo test --locked --test local_broker -- --ignored --test-threads=1
cargo test --locked --manifest-path desktop/Cargo.toml -- --ignored --test-threads=1
```

## iPadOS preview

The iPad app runs the same Rust workspace as the desktop app. It uses UIKit and Metal through GPUI, with a separate bundle ID and settings. The SwiftUI prototype still builds independently with `dev/build-apple.sh`.

On an Apple silicon Mac with Xcode and the iOS SDK installed, run the following from the repository root.

```sh
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
open apple/MQTTMonitor.xcodeproj
```

Select an iPad simulator or a paired iPad running iPadOS 17 or later and choose **Product → Run**. For a physical device, select your development team under **Signing & Capabilities** first. Xcode runs `dev/build-ipad.sh` to build the Rust executable and handles packaging and signing.

The default broker is `127.0.0.1:1884`. On a real iPad, edit the profile under **Settings → Brokers** to use the broker’s reachable host and port. Allow local network access for LAN brokers. TLS server verification uses the iPad trust store. Custom CA and client certificate file selection are unavailable in this preview.

Below 680 points of available width, tap a leaf topic to open the inspector and use **Topics** to return. The iPad bundle includes [Noto Sans](../desktop/fonts/NotoSans-LICENSE) and [Fira Mono](../desktop/fonts/FiraMono-LICENSE) under the SIL Open Font License.

## Performance

These measurements come from an earlier Rust build running on an Apple M1 Pro with 16 GiB of RAM.

| Payload size | Live messages processed per second |
| --- | ---: |
| 256 B | 1,466,485 |
| 32 KiB | 120,791 |
| 1 MiB | 4,244 |

These are medians of two short runs per payload size, using MQTT 5 with QoS 1 over a direct local TCP connection. The real monitor window was open with 2,050 topic-tree rows expanded. All frames sent in these runs were acknowledged and processed. The source, connection, payload size, history settings, and hardware affect the result. These measurements predate later changes to broker connections and history, so they are not a benchmark of the current release.
