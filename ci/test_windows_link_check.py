#!/usr/bin/env -S uv run --script
"""The Windows link check runs on the PR/merge-queue tier (queue coverage).

    uv run --no-project python -m unittest ci/test_windows_link_check.py

A COFF-only link failure (`undefined symbol: obs_encoder_get_caps`) passed
the merge queue because every Windows-target job is deferred to master.
These checks pin the cheap proxy: it links (not only checks) every test
binary for x86_64-pc-windows-msvc, C oracle included, and it runs on the
deferred tier: every non-docs PR and queue run.
"""

from __future__ import annotations

import re
import subprocess
import unittest
from pathlib import Path
from unittest import mock

import windows_link_check

ROOT = Path(__file__).resolve().parent.parent
WORKFLOW = ROOT / ".github" / "workflows" / "build-project.yaml"
JOB = "rust-windows-link"


def job_block(name: str) -> str:
    text = WORKFLOW.read_text()
    match = re.search(rf"^  {re.escape(name)}:\n(.*?)(?=^  [a-z0-9-]+:\n)", text, re.S | re.M)
    assert match, f"{name} job missing"
    return match.group(1)


class LinkArgsTest(unittest.TestCase):
    def test_links_every_test_binary_for_msvc(self):
        args = windows_link_check.link_args()
        self.assertEqual(args[0], "test")
        self.assertIn("--no-run", args)  # links; `check` would never reach lld-link
        self.assertIn("--workspace", args)
        self.assertNotIn("--exclude", args)  # the oracle's archive is the defect site
        self.assertEqual(args[args.index("--target") + 1], "x86_64-pc-windows-msvc")

    def test_main_adds_target_then_links_through_soldr(self):
        calls = []
        with mock.patch.object(windows_link_check, "check_plugin_staticlibs"), \
             mock.patch.object(windows_link_check.local_gate, "add_target", lambda t: calls.append(("add", t))), \
             mock.patch.object(windows_link_check.cmocka_link_check, "fetch_cross_tools",
                               lambda t: calls.append(("fetch", t))), \
             mock.patch.object(windows_link_check.local_gate, "soldr_cargo", lambda a: calls.append(("cargo", a))), \
             mock.patch.dict("os.environ", {"OBS_CMOCKA_LINK": "false"}):
            self.assertEqual(windows_link_check.main(), 0)
        self.assertEqual(calls, [("add", "x86_64-pc-windows-msvc"), ("fetch", "x86_64-pc-windows-msvc"),
                                 ("cargo", windows_link_check.link_args())])

    def test_categories_do_not_serialize_cmocka_passes(self):
        with mock.patch.object(windows_link_check, "check_plugin_staticlibs"), \
             mock.patch.object(windows_link_check.local_gate, "add_target"), \
             mock.patch.object(windows_link_check.cmocka_link_check, "fetch_cross_tools"), \
             mock.patch.object(windows_link_check.local_gate, "soldr_cargo") as cargo, \
             mock.patch("cmocka_link_check.link") as link, \
             mock.patch.dict("os.environ", {"OBS_CMOCKA_LINK": "false"}):
            self.assertEqual(windows_link_check.main(), 0)
        cargo.assert_called_once_with(windows_link_check.link_args())
        link.assert_not_called()

    def test_selected_tier2_pass_links_after_categories(self):
        with mock.patch.object(windows_link_check, "check_plugin_staticlibs"), \
             mock.patch.object(windows_link_check.local_gate, "add_target"), \
             mock.patch.object(windows_link_check.cmocka_link_check, "fetch_cross_tools"), \
             mock.patch.object(windows_link_check.local_gate, "soldr_cargo"), \
             mock.patch.object(windows_link_check.cmocka_link_check, "link") as link, \
             mock.patch.dict(windows_link_check.os.environ, {"OBS_CMOCKA_LINK": "true"}):
            self.assertEqual(windows_link_check.main(), 0)
            root = windows_link_check.cmocka_link_check.ROOT
            self.assertEqual(link.call_args_list, [
                mock.call("win-x64", root / "build_cmocka_link_win-x64", 4),
                mock.call("mac-arm64", root / "build_cmocka_link_mac-arm64", 4),
            ])

    def test_tier2_link_failure_propagates(self):
        import subprocess

        failure = subprocess.CalledProcessError(1, ["cmake", "--build"])
        with mock.patch.object(windows_link_check, "check_plugin_staticlibs"), \
             mock.patch.object(windows_link_check.local_gate, "add_target"), \
             mock.patch.object(windows_link_check.cmocka_link_check, "fetch_cross_tools"), \
             mock.patch.object(windows_link_check.local_gate, "soldr_cargo"), \
             mock.patch.object(windows_link_check.cmocka_link_check, "link", side_effect=[None, failure]), \
             mock.patch.dict(windows_link_check.os.environ, {"OBS_CMOCKA_LINK": "true"}):
            with self.assertRaises(subprocess.CalledProcessError):
                windows_link_check.main()

    def test_link_failure_propagates(self):
        import subprocess

        def fail(_args):
            raise subprocess.CalledProcessError(101, ["soldr", "cargo"])

        with mock.patch.object(windows_link_check, "check_plugin_staticlibs"), \
             mock.patch.object(windows_link_check.local_gate, "add_target", lambda t: None), \
             mock.patch.object(windows_link_check.cmocka_link_check, "fetch_cross_tools"), \
             mock.patch.object(windows_link_check.local_gate, "soldr_cargo", fail):
            with self.assertRaises(subprocess.CalledProcessError):
                windows_link_check.main()


