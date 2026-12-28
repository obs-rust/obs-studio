#!/usr/bin/env -S uv run --script
"""Unit tests for ci/windows_wine_tests.py and ci/wine-runner.sh (#8226).

    uv run --no-project python -m unittest ci/test_windows_wine_tests.py
"""

from __future__ import annotations

import contextlib
import io
import json
import os
import stat
import subprocess
import sys
import tempfile
import threading
import unittest
from pathlib import Path
from unittest import mock

CI = Path(__file__).resolve().parent
ROOT = CI.parent
if str(CI) not in sys.path:
    sys.path.insert(0, str(CI))

import windows_wine_tests


def _sample_metadata(root: Path) -> dict:
    """Synthetic cargo metadata matching the 7 Wine test binaries + excluded obs-gpu-status."""
    specs = [
        ("obs-media-io", "obs_media_io", ["lib"], False),
        ("obs-graphics", "obs-tests-graphics", ["test"], False),
        ("obs-util", "obs_util", ["lib"], False),
        ("obs-data", "obs-tests-core", ["test"], False),
        ("obs-nvenc", "obs-tests-codec", ["test"], False),
        ("obs-preflight", "obs-tests-preflight", ["test"], True),
        ("obs-studio-rust", "obs-tests-app", ["test"], True),
        ("obs-gpu-status", "obs-tests-gpu", ["test"], False),
    ]
    packages = []
    members = []
    for pkg_name, target_name, kind, has_bin in specs:
        pkg_id = f"path+file://{root}/rust/{pkg_name}#{pkg_name}@0.1.0"
        members.append(pkg_id)
        targets = [{"name": target_name, "kind": kind, "test": True}]
        if has_bin:
            targets.append({"name": pkg_name, "kind": ["bin"], "test": False})
        packages.append({
            "id": pkg_id,
            "name": pkg_name,
            "version": "0.1.0",
            "authors": ["OBS Authors"],
            "manifest_path": str(root / "rust" / pkg_name / "Cargo.toml"),
            "targets": targets,
        })
    return {
        "target_directory": str(root / "target"),
        "workspace_members": members,
        "packages": packages,
    }


def _sample_events(meta: dict, root: Path, *, drop_target: str | None = None,
                   extra_target: bool = False, finished: bool = True) -> list[dict]:
    events: list[dict] = []
    for pkg in meta["packages"]:
        if pkg["name"] in windows_wine_tests.WINE_EXCLUDED_CRATES:
            continue
        events.append({
            "reason": "build-script-executed",
            "package_id": pkg["id"],
            "out_dir": str(root / "target" / windows_wine_tests.TARGET / "debug" / "build" / pkg["name"] / "out"),
            "env": [["OBS_TEST_BUILD_VAR", pkg["name"]]],
        })
        for target in pkg["targets"]:
            if target["kind"] == ["bin"]:
                events.append({
                    "reason": "compiler-artifact",
                    "package_id": pkg["id"],
                    "target": target,
                    "profile": {"test": False},
                    "executable": str(root / "target" / windows_wine_tests.TARGET / "debug" / f"{target['name']}.exe"),
                })
            elif target["test"]:
                if target["name"] == drop_target:
                    continue
                events.append({
                    "reason": "compiler-artifact",
                    "package_id": pkg["id"],
                    "target": target,
                    "profile": {"test": True},
                    "executable": str(root / "target" / windows_wine_tests.TARGET / "debug" / "deps" / f"{target['name']}-abc.exe"),
                })
    if extra_target:
        first_pkg = meta["packages"][0]
        events.append({
            "reason": "compiler-artifact",
            "package_id": first_pkg["id"],
            "target": {"name": "unexpected-extra-test", "kind": ["test"], "test": True},
            "profile": {"test": True},
            "executable": str(root / "target" / windows_wine_tests.TARGET / "debug" / "deps" / "extra.exe"),
        })
    if finished:
        events.append({"reason": "build-finished", "success": True})
    return events


