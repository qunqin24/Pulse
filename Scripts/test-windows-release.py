"""Offline checks of Scripts/windows-release.py. Run: python3 Scripts/test-windows-release.py"""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS))
spec = importlib.util.spec_from_file_location("windows_release", SCRIPTS / "windows-release.py")
release = importlib.util.module_from_spec(spec)
spec.loader.exec_module(release)

BOTH = "**中文**\n\n**新功能**\n\n- **甲。** 一句话。\n\n**English**\n\n**New**\n\n- **One.** A sentence.\n"
TEXT = f"# Previews\n\n## 2.1.0-preview.2\n\n{BOTH}\n## 2.1.0-preview.1\n\n{BOTH}"


class WindowsReleaseTests(unittest.TestCase):
    def test_only_a_preview_after_the_released_version(self):
        self.assertIsNone(release.problem("2.1.0-preview.2", TEXT, "2.0.9"))
        for version, mac in (
            ("2.1.0-preview.2", "2.1.0"),
            ("2.1.0-preview.2", "2.10.0"),
            ("2.1.0", "2.0.0"),
            ("2.1.0-beta.1", "2.0.0"),
            ("2.1.0-preview.0", "2.0.0"),
            ("v2.1.0-preview.1", "2.0.0"),
            ("2.1.0-preview.3", "2.0.0"),
        ):
            self.assertIsNotNone(release.problem(version, TEXT, mac), (version, mac))

    def test_both_languages_are_needed(self):
        for body in (BOTH.split("**English**")[0], BOTH.replace("**中文**", "")):
            self.assertIsNotNone(release.problem("2.1.0-preview.1", f"## 2.1.0-preview.1\n\n{body}", "2.0.0"))

    def test_the_page(self):
        first, second = (release.page(f"2.1.0-preview.{at}", TEXT) for at in (1, 2))
        for anchor in ("cn", "en"):
            self.assertIn(f'<h2 id="{anchor}-pulse-2.1.0-preview.2">', second)
        self.assertIn("**Already running 2.1.0-preview.1?**", second)
        self.assertNotIn("Already running", first)
        self.assertIn("Pulse-Windows-2.1.0-preview.1-x64-Setup.exe", first)
        self.assertNotIn(".dmg", first)

    def test_every_written_preview_has_a_page(self):
        text = release.CHANGELOG.read_text(encoding="utf-8")
        for version in release.versions(text):
            self.assertIsNone(release.problem(version, text, "0.0.1"))
            self.assertNotIn("{", release.page(version, text))


if __name__ == "__main__":
    unittest.main()
