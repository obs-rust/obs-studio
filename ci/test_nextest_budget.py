#!/usr/bin/env -S uv run --script
"""nextest enforces the per-test time budget (#2888).

    uv run python -m unittest ci/test_nextest_budget.py

Decided on #2888: a test is SLOW at 10 s and fails at 30 s
(`slow-timeout = { period = "10s", terminate-after = 3 }`); a test that needs
more gets a named override whose comment cites the issue.
"""

from __future__ import annotations

import re
import tomllib
import unittest
from pathlib import Path

CONFIG = Path(__file__).resolve().parent / "nextest.toml"


class NextestBudgetTest(unittest.TestCase):
    def setUp(self) -> None:
        self.text = CONFIG.read_text(encoding="utf-8")
        self.cfg = tomllib.loads(self.text)

    def test_default_profile_marks_slow_at_10s_and_fails_at_30s(self):
        slow = self.cfg["profile"]["default"].get("slow-timeout")
        self.assertEqual(slow, {"period": "10s", "terminate-after": 3})

    def test_every_override_is_named_and_cites_its_issue(self):
        overrides = self.cfg["profile"]["default"].get("overrides", [])
        self.assertTrue(overrides, "expected the named exceptions of #2888")
        for o in overrides:
            self.assertIn("test(", o["filter"], o)
            self.assertNotIn("all()", o["filter"], o)
            if "slow-timeout" not in o:
                # Scheduling-only rules cannot alter selection, concurrency,
                # retries or timeouts. Timeout exceptions keep the #2888 check.
                self.assertEqual(set(o), {"filter", "priority"}, o)
                self.assertIs(type(o["priority"]), int, o)
                self.assertTrue(-100 <= o["priority"] <= 100, o)
        for before, override in zip(self.text.split("[[profile.default.overrides]]"), overrides):
            comment = before.rstrip().splitlines()[-1]
            issue = "#2888" in comment if "slow-timeout" in override else re.search(r"#\d+", comment)
            self.assertTrue(comment.startswith("#") and issue, comment)

    def test_ci_profiles_use_compact_output_and_junit_while_preserving_budgets(self):
        # #8220: CI profiles suppress per-test PASS spam and emit JUnit XML
        # while keeping [profile.default]'s #2888 budgets (for `ci`) and
        # [profile.full]'s non-terminating 60s slow-timeout (for `ci-full`).
        profiles = self.cfg["profile"]
        for name, expected_report in (("ci", "obs-studio-ci"), ("ci-full", "obs-studio-ci-full")):
            with self.subTest(profile=name):
                self.assertIn(name, profiles)
                profile = profiles[name]
                self.assertIs(profile.get("fail-fast"), False)
                self.assertEqual(profile.get("status-level"), "fail")
                self.assertEqual(profile.get("final-status-level"), "slow")
                self.assertEqual(profile.get("failure-output"), "immediate-final")
                self.assertEqual(profile.get("success-output"), "never")
                self.assertIs(profile.get("hide-progress-bar"), True)
                junit = profile.get("junit", {})
                self.assertEqual(junit.get("path"), "junit-ci.xml")
                self.assertEqual(junit.get("report-name"), expected_report)
                self.assertIs(junit.get("store-success-output"), False)
                self.assertIs(junit.get("store-failure-output"), True)

        # `ci` inherits [profile.default]'s #2888 slow-timeout and retries = 0.
        self.assertNotIn("slow-timeout", profiles["ci"])
        self.assertNotIn("retries", profiles["ci"])
        # `ci-full` mirrors [profile.full]'s non-terminating 60s slow-timeout.
        self.assertEqual(profiles["ci-full"].get("slow-timeout"), {"period": "60s"})
        full_overrides = profiles["ci-full"].get("overrides", [])
        self.assertTrue(
            any(o.get("filter") == "all()" and o.get("slow-timeout") == {"period": "60s"} for o in full_overrides),
            full_overrides,
        )

    def test_native_build_timeout_excludes_pure_json_registration_checks(self):
        overrides = self.cfg["profile"]["default"].get("overrides", [])
        native_group = [o for o in overrides if o.get("test-group") == "native-build"]
        self.assertEqual(len(native_group), 1, native_group)
        expr = native_group[0]["filter"]
        self.assertIn("native_build::", expr)
        self.assertIn("!test(/native_build::canonical_.*_(is|are)_registered$/)", expr)
        self.assertIn("!test(/native_build::canonical_.*_guards$/)", expr)


if __name__ == "__main__":
    unittest.main()