class WindowsLinkerEnvTest(unittest.TestCase):
    def test_defaults_to_reld_on_linux(self):
        with mock.patch.object(windows_wine_tests.host_platform, "is_linux", return_value=True):
            self.assertEqual(windows_wine_tests.windows_linker_env({}), {"SOLDR_LINKER": "reld"})

    def test_upgrades_setup_soldr_fast_to_reld(self):
        with mock.patch.object(windows_wine_tests.host_platform, "is_linux", return_value=True):
            self.assertEqual(
                windows_wine_tests.windows_linker_env({"SOLDR_LINKER": "fast"}),
                {"SOLDR_LINKER": "reld"},
            )

    def test_obs_linker_default_opts_out(self):
        with mock.patch.object(windows_wine_tests.host_platform, "is_linux", return_value=True):
            self.assertEqual(
                windows_wine_tests.windows_linker_env({"OBS_LINKER": "default"}),
                {"SOLDR_LINKER": "default"},
            )
            self.assertEqual(
                windows_wine_tests.windows_linker_env({"OBS_LINKER": "default", "SOLDR_LINKER": "fast"}),
                {"SOLDR_LINKER": "default"},
            )

    def test_preserves_explicit_caller_soldr_linker(self):
        with mock.patch.object(windows_wine_tests.host_platform, "is_linux", return_value=True):
            for value in ("default", "lld", "reld"):
                with self.subTest(value=value):
                    self.assertEqual(windows_wine_tests.windows_linker_env({"SOLDR_LINKER": value}), {})

    def test_non_linux_returns_empty(self):
        with mock.patch.object(windows_wine_tests.host_platform, "is_linux", return_value=False):
            self.assertEqual(windows_wine_tests.windows_linker_env({}), {})
            self.assertEqual(windows_wine_tests.windows_linker_env({"SOLDR_LINKER": "fast"}), {})


class QuietAndArgsTest(unittest.TestCase):
    def test_libtest_args_passes_quiet_by_default(self):
        with mock.patch.dict(os.environ, {}, clear=True):
            args = windows_wine_tests.libtest_args()
        self.assertIn("--quiet", args)
        for skip in windows_wine_tests.WINE_SKIPS:
            idx = args.index(skip)
            self.assertEqual(args[idx - 1], "--skip")

    def test_obs_wine_verbose_opts_out_of_quiet(self):
        with mock.patch.dict(os.environ, {"OBS_WINE_VERBOSE": "1"}, clear=True):
            self.assertNotIn("--quiet", windows_wine_tests.libtest_args())
            self.assertNotIn("--quiet", windows_wine_tests.test_args())
            self.assertNotIn("--quiet", windows_wine_tests.doctest_args())

    def test_test_args_and_doctest_args_pass_quiet_and_exact_exclusions_by_default(self):
        with mock.patch.dict(os.environ, {}, clear=True):
            full_args = windows_wine_tests.test_args()
            doc_args = windows_wine_tests.doctest_args()
        for args in (full_args, doc_args):
            self.assertIn("--workspace", args)
            self.assertIn("--locked", args)
            self.assertIn("--no-fail-fast", args)
            self.assertEqual(args[args.index("--target") + 1], windows_wine_tests.TARGET)
            self.assertEqual(args[args.index("--exclude") + 1], "obs-gpu-status")
            sep = args.index("--")
            self.assertIn("--quiet", args[sep + 1:])
            self.assertEqual(args[sep + 1:].count("--skip"), len(windows_wine_tests.WINE_SKIPS))
        self.assertIn("--doc", doc_args)

    def test_build_args_uses_no_run_and_json_with_same_exclusions(self):
        args = windows_wine_tests.build_args()
        self.assertEqual(args[0], "test")
        self.assertIn("--workspace", args)
        self.assertIn("--no-run", args)
        self.assertIn("--locked", args)
        self.assertIn("--message-format=json", args)
        self.assertEqual(args[args.index("--target") + 1], windows_wine_tests.TARGET)
        self.assertEqual(args[args.index("--exclude") + 1], "obs-gpu-status")

    def test_exact_exclusions_and_skips_preserved_zero_dropped_tests(self):
        self.assertEqual(windows_wine_tests.WINE_EXCLUDED_CRATES, ("obs-gpu-status",))
        self.assertEqual(len(windows_wine_tests.WINE_SKIPS), 53)


