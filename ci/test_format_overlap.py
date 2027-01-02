#!/usr/bin/env -S uv run --script
"""The PR format checks run beside the build, not after it.

`check-format` needed the whole `build-project` call for three admission
outputs, so 2-3 minutes of checks followed the slowest Tier 2 job on every PR
run. A small job now computes them with the same immutable-base verifier.
"""
from __future__ import annotations

import json
import re
import subprocess
import unittest
from pathlib import Path
from unittest import mock

import format_admission

ROOT = Path(__file__).resolve().parents[1]
WORKFLOWS = ROOT / ".github" / "workflows"


def job(workflow: str, name: str) -> str:
    text = (WORKFLOWS / workflow).read_text(encoding="utf-8").split("\njobs:\n", 1)[1]
    return re.search(rf"^  {name}:\n(.*?)(?=^  [a-z0-9-]+:\n|\Z)", text, re.M | re.S)[1]


def needs(block: str) -> set[str]:
    value = re.search(r"^    needs: (.*)$", block, re.M)
    return set(re.findall(r"[\w-]+", value[1])) if value else set()


HEAD, BASE = "a" * 40, "b" * 40


def admitted(plan: dict, outputs: str, swift: str = "", fail: bool = False) -> list[str]:
    def run(cmd, env=None, **_):
        if fail and cmd[0] == "uv":
            raise subprocess.CalledProcessError(1, cmd)
        if cmd[0] == "uv":
            Path(env["GITHUB_OUTPUT"]).write_text(outputs, encoding="utf-8")
            return subprocess.CompletedProcess(cmd, 0, json.dumps(plan))
        return subprocess.CompletedProcess(cmd, 0, swift)

    with mock.patch.object(format_admission.subprocess, "run", run):
        return format_admission.admit(BASE, HEAD, "7")


GOOD = {"admission_version": 1, "queue_policy": "heavy-v1"}
SKIPS = "skip_checks=true\nskip_swift-format=true\nskip_validate-data=true\n"


class AdmissionTest(unittest.TestCase):
    def test_a_verified_plan_passes_its_format_skips_on(self):
        self.assertEqual(admitted(GOOD, SKIPS),
                         ["skip_checks=true", "skip_swift-format=true", "swift=false"])
        self.assertEqual(admitted(GOOD, "", swift="a.swift\n"), ["swift=true"])

    def test_an_unknown_plan_or_a_failed_verifier_skips_nothing(self):
        self.assertEqual(admitted({"admission_version": 2}, SKIPS), ["swift=false"])
        self.assertEqual(admitted(GOOD, SKIPS, fail=True), ["swift=false"])
        self.assertEqual(format_admission.admit("", "", ""), ["swift=true"])


class FormatOverlapTest(unittest.TestCase):
    def test_format_checks_do_not_wait_for_the_build(self):
        waits = needs(job("ci.yml", "check-format"))
        self.assertNotIn("build-project", waits)
        self.assertIn("format-admission", waits)
        self.assertEqual(needs(job("ci.yml", "format-admission")), set())

    def test_admission_runs_the_base_checkout(self):
        here = job("ci.yml", "format-admission")
        self.assertIn("ref: ${{ github.event.pull_request.base.sha || github.sha }}", here)
        self.assertIn("run: uv run --no-project ci/format_admission.py", here)

    def test_a_failed_admission_still_runs_the_checks(self):
        caller = job("ci.yml", "check-format")
        self.assertIn("always() && !cancelled()", caller)
        self.assertIn("outputs.skip_checks == 'true'", caller)
        self.assertIn("needs.format-admission.result != 'success'", caller)

    def test_the_gate_requires_admission_and_checks(self):
        self.assertLessEqual({"format-admission", "check-format"}, needs(job("ci.yml", "ci-gate")))


if __name__ == "__main__":
    unittest.main()
