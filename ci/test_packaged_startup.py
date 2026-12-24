#!/usr/bin/env -S uv run --script
"""Saved-profile startup checks reject missing capture plugins and wrong CPU packages.

uv run python -m unittest ci/test_packaged_startup.py
"""

from __future__ import annotations

import http.server
import importlib.util
import json
import os
import re
import struct
import sys
import tempfile
import threading
import unittest
from unittest.mock import AsyncMock, Mock, patch
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location(
    "packaged_startup", ROOT / "test/packaged-startup.py"
)
smoke = importlib.util.module_from_spec(spec)
spec.loader.exec_module(smoke)


class PackagedReadinessTest(unittest.IsolatedAsyncioTestCase):
    def response(self, code, success=False):
        return {
            "d": {
                "requestStatus": {"code": code, "result": success},
                "responseData": {"inputKinds": ["screen_capture"]},
            }
        }

    async def test_not_ready_is_followed_by_a_real_success_response(self):
        client = Mock(
            request=AsyncMock(
                side_effect=[
                    self.response(207),
                    self.response(207),
                    self.response(100, True),
                ]
            )
        )
        result = await smoke.wait_until_ready(
            client, Mock(poll=Mock(return_value=None)), smoke.time.monotonic() + 5
        )
        self.assertEqual(result, {"inputKinds": ["screen_capture"]})
        self.assertEqual(client.request.await_count, 3)
        self.assertTrue(
            all(
                call.args == ("GetInputKindList", {"unversioned": True})
                for call in client.request.await_args_list
            )
        )

    async def test_other_protocol_failures_and_process_exit_are_fatal(self):
        client = Mock(request=AsyncMock(return_value=self.response(702)))
        with self.assertRaisesRegex(RuntimeError, "702"):
            await smoke.wait_until_ready(
                client, Mock(poll=Mock(return_value=None)), smoke.time.monotonic() + 5
            )
        self.assertEqual(client.request.await_count, 1)
        with self.assertRaisesRegex(RuntimeError, "exited"):
            await smoke.wait_until_ready(
                client,
                Mock(poll=Mock(return_value=1), returncode=1),
                smoke.time.monotonic() + 5,
            )
        self.assertEqual(client.request.await_count, 1)

    async def test_not_ready_cannot_extend_the_startup_deadline(self):
        client = Mock(request=AsyncMock(return_value=self.response(207)))
        with patch.object(smoke, "time", Mock(monotonic=Mock(side_effect=[0, 2]))):
            with self.assertRaisesRegex(RuntimeError, "readiness"):
                await smoke.wait_until_ready(
                    client, Mock(poll=Mock(return_value=None)), 1
                )
        self.assertEqual(client.request.await_count, 1)

    async def test_an_unanswered_request_names_the_frontend(self):
        # #2161: OBS connected but never answered; asyncio's bare TimeoutError
        # said nothing about which request or why.
        client = Mock(request=AsyncMock(side_effect=TimeoutError))
        with self.assertRaisesRegex(RuntimeError, "did not answer GetInputKindList"):
            await smoke.wait_until_ready(
                client, Mock(poll=Mock(return_value=None)), smoke.time.monotonic() + 5
            )


class FrontendLogReportTest(unittest.TestCase):
    def test_a_failure_prints_the_newest_frontend_log(self):
        # #2161: the fixture's cleanup deleted the only record of the hang.
        with tempfile.TemporaryDirectory() as tmp:
            logs = Path(tmp) / "logs"
            logs.mkdir()
            (logs / "2026-10-24 13-00-00.txt").write_text("older run\n")
            newest = logs / "2026-10-24 13-29-30.txt"
            newest.write_text("info: Loading module: win-dshow.dll\nhang here\n")
            os.utime(logs / "2026-10-24 13-00-00.txt", (1, 1))
            with patch("builtins.print") as printed:
                smoke.report_frontend_log(Path(tmp))
            text = "\n".join(str(c.args[0]) for c in printed.call_args_list if c.args)
            self.assertIn("hang here", text)
            self.assertNotIn("older run", text)

    def test_no_log_is_reported_without_failing(self):
        with tempfile.TemporaryDirectory() as tmp:
            with patch("builtins.print") as printed:
                smoke.report_frontend_log(Path(tmp))
            self.assertTrue(printed.called)


