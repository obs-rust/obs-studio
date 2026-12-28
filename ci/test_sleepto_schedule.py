"""Check the generated CTest scheduling contract for test_sleepto_deadline (#7504).

The test asserts a 10 ms wall-clock bound on os_sleepto_ns. Beside the
parallel Tier 2 suite, the job's CPU quota throttles the woken thread for
tens of milliseconds (45 ms on master push run 51041134012), so it must run
with no sibling test sharing the quota.
"""
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parent.parent


@unittest.skipUnless(shutil.which("cmake") and shutil.which("ctest") and shutil.which("cc"),
                     "requires CMake, CTest and a C compiler")
class SleeptoScheduling(unittest.TestCase):
    def test_deadline_test_runs_serial(self):
        # Configure the real registration with stand-in link targets. No OBS
        # compilation or change to the C test's assertions is needed.
        with tempfile.TemporaryDirectory() as scratch:
            source = Path(scratch)
            (source / "placeholder.c").write_text("int placeholder;\n")
            (source / "test_sleepto_deadline.c").write_text("int main(void) { return 0; }\n")
            registration = ROOT / "test/cmocka/tests.d/test_sleepto_deadline.cmake"
            (source / "CMakeLists.txt").write_text(
                'cmake_minimum_required(VERSION 3.28)\n'
                'project(schedule_probe C)\nenable_testing()\n'
                'set(OS_LINUX TRUE)\n'
                'add_library(core STATIC placeholder.c)\n'
                'add_library(OBS::libobs ALIAS core)\n'
                'add_library(threads INTERFACE)\n'
                'add_library(Threads::Threads ALIAS threads)\n'
                'add_custom_target(cmocka-tests)\n'
                f'include("{registration.as_posix()}")\n'
                f'include("{ROOT.as_posix()}/test/cmocka/parallel-environment.cmake" OPTIONAL)\n'
            )
            build = source / "build"
            configured = subprocess.run(["cmake", "-S", str(source), "-B", str(build)],
                                        capture_output=True, text=True)
            self.assertEqual(configured.returncode, 0, configured.stdout + configured.stderr)
            result = subprocess.run(["ctest", "--test-dir", str(build), "--show-only=json-v1"],
                                    capture_output=True, text=True, check=True)
            tests = json.loads(result.stdout)["tests"]
            self.assertEqual([test["name"] for test in tests], ["test_sleepto_deadline"])
            properties = {p["name"]: p["value"] for p in tests[0].get("properties", [])}
            self.assertTrue(properties.get("RUN_SERIAL"),
                            "the 10 ms deadline bound fails under the parallel suite's CPU quota")


if __name__ == "__main__":
    unittest.main()
