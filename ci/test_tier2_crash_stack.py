#!/usr/bin/env -S uv run --script
"""A Tier 2 test that ends with a signal leaves its stack in the log (#7674).

cmocka catches the signal itself, prints one line and leaves, so there was
neither a stack nor a core file. The harness preloads crash-stack.c, and
crash_stacks.py turns the addresses into names. This runs both on a disposable
program that installs its crash handler as cmocka does.

    uv run python -m unittest ci/test_tier2_crash_stack.py
"""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from host_platform import is_linux

ROOT = Path(__file__).resolve().parent.parent
TOOLS = ROOT / "rust" / "tools" / "linux-validate"

# cmocka 2.0.2: _cmocka_run_group_tests() installs the handler, and the handler
# prints this line and leaves the test.
FIXTURE = """\
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

static void exception_handler(int sig)
{
	fprintf(stderr, "Test failed with exception: %s(%d)\\n", strsignal(sig), sig);
	_exit(3);
}

__attribute__((noinline)) static void group_setup(volatile int *p)
{
	*p = 1;
}

int main(int argc, char **argv)
{
	signal(SIGSEGV, exception_handler);
	if (argc > 1 && strcmp(argv[1], "crash") == 0)
		group_setup((int *)(uintptr_t)8);
	if (argc > 1 && strcmp(argv[1], "assert") == 0) {
		fprintf(stderr, "0x1 != 0x2\\n[  FAILED  ] a_case\\n");
		return 1;
	}
	/* the handler before it is given back, as cmocka does at the end */
	return signal(SIGSEGV, SIG_DFL) == exception_handler ? 0 : 4;
}
"""


@unittest.skipUnless(is_linux() and shutil.which("cc") and shutil.which("addr2line"),
                     "needs Linux with cc and addr2line, as the Tier 2 runners have")
class CrashStack(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tmp.cleanup)
        cls.dir = Path(tmp.name)
        (cls.dir / "fixture.c").write_text(FIXTURE, encoding="utf-8")
        cls.preload = cls.dir / "crash-stack.so"
        subprocess.run([sys.executable, TOOLS / "crash_stacks.py", "build", cls.preload], check=True)

    def build(self, *flags: str) -> Path:
        program = self.dir / ("fixture" + "".join(flags).replace("=", "-"))
        subprocess.run(["cc", "-g1", "-O1", *flags, self.dir / "fixture.c", "-o", program], check=True)
        return program

    def run_fixture(self, program: Path, what: str) -> tuple[int, str]:
        env = {**os.environ, "LD_PRELOAD": str(self.preload), "LD_LIBRARY_PATH": "/build/libobs-c-reference"}
        env.pop("ASAN_OPTIONS", None)
        run = subprocess.run([program, what], env=env, capture_output=True, text=True, check=False)
        return run.returncode, run.stderr

    def symbolized(self, log: str) -> str:
        path = self.dir / "ctest.log"
        path.write_text(log, encoding="utf-8")
        return subprocess.run([sys.executable, TOOLS / "crash_stacks.py", "report", path],
                              capture_output=True, text=True, check=True).stdout

    def check_crash(self, program: Path) -> None:
        status, log = self.run_fixture(program, "crash")
        self.assertEqual(status, 3, log)  # as without the preload
        self.assertIn("Test failed with exception", log)
        self.assertNotIn("[ RUN", log)
        out = self.symbolized(log)
        self.assertIn(str(program), out)
        self.assertIn("/build/libobs-c-reference", out)
        self.assertIn("signal 11", out)
        self.assertRegex(out, r"group_setup .*fixture\.c:\d+")
        self.assertRegex(out, r"main .*fixture\.c:\d+")

    def test_a_crash_in_the_setup_names_its_function(self) -> None:
        self.check_crash(self.build())

    def test_an_asan_program_runs_and_crashes_the_same_way(self) -> None:
        program = self.build("-fsanitize=address")
        self.assertEqual(self.run_fixture(program, "pass"), (0, ""))
        self.check_crash(program)

    def test_a_program_started_with_a_relative_path(self) -> None:
        program = self.build()
        run = subprocess.run([f"./{program.name}", "crash"], cwd=self.dir, capture_output=True, text=True, check=False,
                             env={**os.environ, "LD_PRELOAD": str(self.preload)})
        self.assertRegex(self.symbolized(run.stderr), r"group_setup .*fixture\.c:\d+")

    def test_a_failed_assertion_has_no_stack(self) -> None:
        status, log = self.run_fixture(self.build(), "assert")
        self.assertEqual(status, 1)
        self.assertNotIn("crash-stack", log)
        self.assertEqual(self.symbolized(log), "")

    def test_a_passing_program_prints_nothing(self) -> None:
        self.assertEqual(self.run_fixture(self.build(), "pass"), (0, ""))

    def test_a_ctest_log_with_prefixes_and_two_crashes(self) -> None:
        _, log = self.run_fixture(self.build(), "crash")
        out = self.symbolized("497/1435 Test #736: x ***Failed\n" + log + "498/1435 Test #737: y Passed\n" + log)
        self.assertEqual(len(re.findall(r"group_setup .*fixture\.c", out)), 2)


class Harness(unittest.TestCase):
    def test_every_part_of_the_run_has_the_preload_and_the_report(self) -> None:
        text = (TOOLS / "validate.sh").read_text(encoding="utf-8")
        self.assertIn("crash_stacks.py\" build", text)
        self.assertRegex(text, r'mode_env\+=\(LD_PRELOAD="\$crash_stack"\)')
        self.assertRegex(text, r'serial_env_args\+=\(--env "LD_PRELOAD=\$crash_stack"\)')
        # before the first exit for a failed test
        self.assertLess(text.index("crash_stacks.py\" report"), text.index('[ "$serial_status" -eq 0 ] || exit'))


if __name__ == "__main__":
    unittest.main()