class InventoryCollectionTest(unittest.TestCase):
    def test_collect_test_binaries_validates_exact_metadata_inventory(self):
        root = Path("/workspace")
        meta = _sample_metadata(root)
        events = _sample_events(meta, root)
        binaries = windows_wine_tests.collect_test_binaries(meta, events)
        names = {b.target_name for b in binaries}
        self.assertEqual(names, {
            "obs_media_io",
            "obs-tests-graphics",
            "obs_util",
            "obs-tests-core",
            "obs-tests-codec",
            "obs-tests-preflight",
            "obs-tests-app",
        })
        by_name = {b.target_name: b for b in binaries}
        app = by_name["obs-tests-app"]
        self.assertEqual(app.cwd, root / "rust" / "obs-studio-rust")
        self.assertEqual(app.env["CARGO_MANIFEST_DIR"], str(root / "rust" / "obs-studio-rust"))
        self.assertEqual(app.env["OBS_TEST_BUILD_VAR"], "obs-studio-rust")
        self.assertTrue(app.env["CARGO_BIN_EXE_obs-studio-rust"].endswith("obs-studio-rust.exe"))
        self.assertIn("OUT_DIR", app.env)

    def test_fails_closed_on_missing_test_binary(self):
        root = Path("/workspace")
        meta = _sample_metadata(root)
        events = _sample_events(meta, root, drop_target="obs_util")
        with self.assertRaisesRegex(ValueError, "inventory mismatch"):
            windows_wine_tests.collect_test_binaries(meta, events)

    def test_fails_closed_on_extra_test_binary(self):
        root = Path("/workspace")
        meta = _sample_metadata(root)
        events = _sample_events(meta, root, extra_target=True)
        with self.assertRaisesRegex(ValueError, "inventory mismatch"):
            windows_wine_tests.collect_test_binaries(meta, events)

    def test_fails_closed_on_incomplete_build(self):
        root = Path("/workspace")
        meta = _sample_metadata(root)
        events = _sample_events(meta, root, finished=False)
        with self.assertRaisesRegex(ValueError, "build"):
            windows_wine_tests.collect_test_binaries(meta, events)


