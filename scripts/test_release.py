import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from release import describe, REPOSITORY


class ReleaseTest(unittest.TestCase):
    def test_flutter_archive_and_tamper_detection(self):
        for tag in ["v2.0.0", "v2.0.0-beta.1"]:
            with self.subTest(tag=tag), tempfile.TemporaryDirectory() as work:
                root = Path(work)
                source = root / "payload"
                source.write_bytes(b"synthetic release")
                for platform in ["macos", "windows"]:
                    describe(source, root, platform, tag, 1001)
                assemble = [sys.executable, Path(__file__).with_name("assemble_github_release.py"),
                            "--tag", tag, "--repository", REPOSITORY, "--assets", root]
                subprocess.run(assemble, check=True)
                archive = json.loads((root / "app-archive.json").read_text())
                self.assertEqual(archive["schemaVersion"], 3)
                self.assertEqual(archive["appName"], "MQTT Monitor")
                self.assertEqual(len(archive["items"]), 2)
                for item in archive["items"]:
                    data = json.loads((root / item["release"].split("/")[-1]).read_text())
                    self.assertEqual(data["channel"], "beta" if "-" in tag else "stable")
                    self.assertEqual(item["buildNumber"], data["buildNumber"])
                    if data["platform"] == "macos":
                        self.assertTrue(data["install"]["macosDmg"]["verifyPrimarySignature"])
                    else:
                        self.assertTrue(data["install"]["inno"]["inheritInstallDirectory"])
                        self.assertIn("/MQTTLEGACY=1", data["install"]["inno"]["silentArgs"])
                    self.assertEqual(data["artifact"]["sha256"], hashlib.sha256(source.read_bytes()).hexdigest())
                next(root.glob("*.exe")).write_bytes(b"damaged")
                self.assertNotEqual(subprocess.run(assemble, capture_output=True).returncode, 0)

    def test_signed_descriptors_use_the_pinned_release_key(self):
        import os
        from unittest.mock import patch
        from release import sign
        if not subprocess.check_output(["openssl", "version"]).startswith(b"OpenSSL 3"):
            self.skipTest("Release signing requires OpenSSL 3")
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            private = root / "test.pem"
            public = root / "test.pub"
            subprocess.run(["openssl", "genpkey", "-algorithm", "Ed25519", "-out", private], check=True)
            subprocess.run(["openssl", "pkey", "-in", private, "-pubout", "-out", public], check=True)
            der = subprocess.check_output(["openssl", "pkey", "-in", private, "-pubout", "-outform", "DER"])
            source = root / "payload"
            source.write_bytes(b"synthetic release")
            for platform in ["macos", "windows"]:
                describe(source, root, platform, "v2.0.0-beta.1", 1001)
            with patch.dict(os.environ, MQTT_UPDATE_PRIVATE_KEY=private.read_text(), MQTT_UPDATE_PUBLIC_KEY="00"*32):
                with self.assertRaises(ValueError):
                    sign(root)
            with patch.dict(os.environ, MQTT_UPDATE_PRIVATE_KEY=private.read_text(), MQTT_UPDATE_PUBLIC_KEY=der[-32:].hex()):
                sign(root)
            for platform in ["macos", "windows"]:
                descriptor = root / f"release-{platform}.json"
                verify = ["openssl", "pkeyutl", "-verify", "-rawin", "-pubin", "-inkey", public,
                          "-in", descriptor, "-sigfile", descriptor.with_suffix(".sig")]
                subprocess.run(verify, capture_output=True, check=True)
                descriptor.write_bytes(descriptor.read_bytes() + b" ")
                self.assertNotEqual(subprocess.run(verify, capture_output=True).returncode, 0)