class PackagedStartupTest(unittest.TestCase):
    def test_windows_loaded_modules_are_reported_and_required_capture_modules_verified(
        self,
    ):
        log = (
            "info:   Loaded Modules:\n"
            + "".join(
                f"info:     {name}.dll\n"
                for name in ("win-capture", "win-dshow", "win-wasapi", "obs-websocket")
            )
            + "info: ---------------------------------\n"
        )
        with patch("builtins.print") as report:
            smoke.require_windows_modules(log)
        self.assertIn("win-dshow.dll", str(report.call_args_list))
        with self.assertRaisesRegex(RuntimeError, "win-dshow.dll"):
            smoke.require_windows_modules(log.replace("info:     win-dshow.dll\n", ""))

    def test_windows_log_without_loaded_module_checkpoint_fails(self):
        with self.assertRaisesRegex(RuntimeError, "Loaded Modules"):
            smoke.require_windows_modules("info: startup completed\n")

    def test_macos_shutdown_timeout_captures_the_owned_live_process(self):
        proc = Mock(pid=123, poll=Mock(return_value=None))
        proc.wait.side_effect = smoke.subprocess.TimeoutExpired(["owned-app"], 30)
        with patch.object(smoke.subprocess, "run") as sample:
            sample.return_value = Mock(
                stdout="owned shutdown stack", stderr="", returncode=0
            )
            with self.assertRaises(smoke.subprocess.TimeoutExpired):
                smoke.close_frontend(proc, "macos")
            sample.assert_called_once()
            self.assertEqual(sample.call_args.args[0][:3], ["sample", "123", "5"])
            self.assertLessEqual(sample.call_args.kwargs["timeout"], 15)

    def test_successful_macos_shutdown_does_not_collect_a_stack(self):
        proc = Mock(wait=Mock(return_value=0))
        with patch.object(smoke.subprocess, "run") as sample:
            smoke.close_frontend(proc, "macos")
            sample.assert_not_called()

    def test_fixture_must_target_the_frontends_actual_config_directory(self):
        with (
            tempfile.TemporaryDirectory() as root,
            patch.dict("os.environ", {"APPDATA": root}),
        ):
            smoke.require_config_directory(Path(root) / "obs-studio-rust", "windows")
            with self.assertRaisesRegex(RuntimeError, "frontend configuration"):
                smoke.require_config_directory(Path(root) / "unrelated", "windows")
        with patch.object(Path, "home", return_value=Path("/example")):
            smoke.require_config_directory(
                Path("/example/Library/Application Support/obs-studio-rust"), "macos"
            )
            with self.assertRaisesRegex(RuntimeError, "frontend configuration"):
                smoke.require_config_directory(Path("/example/unrelated"), "macos")

    def inputs(self, platform):
        return [
            {"inputName": name, "inputKind": kind, "unversionedInputKind": kind}
            for name, kind in zip(smoke.NAMES, smoke.KINDS[platform], strict=True)
        ]

    def validate(self, platform, kinds=None, inputs=None, scene=None, profile=None):
        smoke.validate_profile(
            platform,
            list(smoke.KINDS[platform]) if kinds is None else kinds,
            self.inputs(platform) if inputs is None else inputs,
            {"currentProgramSceneName": smoke.SCENE} if scene is None else scene,
            {"currentProfileName": smoke.PROFILE} if profile is None else profile,
        )

    def test_saved_fixture_contains_the_sources_and_selects_the_profile(self):
        for platform in smoke.KINDS:
            with self.subTest(platform=platform), tempfile.TemporaryDirectory() as root:
                config = Path(root) / "config"
                smoke.write_profile(config, platform, 4455, "test-password")
                collection = json.loads(
                    (config / f"basic/scenes/{smoke.PROFILE}.json").read_text()
                )
                self.assertEqual(
                    {source["id"] for source in collection["sources"]},
                    {*smoke.KINDS[platform], "scene"},
                )
                self.assertEqual(
                    {
                        item["name"]
                        for item in collection["sources"][-1]["settings"]["items"]
                    },
                    set(smoke.NAMES),
                )
                self.assertIn(
                    f"Profile={smoke.PROFILE}", (config / "user.ini").read_text()
                )
                self.assertTrue(
                    json.loads(
                        (config / "plugin_config/obs-websocket/config.json").read_text()
                    )["auth_required"]
                )

    def test_existing_user_config_is_preserved(self):
        with tempfile.TemporaryDirectory() as root:
            config = Path(root) / "config"
            config.mkdir()
            marker = config / "user.ini"
            marker.write_text("user data")
            with self.assertRaisesRegex(RuntimeError, "existing configuration"):
                smoke.write_profile(config, "windows", 4455, "test-password")
            self.assertEqual(marker.read_text(), "user data")

    def test_live_profile_validation(self):
        for platform in smoke.KINDS:
            with self.subTest(platform=platform):
                self.validate(platform)
                with self.assertRaisesRegex(
                    RuntimeError, "capture plugins are missing"
                ):
                    self.validate(platform, kinds=list(smoke.KINDS[platform])[:-1])
                with self.assertRaisesRegex(RuntimeError, "saved input"):
                    self.validate(platform, inputs=self.inputs(platform)[:-1])
                with self.assertRaisesRegex(RuntimeError, "saved scene"):
                    self.validate(
                        platform, scene={"currentProgramSceneName": "Default"}
                    )
                with self.assertRaisesRegex(RuntimeError, "saved profile"):
                    self.validate(platform, profile={"currentProfileName": "Default"})

    def test_package_architecture_is_checked_even_on_an_emulating_host(self):
        with tempfile.TemporaryDirectory() as root:
            app = Path(root) / "obs64.exe"
            for arch, machine in (("x64", 0x8664), ("arm64", 0xAA64)):
                with self.subTest(arch=arch):
                    header = bytearray(0x86)
                    header[:2] = b"MZ"
                    struct.pack_into("<I", header, 0x3C, 0x80)
                    header[0x80:0x84] = b"PE\0\0"
                    struct.pack_into("<H", header, 0x84, machine)
                    app.write_bytes(header)
                    smoke.require_windows_arch(app, arch)
                    with self.assertRaisesRegex(RuntimeError, "is not"):
                        smoke.require_windows_arch(
                            app, "arm64" if arch == "x64" else "x64"
                        )

    def test_release_runs_arm64_package_on_a_native_runner_before_publication(self):
        workflow = (ROOT / ".github/workflows/release-rust.yaml").read_text()
        self.assertTrue(
            "windows_arm64_smoke:" in workflow,
            "release never launches the arm64 package",
        )
        self.assertTrue(
            "windows-11-vs2026-arm" in workflow,
            "arm64 package has no native Windows runner",
        )
        self.assertTrue(
            "test/packaged-startup.py" in workflow,
            "release never reloads a saved capture profile",
        )
        self.assertTrue(
            "needs.windows_arm64_smoke.result == 'success'" in workflow,
            "publication skips native startup validation",
        )


