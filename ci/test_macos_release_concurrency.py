"""Guard macos-26 runner concurrency and macos_smoke gating (#6073, #7587)."""

from pathlib import Path
import re
import unittest


ROOT = Path(__file__).resolve().parents[1]
BUILD_PROJECT = ROOT / ".github/workflows/build-project.yaml"
RELEASE_RUST = ROOT / ".github/workflows/release-rust.yaml"


def job_block(path: Path, name: str) -> str:
    text = path.read_text(encoding="utf-8")
    m = re.search(rf"^  {re.escape(name)}:\n(.*?)(?=^  [a-z0-9_-]+:|\Z)", text, re.S | re.M)
    assert m is not None, f"job {name!r} not found in {path.name}"
    return m.group(1)


class MacosReleaseConcurrencyTest(unittest.TestCase):
    def test_prebuilt_macos_consumers_share_one_runner_and_serialize_asan(self):
        """Consolidate prebuilt macOS consumers into one macos-26 job and serialize ASan after it (#6073)."""
        text = BUILD_PROJECT.read_text(encoding="utf-8")
        for retired in ("rust-tier2-macos", "rust-tier2-macos-ctest"):
            self.assertNotRegex(text, rf"^  {re.escape(retired)}:\s*$", f"{retired} must be consolidated into rust-tests-macos")
        consumer = job_block(BUILD_PROJECT, "rust-tests-macos")
        consumer_needs = re.search(r"^\s+needs:\s*\[([^\]]+)\]", consumer, re.M).group(1).split(", ")
        self.assertIn("rust-tests-macos-build", consumer_needs)
        self.assertIn("rust-tier2-macos-build", consumer_needs)
        self.assertIn("ci/macos_test_artifact.py run", consumer)
        self.assertIn("ci/macos_tier2_bundle.py run", consumer)
        self.assertIn("OBS_TIER2_PREBUILT: 1", consumer)
        asan = job_block(BUILD_PROJECT, "rust-tier2-macos-asan")
        self.assertIn("rust-tests-macos", re.search(r"^\s+needs:\s*\[([^\]]+)\]", asan, re.M).group(1).split(", "))

    def test_macos_smoke_requires_build_and_sign_success(self):
        """Do not claim macos-26 runners or fail with Artifact not found when build/macos_sign failed (#7587)."""
        smoke = job_block(RELEASE_RUST, "macos_smoke")
        cond = re.search(r"^\s+if:\s*(.+)$", smoke, re.M).group(1)
        self.assertIn("needs.build.result == 'success'", cond)
        self.assertIn("needs.macos_sign.result == 'success'", cond)
        self.assertNotIn("always()", cond)


if __name__ == "__main__":
    unittest.main()
