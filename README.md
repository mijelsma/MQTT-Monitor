<p align="center">
  <img src="apple/GPUI.xcassets/AppIcon.appiconset/AppIcon.png" alt="" width="88">
</p>

<h1 align="center">MQTT Monitor</h1>

<p align="center">
  A native MQTT client for macOS and Windows.<br>
  Explore live topics, compare messages and follow device logs in one window.
</p>

<p align="center">
  <a href="https://github.com/mijelsma/MQTT-Monitor/releases/latest"><strong>Download MQTT Monitor</strong></a>
  &nbsp; · &nbsp; <a href="#updating-from-1x">Upgrade from 1.x</a>
  &nbsp; · &nbsp; <a href="docs/inspector.md">Inspector guide</a>
  &nbsp; · &nbsp; <a href="https://github.com/mijelsma/MQTT-Monitor/issues">Issues</a>
</p>

![MQTT Monitor in dark Graphite with a yellow accent, showing the Studio topic tree and the JSON payload for studio/air/climate](docs/images/monitor.png)

## Install MQTT Monitor 2

Choose your package under **Assets** on the [latest GitHub release](https://github.com/mijelsma/MQTT-Monitor/releases/latest).

| Platform | Package |
| --- | --- |
| macOS 15 or later · Apple silicon and Intel | Open the universal `.dmg` and drag **MQTT Monitor** to Applications. |
| Windows 10 or 11 · x64 | Run the installer ending in `-windows-setup.exe` for your user account. |

[Linux downloads for v1.1.1](https://github.com/mijelsma/MQTT-Monitor/releases/tag/v1.1.1) · [Build the iPadOS preview](docs/development.md#ipados-preview)

## Connect to a broker

1. Open **Settings → Brokers → Add broker**. Enter the host and port, then configure credentials or TLS if needed.
2. In **Subscriptions**, edit the default `#` filter to narrow the feed to a branch such as `studio/#`. Set the QoS and history limit for that filter.
3. Save the profile, connect and select a topic. Search by topic or payload to find a particular device.

Keep several brokers connected and group them by site or project. Each profile supports MQTT 3.1.1 or MQTT 5, custom certificate authorities and client certificates.

## Why did the fan slow down?

The examples below follow a studio air sensor. Its readings arrive on `studio/air/climate`, the gateway sends logs on another topic and the fan changes speed automatically.

### Compare consecutive readings

Open **History** and click a message. MQTT Monitor compares it with the previous reading, so you can see which fields changed when the fan slowed down. In this example, CO₂ fell from 549 to 523 ppm and the speed went from 3 to 2. Step through the list with the comparison open. Choose **Split** for two columns or **Diff** for inline changes. Pin a reading to compare several messages against it.

![History showing a side-by-side comparison of two climate readings](docs/images/history.png)

**Settings → Inspector → Open topic history** keeps up to 5,000 messages by default while you inspect a topic. This lets you follow one busy device without increasing the history limit for every sensor.

### Follow the gateway log

Select `studio/gateway/logs` and open **Terminal**. ANSI colors from ESPHome and other devices carry through. Scroll up to pause the live view or choose **Latest** to catch up.

![Color-coded device logs in the terminal with a separate command topic](docs/images/terminal.png)

To ask the gateway for its status, set **Send to** to `studio/gateway/command`, type `status` and press **Enter**. The terminal publishes the text over MQTT and keeps listening on the log topic.

### Watch the sensors together

Add numeric topics or individual JSON fields to the **Dashboard**. Plot fan speed next to CO₂, temperature and power. Set the units, choose lines or bars and pause the charts to inspect a change.

![A dashboard of Studio sensors including temperature, humidity and power](docs/images/dashboard.png)

## Everyday controls

| To | In MQTT Monitor |
| --- | --- |
| Copy a device ID | Hover over a level in the topic path to highlight it, then click once. Drag to select a custom range. |
| Inspect binary data | Choose **Bytes** for hexadecimal offsets, byte values and ASCII. |
| Clear a retained message | Click **Retained ×** and confirm. This clears the broker’s stored value for that topic and preserves local history. |
| Reuse a command | Save a publish shortcut such as `${room}/lighting/desk/set`. Define `room` once or override it per broker. |
| Format incoming data | Choose whether to prettify JSON, keep short arrays inline and wrap terminal lines under **Settings → Inspector**. |
| Personalize the app | Choose a theme, accent color and language under **Settings → Appearance**. English and Dutch are available. |

The [inspector guide](docs/inspector.md) covers selection, JSON formatting, comparisons, terminal controls and buffer limits.

## Updating from 1.x

On a supported Mac or Windows PC running **v1.1.1** with GitHub updates enabled, check for updates inside the app. You can install v2 from there.

On first launch, if no v2 settings exist, MQTT Monitor automatically imports compatible broker profiles, subscriptions, shortcuts, variables, charts and preferences from v1. Your original files stay in place. Keep TLS certificates at their existing paths. Custom dashboard layouts and some styling do not transfer.

When a broker first needs its password, MQTT Monitor retrieves it from the previous credential store and saves it in the new settings file. macOS may ask for Keychain access. If the password is unavailable, enter it once in the broker editor.

In v2, open **Settings → About** to check for updates, install a verified release or opt into betas.

## Settings and privacy

MQTT Monitor has no analytics or automatic crash reporting. It connects to your configured brokers and checks GitHub Releases for updates by default. You can disable automatic checks under **Settings → About**.

**Broker passwords are stored in plain text in `settings.json`.** Keep this file and its backups private. The file may also contain topics, variables and saved messages.

| Platform | Settings file |
| --- | --- |
| macOS | `~/Library/Application Support/MQTT Monitor/settings.json` |
| Windows | `%APPDATA%\MQTT Monitor\settings.json` |

Find your exact path under **Settings → Advanced → Storage**.

### Move settings to another computer

Open **Settings → Advanced → Export settings**. On the other computer, choose **Import settings** in the same panel. Broker usernames are included. Passwords and local TLS paths stay on the original computer. Enter passwords and select certificate files on the new computer. It includes variables and publish shortcuts. Check them for sensitive values before sharing the file.

Import replaces app preferences and closes active connections. Profiles with the same name and matching connection details keep their local passwords and TLS paths. If the connection details differ, rename one of the profiles before importing.

## Building from source

MQTT Monitor 2 is written in Rust. With [Rust 1.100 or later](https://rustup.rs/) and the [native build tools](docs/development.md#desktop) installed, run this from the repository root.

```sh
cargo run --locked --manifest-path desktop/Cargo.toml
```

[Development guide](docs/development.md) · [Tests](docs/development.md#tests) · [Release and signing checks](scripts/RELEASING.md)

**Found a bug?** [Open an issue](https://github.com/mijelsma/MQTT-Monitor/issues) with your OS, app version and steps to reproduce it. Click the version in **Settings → About** to copy your build details. Remove private topics, payloads and credentials from screenshots and logs.

---

<p align="center">
  Made by <strong>Michel Jelsma</strong> · <a href="LICENSE">AGPL-3.0-only</a>
</p>
<p align="center">
  <a href="https://ko-fi.com/micheljelsma"><img src="https://ko-fi.com/img/githubbutton_sm.svg" alt="Support MQTT Monitor on Ko-fi"></a>
</p>
