#!/usr/bin/env -S uv run --script
"""A master build never saves a Tier 2 cache that a newer commit's entry already supersedes (#7294).

    uv run --no-project python -m unittest discover -s ci -p test_tier2_cache_supersede.py
"""

from __future__ import annotations

import contextlib
import io
import re
import tempfile
import unittest
from pathlib import Path

import tier2_cache_supersede as supersede

ROOT = Path(__file__).resolve().parent.parent
WORKFLOW = ROOT / ".github" / "workflows" / "build-project.yaml"
REPO = "obs-rust/obs-studio"
PARENT = "6a8dd8f407997debfdb76f35522bfdd35af40a10"
CHILD = "1fb70e8e53fbf98db503afbb93a2d309e0c5e2be"
GRANDPARENT = "0123456789abcdef0123456789abcdef01234567"
MODCACHE = "libobs-modules-tier2-linux-"
ZCCACHE = "zccache-tier2-linux-both-"

# The cache list on 2026-12-19 when push run 50469686939's build of 6a8dd8f
# reached its save: the queue had already published its child 1fb70e8e at
# 09:33:06Z, and the late 09:37:17Z save then shadowed it.
CACHES = {"actions_caches": [
    {"key": f"{MODCACHE}{CHILD}", "ref": "refs/heads/master", "created_at": "2026-12-19T09:33:06Z"},
    {"key": f"{MODCACHE}{GRANDPARENT}", "ref": "refs/heads/master", "created_at": "2026-12-19T08:50:00Z"},
    {"key": f"{ZCCACHE}{CHILD}-", "ref": "refs/heads/master", "created_at": "2026-12-19T09:33:10Z"},
]}

# compare/{base}...{head}: "ahead" when head descends from base.
HISTORY = {(PARENT, CHILD): "ahead", (PARENT, GRANDPARENT): "behind"}


def api(calls: list[str]):
    def fetch(path: str) -> dict:
        calls.append(path)
        if path.startswith(f"repos/{REPO}/actions/caches"):
            prefix = re.search(r"key=([^&]+)", path)[1]
            return {"actions_caches": [c for c in CACHES["actions_caches"] if c["key"].startswith(prefix)]}
        match = re.fullmatch(rf"repos/{REPO}/compare/([0-9a-f]+)\.\.\.([0-9a-f]+)", path)
        if match:
            return {"status": HISTORY.get((match[1], match[2]), "diverged")}
        raise AssertionError(path)
    return fetch


class SupersedeTest(unittest.TestCase):
    def test_the_late_save_of_the_parent_is_skipped(self):
        calls: list[str] = []
        self.assertEqual(supersede.newer_entry(REPO, PARENT, MODCACHE, api(calls)), f"{MODCACHE}{CHILD}")
        self.assertEqual(supersede.newer_entry(REPO, PARENT, ZCCACHE, api(calls)), f"{ZCCACHE}{CHILD}-")

    def test_an_ancestor_entry_never_blocks_a_newer_commit(self):
        # The queue publish of an older commit can land after this build
        # started; "created after the run started" would then drop the newer save.
        self.assertIsNone(supersede.newer_entry(REPO, CHILD, MODCACHE, api([])))

    def test_its_own_key_is_not_a_newer_entry(self):
        calls: list[str] = []
        self.assertIsNone(supersede.newer_entry(REPO, CHILD, ZCCACHE, api(calls)))
        self.assertFalse(any("/compare/" in c for c in calls), calls)

    def test_main_writes_one_output_per_family_and_fails_open(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "out"
            text = io.StringIO()
            with contextlib.redirect_stdout(text):
                supersede.main(["--repo", REPO, "--sha", PARENT, "--output", str(out),
                                "--family", f"modcache={MODCACHE}", "--family", f"zccache={ZCCACHE}"], fetch=api([]))
            self.assertEqual(out.read_text(encoding="utf-8").split(), ["modcache=false", "zccache=false"])
            self.assertIn(CHILD, text.getvalue())

            def broken(path: str) -> dict:
                raise OSError("api down")
            out.unlink()
            with contextlib.redirect_stdout(io.StringIO()):
                supersede.main(["--repo", REPO, "--sha", PARENT, "--output", str(out),
                                "--family", f"modcache={MODCACHE}"], fetch=broken)
            self.assertEqual(out.read_text(encoding="utf-8").split(), ["modcache=true"])


class WorkflowTest(unittest.TestCase):
    def test_master_tier2_saves_check_for_a_newer_entry_first(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        check = text.index("      - name: Check for Newer Tier 2 Caches 🔎")
        for name, output in (("Save Tier 2 Module Cache 💾", "modcache"), ("Save Tier 2 zccache 💾", "zccache")):
            start = text.index(f"      - name: {name}")
            self.assertLess(check, start)
            body = text[start:text.index("\n      - ", start + 1)]
            self.assertIn(f"steps.tier2-supersede.outputs.{output} != 'false'", body)
        body = text[check:text.index("\n      - ", check + 1)]
        self.assertIn("uv run --no-project ci/tier2_cache_supersede.py", body)
        self.assertIn(f"modcache={MODCACHE}", body)
        self.assertIn(f"zccache={ZCCACHE}", body)
        self.assertIn("refs/heads/master", body)


if __name__ == "__main__":
    unittest.main()
