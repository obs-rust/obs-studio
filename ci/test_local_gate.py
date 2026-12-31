#!/usr/bin/env -S uv run --script
"""Unit tests for ci/local_gate.py.

    uv run python -m unittest ci/test_local_gate.py
"""

from __future__ import annotations

import importlib.util
import contextlib
import io
import os
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

_SPEC = importlib.util.spec_from_file_location("local_gate", Path(__file__).with_name("local_gate.py"))
local_gate = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(local_gate)


class SoldrCacheTest(unittest.TestCase):
    """soldr 0.9.65+ includes the zccache#1935 freshness fix (forge-ci/soldr#4046),
    so the local gate keeps soldr's managed zccache rustc wrapper enabled by
    default (#3437) while allowing explicit opt-out via OBS_GATE_ZCCACHE=0."""

    def cargo_calls(self, lane, env=None):
        calls = []

        def fake_run(cmd, **kw):
            calls.append((cmd, kw.get("env")))
            return subprocess.CompletedProcess(cmd, 0)

        with (
            mock.patch.dict(os.environ, env or {}, clear=False),
            mock.patch.object(local_gate.subprocess, "run", side_effect=fake_run),
            mock.patch.object(local_gate, "run", side_effect=fake_run),
            mock.patch.object(local_gate, "tracked_files", return_value=[]),
            mock.patch.object(local_gate, "managed_nextest_env", return_value=None),
            mock.patch.object(local_gate, "clang_format"),
            mock.patch.object(local_gate, "gersemi"),
            mock.patch.object(local_gate, "ruff_ratchet"),
            mock.patch.object(local_gate, "self_test", create=True),
            mock.patch.object(local_gate, "check_test_binary_inventory") as inventory,
            mock.patch.object(local_gate, "toolchain_gcc_ld", return_value="/sysroot/gcc-ld"),
        ):
            # The caller's own setting must not leak into the check.
            if "SOLDR_RUSTC_WRAPPER" not in (env or {}):
                os.environ.pop("SOLDR_RUSTC_WRAPPER", None)
            if "OBS_GATE_ZCCACHE" not in (env or {}):
                os.environ.pop("OBS_GATE_ZCCACHE", None)
            lane(False)
            if lane is local_gate.lane_lint:
                inventory.assert_called_once_with()
        return [(cmd, e) for cmd, e in calls if cmd[:2] == ["soldr", "cargo"]]

    def test_lanes_use_soldr_rustc_wrapper_by_default(self):
        for lane in (local_gate.lane_lint, local_gate.lane_rust_test):
            calls = self.cargo_calls(lane)
            self.assertTrue(calls, f"{lane.__name__} runs no soldr cargo command")
            for cmd, env in calls:
                with self.subTest(lane=lane.__name__, cmd=" ".join(cmd)):
                    self.assertIsNotNone(env, "cargo runs with the caller's environment")
                    self.assertNotEqual(env.get("SOLDR_RUSTC_WRAPPER"), "none")

    def test_opt_out_disables_rustc_wrapper(self):
        # OBS_GATE_ZCCACHE=0 restores the uncached bypass as an opt-out.
        for cmd, env in self.cargo_calls(local_gate.lane_rust_test, {"OBS_GATE_ZCCACHE": "0"}):
            self.assertEqual((env or {}).get("SOLDR_RUSTC_WRAPPER"), "none", " ".join(cmd))

    def test_soldr_env_preserves_codegen_backend_and_never_forces_llvm(self):
        # Local runs leave SOLDR_CODEGEN_BACKEND unset so soldr defaults to auto;
        # explicit caller overrides (forge or llvm) are preserved verbatim (#6884).
        with mock.patch.dict(os.environ, {}, clear=True):
            env = local_gate.soldr_env()
            self.assertNotIn("SOLDR_CODEGEN_BACKEND", env)
        for value in ("forge", "llvm", "auto"):
            with self.subTest(value=value), mock.patch.dict(os.environ, {"SOLDR_CODEGEN_BACKEND": value}, clear=True):
                self.assertEqual(local_gate.soldr_env().get("SOLDR_CODEGEN_BACKEND"), value)

    def test_cross_target_steps_do_not_fail_fast_under_inherited_forge(self):
        # When rust-tests-linux sets job-level SOLDR_CODEGEN_BACKEND=forge,
        # windows_gnu_no_run (--target x86_64-pc-windows-gnu) must not inherit
        # fail-fast forge (#6884).
        calls = []

        def fake_run(cmd, **kw):
            calls.append((cmd, kw.get("env")))
            return subprocess.CompletedProcess(cmd, 0)

        with (
            mock.patch.dict(os.environ, {"SOLDR_CODEGEN_BACKEND": "forge"}, clear=True),
            mock.patch.object(local_gate, "run", side_effect=fake_run),
            mock.patch.object(local_gate, "toolchain_gcc_ld", return_value="/sysroot/gcc-ld"),
        ):
            local_gate.windows_gnu_no_run(["--workspace"])
        cargo_calls = [(cmd, env) for cmd, env in calls if cmd[:2] == ["soldr", "cargo"]]
        self.assertEqual(len(cargo_calls), 1)
        self.assertEqual(cargo_calls[0][1].get("SOLDR_CODEGEN_BACKEND"), "auto")

    def test_soldr_env_leaves_soldr_jobs_to_soldr(self):
        # soldr 0.9.65+ throttles compile concurrency automatically from cgroup
        # and host memory headroom/pressure (forge-ci/soldr#4520, #4526), so the
        # gate does not inject SOLDR_JOBS (closes #6033).
        with mock.patch.dict(os.environ, {}, clear=False):
            os.environ.pop("SOLDR_JOBS", None)
            self.assertNotIn("SOLDR_JOBS", local_gate.soldr_env())
        with mock.patch.dict(os.environ, {"SOLDR_JOBS": "3"}, clear=False):
            self.assertEqual(local_gate.soldr_env().get("SOLDR_JOBS"), "3")

    def host_test_links(self, linux, env=None):
        """The `SOLDR_LINKER` each native `soldr cargo test` link step gets."""
        base = {"OBS_LINKER": "", "SOLDR_LINKER": ""}
        with mock.patch.object(local_gate.host_platform, "is_linux", return_value=linux):
            calls = self.cargo_calls(local_gate.lane_rust_test, {**base, **(env or {})})
        return {
            " ".join(cmd): e.get("SOLDR_LINKER", "")
            for cmd, e in calls
            if cmd[2] == "test" and "--no-run" not in cmd and "--doc" not in cmd
        }

    def test_linux_test_binaries_link_with_reld(self):
        # reld links the 189 MB obs-tests-core binary in 0.9 s against lld's
        # 2.6 s (#5843). soldr fetches its pinned reld on first use.
        links = self.host_test_links(linux=True)
        self.assertTrue(links)
        for cmd, linker in links.items():
            self.assertEqual(linker, "reld", cmd)

    def test_reld_is_linux_only_and_can_be_declined(self):
        # native_linker_env() enables reld for native Linux host tests only;
        # macOS Mach-O is a bridge to ld64.lld, and Windows cross-links do not
        # opt in even though soldr 0.9.65 installs libllvm_ld.so on glibc >= 2.39
        # hosts (forge-ci/soldr#4281, forge-ci/reld#255).
        # OBS_LINKER=default exports SOLDR_LINKER=default so callers can still
        # decline [workspace.metadata.soldr] linker = "reld" (#6885).
        self.assertEqual(set(self.host_test_links(linux=False).values()), {""})
        self.assertEqual(set(self.host_test_links(linux=True, env={"OBS_LINKER": "default"}).values()), {"default"})
        self.assertEqual(set(self.host_test_links(linux=True, env={"SOLDR_LINKER": "mold"}).values()), {"mold"})

    def test_linux_thp_enabled_only_on_high_ram_linux_hosts(self):
        """RAM-gated Linux jemalloc THP speeds up rustc (~5%) on >=32 GiB hosts
        without raising OOM risk on small runners (forge-ci/soldr#4780, #6885)."""
        gib = 1024 ** 3
        expected = "thp:always,metadata_thp:always"
        with (
            mock.patch.object(local_gate.host_platform, "is_linux", return_value=True),
            mock.patch.object(local_gate, "linux_memory_limit_bytes", return_value=64 * gib),
            mock.patch.object(local_gate, "linux_thp_available", return_value=True),
            mock.patch.dict(os.environ, {}, clear=True),
        ):
            env = local_gate.soldr_env()
            self.assertEqual(env.get("MALLOC_CONF"), expected)
            self.assertEqual(env.get("_RJEM_MALLOC_CONF"), expected)

        # Low-RAM host (< 32 GiB): never inject THP.
        with (
            mock.patch.object(local_gate.host_platform, "is_linux", return_value=True),
            mock.patch.object(local_gate, "linux_memory_limit_bytes", return_value=16 * gib),
            mock.patch.object(local_gate, "linux_thp_available", return_value=True),
            mock.patch.dict(os.environ, {}, clear=True),
        ):
            env = local_gate.soldr_env()
            self.assertNotIn("MALLOC_CONF", env)
            self.assertNotIn("_RJEM_MALLOC_CONF", env)

        # Kernel THP disabled ([never]) or OBS_THP=0 or non-Linux: omit.
        for is_linux, thp_avail, caller in (
            (False, True, {}),
            (True, False, {}),
            (True, True, {"OBS_THP": "0"}),
        ):
            with (
                self.subTest(is_linux=is_linux, thp_avail=thp_avail, caller=caller),
                mock.patch.object(local_gate.host_platform, "is_linux", return_value=is_linux),
                mock.patch.object(local_gate, "linux_memory_limit_bytes", return_value=64 * gib),
                mock.patch.object(local_gate, "linux_thp_available", return_value=thp_avail),
                mock.patch.dict(os.environ, caller, clear=True),
            ):
                env = local_gate.soldr_env()
                self.assertNotIn("MALLOC_CONF", env)
                self.assertNotIn("_RJEM_MALLOC_CONF", env)

        # Caller-specified MALLOC_CONF / _RJEM_MALLOC_CONF always wins.
        with (
            mock.patch.object(local_gate.host_platform, "is_linux", return_value=True),
            mock.patch.object(local_gate, "linux_memory_limit_bytes", return_value=64 * gib),
            mock.patch.object(local_gate, "linux_thp_available", return_value=True),
            mock.patch.dict(os.environ, {"MALLOC_CONF": "custom"}, clear=True),
        ):
            env = local_gate.soldr_env()
            self.assertEqual(env.get("MALLOC_CONF"), "custom")
            self.assertEqual(env.get("_RJEM_MALLOC_CONF"), expected)


