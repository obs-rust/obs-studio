#!/usr/bin/env -S uv run --script
"""Windows Tier 2 runs on Linux under headless Wine in the merge queue (#5844).

    uv run --no-project python -m unittest ci/test_tier2_wine.py

The queue cross-builds the cmocka executables and runs them under Wine; the
native windows-2025-vs2026 job (with its C-reference baseline) runs everywhere
else. Wine must never open a window on a developer's desktop.
"""

from __future__ import annotations

import re
import tempfile
from unittest import mock
import unittest
from pathlib import Path

import tier2_wine
from test_merge_queue import BUILD, job_block

ROOT = Path(__file__).resolve().parent.parent


def condition(job: str) -> str:
    header = job_block(BUILD, job).split("    steps:", 1)[0]
    return re.search(r"^    if: (.+)$", header, re.M).group(1)


class WorkflowTest(unittest.TestCase):
    def test_only_the_queue_overlap_moves_windows_link_checks_into_wine(self):
        link = job_block(BUILD, "cmocka-link")
        wine = job_block(BUILD, "rust-tier2-windows-wine")
        self.assertEqual(condition("cmocka-link").replace("outputs.cmocka_link", "outputs.windows"),
                         condition("rust-tier2-windows-wine"))
        queue = "github.event_name == 'merge_group' && needs.check-event.outputs."
        self.assertIn("exclude: ${{ fromJSON(" + queue + """windows == 'true' && '[{"alias":"win-x64"}]' || '[]') }}""", link)
        guard = queue + "cmocka_link == 'true'"
        self.assertIn("name: Rust Tier 2 (windows, ${{ " + guard + " && 'link + wine' || 'wine' }})", wine)
        self.assertIn("--all-tests ${{ " + guard + " && '--include-link-checks' || '' }}", wine)
        self.assertLess(wine.index("--include-link-checks"), wine.index("run: uv run --no-project ci/tier2_wine.py"))
        self.assertNotIn("continue-on-error", wine)

    def test_wine_job_runs_on_prs_and_the_queue_and_runs_the_script(self):
        block = job_block(BUILD, "rust-tier2-windows-wine")
        self.assertTrue(block)
        wine = condition("rust-tier2-windows-wine")
        self.assertIn("needs.check-event.outputs.windows == 'true'", wine)
        self.assertIn("fast_path != 'true'", wine)
        self.assertNotIn("merge_group", wine)
        self.assertIn("ci/cmocka_link_check.py --alias win-x64 --all-tests", block)
        self.assertIn("ci/tier2_wine.py", block)
        self.assertNotIn("windows-2025", block)

    def test_native_windows_tier2_leaves_the_queue_and_prs(self):
        native = condition("rust-tier2-windows")
        self.assertIn("github.event_name != 'merge_group'", native)
        self.assertIn("github.event_name != 'pull_request'", native)
        self.assertNotIn("github.event_name == 'merge_group'", native)


class ScopeTest(unittest.TestCase):
    def test_the_lanes_own_files_start_the_windows_lane(self):
        from ci_scope import scope
        for path in ("ci/tier2_wine.py", "ci/cmocka_link_check.py"):
            with self.subTest(path=path):
                self.assertTrue(scope([path], event="pull_request", ref="1/merge").windows)


class WinePlanTest(unittest.TestCase):
    def test_empty_and_quarantine_only_plans_fail(self):
        held = next(iter(tier2_wine.QUARANTINE))
        for tests in ([], [{"name": held}]):
            with self.subTest(tests=tests), mock.patch.object(tier2_wine, "parse_args") as args, \
                    mock.patch.object(tier2_wine, "runnable_tests", return_value=tests), \
                    mock.patch.object(tier2_wine, "start_wine"), mock.patch.object(tier2_wine, "wineserver"), \
                    mock.patch.object(tier2_wine, "run_all", return_value=([], [])) as run:
                args.return_value.include_quarantined = False
                self.assertEqual(tier2_wine.main(), 1)
                run.assert_not_called()


class SlowTestTest(unittest.TestCase):
    def test_the_startup_stress_test_gets_a_longer_timeout(self):
        self.assertGreaterEqual(tier2_wine.SLOW_TESTS["test_startup_cycle_stress"], 300)


class PluginOwnerTest(unittest.TestCase):
    def test_windows_graph_configures_the_plugin_owners(self):
        # The unchanged registry gates librtmp, happy-eyeballs, media-playback,
        # file-updater, opts-parser and bpm tests on these owners (#5870).
        lines = (ROOT / "cmake/cross/tier2.cmake").read_text().splitlines()
        for owner in ("shared/happy-eyeballs", "shared/media-playback", "shared/opts-parser",
                      "shared/file-updater", "shared/bpm", "plugins/${_plugin}"):
            index = next(i for i, line in enumerate(lines) if f"${{OBS_SOURCE_ROOT}}/{owner}" in line)
            guard = next(line for line in reversed(lines[:index]) if line.startswith("if("))
            with self.subTest(owner=owner):
                self.assertIn("OS_WINDOWS", guard)


