#!/usr/bin/env -S uv run --script
"""Job timeouts bound a lost runner instead of letting it hold the queue (#2593).

    uv run python -m unittest ci/test_ci_job_timeouts.py

When a CI runner dies, the job stays `in_progress` until its
`timeout-minutes` (or the merge queue's response timeout) ends it. A
60/90-minute timeout on an 8-14-minute job turned one lost runner into a
44-60-minute stall on #2514. The maintainer's `Decided:` on #2593 sets the
bounds at about 2x the measured duration: Fast Gate (`rust-tests-linux`) 30
(35 on master pushes, scheduled and dispatched runs, which run the whole lane,
#7192, #8353);
`rust-tests-windows` 30 / `rust-tests-macos` 25; `rust-tier2-windows` 25 /
`rust-tier2-macos` 25. The macOS Tier 2 lane grew to 17-24 min and timed out
on master at 25, so the same 2x rule set it at 45 (#5415); since #5848 `rust-tier2-macos`
is run-only (2.8 min measured, 30 minutes) and the nightly `rust-tier2-macos-asan` keeps the 45. The Windows
Tier 2 lane grew to 15-24.5 min and was cancelled at 25 in merge groups while
its required Cargo-native ABI tests still passed, so 2x sets it at 40 (#5608).
"""

from __future__ import annotations

import os
import re
import subprocess
import tempfile
import textwrap
import time
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WORKFLOW = ROOT / ".github" / "workflows" / "build-project.yaml"
WINDOWS = "windows-2025-vs2026"
MACOS = "macos-26"


def job_block(text: str, name: str) -> str:
    m = re.search(rf"^  {name}:\n(.*?)(?=^  [a-z0-9-]+:\n)", text, re.S | re.M)
    assert m, f"no {name} job"
    return m.group(1)


def timeout_line(block: str) -> str:
    m = re.search(r"^    timeout-minutes: (.*)$", block, re.M)
    assert m, "job has no timeout-minutes"
    return m.group(1).strip()


def fast_gate_limit(line: str, event: str, pool: bool = False) -> int:
    """What the Fast Gate's `timeout-minutes` expression gives for one event."""
    m = re.fullmatch(r"\$\{\{ (.*) \}\}", line)
    assert m, f"not an expression: {line}"
    expr = m.group(1)
    for github, python in (
        ("inputs.mq-heavy-labels", repr('["self-hosted"]' if pool else "")),
        ("github.event_name", repr(event)),
        ("&&", "and"),
        ("||", "or"),
    ):
        expr = expr.replace(github, python)
    return eval(expr, {"__builtins__": {}})