class SelfTestTest(unittest.TestCase):
    """Every ci/test_*.py runs, one process per file, in parallel (#949)."""

    def fake_run(self, failing=()):
        calls = []

        def fake(cmd, **kw):
            calls.append(cmd)
            name = cmd[cmd.index("-p") + 1]
            code = 1 if name in failing else 0
            return subprocess.CompletedProcess(cmd, code, f"output of {name}\n", "")

        return calls, fake

    def test_runs_every_ci_test_module_in_its_own_process(self):
        # Every ci/test_*.py, not just this file, so new checks (tier 2
        # volume, toolchain pin, registration fragments) run in the gate.
        calls, fake = self.fake_run()
        with mock.patch.object(local_gate.subprocess, "run", side_effect=fake):
            local_gate.self_test()
        names = sorted(cmd[cmd.index("-p") + 1] for cmd in calls)
        expected = sorted(p.name for p in (local_gate.ROOT / "ci").glob("test_*.py"))
        self.assertEqual(names, expected)
        self.assertGreater(len(names), 1)
        self.assertTrue(all("discover" in cmd for cmd in calls))

    def mac_self_test(self, **kwargs):
        seen = {}

        def fake(cmd, **kw):
            seen[cmd[cmd.index("-p") + 1]] = kw.get("env") or {}
            return subprocess.CompletedProcess(cmd, 0, "", "")

        output = io.StringIO()
        with (
            mock.patch.object(local_gate.host_platform, "is_macos", return_value=True),
            mock.patch.object(local_gate.subprocess, "run", side_effect=fake),
            contextlib.redirect_stdout(output),
        ):
            local_gate.self_test(**kwargs)
        return seen, output.getvalue()

    def test_macos_lint_skips_the_linux_only_modules(self):
        # They need bash 4, GNU tools or /proc, and stopped ./lint before
        # rustfmt and clippy on every Mac (#7289).
        seen, output = self.mac_self_test(evidence=False)
        every = {p.name for p in (local_gate.ROOT / "ci").glob("test_*.py")}
        self.assertLessEqual(local_gate.LINUX_ONLY_SELF_TESTS, every, "a listed file does not exist")
        self.assertEqual(set(seen), every - local_gate.LINUX_ONLY_SELF_TESTS)
        self.assertIn(f"{len(local_gate.LINUX_ONLY_SELF_TESTS)} Linux-only", output)

    def test_macos_evidence_runs_every_module(self):
        # ci/client_checks.py attests `--only self-test`: a Mac that skipped
        # files must not report a full pass (#7289).
        seen, output = self.mac_self_test()
        self.assertEqual(set(seen), {p.name for p in (local_gate.ROOT / "ci").glob("test_*.py")})
        self.assertNotIn("Linux-only", output)

    def test_only_self_test_is_evidence_and_the_lint_lane_is_not(self):
        with mock.patch.object(local_gate, "self_test") as self_test:
            local_gate.CHECKS["self-test"]([], False)
        self_test.assert_called_once_with()

        steps = (
            "tracked_files", "untracked_files", "changed_since_master", "format_scope",
            "clang_format", "gersemi", "ruff_ratchet",
            "check_test_binary_inventory", "check_feature_sets", "platform_ifdef_ratchet",
            "live_c_ratchet", "retired_c_tests", "perf_guard_lint", "knowledge_lint",
            "cpp_lint", "rust_workspace_fmt", "native_registration_fmt",
        )
        with contextlib.ExitStack() as stack, contextlib.redirect_stdout(io.StringIO()):
            for step in steps:
                stack.enter_context(mock.patch.object(local_gate, step, return_value=[]))
            self_test = stack.enter_context(mock.patch.object(local_gate, "self_test", side_effect=KeyboardInterrupt))
            with self.assertRaises(KeyboardInterrupt):
                local_gate.lane_lint(False)
        self_test.assert_called_once_with(evidence=False)

    def test_linux_lint_runs_every_module(self):
        calls, fake = self.fake_run()
        with (
            mock.patch.object(local_gate.host_platform, "is_macos", return_value=False),
            mock.patch.object(local_gate.subprocess, "run", side_effect=fake),
            contextlib.redirect_stdout(io.StringIO()),
        ):
            local_gate.self_test(evidence=False)
        self.assertEqual(len(calls), len(list((local_gate.ROOT / "ci").glob("test_*.py"))))

    def test_macos_modules_get_a_temporary_folder_without_a_symlink(self):
        # /var is a link to /private/var there; tests compare resolved paths (#7289).
        with tempfile.TemporaryDirectory() as folder:
            real = Path(folder).resolve() / "real"
            real.mkdir()
            link = real.parent / "link"
            link.symlink_to(real)
            with mock.patch.object(tempfile, "gettempdir", return_value=str(link)):
                seen, _ = self.mac_self_test()
        self.assertEqual({env.get("TMPDIR") for env in seen.values()}, {str(real)})

    def test_a_failing_module_fails_the_step_and_prints_its_output(self):
        calls, fake = self.fake_run(failing={"test_local_gate.py"})
        printed = []
        with (
            mock.patch.object(local_gate.subprocess, "run", side_effect=fake),
            mock.patch("builtins.print", side_effect=lambda *a, **k: printed.append(" ".join(map(str, a)))),
            self.assertRaises(subprocess.CalledProcessError),
        ):
            local_gate.self_test()
        self.assertTrue(any("output of test_local_gate.py" in line for line in printed), printed)

    def test_workers_follow_usable_cpus_capped(self):
        # 164 s of serial self-tests made ./lint slow (#949); scale with cgroup
        # cpu_limit() up to SELF_TEST_MAX_WORKERS (32) and honour
        # OBS_GATE_SELF_TEST_WORKERS override (#8230).
        self.assertEqual(local_gate.SELF_TEST_MAX_WORKERS, 32)
        clean_env = {k: v for k, v in os.environ.items() if k != "OBS_GATE_SELF_TEST_WORKERS"}
        with tempfile.TemporaryDirectory() as directory:
            quota = Path(directory) / "cpu.max"
            quota.write_text("max 100000\n", encoding="utf-8")
            with (
                mock.patch.dict(os.environ, clean_env, clear=True),
                mock.patch.object(local_gate, "CGROUP_CPU_MAX", quota),
            ):
                for usable, want in ((None, 1), (1, 1), (4, 4), (16, 16), (32, 32), (64, 32)):
                    with (
                        self.subTest(usable=usable),
                        mock.patch.object(local_gate.os, "process_cpu_count", create=True, return_value=usable),
                    ):
                        self.assertEqual(local_gate.self_test_workers(), want, usable)

                # Cgroup quota clamps host process_cpu_count.
                for text, want in (("400000 100000\n", 4), ("1600000 100000\n", 16)):
                    quota.write_text(text, encoding="utf-8")
                    with (
                        self.subTest(cgroup=text.strip()),
                        mock.patch.object(local_gate.os, "process_cpu_count", create=True, return_value=64),
                    ):
                        self.assertEqual(local_gate.self_test_workers(), want)

            # OBS_GATE_SELF_TEST_WORKERS explicitly overrides cpu_limit().
            for raw, want in (("6", 6), ("48", 48)):
                with (
                    self.subTest(override=raw),
                    mock.patch.dict(os.environ, {**clean_env, "OBS_GATE_SELF_TEST_WORKERS": raw}, clear=True),
                ):
                    self.assertEqual(local_gate.self_test_workers(), want)
            for bad in ("0", "-2", "not-a-number"):
                with (
                    self.subTest(bad_override=bad),
                    mock.patch.dict(os.environ, {**clean_env, "OBS_GATE_SELF_TEST_WORKERS": bad}, clear=True),
                    self.assertRaises(SystemExit),
                ):
                    local_gate.self_test_workers()

    def test_compact_ci_output_suppresses_ok_lines_and_writes_summary(self):
        # Under GITHUB_ACTIONS=true, suppress per-file ok lines and emit a pass
        # summary + Top-10 slowest breakdown + $GITHUB_STEP_SUMMARY table (#8230).
        files = [Path(f"test_mod_{i:02d}.py") for i in range(12)]
        durations = {f"test_mod_{i:02d}.py": float(i + 1) for i in range(12)}
        clock = [0.0]

        def fake_monotonic():
            return clock[0]

        def fake_run(cmd, **kw):
            name = cmd[cmd.index("-p") + 1]
            clock[0] += durations[name]
            return subprocess.CompletedProcess(cmd, 0, "", "")

        output = io.StringIO()
        with tempfile.TemporaryDirectory() as directory:
            summary_file = Path(directory) / "step_summary.md"
            env = {
                k: v
                for k, v in os.environ.items()
                if k not in ("OBS_GATE_SKIP_SELF_TEST", "OBS_GATE_VERBOSE_SELF_TEST")
            }
            env["GITHUB_ACTIONS"] = "true"
            env["GITHUB_STEP_SUMMARY"] = str(summary_file)
            with (
                mock.patch.dict(os.environ, env, clear=True),
                mock.patch.object(Path, "glob", return_value=files),
                mock.patch.object(local_gate, "self_test_workers", return_value=1),
                mock.patch.object(local_gate.time, "monotonic", side_effect=fake_monotonic),
                mock.patch.object(local_gate.subprocess, "run", side_effect=fake_run),
                contextlib.redirect_stdout(output),
            ):
                local_gate.self_test()
            summary_md = summary_file.read_text(encoding="utf-8")

        text = output.getvalue()
        self.assertNotIn("  ok  ", text)
        self.assertIn("+ unittest: 12/12 passed in ", text)
        self.assertIn("(1 workers)", text)
        self.assertIn("test_mod_11.py", text)
        self.assertIn("test_mod_02.py", text)
        self.assertNotIn("test_mod_00.py", text)
        self.assertNotIn("test_mod_01.py", text)
        self.assertIn("| Module | Duration | Status |", summary_md)
        self.assertIn("`test_mod_11.py`", summary_md)
        self.assertNotIn("`test_mod_00.py`", summary_md)

    def test_compact_ci_output_preserves_fail_lines_for_push_regex(self):
        # Failing runs in CI still print `  FAIL <secs>s <name>` matching
        # ./push's _FAILED_SELF_TEST regex plus full captured failure output (#8230).
        import re

        push_regex = re.compile(r"^\s*FAIL\s+[0-9.]+s\s+(\S+)\s*$")
        files = [Path("test_pass_a.py"), Path("test_fail_b.py"), Path("test_pass_c.py")]

        def fake_run(cmd, **kw):
            name = cmd[cmd.index("-p") + 1]
            code = 1 if name == "test_fail_b.py" else 0
            return subprocess.CompletedProcess(cmd, code, f"captured output of {name}\n", "")

        output = io.StringIO()
        env = {
            k: v
            for k, v in os.environ.items()
            if k not in ("OBS_GATE_SKIP_SELF_TEST", "OBS_GATE_VERBOSE_SELF_TEST", "GITHUB_STEP_SUMMARY")
        }
        env["GITHUB_ACTIONS"] = "true"
        with (
            mock.patch.dict(os.environ, env, clear=True),
            mock.patch.object(Path, "glob", return_value=files),
            mock.patch.object(local_gate, "self_test_workers", return_value=1),
            mock.patch.object(local_gate.subprocess, "run", side_effect=fake_run),
            contextlib.redirect_stdout(output),
            self.assertRaises(subprocess.CalledProcessError),
        ):
            local_gate.self_test()

        text = output.getvalue()
        self.assertNotIn("  ok  ", text)
        matched = [m.group(1) for line in text.splitlines() if (m := push_regex.match(line))]
        self.assertEqual(matched, ["test_fail_b.py"], text)
        self.assertIn("captured output of test_fail_b.py", text)

    def test_verbose_opt_out_and_local_default_print_ok_lines_while_quiet_compacts(self):
        files = [Path("test_alpha.py"), Path("test_beta.py")]

        def fake_run(cmd, **kw):
            return subprocess.CompletedProcess(cmd, 0, "", "")

        base_env = {
            k: v
            for k, v in os.environ.items()
            if k not in (
                "OBS_GATE_SKIP_SELF_TEST",
                "OBS_GATE_VERBOSE_SELF_TEST",
                "GITHUB_ACTIONS",
                "GITHUB_STEP_SUMMARY",
            )
        }
        cases = (
            ("ci-verbose-opt-out", {**base_env, "GITHUB_ACTIONS": "true", "OBS_GATE_VERBOSE_SELF_TEST": "1"}, False, True),
            ("local-default", base_env, False, True),
            ("local-quiet", base_env, True, False),
        )
        for label, env, quiet, expect_ok in cases:
            with self.subTest(case=label):
                output = io.StringIO()
                with (
                    mock.patch.dict(os.environ, env, clear=True),
                    mock.patch.object(Path, "glob", return_value=files),
                    mock.patch.object(local_gate, "self_test_workers", return_value=1),
                    mock.patch.object(local_gate.subprocess, "run", side_effect=fake_run),
                    contextlib.redirect_stdout(output),
                ):
                    if quiet:
                        local_gate.self_test(quiet=True)
                    else:
                        local_gate.self_test()
                text = output.getvalue()
                if expect_ok:
                    self.assertIn("  ok  ", text)
                else:
                    self.assertNotIn("  ok  ", text)
                    self.assertIn("+ unittest: 2/2 passed in ", text)

    def test_timeout_output_is_readable_and_other_failures_are_aggregated(self):
        for stdout, stderr, expected in (
            (b"stdout\xff\n", None, "stdout\ufffd"),
            (None, b"stderr\xff\n", "stderr\ufffd"),
            (b"stdout\xff\n", b"stderr\xff\n", "stdout\ufffd\nstderr\ufffd"),
            (None, None, "timed out"),
            ("text stdout\n", None, "text stdout"),
            (None, "text stderr\n", "text stderr"),
            ("text stdout\n", "text stderr\n", "text stdout\ntext stderr"),
            (b"bytes stdout\n", "text stderr\n", "bytes stdout\ntext stderr"),
            ("text stdout\n", b"bytes stderr\n", "text stdout\nbytes stderr"),
        ):
            with self.subTest(stdout=stdout, stderr=stderr):
                output = io.StringIO()
                calls = []

                def invoke(cmd, **kwargs):
                    name = cmd[cmd.index("-p") + 1]
                    calls.append(name)
                    if name == "test_timeout.py":
                        raise subprocess.TimeoutExpired(cmd, 600, output=stdout, stderr=stderr)
                    return subprocess.CompletedProcess(cmd, 1, "other failure\n", "diagnostic\n")

                files = [Path("test_timeout.py"), Path("test_other.py")]
                with (
                    mock.patch.object(Path, "glob", return_value=files),
                    mock.patch.object(local_gate.subprocess, "run", side_effect=invoke),
                    contextlib.redirect_stdout(output),
                    self.assertRaises(subprocess.CalledProcessError) as failure,
                ):
                    local_gate.self_test()
                self.assertCountEqual(calls, [p.name for p in files])
                self.assertCountEqual(failure.exception.cmd[1:], calls)
                self.assertIn(expected, output.getvalue())
                self.assertIn("timed out after 600 s", output.getvalue())
                self.assertIn("other failure\ndiagnostic", output.getvalue())

    def test_launch_error_does_not_hide_other_failures(self):
        output = io.StringIO()

        def invoke(cmd, **kwargs):
            if cmd[-1] == "test_launch.py":
                raise OSError("process launch failed")
            return subprocess.CompletedProcess(cmd, 1, b"other failure\xff\n", None)

        with (
            mock.patch.object(Path, "glob", return_value=[Path("test_launch.py"), Path("test_other.py")]),
            mock.patch.object(local_gate.subprocess, "run", side_effect=invoke),
            contextlib.redirect_stdout(output),
            self.assertRaises(subprocess.CalledProcessError) as failure,
        ):
            local_gate.self_test()
        self.assertCountEqual(failure.exception.cmd[1:], ["test_launch.py", "test_other.py"])
        self.assertIn("process launch failed", output.getvalue())
        self.assertIn("other failure\ufffd", output.getvalue())

    def test_only_git_heavy_verifier_has_a_longer_deadline(self):
        calls = {}
        output = io.StringIO()

        def invoke(cmd, **kwargs):
            calls[cmd[-1]] = kwargs["timeout"]
            raise subprocess.TimeoutExpired(cmd, kwargs["timeout"])

        with (
            mock.patch.object(Path, "glob", return_value=[Path("test_pr_attestation.py"), Path("test_other.py")]),
            mock.patch.object(local_gate.subprocess, "run", side_effect=invoke),
            contextlib.redirect_stdout(output),
            self.assertRaises(subprocess.CalledProcessError),
        ):
            local_gate.self_test()
        self.assertEqual(calls, {"test_pr_attestation.py": 1800, "test_other.py": 600})
        self.assertIn("timed out after 1800 s", output.getvalue())
        self.assertIn("timed out after 600 s", output.getvalue())

    def test_slow_modules_are_scheduled_first(self):
        submitted = []

        def fake_run(cmd, **kw):
            name = cmd[cmd.index("-p") + 1]
            submitted.append(name)
            return subprocess.CompletedProcess(cmd, 0, f"ok {name}\n", "")

        files = [
            Path("test_alpha.py"),
            Path("test_beta.py"),
            Path("test_pulse_monitor_device.py"),
            Path("test_tier2_configure.py"),
        ]
        with (
            mock.patch.object(Path, "glob", return_value=files),
            mock.patch.object(local_gate, "self_test_workers", return_value=1),
            mock.patch.object(local_gate.subprocess, "run", side_effect=fake_run),
            contextlib.redirect_stdout(io.StringIO()),
        ):
            local_gate.self_test()
        self.assertEqual(
            submitted,
            ["test_tier2_configure.py", "test_pulse_monitor_device.py", "test_alpha.py", "test_beta.py"],
        )