def wine_step(job: str) -> str:
    block = job_block(BUILD, job)
    start = block.index("- name: Install Wine")
    end = block.find("\n      - name:", start + 1)
    return block[start:] if end < 0 else block[start:end]


class WineInstallTest(unittest.TestCase):
    JOBS = ("rust-tier2-windows-wine", "rust-tests-windows-wine")

    def test_both_jobs_install_through_the_resuming_script(self):
        # One 150 s download attempt ended inside the 206 MB libwine and failed
        # the job (#6002); both jobs share the script that resumes it.
        for job in self.JOBS:
            step = wine_step(job)
            with self.subTest(job=job):
                self.assertIn("ci/install_wine.py", step)
                self.assertNotIn("apt-get", step)

    def test_the_step_timeout_covers_every_attempt(self):
        import install_wine
        for job in self.JOBS:
            minutes = int(re.search(r"timeout-minutes: (\d+)", wine_step(job)).group(1))
            with self.subTest(job=job):
                self.assertGreaterEqual(minutes * 60, install_wine.STEP_BUDGET_SECONDS + 60)

    # The hosted runner's list on run 46670449177: its region's mirror first.
    RUNNER_MIRRORS = ("http://us-west-2.ec2.archive.ubuntu.com/ubuntu/\tpriority:1\n"
                      "https://archive.ubuntu.com/ubuntu/\tpriority:2\n"
                      "https://security.ubuntu.com/ubuntu/\tpriority:3\n")

    def run_install(self, results, mirrors=None):
        """main() with apt mocked; each call records its command and, for a
        download, the mirror list apt reads at that moment."""
        import install_wine
        calls, lists = [], []

        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "apt-mirrors.txt"
            if mirrors is not None:
                path.write_text(mirrors)

            def bounded(seconds, *command):
                calls.append(command)
                if "--download-only" in command:
                    lists.append(path.read_text() if path.exists() else None)
                return results.pop(0)

            with mock.patch.object(install_wine.shutil, "which", return_value=None), \
                    mock.patch.object(install_wine.host_apt_mirrors, "main", return_value=0), \
                    mock.patch.object(install_wine, "MIRRORS", path), \
                    mock.patch.object(install_wine, "bounded", side_effect=bounded):
                code = install_wine.main()
            self.after = path.read_text() if path.exists() else None
        self.lists = lists
        return code, calls

    @staticmethod
    def first_mirror(text):
        entries = [line.split() for line in text.splitlines() if line.strip()]
        return min(entries, key=lambda f: int(next(x for x in f if x.startswith("priority:"))[9:]))[0]

    def test_each_download_attempt_starts_on_another_mirror(self):
        # Run 46670449177: the runner's region mirror stalled on the same Wine
        # files in every attempt, and every attempt started on it again, so
        # all four ran out on that one mirror (#6002).
        import install_wine
        code, _ = self.run_install([0] + [124] * (install_wine.DOWNLOAD_ATTEMPTS - 1) + [0, 0],
                                   self.RUNNER_MIRRORS)
        self.assertEqual(code, 0)
        firsts = [self.first_mirror(text) for text in self.lists]
        self.assertEqual(firsts[0], "http://us-west-2.ec2.archive.ubuntu.com/ubuntu/")
        self.assertEqual(len(set(firsts)), len(firsts), firsts)

    def test_the_rotation_reaches_a_mirror_outside_the_runner_list(self):
        # The archive and security hosts stalled in the same minute; a CDN
        # mirror outside Canonical and the runner's cloud is in the rotation.
        self.run_install([0, 0, 0], self.RUNNER_MIRRORS)
        self.assertIn("http://mirrors.edge.kernel.org/ubuntu/", self.lists[0])

    def test_the_runner_mirror_list_is_restored(self):
        self.run_install([0, 124, 124, 0, 0], self.RUNNER_MIRRORS)
        self.assertEqual(self.after, self.RUNNER_MIRRORS)

    def test_a_host_without_a_mirror_list_keeps_its_sources(self):
        code, _ = self.run_install([0, 124, 0, 0])
        self.assertEqual(code, 0)
        self.assertEqual(self.lists, [None, None])
        self.assertIsNone(self.after)

    def test_a_stalled_file_fails_over_within_half_a_minute(self):
        # apt tried a stalled file four times for 30 s each (Acquire::Retries=3)
        # before its mirror method moved on: two minutes of a 150 s attempt.
        _, calls = self.run_install([0, 0, 0], self.RUNNER_MIRRORS)
        download = " ".join(next(c for c in calls if "--download-only" in c))
        timeout = int(re.search(r"Acquire::http::Timeout=(\d+)", download).group(1))
        retries = int(re.search(r"Acquire::Retries=(\d+)", download).group(1))
        self.assertLessEqual(timeout * (retries + 1), 30)

    def test_a_timed_out_download_is_resumed(self):
        # update, two downloads cut off by timeout (124), a finished one, unpack.
        code, calls = self.run_install([0, 124, 124, 0, 0])
        self.assertEqual(code, 0)
        downloads = [c for c in calls if "--download-only" in c]
        self.assertEqual(len(downloads), 3)
        self.assertIn("Dpkg::Options::=--force-unsafe-io", calls[-1])
        self.assertNotIn("--download-only", calls[-1])

    def test_no_unpack_after_every_download_failed(self):
        import install_wine
        code, calls = self.run_install([0] + [124] * install_wine.DOWNLOAD_ATTEMPTS)
        self.assertEqual(code, 124)
        self.assertTrue(all("Dpkg::Options::=--force-unsafe-io" not in c for c in calls))

    def test_the_lists_are_refreshed_before_the_download(self):
        code, calls = self.run_install([0, 0, 0])
        self.assertEqual(code, 0)
        self.assertEqual(calls[0][-1], "update")
        self.assertIn("--download-only", calls[1])

    def test_an_installed_wine_is_left_alone(self):
        import install_wine
        with mock.patch.object(install_wine.shutil, "which", return_value="/usr/bin/wine"), \
                mock.patch.object(install_wine, "bounded") as bounded:
            self.assertEqual(install_wine.main(), 0)
        bounded.assert_not_called()

    def test_the_script_starts_the_windows_lane(self):
        from ci_scope import scope
        self.assertTrue(scope(["ci/install_wine.py"], event="pull_request", ref="1/merge").windows)


