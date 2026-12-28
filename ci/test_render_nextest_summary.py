#!/usr/bin/env -S uv run --script
"""Unit tests for ci/render_nextest_summary.py (#8220).

    uv run python -m unittest ci/test_render_nextest_summary.py
"""

from __future__ import annotations

import importlib.util
import io
import os
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest import mock

CI_DIR = Path(__file__).resolve().parent
MODULE_PATH = CI_DIR / "render_nextest_summary.py"


def load_renderer():
    spec = importlib.util.spec_from_file_location("render_nextest_summary", MODULE_PATH)
    if spec is None or spec.loader is None:
        raise FileNotFoundError(f"Cannot load {MODULE_PATH}")
    mod = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = mod
    spec.loader.exec_module(mod)
    return mod


SAMPLE_JUNIT = """<?xml version="1.0" encoding="UTF-8"?>
<testsuites name="obs-studio-ci" tests="5" failures="1" errors="1" time="42.50">
  <testsuite name="obs-util::unit" tests="3" failures="1" errors="0" skipped="1" time="31.25">
    <testcase name="fast_pass" classname="obs-util::unit" time="0.12" />
    <testcase name="slow_pass" classname="obs-util::unit" time="25.03" />
    <testcase name="broken_case" classname="obs-util::unit" time="6.10">
      <failure message="assertion failed: left != right | expected ok" type="test failure">
\x1b[31mthread 'broken_case' panicked at rust/obs-util/src/lib.rs:42\x1b[0m
line 2 of failure
      </failure>
      <system-out>stdout diagnostic | pipe</system-out>
      <system-err>\x1b[1;31mstderr detail line\x1b[0m</system-err>
    </testcase>
  </testsuite>
  <testsuite name="obs-core::parity" tests="2" failures="0" errors="1" skipped="1" time="11.25">
    <testcase name="skipped_case" classname="obs-core::parity" time="0.00">
      <skipped message="platform skipped" />
    </testcase>
    <testcase name="errored_case" classname="obs-core::parity" time="11.25">
      <error message="process aborted" />
      <system-err>fatal stderr trace line 1
fatal stderr trace line 2</system-err>
    </testcase>
  </testsuite>
</testsuites>
"""


