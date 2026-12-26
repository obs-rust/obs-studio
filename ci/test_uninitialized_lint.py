#!/usr/bin/env -S uv run --script
"""When ./push compiles the C reference with clang-cl and GCC 13, and with what (#7998)."""

from __future__ import annotations

import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import local_gate
import uninitialized_lint as lint


class SelectionTest(unittest.TestCase):
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.builds = self.root / "target/debug/build/obs-c-oracle"

    def write(self, path: str, text: str) -> Path:
        file = self.builds / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text, encoding="utf-8")
        return file

    def built(self) -> None:
        r = self.root
        self.write("script/out/build_script_build.d",
                   f"{r}/target/out/build_script_build: rust/obs-c-oracle/build.rs Cargo.toml\n\n"
                   f"rust/obs-c-oracle/build.rs:\n")
        self.write("run/run/stdout",
                   "cargo:rerun-if-env-changed=OBS_ORACLE_NO_INCREMENTAL\n"
                   f"cargo:rerun-if-changed={r}/rust/obs-c-oracle/../../libobs\n"
                   "cargo:rerun-if-changed=oracle\n"
                   f"cargo:rerun-if-changed={r}/plugins/obs-nvenc/nvenc-helpers.c.h\n")
        self.write("run/out/obs_c_oracle.tu-state-v1",
                   f"v1\tkey\tkey\nD\t00\t{r}/rust/obs-c-oracle/oracle/av1.c\n"
                   f"D\t00\t{r}/rust/obs-c-oracle/../../plugins/obs-outputs/rtmp-av1.h\nD\t00\t/usr/include/stdio.h\n")

    def test_every_input_of_the_build_selects_it(self) -> None:
        self.built()
        inputs = lint.build_inputs(self.root)
        for path in ("libobs/util/c99defs.h",  # a watched directory
                     "rust/obs-c-oracle/oracle/new.c",  # one below the crate
                     "plugins/obs-nvenc/nvenc-helpers.c.h",  # a watched file
                     "plugins/obs-outputs/rtmp-av1.h",  # a header only the compiler named
                     "rust/obs-c-oracle/build.rs", "Cargo.toml",  # flags
                     "ci/uninitialized_lint.py", "ci/uninitialized/uuid/uuid.h"):  # the step itself
            with self.subTest(path=path):
                self.assertTrue(lint.selected(["README.md", path], inputs))

    def test_other_changes_do_not(self) -> None:
        self.built()
        inputs = lint.build_inputs(self.root)
        self.assertFalse(lint.selected([], inputs))
        for path in ("rust/obs-util/src/lib.rs", "libobs-opengl/gl-nix.c.h", "plugins/obs-outputs/rtmp-stream.c.h",
                     "rust/obs-c-oracle/src/lib.rs", "Cargo.lock"):
            with self.subTest(path=path):
                self.assertFalse(lint.selected([path], inputs))

    def test_without_a_list_or_a_base_it_runs(self) -> None:
        self.assertIsNone(lint.build_inputs(self.root))
        self.assertTrue(lint.selected(["README.md"], None))
        self.built()
        self.assertTrue(lint.selected(None, lint.build_inputs(self.root)))

    def test_a_list_older_than_the_build_script_is_no_list(self) -> None:
        self.built()
        script = self.root / "rust/obs-c-oracle/build.rs"
        script.parent.mkdir(parents=True)
        script.write_text("", encoding="utf-8")
        os.utime(self.builds / "run/run/stdout", (1, 1))
        self.assertIsNone(lint.build_inputs(self.root))


class LaneTest(unittest.TestCase):
    """client-lint compiles with both compilers, the lint job of a pull request with GCC 13."""

    def lanes(self, inputs: set[str] | None, changed: list[str] | None, clang: bool) -> list[str]:
        with mock.patch.object(lint, "build_inputs", return_value=inputs), \
                mock.patch.object(lint, "lint_gcc") as gcc, mock.patch.object(lint, "lint_clang") as cl, \
                mock.patch("builtins.print"):
            lint.lint(changed, mock.Mock(), clang=clang)
        return ["gcc"] * gcc.call_count + ["clang-cl"] * cl.call_count

    def test_the_compilers_of_each_lane(self) -> None:
        self.assertEqual(self.lanes({"libobs"}, ["libobs/obs.c.h"], True), ["gcc", "clang-cl"])
        self.assertEqual(self.lanes({"libobs"}, ["libobs/obs.c.h"], False), ["gcc"])
        self.assertEqual(self.lanes({"libobs"}, ["README.md"], True), [])

    def test_client_lint_calls_it(self) -> None:
        for host, calls in ((lint.LINUX, 1), ("aarch64-apple-darwin", 0)):
            with self.subTest(host=host), mock.patch.object(local_gate, "client_host", return_value=host), \
                    mock.patch.object(local_gate, "lane_lint"), mock.patch.object(local_gate, "soldr_dylint"), \
                    mock.patch.object(local_gate, "cross_lint"), mock.patch("builtins.print"), \
                    mock.patch.object(local_gate, "changed_since_master", return_value=["a.c"]), \
                    mock.patch.object(lint, "lint") as step:
                local_gate.lane_client_lint(False)
            self.assertEqual(step.mock_calls, [mock.call(["a.c"], local_gate.soldr_cargo, clang=True)] * calls)

    def test_the_pull_request_diff_is_against_its_base(self) -> None:
        with mock.patch.object(lint.subprocess, "run",
                               return_value=subprocess.CompletedProcess([], 0, "libobs/obs.c.h\n", "")) as run:
            self.assertEqual(lint.ci_changes("abc"), ["libobs/obs.c.h"])
        self.assertEqual([call.args[0][-1] for call in run.mock_calls], ["abc", "HEAD"])
        self.assertTrue(all(call.kwargs["check"] for call in run.mock_calls))


class CompilerTest(unittest.TestCase):
    def test_another_gcc_fails(self) -> None:
        """GCC 15 does not report #7926."""
        for version, good in (("13.3.0", True), ("15.2.0", False), ("130.1", False), ("", False)):
            with self.subTest(version=version), mock.patch.object(
                    lint.subprocess, "run", return_value=subprocess.CompletedProcess([], 0, version + "\n", "")):
                if good:
                    lint.require_gcc_13("gcc")
                else:
                    with self.assertRaisesRegex(SystemExit, "GCC 13"):
                        lint.require_gcc_13("gcc")

    def test_a_missing_compiler_or_header_fails(self) -> None:
        with self.assertRaisesRegex(SystemExit, "no compiler"):
            lint.existing_compiler("")
        with self.assertRaisesRegex(SystemExit, "no compiler"):
            lint.existing_compiler("/nonexistent/gcc")
        with mock.patch.object(lint, "STANDINS", Path("/nonexistent")):
            with self.assertRaisesRegex(SystemExit, "uuid.h"):
                lint.gcc_flags()

    def test_a_compiler_that_misses_a_known_case_fails(self) -> None:
        quiet = subprocess.CompletedProcess([], 0, "", "")
        with mock.patch.object(lint.subprocess, "run", return_value=quiet):
            with self.assertRaisesRegex(SystemExit, "flag.c"):
                lint.require_reports("cc", ["-O2"], ("flag.c",))

    def test_the_standins_reach_only_this_step(self) -> None:
        tracked = subprocess.run(["git", "grep", "-l", "ci/uninitialized[/\"']"], cwd=lint.ROOT, capture_output=True,
                                 text=True).stdout.split()
        self.assertLessEqual(set(tracked), {"ci/uninitialized_lint.py", "ci/test_uninitialized_lint.py"})


if __name__ == "__main__":
    unittest.main()
