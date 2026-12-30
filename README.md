<h1 align="center">MQTT Monitor</h1>

<p align="center">
  A fast, native desktop MQTT client for seeing what's actually happening on your broker.
</p>

<p align="center">
  <a href="https://github.com/mijelsma/MQTT-Monitor/releases/latest">
    <strong>⬇️ Download MQTT Monitor</strong>
  </a>
</p>

<p align="center">
  <a href="https://github.com/mijelsma/MQTT-Monitor/releases/latest">
    <img src="https://img.shields.io/github/v/release/mijelsma/MQTT-Monitor?label=latest%20release" alt="Latest release">
  </a>
  <a href="LICENSE">
    <img src="https://img.shields.io/github/license/mijelsma/MQTT-Monitor" alt="License">
  </a>
</p>

<p align="center">
  <a href="https://ko-fi.com/micheljelsma">
    <img src="https://ko-fi.com/img/githubbutton_sm.svg" alt="Support MQTT Monitor on Ko-fi">
  </a>
  <br>
  <sub>If MQTT Monitor saves you time, consider supporting its development ☕</sub>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/monitor.png">
    <img src="docs/images/monitor-light.png" alt="The live topic tree and the JSON payload for studio/air/climate" width="100%">
  </picture>
</p>

---

## Download

[GitHub Releases](https://github.com/mijelsma/MQTT-Monitor/releases/latest) has the latest published build. This branch shows the Rust version of MQTT Monitor. Until the first stable 2.x release, the download button points to 1.x.

| Platform | Desktop package |
| --- | --- |
| macOS 15 or later | Universal DMG for Apple silicon and Intel |
| Windows 10 or 11 | Per-user x64 installer |

**Already running v1.1.1?** On supported systems with the GitHub updater enabled, check for updates inside the app once v2 is published. Beta releases are opt-in. The [upgrade notes](#updating-from-1x) cover settings and passwords.

Linux users can still download the [Flutter release](https://github.com/mijelsma/MQTT-Monitor/releases/tag/v1.1.1). The [iPadOS preview](#ipados-preview-gpui) builds from source with Xcode.

## Why MQTT Monitor?

I wanted to see what my devices were doing while I was working on them. When a fan suddenly speeds up, I want to find the sensor reading that changed, compare it with the previous one and check the device log. And sometimes I want to send a command while I watch the result.

That's the workflow behind MQTT Monitor. Version 2 uses **Rust** and [GPUI Kit](https://gpui-kit.com/) for the desktop app. The topic tree, history, terminal and dashboard all share the same broker connection.

## Contents

- [Features](#features) · [Message history](#message-history-and-diffs) · [Terminal](#device-logs-in-the-terminal) · [Dashboard](#turn-mqtt-values-into-a-dashboard)
- [Updating from 1.x](#updating-from-1x) · [Privacy](#privacy)
- [Building from source](#building-from-source) · [Reporting issues](#reporting-issues) · [Support](#support-the-project) · [License](#license)

## Features

### Broker connections

Keep several brokers connected and group profiles by site or project. Each profile has its own subscriptions, QoS and history limits. Choose MQTT 3.1.1 or MQTT 5 and configure TLS, a custom CA or a client certificate. On startup, connect automatically, restore the previous connections or stay disconnected.

### A live topic tree

Search topics and payloads while messages arrive. Activity highlights and message counts help you spot a busy branch. Click a single level in a topic path to copy a serial number, drag to select part of a path or copy the whole topic.

Inspect a payload as text, formatted JSON or a hex dump with offsets and ASCII. To clear a retained message, click **Retained ×** and confirm. MQTT Monitor publishes an empty retained message to that exact topic. This changes the broker's stored value and keeps the local history.

### Message history and diffs

Select a message in **History** to compare it with the one before it. Scroll through the list with the comparison open. Choose **Diff** for an inline view or **Split** for side-by-side changes. Pin one message to use it as a baseline while you browse.

<p align="center">
  <img src="docs/images/history.png" alt="Side-by-side changes to CO₂ and fan speed in two consecutive JSON messages" width="100%">
</p>

Set a history limit per subscription and give the topic you're inspecting a larger buffer. **Settings → Inspector → Open topic history** defaults to 5,000 messages. The extra history starts when you select the topic.

### Device logs in the terminal

Open **Terminal** on a log topic to follow ESPHome or other device output in ANSI color. Turn off line wrapping to scroll across long lines, or format JSON as it arrives. Scroll up to pause following and click **Latest** to catch up.

<p align="center">
  <img src="docs/images/terminal.png" alt="Live, color-coded MQTT logs from a demo gateway" width="100%">
</p>

For example, listen on `studio/gateway/logs`, change **Send to** to `studio/gateway/command` and send `status`. The terminal publishes the text over MQTT. It never runs local shell commands.

### Turn MQTT values into a dashboard

Add a numeric topic or a field inside a JSON payload to a chart. Give it a title and unit, choose lines or bars, and pause the dashboard to inspect a change.

<p align="center">
  <img src="docs/images/dashboard-light.png" alt="Live charts for temperature, humidity, power and other sample sensors" width="100%">
</p>

### Message shortcuts, with variables

Save frequently used messages as shortcuts. Define a variable named `room` with the value `studio` and use `${room}/lighting/desk/set` as the publish topic. Broker-specific values take precedence over shared ones.

### Make it feel like yours

Choose a light or dark theme, accent color and topic row spacing. **Settings → Appearance → Language** offers English, Dutch and the system language. Set your defaults for JSON formatting, inline arrays and terminal wrapping in **Settings → Inspector**.

See the [reader and terminal guide](docs/inspector.md) for all controls, defaults and buffer limits.

## Updating from 1.x

The first time a packaged v2 build starts without a settings file, it imports compatible Flutter profiles, subscriptions, shortcuts, variables, charts and preferences. The original Flutter files stay in place. Custom dashboard layouts and some styling don't carry over. Keep certificate files at their existing paths.

When a broker first needs its old password, MQTT Monitor reads it from the previous credential store and saves it in the new settings file. macOS may ask for Keychain access. If the old password is unavailable, enter it once in the broker editor.

In v2, use **Settings → About → Software updates** to check GitHub Releases, choose whether to include betas and install a verified update. The toolbar also shows when an update is available. See [desktop release checks](scripts/RELEASING.md) for packaging and signing details.

## Privacy

MQTT Monitor has no analytics or automatic crash reporting. The desktop app contacts your configured brokers and checks GitHub Releases for updates by default. You can turn off automatic checks in Settings.

**Broker passwords are stored as plain text in `settings.json`.** Anyone with access to the file or a backup can read them. It can also contain private topics, variables and saved messages. Keep it out of version control and issue reports.

| Packaged app | Settings file |
| --- | --- |
| macOS | `~/Library/Application Support/MQTT Monitor/settings.json` |
| Windows | `%APPDATA%\MQTT Monitor\settings.json` |

Find your exact path under **Settings → Advanced → Storage**. Development builds use a separate location.

## Building from source

Install [Rust 1.100 or later](https://rustup.rs/) and the native build tools for your platform. On macOS, use Xcode with the Metal toolchain. On Windows, install the Visual Studio C++ desktop workload and Windows SDK.

From a terminal, run

```sh
git clone --branch feature/rust-port https://github.com/mijelsma/MQTT-Monitor.git
cd MQTT-Monitor
cargo run --locked --manifest-path desktop/Cargo.toml
```

To build and open a macOS development bundle, run

```sh
dev/build-desktop.sh
open "target/debug/macos/MQTT Monitor GPUI.app"
```

### Tests

```sh
cargo test --locked --lib
cargo test --locked --manifest-path desktop/Cargo.toml
python3 -m unittest discover -s scripts
```

See [development notes](docs/development.md) for local broker tests, build profiles and performance measurements.

### iPadOS preview (GPUI)

The iPad app runs the same Rust workspace as the desktop app. It uses UIKit and Metal through GPUI, with a separate bundle ID and settings. The SwiftUI prototype still builds independently with `dev/build-apple.sh`.

On an Apple silicon Mac with Xcode and the iOS SDK installed, run the following from the repository root.

```sh
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
open apple/MQTTMonitorGPUI.xcodeproj
```

Select an iPad simulator or a paired iPad running iPadOS 17 or later and choose **Product → Run**. For a physical device, select your development team under **Signing & Capabilities** first. Xcode runs `dev/build-ipad.sh` to build the Rust executable and handles packaging and signing.

The default broker is `127.0.0.1:1884`. On a real iPad, edit the profile under **Settings → Brokers** to use the broker’s reachable host and port. Allow local network access for LAN brokers. TLS server verification uses the iPad trust store. Custom CA and client certificate file selection are unavailable in this preview.

Below 680 points of available width, tap a leaf topic to open the inspector and use **Topics** to return. The iPad bundle includes [Noto Sans](desktop/fonts/NotoSans-LICENSE) and [Fira Mono](desktop/fonts/FiraMono-LICENSE) under the SIL Open Font License.

## Reporting Issues

[Open an issue](https://github.com/mijelsma/MQTT-Monitor/issues) with your operating system, MQTT Monitor version, steps to reproduce the problem and what you expected to see. Include error messages or a screenshot if helpful. Remove sensitive topics, hostnames, payloads and credentials first.

---

## Support the Project

MQTT Monitor is open source and maintained in my spare time.

If it saves you time and you'd like to support continued development, you can buy me a coffee on Ko-fi.

<p align="center">
  <a href="https://ko-fi.com/micheljelsma">
    <img src="https://ko-fi.com/img/githubbutton_sm.svg" alt="Support MQTT Monitor on Ko-fi">
  </a>
</p>

If you find MQTT Monitor useful, **starring the repository also helps other MQTT users discover it.**

---

## License

MQTT Monitor is licensed under the [GNU Affero General Public License v3.0](LICENSE) (`AGPL-3.0-only`).