class RenderNextestSummaryTest(unittest.TestCase):
    def setUp(self) -> None:
        self.renderer = load_renderer()

    def test_renders_totals_failures_with_stderr_stdout_and_slowest_tests(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            junit = Path(tmp) / "junit-ci.xml"
            junit.write_text(SAMPLE_JUNIT, encoding="utf-8")
            report = self.renderer.collect_report([junit])

        self.assertEqual(report.total_passed, 2)
        self.assertEqual(report.total_failed, 1)
        self.assertEqual(report.total_errored, 1)
        self.assertEqual(report.total_skipped, 1)
        self.assertEqual(report.total_tests, 5)

        md = self.renderer.render_markdown(report, title="Nextest Summary (--workspace)")
        self.assertIn("## Nextest Summary (--workspace)", md)
        self.assertIn("### Suite Summary", md)
        self.assertIn("| `obs-util::unit` | 2 | 1 | 0 | 0 | 3 | 31.25s |", md)
        self.assertIn("| `obs-core::parity` | 0 | 0 | 1 | 1 | 2 | 11.25s |", md)
        self.assertIn("| **Total** | **2** | **1** | **1** | **1** | **5** | **42.50s** |", md)

        # Failures section includes stripped ANSI, escaped pipes, and stderr/stdout excerpts.
        self.assertIn("### Failures (2)", md)
        self.assertIn("`obs-util::unit::broken_case`", md)
        self.assertIn("assertion failed: left != right \\| expected ok", md)
        self.assertNotIn("\x1b[", md)
        self.assertIn("panicked at rust/obs-util/src/lib.rs:42", md)
        self.assertIn("stderr detail line", md)
        self.assertIn("stdout diagnostic \\| pipe", md)
        self.assertIn("`obs-core::parity::errored_case`", md)
        self.assertIn("fatal stderr trace line 1", md)

        # Slowest tests table ordered descending by duration.
        self.assertIn("### Top 5 Slowest Tests", md)
        slow_section = md.split("### Top 5 Slowest Tests", 1)[1]
        self.assertLess(slow_section.index("slow_pass"), slow_section.index("errored_case"))
        self.assertLess(slow_section.index("errored_case"), slow_section.index("broken_case"))
        self.assertIn("| 1 | `slow_pass` | `obs-util::unit` | 25.03s |", slow_section)

    def test_top_20_slowest_tests_default_cap(self) -> None:
        cases_xml = "\n".join(
            f'<testcase name="t_{i:02d}" classname="suite" time="{i + 0.5:.2f}" />'
            for i in range(1, 26)
        )
        xml_text = f'<testsuite name="many" tests="25">{cases_xml}</testsuite>'
        with tempfile.TemporaryDirectory() as tmp:
            junit = Path(tmp) / "many.xml"
            junit.write_text(xml_text, encoding="utf-8")
            report = self.renderer.collect_report([junit])

        md = self.renderer.render_markdown(report)
        self.assertIn("### Top 20 Slowest Tests", md)
        self.assertIn("| 1 | `t_25` | `suite` | 25.50s |", md)
        self.assertIn("| 20 | `t_06` | `suite` | 6.50s |", md)
        self.assertNotIn("`t_05`", md)

    def test_missing_empty_corrupt_and_unexpected_root_fail_open(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            missing = base / "does-not-exist.xml"
            empty = base / "empty.xml"
            empty.write_text("   \n", encoding="utf-8")
            corrupt = base / "corrupt.xml"
            corrupt.write_text("<testsuites><unclosed>", encoding="utf-8")
            wrong_root = base / "wrong.xml"
            wrong_root.write_text("<notjunit />", encoding="utf-8")

            for label, path, expected_fragment in (
                ("missing", missing, "not found"),
                ("empty", empty, "empty"),
                ("corrupt", corrupt, "Malformed"),
                ("wrong_root", wrong_root, "Unexpected JUnit root"),
            ):
                with self.subTest(label=label):
                    buf = io.StringIO()
                    with redirect_stdout(buf):
                        rc = self.renderer.main(["--junit", str(path)])
                    self.assertEqual(rc, 0)
                    output = buf.getvalue()
                    self.assertIn("### Notes", output)
                    self.assertIn(expected_fragment, output)

    def test_github_step_summary_appends_without_clobbering(self) -> None:
        xml_a = '<testsuite name="workspace" tests="1" time="1.0"><testcase name="a" classname="ws" time="1.0"/></testsuite>'
        xml_b = '<testsuite name="obs-util-feat" tests="1" time="2.0"><testcase name="b" classname="feat" time="2.0"/></testsuite>'
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            summary = base / "summary.md"
            summary.write_text("# Existing Summary\n", encoding="utf-8")
            junit_a = base / "a.xml"
            junit_b = base / "b.xml"
            junit_a.write_text(xml_a, encoding="utf-8")
            junit_b.write_text(xml_b, encoding="utf-8")

            with mock.patch.dict(os.environ, {"GITHUB_STEP_SUMMARY": str(summary)}, clear=False):
                self.assertEqual(
                    self.renderer.main(["--junit", str(junit_a), "--github-summary", "--title", "Workspace Run"]),
                    0,
                )
                self.assertEqual(
                    self.renderer.main(["--junit", str(junit_b), "--github-summary", "--title", "Feature Run"]),
                    0,
                )

            text = summary.read_text(encoding="utf-8")
            self.assertTrue(text.startswith("# Existing Summary\n"))
            self.assertIn("## Workspace Run", text)
            self.assertIn("## Feature Run", text)
            self.assertIn("`workspace`", text)
            self.assertIn("`obs-util-feat`", text)


if __name__ == "__main__":
    unittest.main()
