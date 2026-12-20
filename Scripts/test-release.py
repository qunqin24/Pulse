"""Offline release checks. No keychain, real feed, disk image mount or GitHub calls."""

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
import xml.etree.ElementTree as ET
import zipfile


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        scripts = self.root / "Scripts"
        scripts.mkdir()
        for name in ("appcast.py", "changelog.py", "check-release.sh"):
            shutil.copy2(Path(__file__).with_name(name), scripts / name)
        (self.root / "CHANGELOG.md").write_text(
            "## 2.0.0\n\n**中文**\n\n- **新记录** 测试。\n\n**English**\n\n- **New record** Test.\n"
        )
        self.env = {"PATH": f"{scripts}:/usr/bin:/bin", "SPARKLE_PRIVATE_KEY": "test-only"}
        self.stub("Scripts/check-bundle.sh", 'test -x "$1/Contents/MacOS/Pulse"')
        self.stub("Scripts/hdiutil", 'test "$1" = verify')
        self.stub("Scripts/swift", 'test "$3" = "sample" && test -z "${SPARKLE_PRIVATE_KEY:-}"')
        self.stub(".build/artifacts/bin/old_dsa_scripts/sign_update", "exit 1")
        self.stub(".build/artifacts/bin/sign_update", """
            test -z "${SPARKLE_PRIVATE_KEY:-}" || exit 1
            test "$1" = --ed-key-file && test "$2" = - || exit 1
            read -r key
            test "$key" = test-only || exit 1
            length=$(wc -c < "$3" | tr -d ' ')
            printf 'sparkle:edSignature="sample" length="%s"\\n' "$length"
        """)
        self.stub("build.noindex/Pulse.app/Contents/MacOS/Pulse", "exit 0")

    def stub(self, name, body):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("#!/bin/bash\nset -eu\n" + body + "\n")
        path.chmod(0o755)

    def package(self, version="2.0.0"):
        (self.root / "VERSION").write_text(version)
        name = "Pulse.app/Contents/MacOS/Pulse"
        build = self.root / "build.noindex"
        (build / f"Pulse-{version}.dmg").write_bytes(b"test image")
        archive = build / f"Pulse-{version}.zip"
        with zipfile.ZipFile(archive, "w") as output:
            output.write(build / name, name)
        return archive

    def command(self, *args, succeeds=True):
        result = subprocess.run(args, cwd=self.root, env=self.env, capture_output=True, text=True)
        self.assertEqual(result.returncode == 0, succeeds, result.stderr + result.stdout)
        return result.stdout

    def test_preflight(self):
        archive = self.package()
        self.command("Scripts/check-release.sh")
        self.stub("Scripts/swift", "exit 1")
        self.command("Scripts/check-release.sh", succeeds=False)
        self.env.pop("SPARKLE_PRIVATE_KEY")
        self.command("Scripts/check-release.sh", succeeds=False)
        self.package("2.0.0-beta.1")
        self.command("Scripts/check-release.sh")
        self.assertFalse(list(self.root.glob("appcast*.xml")))
        archive = self.package()
        archive.write_bytes(b"invalid")
        self.env["SPARKLE_PRIVATE_KEY"] = "test-only"
        self.stub("Scripts/swift", "exit 0")
        self.command("Scripts/check-release.sh", succeeds=False)

    def test_invalid_signature_preserves_feeds(self):
        archive = self.package()
        args = (sys.executable, "Scripts/appcast.py", "2.0.0", archive)
        self.command(*args, "https://example.invalid/valid.zip")
        before = {p: p.read_bytes() for p in self.root.glob("appcast*.xml")}
        self.assertEqual(len(before), 3)
        self.stub("Scripts/swift", "exit 1")
        self.command(*args, "https://example.invalid/bad.zip", succeeds=False)
        self.assertEqual(before, {p: p.read_bytes() for p in self.root.glob("appcast*.xml")})

    def test_sparkle_interoperability(self):
        # SwiftPM supplies the real tool on macOS CI after the build step.
        tool = Path(__file__).resolve().parents[1] / ".build/artifacts/sparkle/Sparkle/bin/sign_update"
        if not tool.is_file() or sys.platform != "darwin":
            self.skipTest("Requires Sparkle from a macOS SwiftPM build")
        archive = self.package()
        signer = self.root / ".build/artifacts/bin/sign_update"
        signer.unlink()
        signer.symlink_to(tool)
        (self.root / "Scripts/swift").unlink()
        shutil.copy2(Path(__file__).with_name("verify-update.swift"), self.root / "Scripts")
        self.env["HOME"] = str(self.root)
        private, public, other = self.command("swift", "-e", """
            import CryptoKit
            import Foundation
            let key = Curve25519.Signing.PrivateKey()
            print(key.rawRepresentation.base64EncodedString())
            print(key.publicKey.rawRepresentation.base64EncodedString())
            print(Curve25519.Signing.PrivateKey().publicKey.rawRepresentation.base64EncodedString())
        """).splitlines()
        self.env["SPARKLE_PRIVATE_KEY"] = private
        path = self.root / "Scripts/sparkle-public-key.txt"
        path.write_text(public)
        self.command(sys.executable, "Scripts/appcast.py", "--preflight", archive)
        path.write_text(other)
        self.command(sys.executable, "Scripts/appcast.py", "--preflight", archive, succeeds=False)
        self.assertFalse(list(self.root.glob("appcast*.xml")))

    def test_bilingual_notes_and_replacement(self):
        notes = self.command(sys.executable, "Scripts/changelog.py", "2.0.0", "--release-notes")
        for anchor in ("cn", "en"):
            self.assertIn(f'id="{anchor}-pulse-2.0.0"', notes)
        archive = self.package()
        for attempt in (1, 2):
            with zipfile.ZipFile(archive, "a") as output:
                output.writestr(f"change-{attempt}", "test")
            url = f"https://example.invalid/{attempt}.zip"
            self.command(sys.executable, "Scripts/appcast.py", "2.0.0", archive, url)
            for suffix in ("", "-en", "-zh"):
                items = ET.parse(self.root / f"appcast{suffix}.xml").findall("channel/item")
                self.assertEqual(len(items), 1)
                enclosure = items[0].find("enclosure")
                self.assertEqual(enclosure.get("url"), url)
                self.assertEqual(enclosure.get("length"), str(archive.stat().st_size))
                body = "".join(items[0].itertext())
                self.assertEqual("新记录" in body, suffix != "-en")
                self.assertEqual("New record" in body, suffix != "-zh")


if __name__ == "__main__":
    unittest.main()
