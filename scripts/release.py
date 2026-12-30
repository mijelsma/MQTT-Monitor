"""Build the same schema-v3 feed read by MQTT Monitor 1.x and sign each descriptor."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from desktop_release_contract import parse_release_tag, validate_release_descriptor

REPOSITORY = "mijelsma/MQTT-Monitor"


def describe(source, assets, platform, tag, build):
    version, channel = parse_release_tag(tag)
    mac = platform == "macos"
    suffix = "macos.dmg" if mac else "windows-setup.exe"
    name = f"mqtt-monitor-{version}-{suffix}"
    assets.mkdir(parents=True, exist_ok=True)
    file = assets / name
    shutil.copyfile(source, file)
    install = {
        "strategy": "wholeBundleReplace",
        "macosDmg": {"appBundleName": "MQTT Monitor.app", "verifyPrimarySignature": True},
    } if mac else {
        "strategy": "innoInstaller",
        "inno": {
            # Flutter 1.x forwards these options. Rust invokes Inno directly.
            "silentArgs": ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/MQTTLEGACY=1"],
            "inheritInstallDirectory": True,
            "logFileName": "desktop_updater_inno_install.log",
            "relaunchAfterInstall": True,
            "requiresElevation": "never",
            "authenticode": {"required": False},
        },
    }
    with file.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    data = {
        "schemaVersion": 3, "generatedAt": datetime.now(timezone.utc).isoformat(),
        "packageId": "com.micheljelsma.mqttmonitor" if mac else "mqtt_monitor",
        "appName": "MQTT Monitor.app" if mac else "MQTT Monitor",
        "version": version, "buildNumber": build, "platform": platform, "channel": channel,
        "artifact": {
            "kind": "dmg" if mac else "innoInstaller",
            "url": f"https://github.com/{REPOSITORY}/releases/download/{tag}/{name}",
            "sha256": digest, "length": file.stat().st_size,
        },
        "install": install,
        "minimumUpdaterVersion": "2.6.0" if mac else "2.5.0",
        "minimumOS": {platform: "15.0" if mac else "10.0"},
    }
    validate_release_descriptor(data, platform=platform, tag=tag, repository=REPOSITORY, require_hosted_url=True)
    (assets / f"release-{platform}.json").write_bytes((json.dumps(data, indent=2) + "\n").encode())


def sign(assets):
    # Only the Linux publishing job receives this key. It never runs the binaries.
    with tempfile.TemporaryDirectory() as work:
        key = Path(work) / "key.pem"
        key.write_text(os.environ.pop("MQTT_UPDATE_PRIVATE_KEY"))
        key.chmod(0o600)
        public = subprocess.check_output(["openssl", "pkey", "-in", key, "-pubout", "-outform", "DER"])
        if public != bytes.fromhex("302a300506032b6570032100" + os.environ["MQTT_UPDATE_PUBLIC_KEY"]):
            raise ValueError("The Ed25519 key pair does not match the application")
        for platform in ("macos", "windows"):
            path = assets / f"release-{platform}.json"
            subprocess.run(["openssl", "pkeyutl", "-sign", "-rawin", "-inkey", key,
                            "-in", path, "-out", path.with_suffix(".sig")], check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("platform", choices=["macos", "windows", "sign"])
    parser.add_argument("source", type=Path)
    args = parser.parse_args()
    if args.platform == "sign":
        sign(args.source)
    else:
        describe(args.source, Path("dist/github-release"), args.platform, "v" + os.environ["MQTT_RELEASE_VERSION"],
                 int(os.environ["MQTT_BUILD_NUMBER"]))
