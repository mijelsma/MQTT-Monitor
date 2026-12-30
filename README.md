<p align="center">
  <img src="apple/GPUI.xcassets/AppIcon.appiconset/AppIcon.png" alt="" width="88">
</p>

<h1 align="center">MQTT Monitor</h1>

<p align="center">
  A desktop MQTT client for macOS, Windows and Linux, written in Rust.<br>
  Browse topics, compare messages and follow device logs as they arrive.
</p>

<p align="center">
  <a href="https://github.com/mijelsma/MQTT-Monitor/releases/latest"><strong>Download MQTT Monitor</strong></a>
  &nbsp; · &nbsp; <a href="#getting-started">Getting started</a>
  &nbsp; · &nbsp; <a href="#updating-from-1x">Upgrading from 1.x</a>
  &nbsp; · &nbsp; <a href="https://github.com/mijelsma/MQTT-Monitor/issues">Report a bug</a>
</p>

![MQTT Monitor in dark mode. The topic tree on the left shows live activity. The selected climate sensor’s JSON reading is open on the right.](docs/images/monitor.png)

## Getting started

Download the [latest release](https://github.com/mijelsma/MQTT-Monitor/releases/latest) for your computer.

| Platform | Installation |
| --- | --- |
| macOS 15 or later · Apple silicon and Intel | Open the universal `.dmg` and drag **MQTT Monitor** to Applications. |
| Windows 10 or 11 · x64 | Run the installer ending in `-windows-setup.exe`. |
| Linux · x86-64 | On Ubuntu 24.04, install the downloaded package with `sudo apt install ./mqtt-monitor-*-linux-amd64.deb`. Alternatively, unpack the Linux ZIP and run `./mqtt_monitor`. |

[Build the iPadOS preview](docs/development.md#ipados-preview)

1. Open **Settings → Brokers → Add broker**. Give the connection a name, enter the host and port, then add credentials or TLS certificates if needed.
2. Under **Subscriptions**, keep `#` to see everything your account can read, or use a filter like `studio/#`. You can set the QoS and history limit for each filter.
3. Save the broker and click **Connect**. Pick a topic in the tree to see its latest message.

You can keep several brokers connected and switch between them from the toolbar. MQTT Monitor supports MQTT 3.1.1 and MQTT 5, including TLS with a custom CA or client certificate.

## Explore topics

Press **⌘F** on Mac or **Ctrl+F** on Windows to search topic names. If you only know a serial number that appears inside a message, choose **Topic + message** to search the latest message previews too.

Need a device ID? Hover over the part of the topic you want and click to copy it. Drag to select a longer section, or use the copy button for the full path.

JSON can be indented or compact. You can also keep short arrays on one line. For binary messages, **Bytes** shows the offset, hex values and ASCII side by side.

<details>
<summary>See the byte viewer</summary>

![A message displayed as rows of 16 bytes with hexadecimal offsets and an ASCII column](docs/images/bytes.png)

</details>

## See what changed

Why did the fan speed up? Click a reading in **History** to compare it with the previous one. Here the CO₂ level rose from 783 to 826 ppm as the fan switched from speed 2 to 3.

![History in light mode with an orange accent. The split view highlights the changed CO₂ reading and fan speed.](docs/images/history.png)

Step through the list with the comparison open. Choose **Split** for two columns or **Diff** for inline changes. Pin a message to compare several readings against the same one.

The topic you’re viewing keeps up to 5,000 messages by default. Adjust **Settings → Inspector → Open topic history** without changing the limits for other topics.

## Follow device logs and send commands

If an ESPHome device or your own firmware publishes logs over MQTT, select its log topic and open **Terminal**. ANSI colors are preserved. Scroll up to read an earlier line, then click **Latest** to follow the live output again.

![Terminal in dark mode with an orange accent. The gateway log stays visible while a status request is ready to send.](docs/images/terminal.png)

You can send commands without leaving the log. Here, **Send to** is set to `studio/gateway/command`. Pressing **Enter** publishes `status` there while the terminal keeps listening to `studio/gateway/logs`.

[More about the inspector, terminal and history limits](docs/inspector.md)

## Publish a message

Open **Publish** and enter a topic, or choose **Use topic in Publish** on a message. Write plain text or JSON, select QoS 0, 1 or 2 and choose whether the broker should retain it. The JSON editor checks the payload before sending.

- **Shortcuts** save a message for reuse. Click the star to save a command you send often.
- **Variables** work in topics and payloads. A shortcut like `${room}/lighting/desk/set` can use a different `room` for each broker.
- **Retained ×** clears a stored message after confirmation by publishing an empty retained payload to the same topic. Local history stays available.

## Plot sensor readings

Choose **Add to Dashboard** on a numeric message or pick a field from a JSON payload. Give the chart a unit, choose a line or bar chart and adjust the time window. Pause the dashboard to inspect a particular moment across all charts.

![A light dashboard showing temperature, CO₂, fan speed and power readings from the Studio broker](docs/images/dashboard.png)

Under **Settings → Appearance**, choose light or dark mode, pick an accent color and switch between English and Dutch.

## Updating from 1.x

If you use **v1.1.1** on macOS or Windows with GitHub updates enabled, check for updates in the app to install MQTT Monitor 2.

On a fresh v2 setup, MQTT Monitor automatically imports compatible broker profiles, subscriptions, shortcuts, variables, charts and preferences. Your v1 files stay in place. Keep TLS certificates at their existing paths. Custom dashboard layouts and some styling don’t carry over.

When a broker first needs its password, MQTT Monitor reads it from the previous credential store and saves it locally. macOS may ask for Keychain access. If the password is unavailable, enter it once in the broker editor.

On macOS and Windows, open **Settings → About** to check for updates, install a verified release or opt into betas.

On Linux, install the new package manually. Linux builds don’t import v1 profiles or offer automatic updates. Keep your v1 configuration until you’ve set up your brokers in v2.

## Settings and privacy

Use **Settings → Advanced → Export settings** to move your setup to another computer. The export includes usernames, subscriptions, charts, shortcuts and variables. Broker passwords and paths to certificates and private keys stay local. Check variables and saved payloads for sensitive values before sharing the file.

**Import settings** closes active connections and replaces your preferences. Existing broker profiles keep their local passwords and TLS paths when the connection details match. If two brokers share a name but have different connection details, rename one before importing.

**The local `settings.json` contains broker passwords in plain text.** Keep this file and its backups private.

| Platform | Local settings file |
| --- | --- |
| macOS | `~/Library/Application Support/MQTT Monitor/settings.json` |
| Windows | `%APPDATA%\MQTT Monitor\settings.json` |
| Linux | `$XDG_CONFIG_HOME/MQTT Monitor/settings.json` (defaults to `~/.config/MQTT Monitor/settings.json`) |

MQTT Monitor has no analytics or automatic crash reporting. On macOS and Windows, it checks GitHub Releases for updates by default. You can turn off those checks in **Settings → About**.

## Building from source

Install [Rust 1.100 or later](https://rustup.rs/) and the [native build tools](docs/development.md#desktop), then run this from the repository root.

```sh
cargo run --locked --manifest-path desktop/Cargo.toml
```

[Development guide](docs/development.md) · [Tests](docs/development.md#tests) · [Release and signing checks](scripts/RELEASING.md)

If you [report a bug](https://github.com/mijelsma/MQTT-Monitor/issues), include the steps to reproduce it. Click the version in **Settings → About** to copy your build details. Remove private topics, payloads and credentials from screenshots and logs.

---

<p align="center">
  Made by <strong>Michel Jelsma</strong> · <a href="LICENSE">AGPL-3.0-only</a>
</p>
<p align="center">
  <a href="https://ko-fi.com/micheljelsma"><img src="https://ko-fi.com/img/githubbutton_sm.svg" alt="Support MQTT Monitor on Ko-fi"></a>
</p>