class ProbeDependencyInstallTest(unittest.TestCase):
    """#3221: a smoke job failed before the app started because the probe
    resolved `websockets` from pypi.org on every launch (run 41216686881:
    `Failed to fetch: https://pypi.org/simple/websockets/`, exit 2).

    The probe's dependencies come from its uv script lockfile, are installed
    once per job, and the per-mode launches are locked so a re-resolution is
    never in the startup path."""

    WORKFLOW = ROOT / ".github/workflows/release-rust.yaml"
    LOCK = ROOT / "test/packaged-startup.py.lock"
    SYNC = "uv sync --script test/packaged-startup.py --locked"

    def job(self, name: str) -> str:
        """The text of one job, from its key to the next top-level job key."""
        text = self.WORKFLOW.read_text()
        rest = text[text.index(f"\n  {name}:\n") + 1 :]
        following = re.search(r"\n  [a-z_]+:\n", rest)
        job = rest if following is None else rest[: following.start()]
        if "run: uv run --no-project ci/macos_dmg_startup.py" in job:
            # Follow the extracted runner, retaining every lockfile/order assertion.
            import ast

            runner = ast.parse((ROOT / "ci/macos_dmg_startup.py").read_text())
            for node in ast.walk(runner):
                if (
                    isinstance(node, ast.Call)
                    and isinstance(node.func, ast.Name)
                    and node.func.id == "run"
                ):
                    job += "\n" + " ".join(
                        arg.value
                        for arg in node.args
                        if isinstance(arg, ast.Constant) and isinstance(arg.value, str)
                    )
        return job

    def probe_lines(self, job: str) -> list[str]:
        return [
            line
            for line in job.splitlines()
            if "packaged-startup.py" in line and "--app" in line
        ]

    def test_the_probe_is_locked_to_one_pinned_websockets(self):
        self.assertTrue(
            self.LOCK.is_file(),
            "test/packaged-startup.py has no uv script lockfile; uv re-resolves "
            "its dependencies from pypi.org every launch",
        )
        lock = self.LOCK.read_text()
        self.assertIn(
            'requirements = [{ name = "websockets", specifier = "==15.0.1" }]',
            lock,
            "the lockfile no longer pins the probe's websockets dependency",
        )
        self.assertIn('name = "websockets"', lock)
        self.assertIn('hash = "sha256:', lock, "the lockfile carries no hashes")

    def test_each_smoke_job_installs_the_probe_once_before_it_launches(self):
        for name in ("windows_arm64_smoke", "macos_smoke"):
            with self.subTest(job=name):
                job = self.job(name)
                self.assertIn(
                    self.SYNC,
                    job,
                    f"{name} never installs the probe's dependencies from its "
                    "lockfile, so every launch resolves them from the network",
                )
                self.assertLess(
                    job.index(self.SYNC),
                    job.index(self.probe_lines(job)[0]),
                    f"{name} installs the probe after it already launched it",
                )

    def test_no_probe_launch_resolves_dependencies(self):
        for name in ("windows_arm64_smoke", "macos_smoke"):
            for line in self.probe_lines(self.job(name)):
                with self.subTest(job=name, line=line.strip()):
                    self.assertIn(
                        "uv run --no-project --locked",
                        line,
                        "a probe launch is not locked, so uv resolves "
                        "dependencies from pypi.org on the runner",
                    )

    def test_the_install_retries_a_slow_network(self):
        for name in ("windows_arm64_smoke", "macos_smoke"):
            with self.subTest(job=name):
                self.assertIn(
                    "UV_HTTP_RETRIES",
                    self.job(name),
                    f"{name} installs the probe with uv's default retry budget",
                )