class EnvironmentHintTest(unittest.TestCase):
    """Environment failures get a one-line hint naming the documented fix
    (obs-rust/obs-studio#694, docs/rust-port/troubleshooting.md)."""

    CASES = {
        "soldr: IO error: Permission denied (os error 13)": "ownership",
        "soldr: warning: disk space is low (6.2 GiB free). Run `soldr gc` to review": "soldr gc",
        "Could NOT find FFmpeg (missing: avcodec) (Required is at least version \"8.0\")": "./unittest",
        "Cannot connect to the Docker daemon at unix:///var/run/docker.sock": "Docker",
    }

    def test_each_error_maps_to_a_hint(self):
        for line, words in self.CASES.items():
            with self.subTest(line=line):
                hints = local_gate.hints_for(line)
                self.assertEqual(len(hints), 1, hints)
                self.assertIn(words, hints[0])
                self.assertIn("troubleshooting.md", hints[0])

    def test_ordinary_output_has_no_hint(self):
        self.assertEqual(local_gate.hints_for("test result: ok. 12 passed\nerror[E0308]: mismatched types"), [])

    def test_hints_are_not_repeated(self):
        line = "soldr: IO error: Permission denied (os error 13)"
        self.assertEqual(len(local_gate.hints_for(f"{line}\n{line}")), 1)

    def test_missing_soldr_fails_the_lane_with_a_hint(self):
        def missing(cmd, **kw):
            raise FileNotFoundError(2, "No such file or directory", "soldr")

        out = []
        with mock.patch.object(local_gate, "managed_nextest_env", side_effect=AssertionError("tool acquisition must not run without soldr")) as acquire, \
                mock.patch.object(local_gate.subprocess, "Popen", side_effect=missing), \
                mock.patch("builtins.print", side_effect=lambda *a, **k: out.append(" ".join(map(str, a)))), \
                mock.patch("sys.argv", ["local_gate.py", "--lane", "rust-test"]):
            self.assertEqual(local_gate.main(), 1)
        acquire.assert_not_called()
        text = "\n".join(out)
        self.assertIn("lane rust-test: FAILED", text)
        self.assertIn("soldr is not on PATH", text)
        self.assertIn("troubleshooting.md", text)

    def test_run_streams_output_and_reports_hints(self):
        out = []
        with mock.patch("builtins.print", side_effect=lambda *a, **k: out.append(" ".join(map(str, a)))):
            with self.assertRaises(subprocess.CalledProcessError):
                local_gate.run(["sh", "-c", "echo 'soldr: IO error: Permission denied (os error 13)'; exit 3"])
        text = "\n".join(out)
        self.assertIn("Permission denied", text)
        self.assertIn("hint:", text)


