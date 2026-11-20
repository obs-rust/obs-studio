#!/usr/bin/env -S uv run --script
"""The Tier 2 consumer executes one Linux packet at its producer's real root."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]


def jobs():
    text = (ROOT / ".github/workflows/build-project.yaml").read_text()
    return dict(re.findall(r"^  ([\w-]+):\n(.*?)(?=^  [\w-]+:\n|\Z)", text, re.M | re.S))


class RunOnlyTest(unittest.TestCase):
    def test_consumer_only_downloads_verifies_and_executes(self):
        consumer = jobs()["rust-tier2-macos"]
        self.assertIn("rust-tier2-macos-build", consumer)
        self.assertIn("ci/macos_tier2_packet.py consume", consumer)
        self.assertIn("artifact-id", consumer)
        self.assertNotRegex(consumer, r"setup-soldr|cargo |cmake --|validate.sh|brew |xcrun|xcodebuild")

    def test_ci_sets_and_transfers_one_root_including_reruns(self):
        producer = jobs()["rust-tier2-macos-build"]
        consumer = jobs()["rust-tier2-macos"]
        self.assertIn("OBS_TIER2_ROOT:", producer)
        self.assertIn('common-root=', producer)
        self.assertIn("OBS_TIER2_ROOT: ${{ needs.rust-tier2-macos-build.outputs.common-root }}", consumer)
        self.assertIn("ci/macos_tier2_produce.py", producer)
        self.assertIn("ci/macos_tier2_packet.py stage", producer)
        self.assertIn("inputs.mq-heavy-labels", producer)
        self.assertIn("ubuntu-26.04", producer)

    def test_scripts_resolve_the_same_configurable_real_root(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve() / "source"
            root.mkdir()
            code = "import json, macos_tier2_packet as p, macos_tier2_produce as b; print(json.dumps([str(p.COMMON), str(b.produce.__defaults__[0])]))"
            result = subprocess.run([sys.executable, "-c", code], cwd=ROOT / "ci",
                                    env={**os.environ, "OBS_TIER2_ROOT": str(root)},
                                    check=True, capture_output=True, text=True)
            self.assertEqual(json.loads(result.stdout), [str(root), str(root)])


if __name__ == "__main__":
    unittest.main()
