# MQTT Monitor

Choose **Settings → Appearance → Language** to follow your system language (Dutch or English, with English as fallback), or select a language explicitly. Changes take effect immediately.

MQTT Monitor is a native desktop client for exploring MQTT traffic. It is built in **Rust**, with a [GPUI Kit](https://gpui-kit.com/) desktop interface and an asynchronous MQTT engine.

Connect to your brokers, follow messages as they arrive, inspect payloads and history, and publish messages from one workspace.

## Features

- Connect to multiple brokers and organize saved profiles into groups.
- Use MQTT 3.1.1 or MQTT 5, multiple subscriptions, and configurable QoS.
- Authenticate with a username and password, or configure TLS with a custom CA and client certificate.
- Browse and search a live topic tree, inspect JSON and other payloads, and keep configurable message history per subscription.
- Publish messages, save shortcuts, use variables, and chart numeric values.
- Choose light or dark mode, theme colors, panel layout, and connection behavior at startup.
- Import Flutter broker profiles, charts, shortcuts and variables on macOS and Windows.

## Settings and desktop updates

**Settings → Monitoring** controls the rate interval and the QoS and history defaults for new subscriptions. Saved filters keep their current values.

On the first launch of a packaged v2 release, MQTT Monitor imports compatible settings from Flutter if the new settings file is missing. **Settings → Advanced → Storage** shows its location. On macOS this is `~/Library/Application Support/MQTT Monitor/settings.json`. On Windows it is `%APPDATA%\MQTT Monitor\settings.json`. Local development builds have separate settings. **Edit broker → Security → Password storage** uses the system vault by default on macOS, Windows and iPad. Choose **settings.json** and save to keep the password as readable text in that broker's `password` field. Anyone who can read the file or a backup can read the password. Choose the vault again and save to replace the field with a protected reference. Older copies of the file may still contain the original password. A settings file can still contain private topics, variables and saved messages.

Signed desktop builds check GitHub Releases at startup. Use **Settings → About → Software updates** to check manually, opt into beta releases, download a verified update and restart. The monitor toolbar shows an update button when a newer build is available. iPad builds use Apple distribution. See [release and upgrade checks](scripts/RELEASING.md).

## Inspect and compare messages

In **Message**, click a topic level to copy it, or drag over part of the topic path to select it and copy it with Cmd+C or Ctrl+C. The copy button still copies the entire topic. Use **Retained ×** on a current retained message to clear the broker’s stored value after confirmation. This sends an empty retained message to the exact topic. It leaves local history intact. The badge reflects the received MQTT flag, which brokers may omit for live deliveries.

**Bytes** shows the buffered payload with hexadecimal offsets and an ASCII column. Narrow panes show eight bytes per row instead of sixteen.

For a complete JSON preview in **Message** or **History → Payload**, use **Minify** to collapse it to one line and **Prettify** to restore indentation. Both views use **Settings → Inspector → Payload reader → Prettify JSON** when you select a topic. The toolbar changes the format for the current topic only. Copy still uses the original payload.

Set **Max items per inline array** in the same panel to a value from 1 to 10 (default 1). At 3, Pretty JSON shows `[0, 0, 0]` on one line and splits four values across lines. Arrays containing objects or other arrays always expand. This also applies to Pretty JSON in the terminal.

In **History**, click a row or use the up and down buttons to browse messages without leaving the list. Each selection is compared with the immediately preceding message on the same topic. Choose **Payload** to read the selected message, **Diff** for inline changes, or **Split** for synchronized columns. The default layout adapts to the pane width. When the preceding message is unavailable, the selected payload appears instead.

Pin a row to compare several messages against the same baseline. Unpin it to resume comparing with the previous message. Red marks removals and green marks additions. Use the swap button to reverse the comparison. JSON is formatted by field when possible. Choose **RAW** to compare the original content. Binary payloads are compared in hexadecimal. Comparison requires both payloads to be available and supports up to 1 MiB per message.

## Topic terminal

Select a topic in the tree and open **Terminal** next to **Message** and **History**. The terminal starts with available messages and follows new ones. It renders ANSI colors from devices such as ESPHome. Scroll up to read older output, use **Latest** to resume following, or clear the screen without deleting topic history. Copy exports plain text.

Choose **Wrap lines** and **Default JSON format** in **Settings → Inspector → Terminal**. New installations start with wrapping enabled and JSON as received. Switch it off to scroll sideways through long lines. Vertical scrolling and live following still work. In the **JSON** menu, choose **Original** (default), **Prettify JSON** or **Minify JSON**. Formatting applies to complete JSON objects and arrays in the terminal, including messages already on screen. Logs, command input and copied text are unchanged. Toolbar changes last until you close the terminal. Opening it again restores your defaults.

**Settings → Inspector → Open topic history** extends the selected topic’s history to 5,000 messages by default, even for a subscription with history disabled. Drag the slider or type a value from 1 to 10,000. Turn off **Open topic history** to keep the normal limits. In **Edit broker → Subscriptions**, edit a filter to set its own limit from 1 to 1,000 in the same way. Switching topics or brokers restores the previous limit. Earlier discarded messages cannot be recovered. Archived payloads share an 8 MiB buffer. Terminal output is limited to 8 MiB and 16 KiB per message.

**Send to** initially matches the listening topic. Change it to a command topic to keep receiving logs while sending commands. Press **Enter** or **Send** to publish the literal text with the default QoS and retain off. Up and Down recall recent commands during the terminal session. The input sends MQTT messages only. It never runs local shell commands.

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

For quick type checks, run `cargo check --locked --manifest-path desktop/Cargo.toml`. For a macOS app bundle, choose a profile below. The default is now `dev`.

| Command | Use | Bundle under `target/` |
| --- | --- | --- |
| `dev/build-desktop.sh` | Incremental development | `debug/macos/MQTT Monitor GPUI.app` |
| `dev/build-desktop.sh performance` | Release optimizations with source line information for profiling | `performance/macos/MQTT Monitor GPUI.app` |
| `dev/build-desktop.sh release` | Release with Cargo’s standard optimizations | `gpui/macos/MQTT Monitor GPUI.app` |

For the executable alone, use `cargo build --locked --manifest-path desktop/Cargo.toml --profile performance` or replace `--profile performance` with `--release`. The app bundle requires macOS 15 or later. Other desktop platforms have received less testing.

Run Cargo from this repository so it reads `.cargo/config.toml`. The core, desktop app and Xcode use the same `target/` directory. Cargo stores separate artifacts per profile and platform, so the first build of each will still compile dependencies. Development builds retain file and line information for the app and MQTT core. To debug a dependency, override the dependency in Cargo’s profile settings.

The default limit is six parallel jobs. Override it for one invocation with `CARGO_BUILD_JOBS=4 dev/build-desktop.sh`. To inspect build times, add `--timings` to a Cargo build and open `target/cargo-timings/cargo-timing.html`.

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
