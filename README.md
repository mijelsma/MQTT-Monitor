<p align="center">
  <img src="apple/GPUI.xcassets/AppIcon.appiconset/AppIcon.png" alt="" width="80">
</p>

<h1 align="center">MQTT Monitor</h1>

<p align="center">
  A fast MQTT client for macOS, Windows and Linux, written in Rust.<br>
  Keep multiple brokers connected, compare messages and publish from one window.
</p>

<p align="center">
  <a href="https://github.com/mijelsma/MQTT-Monitor/releases/latest"><strong>Download MQTT Monitor</strong></a>
  &nbsp; · &nbsp; <a href="#getting-started">Getting started</a>
  &nbsp; · &nbsp; <a href="docs/inspector.md">Inspector guide</a>
  &nbsp; · &nbsp; <a href="https://github.com/mijelsma/MQTT-Monitor/issues">Report a bug</a>
</p>

<p align="center">
  <a href="https://ko-fi.com/micheljelsma">
    <img src="https://ko-fi.com/img/githubbutton_sm.svg" alt="Support MQTT Monitor on Ko-fi">
  </a>
  <br>
  <sub>If MQTT Monitor saves you time, consider supporting its development ☕</sub>
</p>

![MQTT Monitor in dark mode with the live topic tree and the selected JSON message side by side](docs/images/monitor.png)

## Getting started

Choose the package for your platform from the [latest release](https://github.com/mijelsma/MQTT-Monitor/releases/latest).

| Platform | Installation |
| --- | --- |
| macOS 15+ · Apple silicon and Intel | Open the universal `.dmg` and drag **MQTT Monitor** to Applications. |
| Windows 10 or 11 · x64 | Run the installer ending in `-windows-setup.exe`. |
| Linux · x86-64 | On Ubuntu 24.04, run `sudo apt install ./mqtt-monitor-*-linux-amd64.deb` in your download folder. For the ZIP, extract it and run `./mqtt_monitor`. |

### Connect to a broker

1. Open **Settings → Brokers → Add broker**. Enter a name, host and port. Choose MQTT 3.1.1 or MQTT 5 and configure authentication and TLS if needed.
2. Under **Subscriptions**, enter a topic filter like `studio/#`. Each filter has its own QoS and history limit.
3. Save the broker, click **Connect** and select a topic to inspect its latest message.

Use the broker menu in the toolbar to connect to another broker. Switching between them keeps both connections open, each with its own topic tree and history.

## Inspect a message

- **Search** with **⌘F** on macOS or **Ctrl+F** on Windows and Linux. Choose **Topic + message** to include the latest message previews.
- **Copy** a single topic level with one click. Drag to select a longer section, or use the copy button for the full path.
- **Read JSON** with indentation or in compact form. Set how many items fit on one line under **Settings → Inspector**.
- **Inspect bytes** with hexadecimal offsets, byte values and ASCII side by side.

<details>
<summary>Show the byte viewer</summary>

![The byte viewer showing 16 bytes per row alongside their ASCII representation](docs/images/bytes.png)

</details>

## Compare messages

Click a message in **History** to see what changed since the previous one. Choose **Split** for two columns or **Diff** for inline changes. Pin a message to compare several others against it.

![A side-by-side comparison highlighting three changed fields in a JSON payload](docs/images/history.png)

The selected topic keeps up to 5,000 messages by default. Change **Settings → Inspector → Open topic history** to keep more or fewer messages while you investigate a topic.

## Use a topic as a terminal

Open **Terminal** to follow incoming messages with ANSI colors, optional line wrapping and JSON formatting. Scroll back to read earlier messages and click **Latest** to resume following.

**Send to** starts on the same topic. Change it to publish elsewhere while you keep reading. For example, listen on `service/events` and send `status` to `service/command` with **Enter**.

![The terminal following incoming messages with a separate destination for publishing](docs/images/terminal.png)

## Publish and reuse messages

Choose **Use topic in Publish** to fill in the selected topic, or enter one directly. Write text or JSON, select QoS 0, 1 or 2 and choose whether to retain the message.

- **Shortcuts** save drafts for reuse. Click the star to save one. Loading a shortcut lets you review and edit it before sending.
- **Variables** work in topics and payloads. For example, use `${site}/status` and define a different `site` for each broker.
- Click **Retained** to clear the stored value and hide the topic until a new message with content arrives. You can turn confirmation on or off in **Settings → Inspector**.

## Explore traffic

Open **Traffic** next to Dashboard to see which branches are busy. Drag across a spike to isolate it, then switch from **Flow** to **Heatmap** to see which topics use the most bandwidth. **Statistics** lets you sort the matching topics and export them to CSV.

[How to read Traffic and investigate a spike](docs/traffic.md)

## Build a dashboard

Click **Add to Dashboard** on a numeric message or choose a field from a JSON payload. Set a unit and pick a line or bar chart. Adjust the shared time window or pause all charts together to compare values at the same moment.

![A light dashboard showing 16 live charts on a shared time scale](docs/images/dashboard.png)

## Settings and privacy

| In Settings | What you can do |
| --- | --- |
| **Appearance** | Choose light or dark mode, an accent color and English or Dutch. |
| **Inspector** | Set defaults for JSON, terminal wrapping and message history. |
| **Traffic** | Choose the initial view, time window, visible nodes, motion, history and refresh interval. |
| **Advanced** | Find your settings file, export your setup or import it on another computer. |
| **About** | Click the version to copy build details. On macOS and Windows, check for updates or manage automatic checks. |

Exports include broker profiles, subscriptions, charts, shortcuts and variables. Broker passwords and TLS file paths stay local. Check variables and saved payloads before sharing an export.

Importing closes active connections and replaces your preferences. Matching broker profiles keep their local passwords and TLS paths. If two brokers share a name but have different connection details, rename one before importing.

<details>
<summary>Where is settings.json stored?</summary>

| Platform | Default path |
| --- | --- |
| macOS | `~/Library/Application Support/MQTT Monitor/settings.json` |
| Windows | `%APPDATA%\MQTT Monitor\settings.json` |
| Linux | `~/.config/MQTT Monitor/settings.json` or `$XDG_CONFIG_HOME/MQTT Monitor/settings.json` |

</details>

MQTT Monitor has no analytics or automatic crash reporting.

## Building from source

Install [Rust 1.100 or later](https://rustup.rs/) and the [native build tools](docs/development.md#desktop), then run this from the repository root.

```sh
cargo run --locked --manifest-path desktop/Cargo.toml
```

[Development guide](docs/development.md) · [Tests](docs/development.md#tests) · [Release and signing checks](scripts/RELEASING.md)

---

<p align="center">
  Made by <strong>Michel Jelsma</strong> · <a href="LICENSE">AGPL-3.0-only</a>
</p>