class CrossTargetsTest(unittest.TestCase):
    """PR gate lints win-x64, mac-arm64 and linux-x64 (the host); the release
    gate adds win-arm64, mac-x64 and linux-arm64 (obs-rust/obs-studio#955)."""

    def test_pr_gate_targets(self):
        self.assertEqual(local_gate.CROSS_TARGETS, ("x86_64-pc-windows-msvc", "aarch64-apple-darwin"))

    def test_ci_cross_targets_have_separate_runners_and_one_combined_proof(self):
        import re
        workflow = (local_gate.ROOT / ".github/workflows/build-project.yaml").read_text()
        def job(name):
            return re.search(rf"^  {name}:\n(.*?)(?=^  [a-z0-9-]+:|\Z)", workflow, re.M | re.S).group(1)
        cross = job("rust-cross-lint")
        self.assertIn("fail-fast: false", cross)
        self.assertIn("target: [x86_64-pc-windows-msvc, aarch64-apple-darwin]", cross)
        self.assertIn("--cross-target ${{ matrix.target }}", cross)
        self.assertNotIn("actions/upload-artifact", cross)
        proof = job("rust-cross-proof")
        self.assertIn("needs: [ci-mode, rust-cross-lint]", proof)
        self.assertIn("needs.rust-cross-lint.result == 'success'", proof)
        self.assertIn("name: ${{ needs.ci-mode.outputs.cross_name }}", proof)

    def test_cross_lane_changes_select_both_targets_and_scope_policy_pr_windows(self):
        from ci_scope import scope
        for event in ("pull_request", "merge_group"):
            for path in ("ci/local_gate.py", "ci/test_local_gate.py", "ci/ci_scope.py",
                         "local-gate.toml", ".github/workflows/build-project.yaml"):
                with self.subTest(event=event, path=path):
                    selected = scope([path], event=event)
                    self.assertTrue(selected.cross_lint)
                    self.assertEqual(selected.macos, event == "merge_group" and path == "ci/ci_scope.py")
                    self.assertEqual(selected.windows, path == "ci/ci_scope.py")
            for path in ("docs/ci-tooling.md", "rust/obs-util/src/dstr.rs"):
                self.assertEqual(scope([path], event=event).cross_lint, event == "merge_group" and path.startswith("rust/"))
        workflow = (local_gate.ROOT / ".github/workflows/build-project.yaml").read_text()
        self.assertIn("cross_lint: ${{ steps.native.outputs.cross_lint }}", workflow)
        self.assertIn("needs.check-event.outputs.cross_lint == 'true'", workflow)

    def test_selected_target_keeps_clippy_dylint_and_test_linking(self):
        for target in local_gate.CROSS_TARGETS:
            with self.subTest(target=target), mock.patch.object(sys, "argv", [
                "local_gate.py", "--lane", "cross", "--cross-target", target,
            ]), mock.patch.object(local_gate, "add_target") as add, \
                    mock.patch.object(local_gate, "soldr_cargo") as cargo, \
                    mock.patch.object(local_gate, "soldr_dylint") as dylint:
                self.assertEqual(local_gate.main(), 0)
            add.assert_called_once_with(target)
            scope = ["--workspace", "--exclude", "obs-c-oracle", "--lib", "--bins"]
            clippy_scope = ["--workspace", "--all-targets"] if target == "aarch64-apple-darwin" else scope
            self.assertEqual(cargo.call_args_list, [
                mock.call(["clippy", *clippy_scope, "--locked", "--target", target, "--", "-D", "warnings"]),
                mock.call(["test", "--workspace", "--no-run", "--locked", "--target", target]),
            ])
            dylint.assert_called_once_with(["--all", "--", *scope, "--target", target])

    def test_extra_cross_targets_lint_without_linking(self):
        with mock.patch.object(local_gate, "add_target") as add, \
                mock.patch.object(local_gate, "soldr_cargo") as cargo, \
                mock.patch.object(local_gate, "soldr_dylint") as dylint:
            local_gate.lane_cross_release(False)
        self.assertEqual([c.args[0] for c in add.call_args_list], list(local_gate.RELEASE_CROSS_TARGETS))
        self.assertEqual(len(cargo.call_args_list), 3)
        self.assertTrue(all(c.args[0][0] == "clippy" for c in cargo.call_args_list))
        self.assertEqual(len(dylint.call_args_list), 3)

    def test_release_gate_targets(self):
        self.assertEqual(
            local_gate.RELEASE_CROSS_TARGETS,
            ("aarch64-pc-windows-msvc", "x86_64-apple-darwin", "aarch64-unknown-linux-gnu"),
        )
        self.assertIn("cross-release", local_gate.LANES)


class SysrootQueryTest(unittest.TestCase):
    """`soldr rustc --print sysroot` took up to 876 s with nothing in the log (#7823)."""

    def query(self, script: str) -> tuple[bool, str]:
        with tempfile.TemporaryDirectory() as directory:
            soldr = Path(directory) / "soldr"
            soldr.write_text(f"#!/bin/sh\n{script}\necho {directory}\n")
            soldr.chmod(0o755)
            library = Path(directory) / "lib/rustlib/some-target/lib"
            library.mkdir(parents=True)
            (library / "libcore-1.rlib").touch()
            code = "import local_gate; print('installed', local_gate.target_std_installed('some-target'))"
            started = time.monotonic()
            done = subprocess.run([sys.executable, "-c", code], cwd=Path(__file__).parent, text=True, timeout=20,
                                  env={**os.environ, "PATH": f"{directory}{os.pathsep}{os.environ['PATH']}"},
                                  stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=True)
            return time.monotonic() - started < 15, done.stdout

    def test_the_command_its_messages_and_its_time_reach_the_log(self):
        _, output = self.query("echo waiting for a lock >&2")
        self.assertIn("+ soldr rustc --print sysroot", output)
        self.assertIn("waiting for a lock", output)
        self.assertRegex(output, r"soldr rustc --print sysroot: \d+\.\d\d s")
        self.assertIn("installed True", output)

    def test_a_child_that_keeps_the_output_open_does_not_hold_the_query(self):
        quick, output = self.query("sleep 16 2>/dev/null &")
        self.assertTrue(quick)
        self.assertIn("installed True", output)


class CpuLimitTest(unittest.TestCase):
    def test_the_cgroup_quota_lowers_the_cpu_count(self):
        with tempfile.TemporaryDirectory() as directory:
            quota = Path(directory) / "cpu.max"
            for text, expected in (("max 100000\n", 80), ("400000 100000\n", 4), ("1600000 100000\n", 16),
                                   ("50000 100000\n", 1), ("junk\n", 80), (None, 80)):
                quota.unlink(missing_ok=True)
                if text is not None:
                    quota.write_text(text)
                with self.subTest(text=text), mock.patch.object(local_gate, "CGROUP_CPU_MAX", quota), \
                        mock.patch.object(local_gate.os, "process_cpu_count", create=True, return_value=80):
                    self.assertEqual(local_gate.cpu_limit(), expected)


