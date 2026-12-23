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
    def test_tier2_macos_runners_are_serialized(self):
        """Serialize macos-26 Tier 2 jobs so a full nightly stays within the 5-runner hosted cap (#6073)."""
        ctest = job_block(BUILD_PROJECT, "rust-tier2-macos-ctest")
        asan = job_block(BUILD_PROJECT, "rust-tier2-macos-asan")
        self.assertIn("rust-tier2-macos", re.search(r"^\s+needs:\s*\[([^\]]+)\]", ctest, re.M).group(1).split(", "))
        self.assertIn("rust-tier2-macos-ctest", re.search(r"^\s+needs:\s*\[([^\]]+)\]", asan, re.M).group(1).split(", "))

    def test_macos_smoke_requires_build_and_sign_success(self):
        """Do not claim macos-26 runners or fail with Artifact not found when build/macos_sign failed (#7587)."""
        smoke = job_block(RELEASE_RUST, "macos_smoke")
        cond = re.search(r"^\s+if:\s*(.+)$", smoke, re.M).group(1)
        self.assertIn("needs.build.result == 'success'", cond)
        self.assertIn("needs.macos_sign.result == 'success'", cond)
        self.assertNotIn("always()", cond)


if __name__ == "__main__":
    unittest.main()
