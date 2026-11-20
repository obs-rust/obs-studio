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

    def test_local_common_root_is_allowed_but_other_producer_paths_fail(self):
        import macos_tier2_packet as packet

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            resource = root / "paths"
            resource.write_bytes(b"/home/worker/build/src/fixture")
            common = Path("/home/worker/build/src")
            self.assertEqual(packet.scan(root, ["/home/worker"], common)["producer_path_matches"], 0)
            resource.write_bytes(b"/home/worker/build/src/fixture /home/worker/.soldr/sdk")
            with self.assertRaisesRegex(ValueError, "producer path survives"):
                packet.scan(root, ["/home/worker"], common)

    def test_gate_rejects_missing_or_failed_producer(self):
        import gate_jobs
        from ci_scope import scope

        selected = scope(["libobs/obs.c.h"], event="merge_group")
        expected = gate_jobs.expected_jobs(selected)
        producer = "Build 🧱 / macOS Tier 2 Artifacts 🐧"
        self.assertIn(producer, expected)
        records = [{"name": name, "status": "completed", "conclusion": "success"} for name in expected]
        for conclusion in ("failure", "skipped", "cancelled", None):
            broken = [record | {"conclusion": conclusion} if record["name"] == producer else record for record in records]
            self.assertEqual(gate_jobs.blocking(broken, expected=expected), [producer])
        self.assertEqual(gate_jobs.blocking([record for record in records if record["name"] != producer], expected=expected), [producer])


if __name__ == "__main__":
    unittest.main()