class NextestThreadAdmissionTest(unittest.TestCase):
    """CPU/RAM-aware Nextest thread admission and Linux available-memory probing (#8221)."""

    def probe_available_memory(
        self,
        meminfo_text: str | None,
        *,
        cg2_max: str | None = None,
        cg2_cur: str | None = None,
        cg1_limit: str | None = None,
        cg1_usage: str | None = None,
    ) -> int:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            meminfo = root / "meminfo"
            if meminfo_text is not None:
                meminfo.write_text(meminfo_text, encoding="utf-8")
            paths = {
                "MEMINFO": meminfo,
                "CGROUP_MEMORY_MAX": root / "cg2.max",
                "CGROUP_MEMORY_CURRENT": root / "cg2.cur",
                "CGROUP_V1_MEMORY_LIMIT": root / "cg1.limit",
                "CGROUP_V1_MEMORY_USAGE": root / "cg1.usage",
            }
            for key, content in (
                ("CGROUP_MEMORY_MAX", cg2_max),
                ("CGROUP_MEMORY_CURRENT", cg2_cur),
                ("CGROUP_V1_MEMORY_LIMIT", cg1_limit),
                ("CGROUP_V1_MEMORY_USAGE", cg1_usage),
            ):
                if content is not None:
                    paths[key].write_text(content, encoding="utf-8")
            with contextlib.ExitStack() as stack:
                for attr, path in paths.items():
                    stack.enter_context(mock.patch.object(local_gate, attr, path, create=True))
                return local_gate.linux_available_memory_bytes()

    def test_linux_available_memory_prefers_memavailable_and_falls_back_to_memtotal(self):
        gib = 1024**3
        self.assertEqual(
            self.probe_available_memory("MemTotal:       33554432 kB\nMemFree:         2097152 kB\nMemAvailable:   29360128 kB\n"),
            28 * gib,
        )
        self.assertEqual(
            self.probe_available_memory("MemTotal:       16777216 kB\nMemFree:         4194304 kB\n"),
            16 * gib,
        )
        self.assertEqual(self.probe_available_memory(None), 0)

    def test_linux_available_memory_clamps_by_cgroup_v2_and_v1_headroom(self):
        gib = 1024**3
        host_64g = "MemTotal:       67108864 kB\nMemAvailable:   67108864 kB\n"
        host_4g = "MemTotal:       16777216 kB\nMemAvailable:    4194304 kB\n"
        # Tighter cgroup v2 headroom wins over host MemAvailable.
        self.assertEqual(
            self.probe_available_memory(host_64g, cg2_max=str(8 * gib), cg2_cur=str(4 * gib)),
            4 * gib,
        )
        # Tighter host MemAvailable wins over looser cgroup v2 headroom.
        self.assertEqual(
            self.probe_available_memory(host_4g, cg2_max=str(32 * gib), cg2_cur=str(4 * gib)),
            4 * gib,
        )
        # Unlimited cgroup v2 ("max") falls back to host MemAvailable.
        self.assertEqual(
            self.probe_available_memory(host_64g, cg2_max="max\n", cg2_cur=str(4 * gib)),
            64 * gib,
        )
        # Exhausted cgroup headroom stays positive (1 byte) so admission throttles to 1 instead of treating as unreadable.
        self.assertEqual(
            self.probe_available_memory(host_64g, cg2_max=str(4 * gib), cg2_cur=str(4 * gib)),
            1,
        )
        # Cgroup v1 headroom applies when cgroup v2 files are absent.
        self.assertEqual(
            self.probe_available_memory(host_64g, cg1_limit=str(6 * gib), cg1_usage=str(2 * gib)),
            4 * gib,
        )

    def test_test_threads_respects_cpu_ram_and_override(self):
        gib = 1024**3
        for cpus, avail_bytes, expected in (
            (4, 13 * gib, 6),
            (8, 16 * gib, 8),
            (16, 32 * gib, 16),
            (64, 96 * gib, 16),
            (16, 4 * gib, 4),
            (16, 1 * gib, 1),
            (16, 0, 16),
        ):
            with (
                self.subTest(cpus=cpus, avail_bytes=avail_bytes),
                mock.patch.object(local_gate, "cpu_limit", return_value=cpus),
                mock.patch.object(local_gate.host_platform, "is_linux", return_value=True),
                mock.patch.object(local_gate, "linux_available_memory_bytes", return_value=avail_bytes, create=True),
                mock.patch.dict(os.environ, {}, clear=False),
            ):
                os.environ.pop("OBS_GATE_TEST_THREADS", None)
                self.assertEqual(local_gate.test_threads(), expected)

        with (
            mock.patch.object(local_gate, "cpu_limit", return_value=4),
            mock.patch.object(local_gate.host_platform, "is_linux", return_value=True),
            mock.patch.object(local_gate, "linux_available_memory_bytes", return_value=1 * gib, create=True),
            mock.patch.dict(os.environ, {"OBS_GATE_TEST_THREADS": "20"}, clear=False),
        ):
            self.assertEqual(local_gate.test_threads(), 20)

        for bad in ("0", "-1", "bogus"):
            with (
                self.subTest(bad=bad),
                mock.patch.dict(os.environ, {"OBS_GATE_TEST_THREADS": bad}, clear=False),
                self.assertRaises(SystemExit),
            ):
                local_gate.test_threads()


class ClientLanesTest(unittest.TestCase):
    TARGETS = (
        "x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu",
        "x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc",
        "x86_64-apple-darwin", "aarch64-apple-darwin",
    )

    def test_all_six_targets_lint_once_without_test_linking(self):
        for host in self.TARGETS:
            calls = []
            def capture(cmd, **kw):
                calls.append(cmd)
            with self.subTest(host=host), contextlib.ExitStack() as stack:
                for name in ("tracked_files", "changed_since_master"):
                    stack.enter_context(mock.patch.object(local_gate, name, return_value=[]))
                for name in ("clang_format", "gersemi", "ruff_ratchet", "self_test",
                             "check_test_binary_inventory", "check_feature_sets", "platform_ifdef_ratchet", "live_c_ratchet",
                             "retired_c_tests", "perf_guard_lint", "knowledge_lint", "add_target"):
                    stack.enter_context(mock.patch.object(local_gate, name))
                stack.enter_context(mock.patch.object(local_gate, "host_target", return_value=host, create=True))
                stack.enter_context(mock.patch.object(local_gate, "run", side_effect=capture))
                local_gate.LANES["client-lint"](False)
            for target in self.TARGETS:
                clippy = [c for c in calls if c[:3] == ["soldr", "cargo", "clippy"]
                          and (c[c.index("--target") + 1] if "--target" in c else host) == target]
                dylint = [c for c in calls if c[:2] == ["soldr", "dylint"]
                          and (c[c.index("--target") + 1] if "--target" in c else host) == target]
                self.assertEqual(len(clippy), 1 + (len(local_gate.FEATURE_SETS) if target == host else 0))
                self.assertEqual(len(dylint), 1)
                for command in clippy + dylint:
                    if target != host:
                        self.assertIn("obs-c-oracle", command)
            self.assertFalse(any(c[:3] == ["soldr", "cargo", "test"] for c in calls))

    def test_host_features_and_shared_dylint_are_preserved(self):
        with mock.patch.object(local_gate, "host_target", return_value=self.TARGETS[0], create=True), \
                mock.patch.object(local_gate, "lane_lint") as lint, \
                mock.patch.object(local_gate, "soldr_dylint") as dylint, \
                mock.patch.object(local_gate, "cross_lint") as cross:
            local_gate.LANES["client-lint"](False)
        lint.assert_called_once_with(False, self_tests=False)
        dylint.assert_called_once_with(["--all", "--", "--workspace", "--lib", "--bins"])
        cross.assert_called_once_with(self.TARGETS[1:], link=False)

    def test_failed_target_fails_client_lane(self):
        with mock.patch.object(local_gate, "host_target", return_value=self.TARGETS[0], create=True), \
                mock.patch.object(local_gate, "lane_lint"), mock.patch.object(local_gate, "soldr_dylint"), \
                mock.patch.object(local_gate, "add_target"), \
                mock.patch.object(local_gate, "soldr_cargo", side_effect=subprocess.CalledProcessError(1, "clippy")):
            with self.assertRaises(subprocess.CalledProcessError):
                local_gate.LANES["client-lint"](False)

    def test_unsupported_host_does_not_prove_any_lane(self):
        with mock.patch.object(local_gate, "host_target", return_value="riscv64-unknown-linux-gnu", create=True), \
                mock.patch.object(local_gate, "lane_lint") as lint:
            with self.assertRaises(local_gate.NotApplicable):
                local_gate.LANES["client-lint"](False)
        lint.assert_not_called()

    def test_client_test_preserves_workspace_features_and_linux_gnu_link(self):
        for host in self.TARGETS:
            with self.subTest(host=host), \
                    mock.patch.object(local_gate, "host_target", return_value=host, create=True), \
                    mock.patch.object(local_gate.host_platform, "is_linux", return_value=host.endswith("linux-gnu")), \
                    mock.patch.object(local_gate, "run"), \
                    mock.patch.object(local_gate, "rust_tests") as tests, \
                    mock.patch.object(local_gate, "windows_gnu_no_run") as gnu:
                local_gate.LANES["client-test"](False)
            self.assertEqual(tests.call_args_list, [mock.call(["--workspace"])] +
                             [mock.call(list(args)) for args in local_gate.FEATURE_TEST_SETS])
            self.assertEqual(gnu.call_count, int(host.endswith("linux-gnu")))

    def test_off_host_client_test_exits_not_applicable_without_running_tests(self):
        with mock.patch.object(sys, "argv", ["local_gate.py", "--lane", "client-test",
                                           "--client-target", "aarch64-apple-darwin"]), \
                mock.patch.object(local_gate, "host_target", return_value=self.TARGETS[0]), \
                mock.patch.object(local_gate, "lane_rust_test") as tests:
            self.assertEqual(local_gate.main(), 75)
        tests.assert_not_called()


class CppLintTest(unittest.TestCase):
    """#5453: ./lint runs the C++ lint report only with a compile DB, and
    never fails on it."""

    def call(self, env: dict[str, str]) -> tuple[list, str]:
        with mock.patch.dict(os.environ, env, clear=False), \
                mock.patch.object(local_gate.subprocess, "run",
                                  return_value=subprocess.CompletedProcess([], 1)) as run, \
                contextlib.redirect_stdout(io.StringIO()) as out:
            if not env:
                os.environ.pop("OBS_CPP_LINT_BUILD", None)
            local_gate.cpp_lint()
        return run.call_args_list, out.getvalue()

    def test_without_a_compile_db_it_says_so_and_runs_nothing(self):
        import tempfile
        with tempfile.TemporaryDirectory() as empty:
            for env in ({}, {"OBS_CPP_LINT_BUILD": empty}):
                with self.subTest(env=env):
                    calls, out = self.call(env)
                    self.assertEqual(calls, [])
                    self.assertIn("+ cpp-lint: skipped (set OBS_CPP_LINT_BUILD", out)

    def test_with_a_compile_db_it_runs_the_report_and_ignores_its_exit(self):
        import tempfile
        with tempfile.TemporaryDirectory() as build:
            Path(build, "compile_commands.json").write_text("[]", encoding="utf-8")
            calls, _ = self.call({"OBS_CPP_LINT_BUILD": build})
        self.assertEqual(len(calls), 1)
        self.assertEqual(calls[0].args[0][1:], ["ci/cpp_lint.py", "--build", build])
        self.assertIs(calls[0].kwargs["check"], False)

    def test_the_lint_lane_runs_it(self):
        source = Path(local_gate.__file__).read_text(encoding="utf-8")
        lane = source[source.index("def lane_lint("):source.index("def lane_dylint(")]
        self.assertIn("    cpp_lint()\n", lane)