class ExecutableTest(unittest.TestCase):
    def test_suffixless_registrations_mean_the_exe(self):
        build = Path("/build")
        self.assertEqual(tier2_wine.test_exe("/build/test/cmocka/test_audio_io", build),
                         Path("/build/test/cmocka/test_audio_io.exe"))
        self.assertEqual(tier2_wine.test_exe("/build/test/cmocka/x.exe", build), Path("/build/test/cmocka/x.exe"))
        self.assertIsNone(tier2_wine.test_exe("/usr/bin/cmake", build))
        # The display tests register `xvfb-run-or-display.sh -a <exe>` when CI has xvfb.
        self.assertIsNone(tier2_wine.test_exe("/build/test/cmocka/xvfb-run-or-display.sh", build))
        self.assertIsNone(tier2_wine.test_exe("-a", build))

    def test_the_executable_is_found_behind_a_wrapper(self):
        build = Path("/build")
        with tempfile.TemporaryDirectory() as tmp:
            build = Path(tmp)
            (build / "test").mkdir()
            exe = build / "test" / "test_audio_controls.exe"
            exe.touch()
            plan = [{"name": "test_audio_controls", "command": [str(build / "test/x.sh"), "-a", str(exe)]}]
            with mock.patch.object(tier2_wine, "plan", return_value=plan):
                tests = tier2_wine.runnable_tests(build)
            self.assertEqual(tests[0]["command"], [str(exe)])

    def test_no_cross_build_exemption_list_remains(self):
        self.assertFalse(hasattr(tier2_wine, "NOT_CROSS_BUILT"))


class CrossTreeTest(unittest.TestCase):
    """The cross tree must give consumers what the native libobs target does."""

    def test_cross_core_module_manifest_is_not_empty(self):
        text = (ROOT / "cmake/cross/CMakeLists.txt").read_text()
        self.assertNotIn("set(OBS_CORE_MODULE_COUNT 0)", text)
        self.assertIn("obs-outputs", text)
        self.assertIn("obs-transitions", text)

    def test_libobs_exports_pthreads_and_uthash_to_consumers(self):
        text = (ROOT / "cmake/cross/tier2.cmake").read_text()
        self.assertIn("target_link_libraries(libobs-cross-shared INTERFACE OBS::w32-pthreads)", text)
        self.assertIn("target_link_libraries(libobs-cross-shared INTERFACE Uthash::Uthash)", text)


class HeadlessWineTest(unittest.TestCase):
    def test_environment_never_reaches_a_display(self):
        import os
        os.environ["DISPLAY"], os.environ["WAYLAND_DISPLAY"] = ":0", "wayland-0"
        try:
            env = tier2_wine.wine_env(Path("/tmp/prefix"))
        finally:
            del os.environ["DISPLAY"], os.environ["WAYLAND_DISPLAY"]
        self.assertNotIn("DISPLAY", env)
        self.assertNotIn("WAYLAND_DISPLAY", env)
        overrides = env["WINEDLLOVERRIDES"]
        for name in ("mscoree,mshtml=", "winedbg.exe=d", "winemenubuilder.exe=d"):
            self.assertIn(name, overrides)

    def test_prefix_disables_the_crash_dialog_and_debugger(self):
        # The shared runner (#5845) creates the prefix; tier2_wine.py defaults to it.
        runner = (ROOT / "ci" / "wine-runner.sh").read_text()
        self.assertIn("ShowCrashDialog", runner)
        self.assertIn("AeDebug", runner)
        self.assertEqual(tier2_wine.wine_command(), [str(ROOT / "ci" / "wine-runner.sh")])

    def test_quarantine_names_a_reason_for_every_test(self):
        self.assertTrue(tier2_wine.QUARANTINE)
        for name, reason in tier2_wine.QUARANTINE.items():
            self.assertGreater(len(reason), 40, name)


if __name__ == "__main__":
    unittest.main()
