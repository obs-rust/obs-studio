#!/usr/bin/env -S uv run --script
"""PR asan jobs find a clean master archive (#3501).

    uv run --no-project ci/test_sanitize_cache.py

A PR restores only what master saved. The nightly restored a stale archive,
compiled most of the tree again and saved old and new entries together: 962 MB
became 1.79 GB, the janitor deleted it, and every PR built cold (about 24 min
against about 4). tsan and valgrind shared the family budget with asan, so
their archives pushed it out and were deleted unused.
"""

from __future__ import annotations

import json
import re
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FIXTURES = ROOT / "ci" / "fixtures"
SANITIZERS = (ROOT / ".github/workflows/sanitizers.yaml").read_text(encoding="utf-8")
PUSH = (ROOT / ".github/workflows/push.yaml").read_text(encoding="utf-8")
SIZE_UNITS = {"MB": 1024**2, "GB": 1024**3}


def size(value: str) -> int:
    return int(float(value[:-2]) * SIZE_UNITS[value[-2:]])


def step(text: str, name: str) -> str:
    match = re.search(rf"^ *- name: {name}.*?(?=^ *- |\Z)", text, re.M | re.S)
    assert match, f"no step {name}"
    return match[0]


class FamilyTest(unittest.TestCase):
    def setUp(self):
        self.families = tomllib.loads((ROOT / "ci.toml").read_text(encoding="utf-8"))["cache"]["family"]

    def owner(self, key: str) -> str:
        # Literal prefix classification is first-match at the pinned ci-lint.
        return next(name for name, family in self.families.items()
                    if family.get("prefix") and key.startswith(family["prefix"]))

    def test_asan_archive_has_its_own_budget(self):
        asan = self.owner("zccache-sanitize-asan-ON-seed")
        for key in ("zccache-sanitize-tsan-ON-seed", "zccache-sanitize-valgrind-ON-seed", "zccache-appimage-seed"):
            with self.subTest(key=key):
                self.assertNotEqual(asan, self.owner(key))

    def test_family_holds_the_measured_archive_with_growth_room(self):
        # The limit that deleted the archive was the family's, not a shape's.
        family = self.families[self.owner("zccache-sanitize-asan-ON-seed")]
        snapshot = json.loads((FIXTURES / "sanitize-compiler-cache.json").read_text(encoding="utf-8"))
        for entry in snapshot["entries"]:
            with self.subTest(key=entry["key"]):
                self.assertGreaterEqual(size(family["max"]), 1.25 * entry["size_in_bytes"])


class SanitizersWorkflowTest(unittest.TestCase):
    def test_master_builds_fresh(self):
        restore = step(SANITIZERS, "Restore zccache")
        self.assertIn("github.ref != 'refs/heads/master'", restore)

    def test_only_asan_keeps_an_archive(self):
        self.assertIn("matrix.tool == 'asan'", step(SANITIZERS, "Restore zccache"))
        self.assertIn("matrix.tool == 'asan'", step(SANITIZERS, "Save zccache"))

    def test_build_only_saves_without_running_the_checks(self):
        for name in ("Replay the conversion ratchet", "Triage", "Upload logs"):
            with self.subTest(step=name):
                self.assertIn("!inputs.build_only", step(SANITIZERS, name))
        self.assertIn("SANITIZE_BUILD_ONLY", step(SANITIZERS, "Build, test and launch"))

    def test_a_push_refresh_and_the_nightly_do_not_cancel_each_other(self):
        block = re.search(r"^concurrency:\n((?:  .*\n)+)", SANITIZERS, re.M)[1]
        self.assertIn("github.event_name", block.split("cancel-in-progress")[0])
        self.assertRegex(block, r"cancel-in-progress: \$\{\{ github\.event_name != 'push' \}\}")


class PushWorkflowTest(unittest.TestCase):
    def test_a_master_push_builds_no_asan_archive(self):
        # Only a branch dispatch restores the archive, and the nightly saves one.
        # The push refresh took about 40 minutes of every run that found it stale.
        self.assertNotIn("sanitizers.yaml", PUSH)
        self.assertRegex(SANITIZERS, r"(?m)^  schedule:\n")


if __name__ == "__main__":
    unittest.main()