class PersistentWineserverTest(unittest.TestCase):
    def _make_fake_wine_bin(self, directory: Path, log_file: Path) -> None:
        wine = directory / "wine"
        wine.write_text(f"#!/usr/bin/env bash\necho \"wine $*\" >> {log_file}\n", encoding="utf-8")
        wine.chmod(wine.stat().st_mode | stat.S_IXUSR)
        wineserver = directory / "wineserver"
        wineserver.write_text(f"#!/usr/bin/env bash\necho \"wineserver $*\" >> {log_file}\n", encoding="utf-8")
        wineserver.chmod(wineserver.stat().st_mode | stat.S_IXUSR)

    def test_wine_runner_init_only_and_persistent_flag_and_standalone_safety(self):
        runner = ROOT / "ci" / "wine-runner.sh"
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            fake_bin = tmp_path / "bin"
            fake_bin.mkdir()
            log_file = tmp_path / "wine.log"
            self._make_fake_wine_bin(fake_bin, log_file)
            env = {
                "PATH": f"{fake_bin}:{os.environ['PATH']}",
                "HOME": str(tmp_path),
                "WINEPREFIX": str(tmp_path / "prefix1"),
                "DISPLAY": ":99",
                "WAYLAND_DISPLAY": "wayland-0",
            }
            # --init-only bootstraps the prefix once and exits without running a test binary.
            subprocess.run([str(runner), "--init-only"], env=env, check=True)
            self.assertTrue((tmp_path / "prefix1" / ".obs-prefix-ready").is_file())
            lines = log_file.read_text(encoding="utf-8").splitlines()
            self.assertIn("wineserver -w", lines)
            self.assertTrue(any(line.startswith("wine wineboot -u") for line in lines))
            self.assertNotIn("wine --init-only", lines)

            # With OBS_WINE_PERSISTENT=1 on a fresh prefix, wineserver -w is NOT called (would deadlock -p).
            log_file.write_text("", encoding="utf-8")
            env_persist = {**env, "WINEPREFIX": str(tmp_path / "prefix2"), "OBS_WINE_PERSISTENT": "1"}
            subprocess.run([str(runner), "fake_test.exe", "--quiet"], env=env_persist, check=True)
            lines = log_file.read_text(encoding="utf-8").splitlines()
            self.assertNotIn("wineserver -w", lines)
            self.assertIn("wine fake_test.exe --quiet", lines)

    def test_persistent_wineserver_starts_and_stops_cleanly_on_success(self):
        calls: list[tuple] = []

        def fake_run(cmd, **kwargs):
            calls.append((cmd, kwargs.get("env", {}).get("OBS_WINE_PERSISTENT"),
                          "DISPLAY" in kwargs.get("env", {}), "WAYLAND_DISPLAY" in kwargs.get("env", {})))
            return subprocess.CompletedProcess(cmd, 0)

        prefix = Path("/tmp/test-wine-prefix")
        runner = ROOT / "ci" / "wine-runner.sh"
        with mock.patch.object(windows_wine_tests, "find_wineserver", return_value="/usr/bin/wineserver"), \
             mock.patch.object(windows_wine_tests.subprocess, "run", side_effect=fake_run), \
             mock.patch.dict(os.environ, {"DISPLAY": ":0", "WAYLAND_DISPLAY": "wayland-0"}, clear=False):
            with windows_wine_tests.persistent_wineserver(prefix, runner) as w_env:
                self.assertEqual(w_env["WINEPREFIX"], str(prefix))
                self.assertEqual(w_env["OBS_WINE_PERSISTENT"], "1")
                self.assertNotIn("DISPLAY", w_env)
                self.assertNotIn("WAYLAND_DISPLAY", w_env)

        cmds = [c[0] for c in calls]
        self.assertEqual(cmds[0], [str(runner), "--init-only"])
        self.assertEqual(cmds[1], ["/usr/bin/wineserver", "-p"])
        self.assertEqual(cmds[-1], ["/usr/bin/wineserver", "-k"])
        for _, _, has_display, has_wayland in calls:
            self.assertFalse(has_display)
            self.assertFalse(has_wayland)

    def test_persistent_wineserver_cleans_up_on_failure(self):
        cmds: list[list[str]] = []

        def fake_run(cmd, **_kwargs):
            cmds.append(cmd)
            return subprocess.CompletedProcess(cmd, 0)

        with mock.patch.object(windows_wine_tests, "find_wineserver", return_value="/usr/bin/wineserver"), \
             mock.patch.object(windows_wine_tests.subprocess, "run", side_effect=fake_run):
            with self.assertRaises(RuntimeError):
                with windows_wine_tests.persistent_wineserver(Path("/tmp/p"), ROOT / "ci" / "wine-runner.sh"):
                    raise RuntimeError("boom")
        self.assertIn(["/usr/bin/wineserver", "-p"], cmds)
        self.assertEqual(cmds[-1], ["/usr/bin/wineserver", "-k"])


