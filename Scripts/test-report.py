"""Run the packaged --json command against a synthetic, read-only cache."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
import unittest


PULSE = Path(__file__).resolve().parents[1] / "build.noindex/Pulse.app/Contents/MacOS/Pulse"


class OfflineReportTests(unittest.TestCase):
    def test_localized_balances(self):
        with tempfile.TemporaryDirectory() as home:
            env = {"PATH": os.environ["PATH"], "HOME": home, "CFFIXED_USER_HOME": home}
            # Foundation resolves Application Support independently of $HOME.
            # Refuse to create any files if the temporary home was ignored.
            support = Path(subprocess.check_output(
                ["swift", "-e", "import Foundation; print(URL.applicationSupportDirectory.path)"],
                env=env, text=True, timeout=60,
            ).strip())
            cache = support / "Pulse/last-readings.json"
            self.assertIn(Path(home).resolve(), cache.resolve().parents)
            cache.parent.mkdir(parents=True, exist_ok=True)
            balances = {
                "meshy": {"unit": "credits", "amount": 1234.25},
                "tripo": {"unit": "credits", "amount": 1234.25, "reserved": 3.5},
                "poe": {"unit": "points", "amount": 1234.25},
                "hyper": {"unit": "HC", "amount": 1234.25},
            }
            observed = time.time() - 978307200  # Swift's 2001 reference date
            entries = {
                key: {"windows": [], "observedAt": observed, "creditBalance": "old", "unitBalance": value}
                for key, value in balances.items()
            }
            original = json.dumps(entries).encode()
            cache.write_bytes(original)
            labels = {}
            for language in ("english", "chineseSimplified", "chineseTraditional", "japanese", "korean", "russian"):
                output = subprocess.check_output(
                    [PULSE, "--json", "-settings.enabledProviders", "(meshy, tripo, poe, hyper)",
                     "-settings.language", language],
                    env=env, timeout=10,
                )
                rows = json.loads(output)["accounts"]
                self.assertEqual(len(rows), len(balances))
                self.assertEqual({row["id"]: row["unitBalance"] for row in rows}, balances)
                self.assertTrue(all(row["windows"] == [] and "headline" not in row for row in rows))
                labels[language] = {row["id"]: row["creditBalance"] for row in rows}
                self.assertNotIn("old", labels[language].values())
                self.assertEqual(cache.read_bytes(), original)

            self.assertEqual(labels["english"], {
                "meshy": "1,234 credits", "tripo": "1,234.25 credits, 3.5 reserved",
                "poe": "1,234 points", "hyper": "1,234.25 HC",
            })
            self.assertEqual(len({row["tripo"] for row in labels.values()}), len(labels))
            self.assertIn("234,25 HC", labels["russian"]["hyper"])


if __name__ == "__main__":
    unittest.main()
