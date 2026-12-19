#!/usr/bin/env -S uv run --script
"""A cache tier that did nothing must say so as an annotation, not as plain log text (#7250).

    uv run --no-project python -m unittest discover -s ci -p test_silent_cold_paths.py

Every `echo` in a workflow, a local action or a ci/ shell script whose text
says a cache started cold, was skipped, missed or is unavailable must be a
`::warning::`, `::error::` or `::notice::` line, or carry an
`# allow-silent: <reason>` comment. The master Tier 2 zccache wipe
(`over 2048 MiB on master; starting cold`, #7243) and the cache ledger's
`n/a (no compilations)` (#7243 item 1) both hid a cold cache for days as
plain text.
"""

from __future__ import annotations

import contextlib
import io
import json
import re
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import cache_ledger

ROOT = Path(__file__).resolve().parent.parent
COLD = re.compile(
    r"starting cold|skipp(?:ed|ing) (?:save|restore)|cache(?: ledger)? (?:miss|unavailable)|no .*cache.* restored",
    re.I,
)
ANNOTATION = re.compile(r"::(?:warning|error|notice)(?: [^:]*)?::")
ALLOW = re.compile(r"#\s*allow-silent:\s*\S")


def scanned_files() -> list[Path]:
    files = [*ROOT.glob(".github/workflows/*.y*ml"), *ROOT.glob(".github/actions/*/action.y*ml"), *ROOT.glob("ci/*.sh")]
    return sorted(files)


def silent_lines(text: str) -> list[tuple[int, str]]:
    """(line number, line) of each echo that names a cold cache path without an annotation."""
    found = []
    for number, line in enumerate(text.splitlines(), 1):
        if not re.search(r"\becho\b", line):
            continue
        said = line.split("echo", 1)[1]
        if COLD.search(said) and not ANNOTATION.search(said) and not ALLOW.search(line):
            found.append((number, line.strip()))
    return found


class DetectorTest(unittest.TestCase):
    def test_flags_the_old_master_zccache_wipe(self):
        old = '''            echo "over 2048 MiB on master; starting cold"\n            rm -rf "$dir"\n'''
        self.assertEqual(silent_lines(old), [(1, 'echo "over 2048 MiB on master; starting cold"')])

    def test_flags_plain_ledger_and_restore_lines(self):
        for line in ('[ -d "$d" ] || { echo "no zccache dir restored"; exit 0; }',
                     'uv run x.py || echo "- cache ledger unavailable" >> "$GITHUB_STEP_SUMMARY"',
                     'echo "skipping save: cache miss"'):
            self.assertEqual(len(silent_lines(line)), 1, line)

    def test_annotations_and_reasoned_exceptions_pass(self):
        for line in ('echo "::warning::no zccache dir restored"',
                     'echo "::error title=cache::over cap; starting cold"',
                     'echo "skipping save on a PR"  # allow-silent: PR refs cannot be restored by others'):
            self.assertEqual(silent_lines(line), [], line)

    def test_an_empty_allow_reason_does_not_count(self):
        self.assertEqual(len(silent_lines('echo "starting cold"  # allow-silent:')), 1)


class RepoTest(unittest.TestCase):
    def test_no_silent_cold_cache_paths(self):
        problems = [f"{path.relative_to(ROOT)}:{number}: {line}"
                    for path in scanned_files()
                    for number, line in silent_lines(path.read_text(encoding="utf-8"))]
        self.assertEqual(problems, [], "make each an ::warning::/::error::/::notice:: line, "
                                       "or add '# allow-silent: <reason>'")

    def test_the_table_rows_of_7250_use_no_allow_silent(self):
        for path in scanned_files():
            for line in path.read_text(encoding="utf-8").splitlines():
                if ALLOW.search(line):
                    self.assertNotRegex(line, r"starting cold|zccache dir restored|cache ledger unavailable",
                                        f"{path}: a #7250 row must be an annotation")


class LedgerAnnotationTest(unittest.TestCase):
    def run_ledger(self, report: str, env: dict | None = None) -> str:
        with tempfile.TemporaryDirectory() as tmp:
            out = io.StringIO()
            with mock.patch.dict("os.environ", env or {}, clear=True), \
                    mock.patch.object(cache_ledger, "read_report", return_value=report), \
                    contextlib.redirect_stdout(out):
                self.assertEqual(cache_ledger.main(["--output", f"{tmp}/l.json", "--lane", "tier2-linux-build",
                                                    "--workspace", tmp]), 0)
        return out.getvalue()

    def test_no_compile_data_on_a_compiling_lane_is_a_warning(self):
        for report in ("null", json.dumps({"last_session": {"compilations": 0}})):
            self.assertRegex(self.run_ledger(report), r"::warning::cache ledger `tier2-linux-build`.*n/a", report)

    def test_a_measured_lane_prints_no_warning(self):
        report = json.dumps({"last_session": {"compilations": 2, "hits": 1, "misses": 1}})
        self.assertNotIn("::warning::", self.run_ledger(report))

    def test_the_action_annotates_an_unavailable_ledger(self):
        text = (ROOT / ".github" / "actions" / "job-cache-ledger" / "action.yaml").read_text(encoding="utf-8")
        self.assertIn('echo "::warning::cache ledger unavailable', text)


if __name__ == "__main__":
    unittest.main()
