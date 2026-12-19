#!/usr/bin/env -S uv run --script
"""The AppImage build prunes its compiler cache before saving it (#7323).

    uv run --no-project python -m unittest discover -s ci -p test_appimage_zccache_bound.py

appimage.yaml restored the newest zccache-appimage- entry, built, and saved the
whole store again, so every master run added its misses to what it restored:
527 MB on 2026-12-08, 1.12 GB on 2026-12-19, against the 400MB `appimage`
shape of the `zccache` family in ci.toml. windows-tier2-ccache did the same
until #7312. The prune is the one Tier 2 uses (#7243, #7293):
ci/tier2_zccache_bound.py runs zccache's own least-recently-used disk
maintenance, budgeted the way the store is measured. It runs after the build,
so what this build used is the newest and survives, inside the build image
(its pinned zccache, and the store is root's until it is handed back).
"""

from __future__ import annotations

import re
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WORKFLOW = ROOT / ".github" / "workflows" / "appimage.yaml"
CI_TOML = ROOT / "ci.toml"
MIB = 1024 * 1024


def steps() -> list[str]:
    return re.split(r"\n(?=      - (?:name|uses): )", WORKFLOW.read_text(encoding="utf-8"))


def index(all_steps: list[str], name: str) -> int:
    return next(i for i, s in enumerate(all_steps) if f"name: {name}" in s)


def shape_bytes() -> int:
    """The zccache family's appimage shape; the repo's sizes are binary (ci/cache_ledger.py)."""
    text = CI_TOML.read_text(encoding="utf-8")
    line = next(line for line in text.splitlines() if line.startswith("zccache = "))
    family = tomllib.loads(line)["zccache"]
    amount, unit = re.fullmatch(r"(\d+)(MB|GB)", family["shapes"]["appimage"]["max"]).groups()
    return int(amount) * (MIB if unit == "MB" else 1024 * MIB)


class AppImageZccacheBound(unittest.TestCase):
    def prune_step(self) -> str:
        hits = [s for s in steps() if "ci/tier2_zccache_bound.py" in s]
        self.assertEqual(len(hits), 1, "no step prunes .zccache with ci/tier2_zccache_bound.py (#7323)")
        return hits[0]

    def test_the_store_is_pruned_after_the_build_and_before_the_save(self) -> None:
        all_steps = steps()
        prune = all_steps.index(self.prune_step())
        self.assertLess(index(all_steps, "Build 🧱"), prune)
        self.assertLess(prune, index(all_steps, "Save zccache"))
        # Inside the image: its pinned zccache, and root still owns the store.
        self.assertLess(prune, index(all_steps, "Return zccache to the runner user"))

    def test_the_prune_runs_whenever_the_save_runs(self) -> None:
        all_steps = steps()
        save_if = re.search(r"if: (.*)", all_steps[index(all_steps, "Save zccache")]).group(1)
        self.assertIn("always()", save_if)
        self.assertRegex(self.prune_step(), r"if: always\(\)")

    def test_the_prune_uses_the_image_zccache_and_evicts(self) -> None:
        body = self.prune_step()
        self.assertIn("build-aux/appimage/manylinux/run.py", body)
        self.assertIn("--zccache /usr/local/bin/zccache", body)
        self.assertIn('--dir "$ZCCACHE_CACHE_DIR"', body)
        self.assertIn("--prune", body)
        self.assertNotIn("rm -rf", body)

    def test_the_cap_fits_the_family_shape(self) -> None:
        cap = re.search(r"--cap-mib (\d+)", self.prune_step())
        self.assertIsNotNone(cap, "the prune has no --cap-mib")
        self.assertLessEqual(int(cap[1]) * MIB, shape_bytes())

    def test_the_shape_is_not_raised_to_hide_the_growth(self) -> None:
        self.assertLessEqual(shape_bytes(), 400 * MIB)

    def test_the_bound_declares_the_python_it_needs(self) -> None:
        # The image's uv picks the interpreter from the script's metadata, as
        # it does for build.py; the bound needs datetime.UTC (3.11).
        text = (ROOT / "ci" / "tier2_zccache_bound.py").read_text(encoding="utf-8")
        self.assertRegex(text, r'# /// script\n# requires-python = ">=3\.11"\n# ///')


if __name__ == "__main__":
    unittest.main()