class CrashReportEvidenceTest(unittest.TestCase):
    """#2714: a signal exit printed only `-11`, so the frame that faulted was an
    artifact download away and the hang variant produced nothing at all."""

    HEADER = (
        '{"app_name":"OBS-Studio-Rust","timestamp":"2026-10-27 15:36:19.00 +0000",'
        '"bug_type":"309","os_version":"macOS 26.6.1 (25G76)","incident_id":"0A1B"}'
    )
    BODY = json.dumps(
        {
            "procLaunch": "2026-10-27 15:36:02.51",
            "exception": {
                "type": "EXC_BAD_ACCESS",
                "signal": "SIGSEGV",
                "subtype": "KERN_INVALID_ADDRESS at 0x0",
            },
            "faultingThread": 0,
            "threads": [
                {
                    "id": 1,
                    "name": "com.apple.main-thread",
                    "frames": [
                        {
                            "imageIndex": 0,
                            "imageOffset": 1234,
                            "symbol": "obs_shutdown",
                            "symbolLocation": 332,
                        },
                        {
                            "imageIndex": 0,
                            "imageOffset": 99,
                            "symbol": "free_module",
                            "symbolLocation": 57,
                        },
                        {"imageIndex": 1, "imageOffset": 777},
                    ],
                },
                {"id": 2, "frames": [{"imageIndex": 0, "symbol": "other"}]},
            ],
            "usedImages": [{"name": "libobs"}, {"name": "obs-websocket"}],
        }
    )

    def write_report(self, directory, age=0.0, body=None, name=None):
        report = Path(directory) / (
            name or "OBS-Studio-Rust-2026-10-27-153619.ips"
        )
        report.write_text(
            f"{self.HEADER}\n{self.BODY if body is None else body}\n",
            encoding="utf-8",
        )
        if age:
            stamp = os.stat(report).st_mtime - age
            os.utime(report, (stamp, stamp))
        return report

    def test_a_crash_report_names_the_exception_thread_and_frames(self):
        lines = smoke.summarize_diagnostic_report(f"{self.HEADER}\n{self.BODY}")
        text = "\n".join(lines)
        self.assertIn("EXC_BAD_ACCESS", text)
        self.assertIn("SIGSEGV", text)
        self.assertIn("crashed thread: 0 com.apple.main-thread", text)
        self.assertIn("frame 0: libobs obs_shutdown + 332", text)
        self.assertIn("frame 1: libobs free_module + 57", text)
        self.assertIn("frame 2: obs-websocket", text)
        self.assertNotIn("other", text, "lines past the crashed thread are noise")

    def test_the_summary_is_bounded_to_the_first_frames(self):
        body = json.loads(self.BODY)
        body["threads"][0]["frames"] = [
            {"imageIndex": 0, "symbol": f"symbol_{index}", "symbolLocation": index}
            for index in range(40)
        ]
        lines = smoke.summarize_diagnostic_report(
            f"{self.HEADER}\n{json.dumps(body)}", frames=10
        )
        frames = [line for line in lines if line.startswith("frame ")]
        self.assertEqual(len(frames), 10)
        self.assertTrue(frames[-1].startswith("frame 9:"))

    def test_the_newest_report_is_printed_into_the_step_output(self):
        with tempfile.TemporaryDirectory() as tmp, patch("builtins.print") as printed:
            report = self.write_report(tmp)
            self.assertTrue(smoke.report_crash_reports([Path(tmp)], since=0.0))
            text = "\n".join(str(c.args[0]) for c in printed.call_args_list if c.args)
        self.assertIn(report.name, text)
        self.assertIn("EXC_BAD_ACCESS", text)
        self.assertIn("frame 0: libobs obs_shutdown + 332", text)

    def test_no_report_is_a_notice_and_never_a_new_failure(self):
        for directory in (Path(tempfile.gettempdir()) / "absent-reports",):
            with patch("builtins.print") as printed:
                self.assertFalse(smoke.report_crash_reports([directory], since=0.0))
            text = "\n".join(str(c.args[0]) for c in printed.call_args_list if c.args)
            self.assertIn("no crash report", text)

    def test_an_older_report_is_not_offered_as_this_runs_evidence(self):
        with tempfile.TemporaryDirectory() as tmp:
            self.write_report(tmp, age=3600)
            with patch("builtins.print") as printed:
                started = smoke.time.time()
                self.assertFalse(
                    smoke.report_crash_reports([Path(tmp)], since=started)
                )
            text = "\n".join(str(c.args[0]) for c in printed.call_args_list if c.args)
            self.assertIn("no crash report", text)

    def test_an_unparsable_report_says_so_without_raising(self):
        with tempfile.TemporaryDirectory() as tmp, patch("builtins.print") as printed:
            self.write_report(tmp, body="not json at all", name="legacy.crash")
            self.assertTrue(smoke.report_crash_reports([Path(tmp)], since=0.0))
            text = "\n".join(str(c.args[0]) for c in printed.call_args_list if c.args)
        self.assertIn("legacy.crash", text)
        self.assertIn("no frames parsed", text)

    def test_a_signal_exit_prints_the_report_before_raising(self):
        proc = Mock(pid=123, poll=Mock(return_value=-11))
        proc.wait.return_value = -11
        with tempfile.TemporaryDirectory() as tmp, patch(
            "builtins.print"
        ) as printed, patch.object(
            smoke, "diagnostic_report_directories", return_value=[Path(tmp)]
        ):
            self.write_report(tmp)
            with self.assertRaisesRegex(RuntimeError, "-11|SIGSEGV"):
                smoke.close_frontend(proc, "macos", since=0.0)
            text = "\n".join(str(c.args[0]) for c in printed.call_args_list if c.args)
        self.assertIn("EXC_BAD_ACCESS", text)
        self.assertIn("frame 0: libobs obs_shutdown + 332", text)

    def test_a_clean_shutdown_prints_no_evidence(self):
        proc = Mock(wait=Mock(return_value=0))
        with patch.object(smoke, "report_crash_reports") as reports:
            smoke.close_frontend(proc, "macos")
            reports.assert_not_called()


if __name__ == "__main__":
    unittest.main()