class ClangFormatScopeTest(unittest.TestCase):
    """CI's clang-format job checks every changed C/C++/ObjC file
    (.github/actions/run-clang-format, checkGlob '*.c' '*.h' ...), but the
    lint lane only formatted the upstream OBS directories. C under rust/
    (obs-c-oracle wrappers, the platform_windows SEH shim) passed the local
    gate and then failed CI's clang-format (#707)."""

    def test_rust_c_sources_are_checked(self):
        files = [
            "rust/obs-util/src/platform/windows/plugin_seh.c",
            "rust/obs-c-oracle/oracle/platform_windows.c",
            "libobs/obs.c.h",
        ]
        checked = [
            f
            for f in files
            if local_gate.top_dir_matches(f, local_gate.CLANG_DIRS)
            and f.endswith(local_gate.CLANG_EXTS)
            and not local_gate.excluded(f, local_gate.CLANG_EXCLUDE)
        ]
        self.assertEqual(checked, files)


class NativeRegistrationRustfmtTest(unittest.TestCase):
    """Cargo fmt cannot follow the OUT_DIR include used for module discovery,
    so the lane rustfmt-checks the registration tree itself. That tree is 370
    files and 33 067 characters of command line, and Windows stops at 32 767
    (WinError 206, #6378)."""

    WINDOWS_COMMAND_LIMIT = 32_767

    def commands(self, fix: bool) -> list[list[str]]:
        calls: list[list[str]] = []

        def fake_run(cmd, **kw):
            calls.append(cmd)
            return subprocess.CompletedProcess(cmd, 0)

        with mock.patch.object(local_gate, "run", side_effect=fake_run):
            local_gate.native_registration_fmt(fix)
        return calls

    def test_every_command_fits_a_windows_command_line(self):
        for fix in (False, True):
            for cmd in self.commands(fix):
                with self.subTest(fix=fix, length=len(" ".join(cmd))):
                    self.assertLess(len(" ".join(cmd)), self.WINDOWS_COMMAND_LIMIT)

    def test_the_commands_cover_every_registration_source(self):
        directory = local_gate.ROOT / "rust/obs-build/tests/native/registration"
        expected = sorted(
            str(path.relative_to(local_gate.ROOT)).replace("\\", "/") for path in directory.rglob("*.rs")
        )
        sent = [arg for cmd in self.commands(False) for arg in cmd if arg.endswith(".rs")]
        self.assertEqual(sorted(arg.replace("\\", "/") for arg in sent), expected)


class FormatScopeTest(unittest.TestCase):
    """./lint formats only changed files locally; CI checks every file (#1050)."""

    FILES = ["libobs/obs.c.h", "frontend/a.cpp", "frontend/b.cpp", "CMakeLists.txt"]

    def test_ci_checks_every_file(self):
        self.assertEqual(local_gate.format_scope(self.FILES, ["frontend/a.cpp"], ci=True), self.FILES)

    def test_local_checks_only_changed_files(self):
        self.assertEqual(
            local_gate.format_scope(self.FILES, ["frontend/a.cpp", "docs/x.md"], ci=False), ["frontend/a.cpp"]
        )

    def test_unknown_changes_check_every_file(self):
        # No merge-base with origin/master: nothing to compare against.
        self.assertEqual(local_gate.format_scope(self.FILES, None, ci=False), self.FILES)

    def test_formatter_config_change_checks_every_file(self):
        for config in (".clang-format", "libobs/.clang-format", ".gersemirc", "ci/local_gate.py"):
            with self.subTest(config=config):
                self.assertEqual(local_gate.format_scope(self.FILES, [config], ci=False), self.FILES)


class LintFormatsNewFilesTest(unittest.TestCase):
    """./lint run before `git add` formats the new files too. They are not in
    `git ls-files`, so they were never given to clang-format or gersemi, and CI
    failed on them once committed (#7174, #7161 run 50232551601)."""

    class Stop(Exception):
        pass

    def formatted(self, changed: list[str]) -> list[str]:
        tracked = ["frontend/a.cpp", "frontend/b.cpp", "cmake/old.cmake"]
        untracked = ["cmake/new.cmake"]
        outputs = {
            ("ls-files", "-z"): "\0".join(tracked) + "\0",
            ("ls-files", "--others", "--exclude-standard"): "\n".join(untracked) + "\n",
            ("merge-base", "HEAD", "origin/master"): "base\n",
            ("diff", "--name-only", "base"): "\n".join(c for c in changed if c not in untracked) + "\n",
        }

        def fake(cmd, **kw):
            out = outputs.get(tuple(cmd[1:]), "")
            if kw.get("text"):
                return subprocess.CompletedProcess(cmd, 0, out, "")
            return subprocess.CompletedProcess(cmd, 0, out.encode(), b"")

        seen = []

        def stop(files, fix):
            seen.append(list(files))
            raise self.Stop

        env = {k: v for k, v in os.environ.items() if k != "GITHUB_ACTIONS"}
        with tempfile.TemporaryDirectory() as tmp:
            for name in tracked + untracked:
                (Path(tmp) / name).parent.mkdir(parents=True, exist_ok=True)
                (Path(tmp) / name).write_text("x\n")
            with (
                mock.patch.object(local_gate, "ROOT", Path(tmp)),
                mock.patch.dict(os.environ, env, clear=True),
                mock.patch.object(local_gate.subprocess, "run", side_effect=fake),
                mock.patch.object(local_gate, "clang_format", side_effect=stop),
                mock.patch.object(local_gate, "gersemi"),
                mock.patch.object(local_gate, "ruff_ratchet"),
                mock.patch.object(local_gate, "self_test"),
                mock.patch.object(local_gate, "check_test_binary_inventory"),
                mock.patch.object(local_gate, "check_feature_sets"),
                mock.patch.object(local_gate, "platform_ifdef_ratchet"),
                mock.patch.object(local_gate, "live_c_ratchet"),
                mock.patch.object(local_gate, "retired_c_tests"),
                mock.patch.object(local_gate, "perf_guard_lint"),
                mock.patch.object(local_gate, "knowledge_lint"),
                mock.patch.object(local_gate, "cpp_lint"),
                mock.patch.object(local_gate, "rust_workspace_fmt"),
                mock.patch.object(local_gate, "native_registration_fmt"),
                mock.patch.object(sys, "stdout", new=io.StringIO()),
                self.assertRaises(subprocess.CalledProcessError),
            ):
                local_gate.lane_lint(False)
        return seen[0]

    def test_a_new_file_is_formatted_with_the_changed_ones(self):
        self.assertEqual(self.formatted(["frontend/a.cpp", "cmake/new.cmake"]), ["frontend/a.cpp", "cmake/new.cmake"])

    def test_a_new_file_is_formatted_when_every_file_is(self):
        # A formatter configuration change widens the check to every file.
        self.assertIn("cmake/new.cmake", self.formatted([".gersemirc", "cmake/new.cmake"]))


class FormatScopeUpstreamConfigTest(unittest.TestCase):
    """A formatter change that landed on master after the branch point must
    widen the local check too (#1050 review)."""

    def test_upstream_config_change_counts_as_changed(self):
        outputs = {
            ("merge-base", "HEAD", "origin/master"): "base\n",
            ("diff", "--name-only", "base"): "frontend/a.cpp\n",
            ("ls-files", "--others", "--exclude-standard"): "",
            ("diff", "--name-only", "base", "origin/master", "--", *local_gate.FORMAT_CONFIG_PATHS,
             *(f":(glob)**/{n}" for n in local_gate.FORMAT_CONFIG_NAMES)): "ci/local_gate.py\n",
        }

        def fake(cmd, **kw):
            return subprocess.CompletedProcess(cmd, 0, outputs.get(tuple(cmd[1:]), ""), "")

        with mock.patch.object(local_gate.subprocess, "run", side_effect=fake):
            changed = local_gate.changed_since_master()
        self.assertIn("ci/local_gate.py", changed)
        files = ["frontend/a.cpp", "frontend/b.cpp"]
        self.assertEqual(local_gate.format_scope(files, changed, ci=False), files)


class EmptyTestDiffTest(unittest.TestCase):
    """A shell that loses the base must not turn the changed-crates step into
    the whole gate. On a Windows runner PowerShell reads `${BASE}` as an unset
    variable, so the step passed `--test-diff ""`, argparse saw a falsy value
    and the gate ran every lane — the POSIX-only ci/ self-tests included
    (#2743)."""

    def test_an_empty_base_is_refused(self):
        ran = []
        lanes = {name: (lambda fix, name=name: ran.append(name)) for name in local_gate.LANES}
        with (
            mock.patch.object(sys, "argv", ["local_gate.py", "--test-diff", ""]),
            mock.patch.object(local_gate, "LANES", lanes),
            mock.patch.object(local_gate, "test_diff") as test_diff,
            mock.patch.object(sys, "stderr", new=io.StringIO()) as stderr,
            self.assertRaises(SystemExit) as raised,
        ):
            local_gate.main()
        self.assertEqual(raised.exception.code, 2)
        self.assertIn("--test-diff needs a base commit", stderr.getvalue())
        self.assertEqual(ran, [])
        test_diff.assert_not_called()


