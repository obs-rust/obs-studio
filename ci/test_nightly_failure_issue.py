#!/usr/bin/env -S uv run --script
"""The nightly full run opens an issue when it fails (#992).

    uv run python -m unittest ci/test_nightly_failure_issue.py

PRs and the merge queue run only the fast path, so the scheduled run on master
is the safety net for anything that slips through. It is only useful if a
failure is noticed, so scheduled.yaml files (or updates) an issue on failure.
"""

from __future__ import annotations

import os
import unittest
from pathlib import Path
from unittest import mock

import scheduled_steps

ROOT = Path(__file__).resolve().parent.parent
SCHEDULED = ROOT / ".github" / "workflows" / "scheduled.yaml"


class NightlyFailureIssueTest(unittest.TestCase):
    def setUp(self):
        text = SCHEDULED.read_text(encoding="utf-8")
        start = text.index("  report-nightly-failure:")
        end = text.index("\n  analyze-project:", start)
        self.job = text[start:end]

    def test_runs_only_after_a_failed_scheduled_build(self):
        self.assertIn("needs: [build-project, analyze-project, codeql]", self.job)
        for need in ("!cancelled()", "github.event_name == 'schedule'", "contains(needs.*.result, 'failure')",
                     "contains(needs.*.result, 'cancelled')"):
            self.assertIn(need, self.job)

    def test_can_write_issues(self):
        self.assertIn("issues: write", self.job)
        self.assertIn("actions: read", self.job)

    def test_names_the_commits_since_the_last_green_build(self):
        answers = {"workflows": "2 bbb\n1 aaa", "runs/2/": "false", "runs/1/": "true"}

        def gh_api(path, _jq):
            return next(value for key, value in answers.items() if key in path)

        env = {"GH_REPO": "o/r", "SHA": "ccc"}
        with mock.patch.object(scheduled_steps, "gh_api", gh_api), mock.patch.dict(os.environ, env):
            self.assertEqual(scheduled_steps.commit_range(),
                             "\n\nCommits since the last green nightly: https://github.com/o/r/compare/aaa...ccc")
            answers["workflows"] = ""
            self.assertEqual(scheduled_steps.commit_range(), "")

    def test_ci_plan_guards_name_the_producer_result(self):
        pull = (ROOT / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8")
        self.assertNotIn("!= 'false'", pull)
        for producer, output in (("format-admission", "swift"), ("build-project", "data")):
            self.assertIn(f"needs.{producer}.result != 'success' || needs.{producer}.outputs.{output} == 'true'", pull)

    def test_reuses_an_open_issue_instead_of_piling_up(self):
        # The lookup and the comment/create choice moved into
        # ci/scheduled_steps.py (#2822); the step is that one call now.
        self.assertIn("ci/scheduled_steps.py report-nightly-failure", self.job)
        module = (ROOT / "ci" / "scheduled_steps.py").read_text(encoding="utf-8")
        self.assertIn("'issue',", module)
        self.assertIn("'--state',", module)
        self.assertIn("'open',", module)
        self.assertIn("'comment',", module)
        self.assertIn("'create',", module)


if __name__ == "__main__":
    unittest.main()