class PluginStaticlibTest(unittest.TestCase):
    def run_check(self, references):
        calls = []
        ar = subprocess.CompletedProcess([], 0, stdout="/llvm/bin/llvm-lib\n")
        with mock.patch.object(windows_link_check.cmocka_link_check.subprocess, "run", return_value=ar), \
             mock.patch.object(windows_link_check.local_gate, "soldr_cargo", lambda a: calls.append(a)), \
             mock.patch.object(windows_link_check.test_plugin_staticlib_adapters, "check_archive",
                               side_effect=lambda archive, tool: calls.append((archive.name, tool)) or references), \
             mock.patch.dict(windows_link_check.os.environ, {"CARGO_TARGET_DIR": "/t"}):
            windows_link_check.check_plugin_staticlibs()
        return calls

    def test_builds_win_asio_staticlib_alone_then_reads_its_archive(self):
        calls = self.run_check([])
        self.assertEqual(calls, [
            ["build", "-p", "obs-asio-native", "--locked", "--target", "x86_64-pc-windows-msvc"],
            ("obs_asio.lib", "/llvm/bin/llvm-readobj"),
        ])

    def test_adapter_reference_fails(self):
        with self.assertRaisesRegex(SystemExit, "wasapi_monitor_get_device"):
            self.run_check(["obs_asio.lib(m.o): wasapi_monitor_get_device"])

    def test_main_checks_plugin_staticlibs_after_the_link(self):
        order = []
        with mock.patch.object(windows_link_check.local_gate, "add_target"), \
             mock.patch.object(windows_link_check.cmocka_link_check, "fetch_cross_tools"), \
             mock.patch.object(windows_link_check.local_gate, "soldr_cargo", lambda a: order.append("link")), \
             mock.patch.object(windows_link_check, "check_plugin_staticlibs", lambda: order.append("plugins")), \
             mock.patch.dict(windows_link_check.os.environ, {"OBS_CMOCKA_LINK": "false"}):
            self.assertEqual(windows_link_check.main(), 0)
        self.assertEqual(order, ["link", "plugins"])


class WorkflowTest(unittest.TestCase):
    def setUp(self):
        self.block = job_block(JOB)
        self.condition = re.search(r"^    if: (.*)$", self.block, re.M).group(1)

    def test_runs_the_script_in_one_line(self):
        self.assertIn("run: uv run --no-project ci/windows_link_check.py", self.block)
        self.assertIn("OBS_CMOCKA_LINK: 'false'", self.block)

    def test_selected_on_the_deferred_pr_tier(self):
        self.assertIn("needs.check-event.outputs.deferred == 'true'", self.condition)
        self.assertIn("needs.check-event.outputs.windows_link == 'true'", self.condition)

    def test_never_stands_down_on_proofs_or_attestation(self):
        # Only complete verified-member admission can defer the PR link.
        self.assertIn("github.event_name != 'pull_request' || needs.ci-mode.outputs.fast_path != 'true'", self.condition)
        for skip in ("cross_hit", "skip_rust-cross-lint", "cross_lint", "outputs.windows =="):
            self.assertNotIn(skip, self.condition)
        self.assertIn("needs.check-event.outputs.docs_only != 'true'", self.condition)
        self.assertNotIn("outputs.cmocka_link", self.condition)
        self.assertNotIn("apt-get", self.block)

    def test_is_linux_hosted_and_bounded(self):
        self.assertIn("inputs.mq-heavy-labels", self.block)
        self.assertIn("'ubuntu-26.04'", self.block)
        minutes = int(re.search(r"timeout-minutes: (\d+)", self.block).group(1))
        self.assertLessEqual(minutes, 30)  # far inside the queue's 60-minute response timeout


if __name__ == "__main__":
    unittest.main()
