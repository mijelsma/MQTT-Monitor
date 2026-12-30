# MQTT Monitor desktop releases

The tag workflow creates a **draft** in mijelsma/MQTT-Monitor. Publish it in GitHub Releases only after the upgrade checks below. Published assets are immutable for update purposes. Make a new version if anything changes.

## Branch checks

Pushing to `feature/rust-port` builds an ad hoc signed universal Mac app, a Windows x64 installer and Linux x64 DEB and ZIP downloads with test version `2.0.0-beta.0`. These artifacts are for testing only. The Windows runner installs the checksum-pinned v1.1.1 package and reproduces its unquoted PowerShell arguments. It checks the original executable after a clean upgrade and after a previous installer registered the wrong directory. A separate job runs the release selector from v1.1.1 and the desktop_updater 2.7.0 parser against the generated assets using a simulated GitHub response.

Only a version tag enables Apple signing, notarization, descriptor signing and draft creation. The branch checks do not publish anything or verify an actual in-app restart.

For a curated draft, commit the release body in `docs/releases/vX.Y.Z.md` before tagging. If that file is absent the workflow uses GitHub’s generated notes.

## One-time setup

Keep the five Apple signing and notary secrets from v1. The packaging job expects the Developer ID Application identity for team T589Z25JDU. For Rust updates, keep a separate Ed25519 key pair across releases. Generate it once on a trusted machine outside the repository with OpenSSL 3. Use a protected, backed-up directory.

```sh
umask 077
openssl genpkey -algorithm ED25519 -out mqtt-update.pem
openssl pkey -in mqtt-update.pem -pubout -outform DER | tail -c 32 | xxd -p -c 32
```

Set the repository Actions variable `MQTT_UPDATE_PUBLIC_KEY` to the 64 lowercase hex characters printed by the second command. Store the PEM file as the multiline Actions secret `MQTT_UPDATE_PRIVATE_KEY`. Never commit the private key. Restrict permission to create release tags and edit the workflow. The public key is compiled into the macOS and Windows apps. The signing job checks that its private key matches. A key change requires a migration release trusted by the previous key.

## Build and verification

1. Run `python3 -m unittest discover -s scripts` with Python 3.11+ and OpenSSL 3, then the Rust and broker tests described in the README. A tag like `v2.0.0-beta.1` selects beta. A tag like `v2.0.0` selects stable. Use the Rust branch commit with this workflow.
2. The workflow builds a universal Developer ID signed and notarized macOS DMG and an x64 Windows Inno Setup installer. The Windows executable retains the v1 filename, per-user install location and AppId. Like v1, the Windows installer has no Authenticode signature. Rust verifies the detached signature on the platform descriptor and checks the package length and SHA-256. Windows SmartScreen may prompt for manual installs.
3. Check the draft contains the DMG, EXE, Linux DEB, Linux ZIP, Linux SHA-256 file, `app-archive.json`, `release-macos.json`, `release-windows.json` and the matching binary .sig files. The archive and descriptors implement schema 3 for Flutter desktop_updater 2.7.0. v1 relies on its existing verifier and GitHub release trust. The new Ed25519 verification starts with v2. Release clients need the GitHub updater enabled in their original build.
4. Use test accounts, a disposable broker and copies of v1 profiles on Windows 10/11 x64 and macOS 15+ (Intel and Apple silicon). Start with v1.1.1, save an authenticated profile with subscriptions, scoped shortcuts, variables, charts, an active broker and a language. Verify the draft packages locally, including the actual signed app launch and the silent Inno upgrade. Drafts are invisible to normal update checks. Publish a beta first and verify discovery, install, restart and reconnect from a v1 beta-enabled client. Verify a second beta upgrade from Rust and confirm stable clients skip both.
5. The old Flutter deployment target was lower than macOS 15. v1 may ignore the descriptor's minimumOS field. Before a public rollout, resolve eligibility for older Macs, for example in a Flutter maintenance release that enforces the OS floor. Linux builds are manual downloads. Keep Linux out of the v1 update archive until migration and directory replacement have been verified.
6. Confirm the app can persist and reopen v2 settings. Original Flutter storage stays intact. A macOS Keychain prompt may appear. When connecting to each broker, the app resolves its old credential and saves the password in plain text in settings.json. Windows reads Flutter data as the current user. Failed reads and writes leave the reference available for retry. If a password is unavailable, re-enter it in the broker editor. Keep the original credentials and TLS file paths available. Each broker receives its own copy of scoped shortcuts and variables. v1 saved dashboard layouts and unsupported styling are not recreated. The last-used QoS strategy resolves to its saved value during migration.

## Linux packages

The Linux job runs on Ubuntu 24.04 x86-64. It builds the Rust client with X11 and Wayland support. To reproduce it, install the packages listed in the Linux job, set `MQTT_RELEASE_VERSION` and `MQTT_BUILD_NUMBER`, run `cargo build --release --locked --manifest-path desktop/Cargo.toml`, then `bash scripts/package-linux.sh` from the repository root.

Before publishing, check the downloads with `sha256sum --check mqtt-monitor-*-linux.sha256`. Install the DEB on a clean system and launch MQTT Monitor from the application menu. Extract the ZIP separately and launch `./mqtt_monitor`. Check the version in About and connect to a test broker. The ZIP requires compatible system libraries and a graphics driver. Neither download is listed in the automatic update feed.

## Other builds

The iPad simulator and development bundles have no release signing key or installer. The Xcode project uses its own app identifier and distribution process.