class MigrationFixtureTest(unittest.TestCase):
    def test_custom_locations_prepare_real_saved_capture_inputs(self):
        with tempfile.TemporaryDirectory() as root:
            config = Path(root) / "obs-studio-rust"
            fixture = smoke.ConfigFixture(
                config, "windows", "migrate-custom", 4455, "test secret"
            )
            try:
                self.assertFalse(
                    config.exists(), "precreating Rust config would bypass migration"
                )
                original = Path(root) / "obs-studio"
                import configparser

                parser = configparser.ConfigParser(interpolation=None)
                parser.read(original / "global.ini")
                locations = {
                    key: Path(value) for key, value in parser["Locations"].items()
                }
                self.assertEqual(len(set(locations.values())), 4)
                scenes = (
                    locations["scenecollections"]
                    / f"obs-studio/basic/scenes/{smoke.PROFILE}.json"
                )
                collection = json.loads(scenes.read_text())
                self.assertEqual(
                    {source["id"] for source in collection["sources"]},
                    {*smoke.KINDS["windows"], "scene"},
                )
                websocket = (
                    Path(root) / "obs-studio/plugin_config/obs-websocket/config.json"
                )
                settings = json.loads(websocket.read_text())
                self.assertEqual(
                    (settings["server_port"], settings["server_password"]),
                    (4455, "test secret"),
                )
                with self.assertRaisesRegex(RuntimeError, "Rust configuration"):
                    fixture.verify()
            finally:
                fixture.cleanup()
            self.assertFalse(original.exists())
            self.assertFalse(config.exists())

    def test_existing_user_settings_are_not_fixture_owned(self):
        with tempfile.TemporaryDirectory() as root:
            config = Path(root) / "obs-studio-rust"
            config.mkdir()
            marker = config / "user.ini"
            marker.write_text("existing settings")
            with self.assertRaisesRegex(RuntimeError, "existing"):
                smoke.ConfigFixture(config, "windows", "existing", 4455, "test secret")
            self.assertEqual(marker.read_text(), "existing settings")

    def test_validator_rejects_original_settings_changes(self):
        with tempfile.TemporaryDirectory() as root:
            fixture = smoke.ConfigFixture(
                Path(root) / "obs-studio-rust",
                "macos",
                "migrate-default",
                4455,
                "test secret",
            )
            try:
                original = Path(root) / "obs-studio/global.ini"
                original.write_text("changed by the application")
                with self.assertRaisesRegex(RuntimeError, "original settings"):
                    fixture.verify()
            finally:
                fixture.cleanup()


