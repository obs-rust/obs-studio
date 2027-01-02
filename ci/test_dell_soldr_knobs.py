#!/usr/bin/env -S uv run --script
"""Phase 5 (#6885, #6876) Dell E640 soldr daemon/cache tuning and perf guardrails.

    uv run python -m unittest ci/test_dell_soldr_knobs.py
"""

from __future__ import annotations

import re
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BUILD_PROJECT = ROOT / ".github/workflows/build-project.yaml"
RELEASE_RUST = ROOT / ".github/workflows/release-rust.yaml"
CARGO_TOML = ROOT / "Cargo.toml"
CI_TOOLING_DOC = ROOT / "docs/ci-tooling.md"
TIER2_RUN_TEST = ROOT / "ci/test_tier2_run.py"

DELL_ROUTABLE_JOBS = (
    "macos-build",
    "rust-tests-linux",
    "rust-lint-linux",
    "cross-compile",
    "rust-cross-lint",
    "rust-windows-link",
    "cmocka-link",
    "rust-cross-lint-release",
    "rust-tests-macos-build",
    "rust-linux-tier2-build",
    "rust-tier2-macos-build",
)


def job_block(path: Path, name: str) -> str:
    text = path.read_text(encoding="utf-8")
    m = re.search(rf"^  {re.escape(name)}:\s*$", text, re.M)
    assert m, f"job {name!r} not found in {path.name}"
    rest = text[m.start() :]
    nxt = re.search(r"^  [a-zA-Z0-9_-]+:\s*$", rest[len(m.group(0)) :], re.M)
    return rest[: len(m.group(0)) + nxt.start()] if nxt else rest


class DellSoldrKnobsTest(unittest.TestCase):
    def test_ci_workflows_set_soldr_durability_none(self):
        """Ephemeral and persistent Dell CI jobs skip crash-recovery fsyncs (#6885)."""
        for path in (BUILD_PROJECT, RELEASE_RUST):
            with self.subTest(workflow=path.name):
                text = path.read_text(encoding="utf-8")
                env = re.search(r"^env:\n((?:[ \t].*\n|\n)+)", text, re.M)
                self.assertIsNotNone(env)
                self.assertRegex(env[1], r"(?m)^  SOLDR_DURABILITY:\s*none\s*$")

    def test_dell_routable_jobs_set_soldr_cache_lifecycle(self):
        """Persistent Dell lanes flush at job boundaries (`job`), hosted runners flush per command (`command`)."""
        for job in DELL_ROUTABLE_JOBS:
            with self.subTest(job=job):
                block = job_block(BUILD_PROJECT, job)
                m = re.search(
                    r"(?m)^    env:\n(?:      .*\n)*?      SOLDR_CACHE_LIFECYCLE:\s*(.+?)\s*$",
                    block,
                )
                self.assertIsNotNone(m, f"{job} must set job-level SOLDR_CACHE_LIFECYCLE (#6885)")
                val = m.group(1)
                self.assertIn("'job'", val)
                self.assertIn("'command'", val)
                self.assertNotIn("runner.", val, "runner context is invalid in job-level env:")
                if job == "macos-build":
                    self.assertIn("matrix.target == 'arm64'", val)

    def test_dell_routable_jobs_set_zccache_staged_reflink_dir(self):
        """Dell-routable lanes share staged reflink payloads on /var/cache/obs-runner; hosted lanes leave it empty."""
        for job in DELL_ROUTABLE_JOBS:
            with self.subTest(job=job):
                block = job_block(BUILD_PROJECT, job)
                m = re.search(
                    r"(?m)^    env:\n(?:      .*\n)*?      ZCCACHE_STAGED_REFLINK_DIR:\s*(.+?)\s*$",
                    block,
                )
                self.assertIsNotNone(m, f"{job} must set job-level ZCCACHE_STAGED_REFLINK_DIR (#6885)")
                val = m.group(1)
                self.assertIn("'/var/cache/obs-runner/zccache-staged-reflinks'", val)
                self.assertIn("|| ''", val)
                self.assertNotIn("runner.", val, "runner context is invalid in job-level env:")
                if job == "macos-build":
                    self.assertIn("matrix.target == 'arm64'", val)

    def test_workspace_perf_settings_and_guardrails(self):
        """Verify Cargo.toml perf levers and never-violate guardrails (#6885)."""
        raw = CARGO_TOML.read_text(encoding="utf-8")
        data = tomllib.loads(raw)
        self.assertEqual(data["workspace"]["metadata"]["soldr"]["linker"], "reld")
        for profile in ("dev", "test"):
            override = data["profile"][profile]["build-override"]
            self.assertEqual(override["opt-level"], 3)
            self.assertIs(override["debug"], False)
        self.assertNotRegex(raw, r"(?m)^\s*codegen-units\s*=\s*1\b", "Never pin codegen-units = 1 in Cargo.toml")
        for path in (CARGO_TOML, BUILD_PROJECT, RELEASE_RUST, ROOT / "ci/local_gate.py"):
            self.assertNotIn(
                "share-generics=y",
                path.read_text(encoding="utf-8"),
                f"Never add -Zshare-generics=y in {path.name} (#6885)",
            )
        self.assertIn("CARGO_INCREMENTAL=0", TIER2_RUN_TEST.read_text(encoding="utf-8"))

    def test_docs_cover_dell_knobs_and_reflink_dir(self):
        doc = CI_TOOLING_DOC.read_text(encoding="utf-8")
        self.assertIn("SOLDR_DURABILITY=none", doc)
        self.assertIn("SOLDR_CACHE_LIFECYCLE=job", doc)
        self.assertIn("ZCCACHE_STAGED_REFLINK_DIR=/var/cache/obs-runner/zccache-staged-reflinks", doc)
        self.assertNotIn("`ZCCACHE_STAGED_REFLINK_DIR` remains deferred", doc)
        self.assertIn("persistent-root", doc)
        self.assertNotIn("s3-bucket: forge-ci", doc)


if __name__ == "__main__":
    unittest.main()
