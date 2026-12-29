#!/usr/bin/env -S uv run --script
"""A Tier 2 test that runs out of time leaves the stacks of its threads (#7726).

CTest killed such a test at once, so the log did not say what it was waiting for.
Now CTest sends a signal first, and the preloaded crash-stack.c answers it with
one stack for each thread. This runs all of it on a disposable CTest project whose
test waits in three ways: for a thread, for a mutex and for a condition.

    uv run python -m unittest ci/test_tier2_timeout_stacks.py
"""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

from host_platform import is_linux

ROOT = Path(__file__).resolve().parent.parent
TOOLS = ROOT / "rust" / "tools" / "linux-validate"

FIXTURE = """\
#define _GNU_SOURCE
#include <pthread.h>
#include <signal.h>
#include <string.h>
#include <unistd.h>

static pthread_mutex_t held = PTHREAD_MUTEX_INITIALIZER;
static pthread_mutex_t free_one = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t never = PTHREAD_COND_INITIALIZER;

static void *wants_the_mutex(void *arg)
{
	pthread_mutex_lock(&held);
	return arg;
}

static void *wants_the_condition(void *arg)
{
	pthread_mutex_lock(&free_one);
	for (;;)
		pthread_cond_wait(&never, &free_one);
	return arg;
}

static void *takes_no_signals(void *arg)
{
	sigset_t all;
	sigfillset(&all);
	pthread_sigmask(SIG_BLOCK, &all, NULL);
	for (;;)
		pause();
	return arg;
}

__attribute__((noinline)) static void waits_for_the_thread(pthread_t thread)
{
	pthread_join(thread, NULL);
	__asm__ volatile("");
}

int main(int argc, char **argv)
{
	if (argc > 1 && strcmp(argv[1], "pass") == 0)
		return 0;
	pthread_t threads[3];
	/* as many as the software renderer has on a large machine */
	for (int i = 0; i < 64; i++)
		pthread_create(&threads[0], NULL, takes_no_signals, NULL);
	pthread_mutex_lock(&held);
	pthread_create(&threads[0], NULL, takes_no_signals, NULL);
	pthread_setname_np(threads[0], "deaf");
	pthread_create(&threads[1], NULL, wants_the_condition, NULL);
	pthread_create(&threads[2], NULL, wants_the_mutex, NULL);
	waits_for_the_thread(threads[2]);
	return 0;
}
"""

# As test_pulse_monitor_device.py does: the test is a child of the command.
WRAPPER = """\
import subprocess, sys
sys.exit(subprocess.run(sys.argv[1:]).returncode)
"""

PROJECT = """\
cmake_minimum_required(VERSION 3.28)
project(fixture LANGUAGES NONE)
enable_testing()
add_test(NAME hangs COMMAND "{program}" hang)
add_test(NAME wrapped COMMAND "{python}" "{wrapper}" "{program}" hang)
add_test(NAME passes COMMAND "{program}" pass)
set_tests_properties(hangs wrapped PROPERTIES TIMEOUT 1)
include("{root}/test/cmocka/timeout-stacks.cmake" OPTIONAL)
"""

WAITS = ("waits_for_the_thread", "wants_the_mutex", "wants_the_condition")


@unittest.skipUnless(is_linux() and all(map(shutil.which, ("cc", "addr2line", "cmake", "ctest"))),
                     "needs Linux with cc, addr2line and CMake, as the Tier 2 runners have")
