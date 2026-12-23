#!/usr/bin/env -S uv run --script
"""The ci/ self-tests run on the standard pool, not in the 26.04 lint job (#427).

    uv run python -m unittest ci/test_selftest_pool.py

The lint lane spent 27 s of its 70 s on a scarce ubuntu-26.04 runner
running the 373 plain-Python ci/ tests. CI now runs them in their own
ubuntu-latest job alongside, and the 26.04 lint step skips them
(OBS_GATE_SKIP_SELF_TEST=1). ./lint still runs them locally.
"""

from __future__ import annotations

import os
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent
WORKFLOW = ROOT / ".github" / "workflows" / "build-project.yaml"


def job(name: str) -> str:
    text = WORKFLOW.read_text(encoding="utf-8")
    m = re.search(rf"^  {re.escape(name)}:\n(.*?)(?=^  [a-z0-9-]+:\n|\Z)", text, re.S | re.M)
    assert m, f"no job {name}"
    return m.group(1)


class WorkflowTest(unittest.TestCase):
    def test_self_tests_have_their_own_standard_pool_job(self):
        fmt = (ROOT / ".github" / "workflows" / "check-format.yaml").read_text(encoding="utf-8")
        j = fmt[fmt.index("  checks:"):fmt.index("  swift-format:")]
        self.assertIn(
            "runs-on: ${{ inputs.mq-heavy-labels != '' && fromJSON(inputs.mq-heavy-labels) || 'ubuntu-latest' }}\n",
            j,
        )
        self.assertIn("local_gate.py --only self-test", j)

    def test_fast_gate_formatters_use_job_local_uv_cache(self):
        steps = job("rust-tests-linux").split("\n      - name: ")
        for name in ("Local Gate (lint)", "Local Gate (queue checks)"):
            with self.subTest(step=name):
                step, = (s for s in steps if s.startswith(name))
                self.assertIn("ci/local_gate.py --lane lint", step)
                self.assertIn("\n          UV_CACHE_DIR: ${{ runner.temp }}/uv-fast-gate\n", step)
                self.assertIn("\n          UV_LINK_MODE: copy\n", step)

    def test_lint_step_skips_them_in_ci(self):
        j = job("rust-tests-linux")
        step = j[j.index("Local Gate (lint)"):]
        step = step[: step.index("\n\n")]
        self.assertIn('OBS_GATE_SKIP_SELF_TEST: "1"', step)


def gate_soldr_tests() -> str:
    import importlib

    return importlib.import_module("local_gate").SOLDR_SELF_TESTS


class GateTest(unittest.TestCase):
    def test_env_var_runs_only_the_soldr_tests(self):
        import importlib

        gate = importlib.import_module("local_gate")
        with mock.patch.object(gate, "run") as run, mock.patch.dict(os.environ, {"OBS_GATE_SKIP_SELF_TEST": "1"}):
            gate.self_test()
        run.assert_called_once()
        self.assertEqual(run.call_args.args[0][-1], gate.SOLDR_SELF_TESTS)

    def test_only_optional_probe_skips_without_soldr(self):
        cmd = [sys.executable, str(ROOT / "ci" / gate_soldr_tests()), "RustSourceProbeTest"]
        with tempfile.TemporaryDirectory() as empty_path:
            env = dict(os.environ, PATH=empty_path)
            env.pop("OBS_GATE_SKIP_SELF_TEST", None)
            optional = subprocess.run(cmd, env=env, capture_output=True, text=True, check=False)
            self.assertEqual(optional.returncode, 0, optional.stderr)
            self.assertIn("skipped=1", optional.stderr)
            env["OBS_GATE_SKIP_SELF_TEST"] = "1"
            required = subprocess.run(cmd, env=env, capture_output=True, text=True, check=False)
            self.assertNotEqual(required.returncode, 0, required.stderr)
            self.assertIn("FileNotFoundError", required.stderr)

    def test_self_test_runs_by_default(self):
        import importlib

        gate = importlib.import_module("local_gate")
        env = {k: v for k, v in os.environ.items() if k != "OBS_GATE_SKIP_SELF_TEST"}
        done = subprocess.CompletedProcess([], 0, "", "")
        # The default path runs each ci/test_*.py in its own process (#949);
        # mock that, or this test reruns the whole suite, itself included.
        with mock.patch.object(gate.subprocess, "run", return_value=done) as run, mock.patch.dict(
            os.environ, env, clear=True
        ):
            gate.self_test()
        files = sorted(p.name for p in (ROOT / "ci").glob("test_*.py"))
        self.assertEqual(sorted(c.args[0][-1] for c in run.call_args_list), files)


if __name__ == "__main__":
    unittest.main()
