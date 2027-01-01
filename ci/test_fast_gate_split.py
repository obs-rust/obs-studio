#!/usr/bin/env -S uv run --script
"""Fast Lint and Fast Gate run side by side (#8353).

Lint, Dylint and the unit tests ran one after another in one job and reached
its 20 minute bound. Neither job waits for the other, and CI Gate requires both.
"""
from __future__ import annotations

import re
import unittest
from pathlib import Path

import gate_jobs
from ci_scope import Scope

BUILD = (Path(__file__).resolve().parents[1] / ".github/workflows/build-project.yaml").read_text(encoding="utf-8")
JOBS = dict(re.findall(r"^  ([\w-]+):\n(.*?)(?=^  [\w-]+:\n|\Z)", BUILD.split("\njobs:\n", 1)[1], re.M | re.S))
LINT, TESTS = "Build 🧱 / Fast Lint 🔎", "Build 🧱 / Fast Gate ⚡"


def line(job: str, key: str) -> str:
    return re.search(rf"^    {key}: (.*)$", JOBS[job], re.M)[1]


def succeeded(name: str) -> dict:
    return {"name": name, "status": "completed", "conclusion": "success"}


class SplitTest(unittest.TestCase):
    def test_lint_and_tests_are_parallel_jobs_with_one_condition(self):
        for key in ("if", "needs", "runs-on", "timeout-minutes"):
            with self.subTest(key=key):
                self.assertEqual(line("rust-lint-linux", key), line("rust-tests-linux", key))
        self.assertEqual(line("rust-lint-linux", "name"), "Fast Lint 🔎")
        self.assertNotIn("rust-tests-linux", line("rust-lint-linux", "needs"))

    def test_each_step_lives_in_exactly_one_job(self):
        for command in ("ci/local_gate.py --lane lint\n", "ci/local_gate.py --lane lint --queue-checks",
                        "ci/local_gate.py --lane dylint"):
            with self.subTest(command=command):
                self.assertIn(command, JOBS["rust-lint-linux"])
                self.assertNotIn(command, JOBS["rust-tests-linux"])
        for command in ("ci/local_gate.py --test-diff", "ci/local_gate.py --lane rust-test",
                        "Build Touched Linux Targets"):
            with self.subTest(command=command):
                self.assertIn(command, JOBS["rust-tests-linux"])
                self.assertNotIn(command, JOBS["rust-lint-linux"])

    def test_gate_requires_both_on_pr_and_queue(self):
        selected = Scope(core=True, macos=False, windows=False)
        manifests = {"merge_group": gate_jobs.expected_jobs(selected),
                     "pull_request": gate_jobs.pr_expected_jobs(selected, [], {})}
        for event, expected in manifests.items():
            for missing in (LINT, TESTS):
                with self.subTest(event=event, missing=missing):
                    self.assertIn(missing, expected)
                    rest = [succeeded(n) for n in expected if n != missing]
                    for extra in ([], [{**succeeded(missing), "conclusion": "skipped"}]):
                        self.assertEqual(gate_jobs.blocking(rest + extra, expected=expected), [missing])


if __name__ == "__main__":
    unittest.main()
