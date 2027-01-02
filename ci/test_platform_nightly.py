#!/usr/bin/env -S uv run --script
"""macOS and Windows jobs run in the nightly and for release only.

PRs, merge groups and master pushes keep the Linux tests and the cross-target
lint; they start no macOS or Windows job and no Linux job that cross-builds for
them. The nightly and the release gate run them all, and release publishes
nothing unless each of them succeeded in its own run.
"""
from __future__ import annotations

import re
import subprocess
import unittest
from pathlib import Path

import gate_jobs
from ci_scope import Scope

ROOT = Path(__file__).resolve().parents[1]
WORKFLOWS = ROOT / ".github" / "workflows"
PLATFORM = "needs.check-event.outputs.platform == 'true'"
PLATFORM_JOB_IDS = (
    "macos-build", "windows-build", "cross-compile", "rust-windows-link",
    "rust-tests-windows-wine", "cmocka-link", "rust-tier2-windows-wine",
    "rust-tests-macos-build", "rust-tier2-macos-build", "select-macos-darling",
    "select-macos-kvm", "rust-tests-macos-darling", "rust-tier2-macos-kvm",
    "rust-tests-macos", "rust-tests-windows", "rust-tier2-windows",
)
PLATFORM_NAME = re.compile(r"macOS|windows|Windows|win-x64|mac-arm64")


def jobs(name: str) -> dict[str, str]:
    text = (WORKFLOWS / name).read_text(encoding="utf-8").split("\njobs:\n", 1)[1]
    return dict(re.findall(r"^  ([\w-]+):\n(.*?)(?=^  [\w-]+:\n|\Z)", text, re.M | re.S))


def planned_platform(event: str, ref_type: str = "branch", ref: str = "master", full: str = "false") -> str:
    """Run Event Data's own shell that decides the `platform` output."""
    block = jobs("build-project.yaml")["check-event"]
    snippet = re.search(r"^ +event_full=false\n.*?^ +fi\n", block, re.M | re.S)[0]
    script = snippet.replace("${{ inputs.full }}", full) + 'echo "$event_full"\n'
    env = {"GITHUB_EVENT_NAME": event, "GITHUB_REF_TYPE": ref_type, "GITHUB_REF_NAME": ref}
    return subprocess.run(["bash", "-euc", script], env=env, check=True,
                          capture_output=True, text=True).stdout.strip()


def everything() -> Scope:
    return Scope(core=True, macos=True, windows=True, qt=True, tier2=True, qt_sdk=True,
                 cross_targets="mac-arm64,win-x64", cross_lint=True, windows_link=True,
                 cmocka_link=True)


def succeeded(name: str) -> dict:
    return {"name": name, "status": "completed", "conclusion": "success",
            "runner_name": "r", "runner_id": 1, "steps": [{}]}


class PlannerTest(unittest.TestCase):
    def test_pr_queue_and_master_push_select_no_platform_job(self):
        for event, ref in (("pull_request", "1/merge"), ("merge_group", "gh-readonly-queue/master/pr-1"),
                           ("push", "master")):
            with self.subTest(event=event):
                self.assertEqual(planned_platform(event, ref=ref), "false")

    def test_nightly_dispatch_and_release_select_them(self):
        cases = (("schedule", "branch", "master", "false"), ("workflow_dispatch", "branch", "master", "false"),
                 ("push", "tag", "32.0.0", "false"), ("push", "branch", "release/32.0", "false"),
                 ("schedule", "branch", "master", "true"))
        for case in cases:
            with self.subTest(case=case):
                self.assertEqual(planned_platform(*case), "true")

    def test_every_platform_job_requires_the_planner_output(self):
        workflow = jobs("build-project.yaml")
        self.assertIn("      platform: ${{ steps.native.outputs.platform }}\n", workflow["check-event"])
        self.assertIn('echo "platform=${event_full}"', workflow["check-event"])
        for name in PLATFORM_JOB_IDS:
            with self.subTest(job=name):
                condition = re.search(r"^    if: (.*)$", workflow[name], re.M)[1]
                self.assertIn(PLATFORM, condition)
                self.assertNotRegex(condition, r"\|\| needs\.check-event\.outputs\.platform")

    def test_no_job_links_cross_targets_outside_the_platform_jobs(self):
        lint = jobs("build-project.yaml")["rust-cross-lint"]
        self.assertNotIn("--queue-checks", lint)
        self.assertNotIn("exclude:", lint)


class GateTest(unittest.TestCase):
    def test_queue_and_pr_expect_both_cross_lints_and_no_platform_job(self):
        lint = {f"Build 🧱 / Rust Cross Lint 🦀 ({t})"
                for t in ("x86_64-pc-windows-msvc", "aarch64-apple-darwin")}
        queue = gate_jobs.expected_jobs(everything(), [])
        pr = gate_jobs.pr_expected_jobs(everything(), [], {})
        for name, expected in (("merge_group", queue), ("pull_request", pr)):
            with self.subTest(event=name):
                self.assertLessEqual(lint, expected)
                self.assertIn("Build 🧱 / Fast Gate ⚡", expected)
                self.assertEqual({n for n in expected - lint if "Rust Cross Lint" not in n
                                  and PLATFORM_NAME.search(n)}, set())

    def test_release_requires_every_platform_job(self):
        required = gate_jobs.platform_jobs("Release gate 🚦")
        passed = [succeeded(n) for n in required]
        self.assertEqual(gate_jobs.blocking(passed, expected=required), [])
        for name in sorted(required):
            with self.subTest(missing=name):
                rest = [j for j in passed if j["name"] != name]
                self.assertEqual(gate_jobs.blocking(rest, expected=required), [name])
                skipped = {**succeeded(name), "conclusion": "skipped"}
                self.assertEqual(gate_jobs.blocking([*rest, skipped], expected=required), [name])

    def test_platform_job_names_exist_in_the_build_workflow(self):
        names = re.findall(r"^    name: (.*)$", (WORKFLOWS / "build-project.yaml").read_text(), re.M)
        stems = [n.split("${{")[0] for n in names]
        for name in gate_jobs.PLATFORM_JOBS:
            with self.subTest(name=name):
                self.assertTrue(any(name == n or (s != n and name.startswith(s)) for n, s in zip(names, stems)))

    def test_release_publishes_only_after_the_platform_check(self):
        release = jobs("release-rust.yaml")["release"]
        check = release.index('ci/gate_jobs.py --require-platform "Release gate 🚦"')
        self.assertLess(check, release.index("Create or repair release"))
        self.assertIn("actions: read", release)
        self.assertIn("needs.gate.result == 'success'", release)
        self.assertIn("    name: Release gate 🚦\n", jobs("release-rust.yaml")["gate"])

    def test_nightly_runs_the_build_and_reports_its_failure(self):
        scheduled = jobs("scheduled.yaml")
        self.assertIn("uses: ./.github/workflows/build-project.yaml", scheduled["build-project"])
        self.assertIn("needs: [build-project,", scheduled["report-nightly-failure"])


if __name__ == "__main__":
    unittest.main()