class TestDiffGnuOracleTest(unittest.TestCase):
    """--test-diff also builds the C oracle for windows-gnu when the diff
    touches its C inputs, on a Linux host only (#4168)."""

    def run_test_diff(self, files, platform="linux"):
        cargo = []

        def fake_subprocess(cmd, **kw):
            if cmd[:2] == ["git", "diff"]:
                return subprocess.CompletedProcess(cmd, 0, stdout="\n".join(files))
            if "metadata" in cmd:
                root = local_gate.ROOT
                packages = [
                    {"name": "obs-util", "manifest_path": str(root / "rust/obs-util/Cargo.toml"), "dependencies": []},
                    {"name": "obs-c-oracle", "manifest_path": str(root / "rust/obs-c-oracle/Cargo.toml"),
                     "dependencies": [{"name": "obs-util"}]},
                ]
                return subprocess.CompletedProcess(cmd, 0, stdout=__import__("json").dumps({"packages": packages}))
            raise AssertionError(cmd)

        with (
            # The merge queue runs this file too, and there the files come
            # from the event (ci/test_rust_scope.py).
            mock.patch.dict(os.environ, {"GITHUB_EVENT_NAME": "pull_request"}),
            mock.patch.object(local_gate.subprocess, "run", side_effect=fake_subprocess),
            mock.patch.object(local_gate, "rust_tests"),
            mock.patch.object(local_gate, "run", side_effect=lambda cmd, *a, **k: cargo.append(cmd)),
            mock.patch.object(local_gate, "soldr_cargo", side_effect=lambda args, env=None: cargo.append(["soldr", "cargo", *args])),
            mock.patch.object(local_gate, "toolchain_gcc_ld", return_value="/sysroot/gcc-ld"),
            mock.patch.object(local_gate.host_platform, "is_linux", return_value=platform == "linux"),
            mock.patch.object(sys, "stdout", new=io.StringIO()),
        ):
            local_gate.test_diff("base")
        return [c for c in cargo if "x86_64-pc-windows-gnu" in c]

    def test_an_oracle_change_builds_the_oracle_for_windows_gnu(self):
        calls = self.run_test_diff(["rust/obs-c-oracle/oracle/output_pause_queries.c"])
        self.assertIn(["soldr", "rustup", "target", "add", "x86_64-pc-windows-gnu"], calls)
        self.assertIn(
            ["soldr", "cargo", "test", "-p", "obs-c-oracle", "--locked", "--no-run", "--target", "x86_64-pc-windows-gnu"], calls
        )

    def test_a_libobs_change_builds_it_too(self):
        self.assertTrue(self.run_test_diff(["libobs/obs-output.c.h"]))

    def test_a_crate_change_without_oracle_inputs_does_not(self):
        self.assertEqual(self.run_test_diff(["rust/obs-util/src/lib.rs"]), [])

    def test_not_on_a_macos_or_windows_host(self):
        for platform in ("darwin", "win32"):
            with self.subTest(platform=platform):
                self.assertEqual(self.run_test_diff(["rust/obs-c-oracle/build.rs"], platform), [])


class CargoMetadataPorcelainTest(unittest.TestCase):
    """Agent shells set SOLDR_PORCELAIN, which makes `soldr cargo metadata`
    print soldr's one-line status instead of Cargo's JSON. Every caller that
    parses that JSON runs soldr with porcelain off (#7171)."""

    class Stop(Exception):
        pass

    def metadata_env(self, call):
        seen = []

        def fake_subprocess(cmd, **kw):
            if cmd[:2] == ["git", "diff"]:
                return subprocess.CompletedProcess(cmd, 0, stdout="rust/obs-util/src/lib.rs")
            if cmd[:3] == ["soldr", "cargo", "metadata"]:
                seen.append(kw.get("env"))
                raise self.Stop
            raise AssertionError(cmd)

        with (
            mock.patch.dict(os.environ, {"SOLDR_PORCELAIN": "1", "GITHUB_EVENT_NAME": "pull_request"}),
            mock.patch.object(local_gate.subprocess, "run", side_effect=fake_subprocess),
            self.assertRaises(self.Stop),
        ):
            call()
        self.assertEqual(len(seen), 1)
        self.assertIsNotNone(seen[0], "the metadata child inherits SOLDR_PORCELAIN=1")
        return seen[0]

    def test_the_test_binary_inventory_reads_cargo_json(self):
        self.assertEqual(self.metadata_env(local_gate.check_test_binary_inventory)["SOLDR_PORCELAIN"], "0")

    def test_the_pr_test_scope_reads_cargo_json(self):
        self.assertEqual(self.metadata_env(lambda: local_gate.test_diff("base"))["SOLDR_PORCELAIN"], "0")


class LaneGroupTest(unittest.TestCase):
    """The Docker Tier 2 lane shares no build directory with the host lanes, so
    it runs as its own heavy chain beside them instead of after them (#2769)."""

    def lanes(self):
        import tomllib
        return tomllib.loads((Path(__file__).resolve().parent.parent / "local-gate.toml").read_text())["gate"]["lanes"]

    def test_tier2_linux_runs_beside_the_host_lanes(self):
        lanes = self.lanes()
        groups = {name: lanes[name].get("group", "") for name in ("lint", "rust-test", "cross")}
        self.assertEqual(set(groups.values()), {""}, "the host lanes must stay in one chain")
        docker = lanes["tier2-linux"].get("group", "")
        self.assertTrue(docker, "tier2-linux needs its own heavy group to overlap the host lanes")
        self.assertNotIn(docker, groups.values())

    def test_the_new_group_stays_a_heavy_lane(self):
        self.assertEqual(self.lanes()["tier2-linux"].get("weight", "heavy"), "heavy")


class RustWorkspaceFmtTest(unittest.TestCase):
    """Batched parallel rustfmt replaces single-threaded `cargo fmt --all` (#8227)."""

    WINDOWS_COMMAND_LIMIT = 32_767

    def test_covers_every_tracked_workspace_rs_file_in_windows_safe_chunks_with_edition(self):
        tracked = local_gate.tracked_files()
        commands: list[list[str]] = []

        def fake_run(cmd, **kw):
            commands.append(cmd)
            return subprocess.CompletedProcess(cmd, 0)

        with (
            mock.patch.object(local_gate, "rustfmt_command", return_value=["/sysroot/bin/rustfmt"]),
            mock.patch.object(local_gate, "run", side_effect=fake_run),
        ):
            local_gate.rust_workspace_fmt(tracked, False)

        self.assertTrue(commands, "expected batched rustfmt commands")
        for cmd in commands:
            self.assertLess(len(" ".join(cmd)), self.WINDOWS_COMMAND_LIMIT)
            self.assertEqual(cmd[:5], ["/sysroot/bin/rustfmt", "--edition", "2024", "--config", "skip_children=true"])
            self.assertIn("--check", cmd)

        sent = sorted(arg.replace("\\", "/") for cmd in commands for arg in cmd if arg.endswith(".rs"))
        # Every tracked .rs file under a workspace member except nested non-workspace packages (the fuzz crates).
        expected = sorted(
            f for f in tracked
            if f.endswith(".rs")
            and f.startswith("rust/")
            and not f.startswith(("rust/tools/", "rust/README.d/", "rust/obs-codec/fuzz/",
                                  "rust/obs-media-playback/fuzz/"))
        )
        self.assertEqual(sent, expected)

    def test_respects_per_crate_edition_and_excludes_nested_non_workspace_crates(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "Cargo.toml").write_text(
                '[workspace]\nmembers = ["crates/*"]\nexclude = ["crates/excluded"]\n'
                '[workspace.package]\nedition = "2024"\n',
                encoding="utf-8",
            )
            for rel, content in (
                ("crates/alpha/Cargo.toml", '[package]\nname = "alpha"\nversion = "0.1.0"\nedition = "2021"\n'),
                ("crates/alpha/src/lib.rs", "pub fn a() {}\n"),
                ("crates/alpha/fuzz/Cargo.toml", '[package]\nname = "alpha-fuzz"\nversion = "0.1.0"\nedition = "2021"\n'),
                ("crates/alpha/fuzz/target.rs", "fn unformatted(){}\n"),
                ("crates/beta/Cargo.toml", '[package]\nname = "beta"\nversion = "0.1.0"\nedition.workspace = true\n'),
                ("crates/beta/src/lib.rs", "pub fn b() {}\n"),
                ("crates/excluded/Cargo.toml", '[package]\nname = "excluded"\nversion = "0.1.0"\nedition = "2024"\n'),
                ("crates/excluded/src/lib.rs", "fn excluded(){}\n"),
            ):
                p = root / rel
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text(content, encoding="utf-8")

            files = [
                "crates/alpha/src/lib.rs",
                "crates/alpha/fuzz/target.rs",
                "crates/beta/src/lib.rs",
                "crates/excluded/src/lib.rs",
            ]
            commands: list[list[str]] = []

            def fake_run(cmd, **kw):
                commands.append(cmd)
                return subprocess.CompletedProcess(cmd, 0)

            with (
                mock.patch.object(local_gate, "ROOT", root),
                mock.patch.object(local_gate, "rustfmt_command", return_value=["/sysroot/bin/rustfmt"]),
                mock.patch.object(local_gate, "run", side_effect=fake_run),
            ):
                local_gate.rust_workspace_fmt(files, False)

        by_edition = {cmd[cmd.index("--edition") + 1]: [a for a in cmd if a.endswith(".rs")] for cmd in commands}
        self.assertEqual(by_edition, {"2021": ["crates/alpha/src/lib.rs"], "2024": ["crates/beta/src/lib.rs"]})

    def test_formatting_violation_fails_check_and_fix_omits_check_flag(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "Cargo.toml").write_text('[workspace]\nmembers = ["crates/*"]\n', encoding="utf-8")
            (root / "crates/demo").mkdir(parents=True)
            (root / "crates/demo/Cargo.toml").write_text(
                '[package]\nname = "demo"\nversion = "0.1.0"\nedition = "2024"\n', encoding="utf-8"
            )
            (root / "crates/demo/src").mkdir()
            bad = root / "crates/demo/src/lib.rs"
            bad.write_text("pub fn bad(){let x=1;let _=x;}\n", encoding="utf-8")

            files = ["crates/demo/src/lib.rs"]
            seen: list[list[str]] = []

            def fake_run(cmd, **kw):
                seen.append(cmd)
                if "--check" in cmd:
                    raise subprocess.CalledProcessError(1, cmd)
                return subprocess.CompletedProcess(cmd, 0)

            with (
                mock.patch.object(local_gate, "ROOT", root),
                mock.patch.object(local_gate, "rustfmt_command", return_value=["/sysroot/bin/rustfmt"]),
                mock.patch.object(local_gate, "run", side_effect=fake_run),
            ):
                with self.assertRaises(subprocess.CalledProcessError):
                    local_gate.rust_workspace_fmt(files, False)
                local_gate.rust_workspace_fmt(files, True)

            self.assertEqual(len(seen), 2)
            self.assertIn("--check", seen[0])
            self.assertNotIn("--check", seen[1])

            # Live check when soldr is available (CI checks job on ubuntu-latest has no soldr).
            if local_gate.shutil.which("soldr"):
                with mock.patch.object(local_gate, "ROOT", root), contextlib.redirect_stdout(io.StringIO()):
                    with self.assertRaises(subprocess.CalledProcessError):
                        local_gate.rust_workspace_fmt(files, False)
                    local_gate.rust_workspace_fmt(files, True)
                    local_gate.rust_workspace_fmt(files, False)

    def test_out_of_line_rustfmt_skip_mod_routes_crate_to_cargo_fmt(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "Cargo.toml").write_text('[workspace]\nmembers = ["crates/*"]\n', encoding="utf-8")
            for rel, content in (
                ("crates/normal/Cargo.toml", '[package]\nname = "normal"\nversion = "0.1.0"\nedition = "2024"\n'),
                ("crates/normal/src/lib.rs", "pub fn ok() {}\n"),
                ("crates/skipped/Cargo.toml", '[package]\nname = "skipped"\nversion = "0.1.0"\nedition = "2024"\n'),
                ("crates/skipped/src/lib.rs", "#[rustfmt::skip]\npub mod generated;\n"),
                ("crates/skipped/src/generated.rs", "pub fn messy(){let x=1;let _=x;}\n"),
            ):
                p = root / rel
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text(content, encoding="utf-8")

            files = [
                "crates/normal/src/lib.rs",
                "crates/skipped/src/lib.rs",
                "crates/skipped/src/generated.rs",
            ]
            rustfmt_cmds: list[list[str]] = []
            cargo_cmds: list[list[str]] = []

            with (
                mock.patch.object(local_gate, "ROOT", root),
                mock.patch.object(local_gate, "rustfmt_command", return_value=["/sysroot/bin/rustfmt"]),
                mock.patch.object(local_gate, "run", side_effect=lambda cmd, **kw: rustfmt_cmds.append(cmd)),
                mock.patch.object(local_gate, "soldr_cargo", side_effect=lambda args, *a, **kw: cargo_cmds.append(args)),
            ):
                local_gate.rust_workspace_fmt(files, False)

        self.assertEqual(len(rustfmt_cmds), 1)
        self.assertIn("crates/normal/src/lib.rs", rustfmt_cmds[0])
        self.assertNotIn("crates/skipped/src/generated.rs", rustfmt_cmds[0])
        self.assertEqual(cargo_cmds, [["fmt", "-p", "skipped", "--check"]])

    def test_only_rustfmt_is_exposed_by_cli(self):
        self.assertIn("rustfmt", local_gate.CHECKS)
        with mock.patch.object(sys, "argv", ["local_gate.py", "--only", "rustfmt"]):
            args = local_gate.parse_args()
        self.assertEqual(args.only, "rustfmt")