class ConcurrentExecutionAndSummaryTest(unittest.TestCase):
    def test_ordering_and_thread_budget_stay_within_vcpus(self):
        root = Path("/workspace")
        binaries = windows_wine_tests.collect_test_binaries(
            _sample_metadata(root), _sample_events(_sample_metadata(root), root)
        )
        ordered = windows_wine_tests.ordered_binaries(binaries)
        self.assertEqual(ordered[0].target_name, "obs-tests-core")
        self.assertEqual(ordered[1].target_name, "obs-tests-app")
        for cpus in (1, 2, 4, 8, 16):
            workers = windows_wine_tests.max_workers(cpus=cpus, binary_count=len(ordered))
            self.assertLessEqual(workers, 2)
            self.assertLessEqual(workers, cpus)
            threads = windows_wine_tests.threads_per_binary(cpus=cpus, workers=workers)
            self.assertGreaterEqual(threads, 1)
            self.assertLessEqual(threads * workers, cpus)

    def test_overlaps_obs_tests_core_with_smaller_binaries(self):
        root = Path("/workspace")
        meta = _sample_metadata(root)
        binaries = windows_wine_tests.collect_test_binaries(meta, _sample_events(meta, root))
        barrier = threading.Barrier(2, timeout=5)
        overlap_proved = False

        def fake_run(cmd, **_kwargs):
            nonlocal overlap_proved
            exe = Path(cmd[1]).name
            if exe.startswith(("obs-tests-core", "obs-tests-app")):
                barrier.wait()
                overlap_proved = True
            out = "running 10 tests\n..........\ntest result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.10s\n"
            return subprocess.CompletedProcess(cmd, 0, stdout=out)

        with mock.patch.object(windows_wine_tests.local_gate, "cpu_limit", return_value=4), \
             mock.patch.object(windows_wine_tests.subprocess, "run", side_effect=fake_run):
            results = windows_wine_tests.run_test_binaries(
                binaries, ROOT / "ci" / "wine-runner.sh", {"WINEPREFIX": "/tmp/p"}, verbose=False
            )
        self.assertTrue(overlap_proved, "obs-tests-core and obs-tests-app must execute concurrently")
        self.assertEqual(len(results), 7)
        self.assertTrue(all(r.returncode == 0 for r in results))

    def test_no_fail_fast_runs_all_binaries_and_preserves_failure_diagnostics(self):
        root = Path("/workspace")
        meta = _sample_metadata(root)
        binaries = windows_wine_tests.collect_test_binaries(meta, _sample_events(meta, root))
        executed: list[str] = []
        lock = threading.Lock()

        def fake_run(cmd, **_kwargs):
            exe = Path(cmd[1]).name
            with lock:
                executed.append(exe)
            if exe.startswith("obs-tests-app"):
                out = (
                    "running 2 tests\n.F\nfailures:\n---- broken_case stdout ----\n"
                    "assertion failed: expected 42\n"
                    "test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.20s\n"
                )
                return subprocess.CompletedProcess(cmd, 101, stdout=out)
            out = "running 3 tests\n...\ntest result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.05s\n"
            return subprocess.CompletedProcess(cmd, 0, stdout=out)

        with mock.patch.object(windows_wine_tests.local_gate, "cpu_limit", return_value=4), \
             mock.patch.object(windows_wine_tests.subprocess, "run", side_effect=fake_run):
            results = windows_wine_tests.run_test_binaries(
                binaries, ROOT / "ci" / "wine-runner.sh", {"WINEPREFIX": "/tmp/p"}, verbose=False
            )
        self.assertEqual(len(executed), 7, "--no-fail-fast must execute all 7 binaries")
        failed = [r for r in results if r.returncode != 0]
        self.assertEqual(len(failed), 1)
        self.assertEqual(failed[0].returncode, 101)
        self.assertEqual(failed[0].failed, 1)
        self.assertIn("assertion failed: expected 42", failed[0].output)

    def test_summary_table_written_to_stdout_and_github_step_summary(self):
        results = [
            windows_wine_tests.BinaryResult("obs-tests-core", 0, 11284, 0, 5, 38, 120.5, ""),
            windows_wine_tests.BinaryResult("doctests", 0, 42, 0, 1, 0, 4.2, ""),
        ]
        with tempfile.TemporaryDirectory() as tmp:
            summary_file = Path(tmp) / "step_summary.md"
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf), \
                 mock.patch.dict(os.environ, {"GITHUB_STEP_SUMMARY": str(summary_file)}, clear=False):
                windows_wine_tests.emit_summary(results, total_elapsed=124.7)
            stdout_text = buf.getvalue()
            file_text = summary_file.read_text(encoding="utf-8")
        for text in (stdout_text, file_text):
            self.assertIn("obs-tests-core", text)
            self.assertIn("11284", text)
            self.assertIn("doctests", text)
            self.assertIn("120.5s", text)
            self.assertIn("Total", text)

    def test_main_wires_reld_persistent_wine_binaries_doctests_and_cleanup(self):
        root = Path("/workspace")
        meta = _sample_metadata(root)
        events = _sample_events(meta, root)
        events_stdout = "\n".join(json.dumps(e) for e in events) + "\n"
        seen_cmds: list[tuple[list[str], dict[str, str]]] = []

        def fake_run(cmd, **kwargs):
            env = dict(kwargs.get("env") or {})
            seen_cmds.append((list(cmd), env))
            if cmd[:3] == ["soldr", "cargo", "metadata"]:
                return subprocess.CompletedProcess(cmd, 0, stdout=json.dumps(meta))
            if cmd[:3] == ["soldr", "cargo", "test"] and "--no-run" in cmd:
                return subprocess.CompletedProcess(cmd, 0, stdout=events_stdout)
            if cmd[:3] == ["soldr", "cargo", "test"] and "--doc" in cmd:
                out = "running 2 tests\n..\ntest result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.50s\n"
                return subprocess.CompletedProcess(cmd, 0, stdout=out)
            if Path(cmd[0]).name == "wine-runner.sh" and len(cmd) > 1 and cmd[1].endswith(".exe"):
                out = "running 5 tests\n.....\ntest result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.10s\n"
                return subprocess.CompletedProcess(cmd, 0, stdout=out)
            return subprocess.CompletedProcess(cmd, 0, stdout="")

        with mock.patch.object(windows_wine_tests.local_gate, "add_target") as add_target, \
             mock.patch.object(windows_wine_tests.local_gate, "cpu_limit", return_value=4), \
             mock.patch.object(windows_wine_tests.host_platform, "is_linux", return_value=True), \
             mock.patch.object(windows_wine_tests, "find_wineserver", return_value="/usr/bin/wineserver"), \
             mock.patch.object(windows_wine_tests.subprocess, "run", side_effect=fake_run), \
             mock.patch.dict(os.environ, {"SOLDR_LINKER": "fast"}, clear=False):
            os.environ.pop("OBS_LINKER", None)
            os.environ.pop("OBS_WINE_VERBOSE", None)
            os.environ.pop("GITHUB_STEP_SUMMARY", None)
            rc = windows_wine_tests.main()

        self.assertEqual(rc, 0)
        add_target.assert_called_once_with(windows_wine_tests.TARGET)
        meta_cmd = [env for cmd, env in seen_cmds if cmd[:3] == ["soldr", "cargo", "metadata"]]
        build_cmd = [env for cmd, env in seen_cmds if cmd[:3] == ["soldr", "cargo", "test"] and "--no-run" in cmd]
        doc_cmd = [(cmd, env) for cmd, env in seen_cmds if cmd[:3] == ["soldr", "cargo", "test"] and "--doc" in cmd]
        self.assertEqual(meta_cmd[0]["SOLDR_PORCELAIN"], "0")
        self.assertEqual(build_cmd[0]["SOLDR_LINKER"], "reld")
        self.assertEqual(build_cmd[0]["SOLDR_PORCELAIN"], "0")
        self.assertEqual(build_cmd[0]["SOLDR_VERDICTS"], "off")
        self.assertEqual(doc_cmd[0][1]["SOLDR_LINKER"], "reld")
        self.assertIn("--quiet", doc_cmd[0][0])
        self.assertEqual(doc_cmd[0][1]["OBS_WINE_PERSISTENT"], "1")
        wineserver_cmds = [cmd for cmd, _ in seen_cmds if cmd[0] == "/usr/bin/wineserver"]
        self.assertEqual(wineserver_cmds, [["/usr/bin/wineserver", "-p"], ["/usr/bin/wineserver", "-k"]])


if __name__ == "__main__":
    unittest.main()