class JobTimeoutTest(unittest.TestCase):
    def setUp(self):
        self.text = WORKFLOW.read_text(encoding="utf-8")

    def test_fast_gate_limit_per_event(self):
        """Hosted PR runs get 30m: 20m cancelled four healthy runs in one day (#8353).
        Runs of the whole Fast Gate, not a PR's touched crates, get 35m: master
        pushes (#7192), the nightly and dispatched runs (#8353). So does the pool."""
        line = timeout_line(job_block(self.text, "rust-tests-linux"))
        for event, minutes in (
            ("pull_request", 30),
            ("merge_group", 30),
            ("push", 35),
            ("schedule", 35),
            ("workflow_dispatch", 35),
        ):
            with self.subTest(event=event):
                self.assertEqual(fast_gate_limit(line, event), minutes)
            with self.subTest(event=event, pool=True):
                self.assertEqual(fast_gate_limit(line, event, pool=True), 35)

    def test_fast_gate_soft_budget_warns_after_20m(self):
        """A run over 20m (1200s) still gets a ::warning::, below its hard limit."""
        block = job_block(self.text, "rust-tests-linux")
        self.assertIn("FAST_GATE_START_EPOCH=$(date +%s)", block)
        self.assertLess(
            block.index("FAST_GATE_START_EPOCH=$(date +%s)"),
            block.index("actions/checkout@"),
        )
        step = block.split("      - name: Check Fast Gate Soft Budget ⏱️\n", 1)[1]
        self.assertIn("        if: always()\n", step)
        run = re.search(r"^        run: \|\n((?:          [^\n]*\n|\n)*)", step, re.M)
        self.assertIsNotNone(run)
        script = textwrap.dedent(run.group(1))
        now = int(time.time())
        with tempfile.TemporaryDirectory() as tmp:
            summary = Path(tmp) / "summary.md"
            fast = subprocess.run(
                ["bash", "--noprofile", "--norc", "-e", "-o", "pipefail", "-c", script],
                env={**os.environ, "FAST_GATE_START_EPOCH": str(now - 300), "GITHUB_STEP_SUMMARY": str(summary)},
                capture_output=True, text=True, timeout=10, check=False,
            )
            self.assertEqual(fast.returncode, 0, fast.stderr)
            self.assertNotIn("::warning::", fast.stdout)
            self.assertIn("Fast Gate elapsed:", summary.read_text(encoding="utf-8"))

            summary.write_text("", encoding="utf-8")
            slow = subprocess.run(
                ["bash", "--noprofile", "--norc", "-e", "-o", "pipefail", "-c", script],
                env={**os.environ, "FAST_GATE_START_EPOCH": str(now - 1300), "GITHUB_STEP_SUMMARY": str(summary)},
                capture_output=True, text=True, timeout=10, check=False,
            )
            self.assertEqual(slow.returncode, 0, slow.stderr)
            self.assertIn("::warning::Fast Gate exceeded 20m soft budget", slow.stdout)
            self.assertIn("Fast Gate elapsed:", summary.read_text(encoding="utf-8"))

            unset = subprocess.run(
                ["bash", "--noprofile", "--norc", "-e", "-o", "pipefail", "-c", script],
                env={k: v for k, v in os.environ.items() if k != "FAST_GATE_START_EPOCH"},
                capture_output=True, text=True, timeout=10, check=False,
            )
            self.assertEqual(unset.returncode, 0, unset.stderr)
            self.assertEqual(unset.stdout, "")

    def test_rust_tests_time_out_per_os(self):
        """Consolidated prebuilt macOS job (Rust tests + Tier 2 CTest + Cargo-native) runs ~7-9 min; 30m bound (#6073); windows 30 (#2593 A)."""
        self.assertEqual(timeout_line(job_block(self.text, "rust-tests-macos")), "30")
        self.assertEqual(timeout_line(job_block(self.text, "rust-tests-windows")), "30")

    def test_rust_tier2_windows_times_out_at_40(self):
        """`rust-tier2-windows` runs 15-24.5 min and was cancelled at 25 in merge groups; 2x is 40 (#5608)."""
        self.assertEqual(timeout_line(job_block(self.text, "rust-tier2-windows")), "40")

    def test_rust_tier2_macos_asan_keeps_the_native_build_timeout_of_45(self):
        """The nightly ASan job still builds libobs natively: the old lane ran 17-24 min, 2x is 45 (#5415)."""
        self.assertEqual(timeout_line(job_block(self.text, "rust-tier2-macos-asan")), "45")


class Tier2AptTimeoutTest(unittest.TestCase):
    def test_all_tier2_apt_calls_have_command_and_step_bounds(self):
        """A mirror stall must not consume the build's 45-minute budget (#5213)."""
        calls = 0
        for workflow in (WORKFLOW, WORKFLOW.with_name("ci.yml")):
            text = workflow.read_text(encoding="utf-8")
            for job in re.finditer(r"^  ([\w-]+):\n(.*?)(?=^  [\w-]+:\n|\Z)", text, re.M | re.S):
                name, body = job.groups()
                if "tier2" not in name:
                    continue
                for step in re.split(r"^      - ", body, flags=re.M)[1:]:
                    apt_calls = list(re.finditer(r"^([^#\n]*?)\bapt-get\b", step, re.M))
                    if not apt_calls:
                        continue
                    with self.subTest(workflow=workflow.name, job=name, step=step.splitlines()[0]):
                        bound = re.search(r"^        timeout-minutes: (\d+)$", step, re.M)
                        self.assertIsNotNone(bound, "apt step has no timeout-minutes")
                        self.assertTrue(0 < int(bound[1]) <= 10, "apt step must finish within 10 minutes")
                    for call in apt_calls:
                        calls += 1
                        with self.subTest(workflow=workflow.name, job=name, command=call[0].strip()):
                            bound = re.search(r"\btimeout (?:--kill-after=\d+s? )?([1-9]\d*)\b", call[1])
                            self.assertIsNotNone(bound, "apt-get has no command timeout")
                            self.assertLessEqual(int(bound[1]), 300, "apt command exceeds five minutes")
        self.assertGreater(calls, 0, "Tier 2 apt calls disappeared from the workflow scan")

    def test_acquire_bounds_are_set_before_the_prebaked_fast_path(self):
        bootstrap = job_block(WORKFLOW.read_text(encoding="utf-8"), "rust-linux-tier2-build")
        bootstrap = bootstrap.split("name: Install Git", 1)[1].split("\n      - ", 1)[0]
        config = bootstrap.split('if [ "$TIER2_PREBAKED" = true ]; then', 1)[0]
        for option in ('Acquire::http::Timeout "20";', 'Acquire::https::Timeout "20";',
                       'Acquire::Retries "3";'):
            self.assertIn(option, config)
        self.assertIn("> /etc/apt/apt.conf.d/99-ci-acquire-bounds", config)


if __name__ == "__main__":
    unittest.main()