class ParallelLaneLintTest(unittest.TestCase):
    """lane_lint(fix=False) runs independent read-only checks concurrently; fix=True stays sequential (#8227)."""

    ALL_CHECKS = (
        "clang_format",
        "gersemi",
        "ruff_ratchet",
        "self_test",
        "check_test_binary_inventory",
        "check_feature_sets",
        "platform_ifdef_ratchet",
        "live_c_ratchet",
        "retired_c_tests",
        "perf_guard_lint",
        "knowledge_lint",
        "cpp_lint",
        "rust_workspace_fmt",
        "native_registration_fmt",
    )

    def _patch_base(self, stack: contextlib.ExitStack) -> None:
        stack.enter_context(mock.patch.dict(os.environ, {"GITHUB_ACTIONS": "true"}, clear=False))
        stack.enter_context(mock.patch.object(local_gate, "tracked_files", return_value=["a.py"]))
        stack.enter_context(mock.patch.object(local_gate, "cpu_limit", return_value=4))

    def test_read_only_lane_lint_runs_independent_checks_concurrently(self):
        import threading

        barrier = threading.Barrier(2, timeout=3.0)
        with contextlib.ExitStack() as stack, contextlib.redirect_stdout(io.StringIO()):
            self._patch_base(stack)
            for name in self.ALL_CHECKS:
                if name == "platform_ifdef_ratchet":
                    stack.enter_context(mock.patch.object(local_gate, name, side_effect=lambda: barrier.wait()))
                elif name == "live_c_ratchet":
                    stack.enter_context(mock.patch.object(local_gate, name, side_effect=lambda: barrier.wait()))
                else:
                    stack.enter_context(mock.patch.object(local_gate, name))
            local_gate.lane_lint(False, clippy=False)

    def test_read_only_lane_lint_aggregates_failures_with_deterministic_output(self):
        def fail_clang(_files, _fix):
            local_gate._emit("clang-out\n")
            raise SystemExit("local_gate: clang-format check failed")

        def ok_gersemi(_files, _fix):
            local_gate._emit("gersemi-out\n")

        def fail_ratchet():
            local_gate._emit("ratchet-out\n")
            raise subprocess.CalledProcessError(1, ["live_c_ratchet"])

        output = io.StringIO()
        with contextlib.ExitStack() as stack, contextlib.redirect_stdout(output):
            self._patch_base(stack)
            for name in self.ALL_CHECKS:
                if name == "clang_format":
                    stack.enter_context(mock.patch.object(local_gate, name, side_effect=fail_clang))
                elif name == "gersemi":
                    stack.enter_context(mock.patch.object(local_gate, name, side_effect=ok_gersemi))
                elif name == "live_c_ratchet":
                    stack.enter_context(mock.patch.object(local_gate, name, side_effect=fail_ratchet))
                else:
                    stack.enter_context(mock.patch.object(local_gate, name))
            with self.assertRaises(subprocess.CalledProcessError) as raised:
                local_gate.lane_lint(False, clippy=False)

        text = output.getvalue()
        self.assertIn("clang-out", text)
        self.assertIn("gersemi-out", text)
        self.assertIn("ratchet-out", text)
        self.assertLess(text.index("clang-out"), text.index("gersemi-out"))
        self.assertLess(text.index("gersemi-out"), text.index("ratchet-out"))
        self.assertIn("clang-format", raised.exception.cmd)
        self.assertIn("live-c-ratchet", raised.exception.cmd)

    def test_fix_mode_runs_sequentially(self):
        import threading

        lock = threading.Lock()
        active = 0
        max_active = 0
        fix_flags: dict[str, bool] = {}

        def make_hook(name: str, has_fix: bool):
            def hook(*args, **kwargs):
                nonlocal active, max_active
                with lock:
                    active += 1
                    max_active = max(max_active, active)
                time.sleep(0.01)
                if has_fix:
                    fix_flags[name] = args[-1]
                with lock:
                    active -= 1
            return hook

        with_fix = {"clang_format", "gersemi", "knowledge_lint", "rust_workspace_fmt", "native_registration_fmt"}
        with contextlib.ExitStack() as stack, contextlib.redirect_stdout(io.StringIO()):
            self._patch_base(stack)
            for name in self.ALL_CHECKS:
                stack.enter_context(mock.patch.object(local_gate, name, side_effect=make_hook(name, name in with_fix)))
            local_gate.lane_lint(True, clippy=False)

        self.assertEqual(max_active, 1)
        self.assertEqual(fix_flags, {name: True for name in with_fix})


class FastGateDylintSplitAndFormatStepTest(unittest.TestCase):
    """Fast Gate splits lint and dylint steps; Check Formatting uses --only rustfmt (#8227)."""

    def _job(self, name: str) -> str:
        import re

        text = (local_gate.ROOT / ".github/workflows/build-project.yaml").read_text(encoding="utf-8")
        m = re.search(rf"^  {re.escape(name)}:\n(.*?)(?=^  [a-z0-9-]+:\n|\Z)", text, re.M | re.S)
        assert m, f"no job {name}"
        return m.group(1)

    def _step(self, job_text: str, name: str) -> str:
        import re

        m = re.search(rf"      - name: {re.escape(name)}[^\n]*\n(.*?)(?=      - |\Z)", job_text, re.S)
        assert m, f"no step {name}"
        return m.group(1)

    def test_fast_gate_splits_lint_and_dylint_steps_with_proof_upload(self):
        fast = self._job("rust-tests-linux")
        lint_step = self._step(fast, "Local Gate (lint) 🧪")
        dylint_step = self._step(fast, "Local Gate (dylint) 🦀")
        upload_step = self._step(fast, "Upload Dylint Lane Proof 🧾")

        self.assertIn("if: github.event_name != 'merge_group'", lint_step)
        self.assertIn("uv run --no-project ci/local_gate.py --lane lint", lint_step)
        self.assertNotIn("--lane dylint", lint_step)

        self.assertIn("if: github.event_name != 'merge_group'", dylint_step)
        self.assertIn("uv run --no-project ci/local_gate.py --lane dylint", dylint_step)
        self.assertIn("ci/lane_proof.py key --lane dylint", dylint_step)
        self.assertIn("dylint-lane-proof", dylint_step)

        import re

        step_id = re.search(r"^\s*id:\s*(\S+)", dylint_step, re.M)
        self.assertIsNotNone(step_id, "Local Gate (dylint) step must set an id for proof upload")
        self.assertIn(f"steps.{step_id.group(1)}.outputs.name", upload_step)

    def test_check_formatting_steps_use_only_rustfmt(self):
        for job_name in ("rust-tests-macos-build", "rust-tests-windows"):
            with self.subTest(job=job_name):
                step = self._step(self._job(job_name), "Check Formatting 🎨")
                self.assertIn("uv run --no-project ci/local_gate.py --only rustfmt", step)
                self.assertNotIn("soldr cargo fmt", step)


if __name__ == "__main__":
    unittest.main()
