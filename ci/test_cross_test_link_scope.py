#!/usr/bin/env -S uv run --script
"""Windows and macOS test binaries are linked in the nightly and for release only.

A `cargo test --no-run` for another platform builds for that platform, so PRs,
merge groups and master pushes do not run it. They keep the cross-target lint,
which is what catches compile errors there. The nightly and the release gate
link, and a failed link fails their job.
"""
from __future__ import annotations

import os
import re
import unittest
from unittest import mock

import local_gate
from test_platform_nightly import PLATFORM, jobs, planned_platform

SWITCH = "OBS_GATE_CROSS_TEST_LINK"
CI_ENV = f"      {SWITCH}: ${{{{ needs.check-event.outputs.platform }}}}\n"
LINKING = {"rust-tests-linux": ("ci/local_gate.py --lane rust-test", "ci/local_gate.py --test-diff"),
           "rust-cross-lint": ("ci/local_gate.py --lane cross --cross-target",)}


def calls(value: str | None, action) -> list[list[str]]:
    """The cargo and dylint argument lists `action` runs with the switch at `value`."""
    seen: list[list[str]] = []

    def record(args, *_, **__):
        seen.append(list(args))

    env = {} if value is None else {SWITCH: value}
    with mock.patch.dict(os.environ, env), mock.patch.object(local_gate, "soldr_cargo", record), \
            mock.patch.object(local_gate, "soldr_lint", record), mock.patch.object(local_gate, "run", record), \
            mock.patch.object(local_gate, "add_target"), \
            mock.patch.object(local_gate, "toolchain_gcc_ld", return_value="/ld"), \
            mock.patch.object(local_gate, "cross_target_codegen_env", return_value={}):
        if value is None:
            os.environ.pop(SWITCH, None)
        action()
    return seen


def links(seen: list[list[str]]) -> list[list[str]]:
    return [args for args in seen if "--no-run" in args]


def windows_gnu() -> None:
    local_gate.windows_gnu_no_run(["--workspace"])


def cross() -> None:
    local_gate.cross_lint(local_gate.CROSS_TARGETS, link=True)


class SwitchTest(unittest.TestCase):
    def test_off_links_nothing_and_still_lints_both_targets(self):
        self.assertEqual(links(calls("false", windows_gnu)), [])
        seen = calls("false", cross)
        self.assertEqual(links(seen), [])
        for target in local_gate.CROSS_TARGETS:
            with self.subTest(target=target):
                lint, = (a for a in seen if target in a)
                # One pass is both Clippy and Dylint (#7828). With no link it
                # is what type-checks the test code.
                for check in ("clippy", "dylint"):
                    self.assertIn(f"{check} --target {target}", lint)
                # No target selector: soldr checks all targets, tests included.
                self.assertFalse({"--lib", "--bins"} & set(lint))

    def test_on_and_unset_link(self):
        for value in ("true", None):
            with self.subTest(value=value):
                self.assertEqual(len(links(calls(value, windows_gnu))), 1)
                self.assertEqual(len(links(calls(value, cross))), len(local_gate.CROSS_TARGETS))


class WorkflowTest(unittest.TestCase):
    def test_every_job_that_links_takes_the_switch_from_the_planner(self):
        workflow = jobs("build-project.yaml")
        for name, commands in LINKING.items():
            with self.subTest(job=name):
                self.assertIn(CI_ENV, workflow[name].split("    steps:\n")[0])
                for command in commands:
                    self.assertIn(command, workflow[name])
        self.assertEqual(len(re.findall(SWITCH, "".join(workflow.values()))), len(LINKING))

    def test_change_paths_are_off_and_nightly_and_release_are_on(self):
        # The same planner output as the macOS and Windows jobs (PLATFORM).
        self.assertIn("platform", PLATFORM)
        for event, ref in (("pull_request", "1/merge"), ("merge_group", "gh-readonly-queue/master/pr-1"),
                           ("push", "master")):
            with self.subTest(event=event):
                self.assertEqual(planned_platform(event, ref=ref), "false")
        self.assertEqual(planned_platform("schedule"), "true")
        self.assertEqual(planned_platform("schedule", full="true"), "true")

    def test_a_failed_link_blocks_the_release(self):
        release = jobs("release-rust.yaml")
        self.assertIn("uses: ./.github/workflows/build-project.yaml", release["gate"])
        self.assertIn("      full: true\n", release["gate"])
        self.assertIn("needs.gate.result == 'success'", release["release"])
        for name in LINKING:
            with self.subTest(job=name):
                self.assertNotIn("\n    continue-on-error", jobs("build-project.yaml")[name])


if __name__ == "__main__":
    unittest.main()