class MacPermissionsDialogTest(unittest.TestCase):
    """#6251: the macOS first-run import shows the permissions dialog on purpose
    (#6155), so the migrate modes must press its Continue button and prove it."""

    def test_only_macos_migration_expects_the_dialog(self):
        self.assertTrue(smoke.expects_permissions_dialog("macos", "migrate-default"))
        self.assertTrue(smoke.expects_permissions_dialog("macos", "migrate-custom"))
        self.assertFalse(smoke.expects_permissions_dialog("macos", "fresh"))
        self.assertFalse(smoke.expects_permissions_dialog("macos", "existing"))
        self.assertFalse(
            smoke.expects_permissions_dialog("windows", "migrate-default")
        )

    def result(self, stdout="", returncode=0, stderr=""):
        return Mock(stdout=stdout, returncode=returncode, stderr=stderr)

    def test_polls_until_continue_is_pressed_in_the_owned_process(self):
        runner = Mock(side_effect=[self.result("waiting\n"), self.result("clicked\n")])
        dismisser = smoke.PermissionsDialogDismisser(
            4242, runner=runner, interval=0, descendants=lambda pid: [4243]
        )
        dismisser.run()
        self.assertTrue(dismisser.clicked)
        self.assertEqual(runner.call_count, 2)
        command = runner.call_args.args[0]
        self.assertEqual(command[:2], ["osascript", "-e"])
        self.assertIn('button "Continue"', command[2])
        self.assertEqual(command[3:], ["4242", "4243"])

    def test_an_osascript_error_is_kept_for_the_startup_failure(self):
        runner = Mock(
            return_value=self.result(
                returncode=1,
                stderr="osascript is not allowed assistive access. (-1719)",
            )
        )
        dismisser = smoke.PermissionsDialogDismisser(
            4242, runner=runner, interval=0, descendants=lambda pid: []
        )
        dismisser.stop()
        dismisser.run()
        self.assertFalse(dismisser.clicked)
        self.assertEqual(runner.call_count, 1)
        self.assertIn("assistive access", dismisser.describe())

    def write_global(self, root, text):
        (root / "global.ini").write_text(text, encoding="utf-8")

    def test_the_imported_config_records_the_dialog_was_continued(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.write_global(root, "[General]\nMacOSPermissionsDialogLastShown=1\n")
            smoke.require_permissions_dialog_continued(root)

    def test_a_seed_that_survived_the_import_or_a_missing_value_fails(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for text in (
                "[General]\nMacOSPermissionsDialogLastShown=2147483647\n",
                "[General]\nLastVersion=1\n",
            ):
                self.write_global(root, text)
                with self.assertRaisesRegex(RuntimeError, "permissions dialog"):
                    smoke.require_permissions_dialog_continued(root)


class GpuStatusTest(unittest.TestCase):
    """obs-rust/obs-studio#941: the packaged app reports a real adapter in
    GetStats.gpuAcceleration and logs its GPU state at startup."""

    def status(self, **overrides):
        status = {
            "state": "yellow",
            "adapter": "Microsoft Basic Render Driver",
            "detectedGpus": [],
            "summary": "Rendering on the CPU.",
            "causes": [],
        }
        status.update(overrides)
        return status

    def test_a_real_adapter_in_any_state_passes(self):
        for state in ("green", "yellow", "red"):
            smoke.validate_gpu_status(self.status(state=state))
        smoke.validate_gpu_status(self.status(adapter="Apple M1 (Virtual)"))

    def test_a_missing_status_fails(self):
        with self.assertRaisesRegex(RuntimeError, "gpuAcceleration is missing"):
            smoke.validate_gpu_status(None)

    def test_a_bare_api_name_is_not_an_adapter(self):
        for api in ("OpenGL", "Direct3D 11", "Metal"):
            with self.assertRaisesRegex(RuntimeError, "API name"):
                smoke.validate_gpu_status(self.status(adapter=api))

    def test_unknown_state_or_shape_fails(self):
        with self.assertRaisesRegex(RuntimeError, "state"):
            smoke.validate_gpu_status(self.status(state="blue"))
        with self.assertRaisesRegex(RuntimeError, "detectedGpus"):
            smoke.validate_gpu_status(self.status(detectedGpus=None))

    def test_startup_log_reports_the_gpu_state(self):
        smoke.require_gpu_log("info: GPU acceleration: green: Rendering on X.\n")
        smoke.require_gpu_log("warning: ==== GPU acceleration: YELLOW ====\n")
        with self.assertRaisesRegex(RuntimeError, "GPU acceleration"):
            smoke.require_gpu_log("info: Loading up OpenGL on adapter X\n")


class WindowsCloseFrontendTest(unittest.TestCase):
    def run_windows_close(self, visible, owners=None, ticks=None):
        import ctypes

        api = Mock()
        api.EnumWindows.side_effect = lambda callback, _: callback(42, 0)
        api.GetWindowThreadProcessId.side_effect = (
            lambda hwnd, pid: setattr(pid._obj, "value", next(owner_values))
        )
        owner_values = iter(owners or [123] * 10)
        api.IsWindowVisible.side_effect = visible
        api.PostMessageW.return_value = 1
        proc = Mock(pid=123, poll=Mock(return_value=None), wait=Mock(return_value=0))
        with (
            patch.object(ctypes, "WinDLL", return_value=api, create=True),
            patch.object(ctypes, "WINFUNCTYPE", side_effect=lambda *args: lambda fn: fn, create=True),
            patch.object(smoke.time, "monotonic", side_effect=ticks or [0] * 10),
            patch.object(smoke.time, "sleep"),
        ):
            smoke.close_frontend(proc, "windows")
        return api, proc

    def test_waits_for_a_visible_window_of_the_owned_process(self):
        api, proc = self.run_windows_close([False, True])
        self.assertEqual(api.EnumWindows.call_count, 2)
        api.PostMessageW.assert_called_once_with(42, 0x0010, 0, 0)
        proc.wait.assert_called_once_with(timeout=30)

    def test_never_closes_an_unrelated_process(self):
        with self.assertRaisesRegex(RuntimeError, "owned frontend window"):
            self.run_windows_close([True] * 10, owners=[456] * 10, ticks=[0, 31])

    def test_permanently_invisible_owned_window_times_out(self):
        with self.assertRaisesRegex(RuntimeError, "owned frontend window"):
            self.run_windows_close([False] * 10, ticks=[0, 31])


class StartupFailureReportTest(unittest.TestCase):
    """#3168: a trap during startup must say which mode died and carry the report."""

    def test_a_macos_startup_trap_prints_the_report_and_names_the_mode(self):
        with patch.object(smoke, "report_crash_reports") as reports, patch.object(
            smoke, "diagnostic_report_directories", return_value=[Path("/reports")]
        ):
            error = smoke.startup_failure(
                RuntimeError("packaged app exited during startup: -5"),
                "macos",
                12.5,
                "migrate-default",
            )
        self.assertEqual(
            str(error),
            "config mode migrate-default: packaged app exited during startup: -5",
        )
        reports.assert_called_once_with([Path("/reports")], 12.5)

    def test_a_windows_startup_failure_names_the_mode_without_a_crash_report(self):
        with patch.object(smoke, "report_crash_reports") as reports:
            error = smoke.startup_failure(
                RuntimeError("packaged app exited during startup: 1"),
                "windows",
                0.0,
                "fresh",
            )
        self.assertIn("config mode fresh", str(error))
        reports.assert_not_called()


class FrontendStartupProgressTest(unittest.TestCase):
    """#3241: obs-websocket starts its server on its own thread from
    `obs_module_load`, so it answers while the frontend is still blocked in
    `OBSBasic::OBSInit` (a tray/AppKit scene-activation deadlock). A protocol
    handshake alone therefore cannot tell "ready" from "still starting": the
    frontend's own `OBSBasic::OBSInit: N ms` summary is the progress signal,
    and a shutdown timeout without it is a startup hang."""

    def config_with_log(self, root, text, name="2026-10-31 12-00-00.txt"):
        logs = Path(root) / "logs"
        logs.mkdir(parents=True, exist_ok=True)
        (logs / name).write_text(text, encoding="utf-8")
        return Path(root)

    def test_the_summary_line_marks_the_frontend_as_started(self):
        with tempfile.TemporaryDirectory() as root:
            config = self.config_with_log(
                root, "info: Loaded Modules:\ninfo: OBSBasic::OBSInit: 512 ms\n"
            )
            self.assertTrue(smoke.frontend_finished_startup(config))

    def test_a_log_without_the_summary_has_not_finished_startup(self):
        with tempfile.TemporaryDirectory() as root:
            config = self.config_with_log(
                root, "info:   Loaded Modules:\ninfo:     obs-websocket.dll\n"
            )
            self.assertFalse(smoke.frontend_finished_startup(config))

    def test_a_missing_log_is_not_started(self):
        with tempfile.TemporaryDirectory() as root:
            self.assertFalse(smoke.frontend_finished_startup(Path(root)))

    def test_an_older_launch_summary_does_not_count(self):
        with tempfile.TemporaryDirectory() as root:
            config = self.config_with_log(
                root, "info: OBSBasic::OBSInit: 512 ms\n", name="old.txt"
            )
            (Path(root) / "logs" / "new.txt").write_text("info:   Loaded Modules:\n")
            os.utime(Path(root) / "logs" / "old.txt", (1, 1))
            self.assertFalse(smoke.frontend_finished_startup(config))

    def test_a_shutdown_timeout_before_the_summary_is_a_startup_failure(self):
        with tempfile.TemporaryDirectory() as root:
            config = self.config_with_log(root, "info:   Loaded Modules:\n")
            timeout = smoke.subprocess.TimeoutExpired(["owned-app"], 30)
            with patch.object(smoke, "report_crash_reports") as reports:
                raised = smoke.shutdown_timeout_failure(
                    config, "windows", 0.0, "migrate-custom", timeout
                )
            self.assertIsInstance(raised, RuntimeError)
            self.assertIn("config mode migrate-custom", str(raised))
            self.assertIn("did not finish OBSInit", str(raised))
            reports.assert_not_called()

    def test_a_shutdown_timeout_after_the_summary_stays_a_shutdown_failure(self):
        with tempfile.TemporaryDirectory() as root:
            config = self.config_with_log(
                root, "info: OBSBasic::OBSInit: 512 ms\n"
            )
            timeout = smoke.subprocess.TimeoutExpired(["owned-app"], 30)
            raised = smoke.shutdown_timeout_failure(
                config, "windows", 0.0, "fresh", timeout
            )
            self.assertIs(raised, timeout)


class ExitWatchdogTest(unittest.TestCase):
    """The exit watchdog's helper in the Windows package (#4589)."""

    def test_a_missing_helper_is_reported(self):
        with tempfile.TemporaryDirectory() as root:
            app = Path(root) / "obs64.exe"
            app.write_bytes(b"")
            with self.assertRaisesRegex(RuntimeError, "helper is missing"):
                smoke.require_windows_watchdog_helper(app, "x64")

    def test_a_helper_for_another_cpu_is_rejected(self):
        with tempfile.TemporaryDirectory() as root:
            app = Path(root) / "obs64.exe"
            helper = Path(root) / smoke.WATCHDOG_HELPER
            pe = bytearray(64)
            pe[:2] = b"MZ"
            struct.pack_into("<I", pe, 0x3C, 64)
            helper.write_bytes(bytes(pe) + b"PE\0\0" + struct.pack("<H", 0xAA64))
            with self.assertRaisesRegex(RuntimeError, "is not x64"):
                smoke.require_windows_watchdog_helper(app, "x64")
            self.assertEqual(smoke.require_windows_watchdog_helper(app, "arm64"), helper)

    def test_the_log_must_say_the_helper_started(self):
        smoke.require_watchdog_started(f"info: {smoke.WATCHDOG_STARTED}\n")
        with self.assertRaisesRegex(RuntimeError, "did not start the exit watchdog"):
            smoke.require_watchdog_started("info: Loaded Modules:\n")


class PackagedVst3Test(unittest.TestCase):
    def test_supported_packages_run_the_scanner_beside_the_app(self):
        for platform, arch, scanner in (
            ("windows", "x64", "obs-vst3-scanner.exe"),
            ("macos", None, "obs-vst3-scanner"),
        ):
            with self.subTest(platform=platform), tempfile.TemporaryDirectory() as root:
                app = Path(root) / "OBS-Studio-Rust"
                helper = app.with_name(scanner)
                helper.touch()
                result = smoke.subprocess.CompletedProcess(
                    [str(helper)], 1, "", "Usage: obs-vst3-scanner <vst3list.json>\n"
                )
                with patch.object(smoke.subprocess, "run", return_value=result) as run:
                    self.assertTrue(smoke.check_vst3_scanner(app, platform, arch))
                run.assert_called_once_with(
                    [str(helper)], cwd=app.parent, capture_output=True, text=True,
                    timeout=10, check=False,
                )

    def test_windows_arm64_does_not_expect_vst3(self):
        with patch.object(smoke.subprocess, "run") as run:
            self.assertFalse(smoke.check_vst3_scanner(Path("obs64.exe"), "windows", "arm64"))
        run.assert_not_called()

    def test_missing_or_unlaunchable_scanner_is_rejected(self):
        with tempfile.TemporaryDirectory() as root:
            app = Path(root) / "OBS-Studio-Rust"
            helper = app.with_name("obs-vst3-scanner")
            with self.assertRaisesRegex(RuntimeError, "scanner.*missing"):
                smoke.check_vst3_scanner(app, "macos", None)
            helper.touch()
            result = smoke.subprocess.CompletedProcess([str(helper)], 1, "", "loader error")
            with patch.object(smoke.subprocess, "run", return_value=result):
                with self.assertRaisesRegex(RuntimeError, "scanner.*loader error"):
                    smoke.check_vst3_scanner(app, "macos", None)

    def test_vst3_filter_registration_required(self):
        smoke.require_vst3_filter({"sourceFilterKinds": ["vst3_filter"]})
        for response in ({}, {"sourceFilterKinds": ["vst_filter"]}, {"sourceFilterKinds": "vst3_filter"}):
            with self.subTest(response=response), self.assertRaisesRegex(RuntimeError, "vst3_filter"):
                smoke.require_vst3_filter(response)


# A stand-in for the packaged `--mcp-attach` bridge: one JSON-RPC reply per
# request line, as the real bridge relays them from the running app.
FAKE_BRIDGE = r"""
import json, sys
fmt, scenes = sys.argv[1], sys.argv[2:]
for line in sys.stdin:
    message = json.loads(line)
    if "id" not in message:
        continue
    method = message["method"]
    if method == "initialize":
        result = {"serverInfo": {"name": "obs-mcp"}, "protocolVersion": "2025-06-18"}
    elif method == "tools/list":
        schema = {"type": "object", "properties": {"n": {"type": "integer"}}}
        if fmt:
            schema["properties"]["n"]["format"] = fmt
        result = {"tools": [{"name": "scenes_list", "inputSchema": schema}]}
    else:
        result = {"content": [], "isError": False, "structuredContent": {"scenes": scenes}}
    print(json.dumps({"jsonrpc": "2.0", "id": message["id"], "result": result}), flush=True)
"""


class PackagedMcpTest(unittest.TestCase):
    """#7189: the packaged MCP server is used live on Windows and macOS."""

    def bridge(self, *args):
        return [sys.executable, "-c", FAKE_BRIDGE, *args]

    def test_the_attach_bridge_sits_next_to_the_frontend(self):
        self.assertEqual(
            smoke.mcp_cli(Path("pkg/bin/64bit/obs64.exe"), "windows"),
            Path("pkg/bin/64bit/obs-studio-rust.exe"),
        )
        self.assertEqual(
            smoke.mcp_cli(Path("OBS.app/Contents/MacOS/OBS-Studio-Rust"), "macos"),
            Path("OBS.app/Contents/MacOS/obs-studio-rust-cli"),
        )

    def test_the_fresh_profile_turns_on_loopback_http(self):
        with tempfile.TemporaryDirectory() as directory:
            config = Path(directory)
            smoke.seed_mcp_settings(config, 4567, "t" * 64)
            settings = json.loads(
                (config / "plugin_config/obs-mcp/settings.json").read_text()
            )
            self.assertEqual(
                settings,
                {
                    "ipc_enabled": True,
                    "http_enabled": True,
                    "http_port": 4567,
                    "http_token": "t" * 64,
                },
            )

    def test_attach_session_lists_tools_and_the_saved_scene(self):
        tools = smoke.mcp_attach_session(self.bridge("", smoke.SCENE), smoke.SCENE)
        self.assertEqual(tools, 1)

    def test_attach_session_requires_the_saved_scene(self):
        with self.assertRaisesRegex(RuntimeError, "scenes_list"):
            smoke.mcp_attach_session(self.bridge("", "Scene"), smoke.SCENE)

    def test_attach_session_rejects_non_standard_schema_formats(self):
        with self.assertRaisesRegex(RuntimeError, "format"):
            smoke.mcp_attach_session(self.bridge("uint64", smoke.SCENE), smoke.SCENE)

    def test_a_silent_bridge_fails_with_its_stderr(self):
        silent = [sys.executable, "-c", "import sys; sys.stderr.write('no server running'); sys.stderr.flush(); sys.stdin.read()"]
        with self.assertRaisesRegex(RuntimeError, "no server running"):
            smoke.mcp_attach_session(silent, smoke.SCENE, timeout=2)

    def test_http_status_reports_the_bearer_verdict(self):
        token = "good"

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                self.rfile.read(int(self.headers["Content-Length"]))
                ok = self.headers.get("Authorization") == f"Bearer {token}"
                self.send_response(200 if ok and self.path == "/mcp" else 401)
                self.send_header("Content-Length", "0")
                self.end_headers()

            def log_message(self, *args):
                pass

        server = http.server.HTTPServer(("127.0.0.1", 0), Handler)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            port = server.server_address[1]
            self.assertEqual(smoke.mcp_http_status(port, None), 401)
            self.assertEqual(smoke.mcp_http_status(port, "bad"), 401)
            self.assertEqual(smoke.mcp_http_status(port, token), 200)
        finally:
            server.shutdown()
            server.server_close()

    def test_fresh_launches_check_the_mcp_server(self):
        source = (ROOT / "test/packaged-startup.py").read_text(encoding="utf-8")
        self.assertIn("seed_mcp_settings(config", source)
        self.assertIn("check_running_mcp(", source)


class WindowsLaunchWorkingDirectoryTest(unittest.TestCase):
    def test_windows_launch_working_directory_is_outside_install_tree(self):
        # Regression test for #7603: launching obs64.exe from outside bin/64bit
        # (e.g. C:\Windows\System32 under UAC Run as administrator) must be
        # exercised rather than masked with cwd=app.parent.
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            install_root = root / "OBS-Studio-Rust"
            app = install_root / "bin/64bit/obs64.exe"
            app.parent.mkdir(parents=True)
            app.write_text("exe", encoding="utf-8")
            launch_cwd = root / "unrelated-cwd"
            launch_cwd.mkdir()

            resolved = smoke.launch_working_directory(app, "windows", launch_cwd)
            self.assertEqual(resolved, launch_cwd)
            self.assertNotEqual(resolved, app.parent)
            self.assertFalse(resolved.is_relative_to(install_root))

            macos_app = root / "OBS-Studio-Rust.app/Contents/MacOS/OBS-Studio-Rust"
            self.assertEqual(
                smoke.launch_working_directory(macos_app, "macos", launch_cwd),
                macos_app.parent,
            )

        source = (ROOT / "test/packaged-startup.py").read_text(encoding="utf-8")
        self.assertIn("launch_working_directory(", source)
        self.assertNotIn("subprocess.Popen(command, cwd=app.parent)", source)