class TimeoutStacks(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tmp.cleanup)
        cls.dir = Path(tmp.name)
        cls.program = cls.dir / "fixture"
        cls.wrapper = cls.dir / "wrapper.py"
        cls.wrapper.write_text(WRAPPER, encoding="utf-8")
        (cls.dir / "fixture.c").write_text(FIXTURE, encoding="utf-8")
        subprocess.run(["cc", "-g1", "-O1", "-pthread", cls.dir / "fixture.c", "-o", cls.program], check=True)
        cls.preload = cls.dir / "crash-stack.so"
        subprocess.run([sys.executable, TOOLS / "crash_stacks.py", "build", cls.preload], check=True)
        cls.env = {**os.environ, "LD_PRELOAD": str(cls.preload)}

    def ctest(self, name: str, stacks: str = "ON") -> str:
        """The log of a CTest run of one test, with the report after it."""
        source = self.dir / f"source-{name}-{stacks}"
        source.mkdir()
        (source / "CMakeLists.txt").write_text(
            PROJECT.format(program=self.program, python=sys.executable, wrapper=self.wrapper, root=ROOT),
            encoding="utf-8")
        build = self.dir / f"build-{name}-{stacks}"
        subprocess.run(["cmake", "-S", source, "-B", build, f"-DOBS_TEST_TIMEOUT_STACKS={stacks}"],
                       check=True, capture_output=True)
        run = subprocess.run(["ctest", "--test-dir", build, "--output-on-failure", "-R", f"^{name}$"],
                             env=self.env, capture_output=True, text=True, check=False)
        return run.stdout + self.report(run.stdout)

    def report(self, log: str) -> str:
        path = self.dir / "ctest.log"
        path.write_text(log, encoding="utf-8")
        return subprocess.run([sys.executable, TOOLS / "crash_stacks.py", "report", path],
                              capture_output=True, text=True, check=True).stdout

    def check_waits(self, log: str) -> None:
        for function in WAITS:
            self.assertRegex(log, rf"{function} .*fixture\.c:\d+", log)
        self.assertRegex(log, r"pthread_cond_wait", log)

    def left_over(self) -> list[str]:
        """The fixture's processes that still run."""
        time.sleep(0.2)
        run = subprocess.run(["pgrep", "-f", f"^{re.escape(str(self.program))} hang"], capture_output=True,
                             text=True, check=False)
        return run.stdout.split()

    def test_a_hanging_test_names_what_each_thread_waits_for(self) -> None:
        log = self.ctest("hangs")
        self.assertRegex(log, r"hangs .*\*\*\*Timeout")
        self.check_waits(log)
        # a thread that takes no signals is named at least
        self.assertRegex(log, r"thread \d+ \(deaf\).*no answer")
        self.assertEqual(len(re.findall(r"  thread .*no answer", log)), 65)
        self.assertEqual(self.left_over(), [])

    def test_a_test_behind_a_wrapper(self) -> None:
        log = self.ctest("wrapped")
        self.assertRegex(log, r"wrapped .*\*\*\*Timeout")
        self.check_waits(log)
        self.assertEqual(self.left_over(), [])

    def test_a_passing_test_prints_nothing(self) -> None:
        self.assertNotIn("crash-stack", self.ctest("passes"))

    def test_nothing_changes_without_the_option(self) -> None:
        log = self.ctest("hangs", stacks="OFF")
        self.assertRegex(log, r"hangs .*\*\*\*Timeout")
        self.assertNotIn("crash-stack", log)

    def test_the_serial_part_prints_whole_stacks(self) -> None:
        registry = self.dir / "registry.json"
        logs = self.dir / "logs"
        script = ("import importlib.util, sys, json\n"
                  "from pathlib import Path\n"
                  "from types import SimpleNamespace\n"
                  "spec = importlib.util.spec_from_file_location('serial_runner', sys.argv[1])\n"
                  "runner = importlib.util.module_from_spec(spec)\n"
                  "spec.loader.exec_module(runner)\n"
                  "test = json.loads(Path(sys.argv[2]).read_text())\n"
                  "logs = Path(sys.argv[3]); logs.mkdir()\n"
                  "args = SimpleNamespace(xvfb='', env=['LD_PRELOAD=' + sys.argv[4]])\n"
                  "import os\n"
                  "started = runner.start_test(test, sorted(os.sched_getaffinity(0))[:1], args, logs)\n"
                  "sys.exit(runner.collect([started], 1.0))\n")
        registry.write_text('{"name": "hangs", "command": ["%s", "hang"]}' % self.program, encoding="utf-8")
        run = subprocess.run([sys.executable, "-c", script, TOOLS / "serial-runner.py", registry, logs, self.preload],
                             capture_output=True, text=True, check=False)
        self.assertEqual(run.returncode, 1, run.stderr)
        self.assertIn("hangs: FAIL (timeout", run.stdout)
        self.check_waits(run.stdout + self.report(run.stdout))
        self.assertEqual(self.left_over(), [])


class Harness(unittest.TestCase):
    def test_only_the_harness_that_preloads_the_library_asks_for_the_signal(self) -> None:
        self.assertIn("-DOBS_TEST_TIMEOUT_STACKS=ON", (TOOLS / "validate.sh").read_text(encoding="utf-8"))
        cmake = (ROOT / "test" / "cmocka" / "CMakeLists.txt").read_text(encoding="utf-8")
        self.assertIn("timeout-stacks.cmake", cmake)


if __name__ == "__main__":
    unittest.main()
