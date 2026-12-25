#!/usr/bin/env -S uv run --script
"""rust/tools/sanitize/triage.py: LeakSanitizer reports.

    uv run python -m unittest ci/test_sanitize_triage.py

A leak allocated inside a library's one-time initialization that was unloaded
before LeakSanitizer reported (every frame above OBS's own is
`(<unknown module>)` or pthread_once; the OpenGL driver under gs_create) is
not an OBS finding: it is listed as external, not counted. Each leak in a
report is triaged on its own, so a real OBS leak next to it still counts.

Exit 77 is ctest's skip code, not a failure. A test in KNOWN is listed, not
counted: its exit and its sanitizer reports. The list keeps itself honest
(#3238): every bug entry names its issue, a known bug that ran clean is a
finding (the fix must drop its entry), a tool limitation that ran clean is
listed, and the known list comes first in the summary.

A frame in valgrind's own replacement functions
(`/usr/src/valgrind*/memcheck/../shared/vg_replace_strmem.c`) is not an OBS
frame, although its path has `shared/` in it (#4045). Nor is a test's own
interposer of a libc pthread function (test_pthread_init_failures): a driver
race under it stays external (#7020).

A ported Rust function in libobs.so has no source line in an ASan stack, only
its module (`libobs/libobs.so.30+0x...`). It is still OBS's first frame: a
driver allocation under it (`<unknown module>` frames only) is external, as it
is under gs_create (#6025).

A test that a sanitizer killed, or that ended before cmocka was done, is a
finding although its exit code is 0 (#7904).

A non-zero exit of the app launch is a finding, unless it only repeats a
report of the sanitizer (#7910).
"""

import contextlib
import importlib.util
import io
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent
TRIAGE = ROOT / "rust/tools/sanitize/triage.py"

DRIVER_LEAK = """\
Direct leak of 128 byte(s) in 1 object(s) allocated from:
    #0 0x78f44f328e9f in realloc ../../../../src/libsanitizer/asan/asan_malloc_linux.cpp:81
    #1 0x74f439a65216  (<unknown module>)
    #2 0x78f44d8b14bb in __pthread_once_slow nptl/pthread_once.c:116
    #3 0x78f44d8b1538 in ___pthread_once nptl/pthread_once.c:143
    #4 0x74f43c3335aa  (<unknown module>)
    #5 0x78f44e97c5f2 in gs_create /home/runner/work/obs-studio/obs-studio/libobs/graphics/graphics.c.h:232
    #6 0x78f44e804248 in obs_init_graphics /home/runner/work/obs-studio/obs-studio/libobs/obs.c.h:234

"""
OBS_LEAK = """\
Direct leak of 64 byte(s) in 1 object(s) allocated from:
    #0 0x7b7254b29ddf in malloc ../../../../src/libsanitizer/asan/asan_malloc_linux.cpp:67
    #1 0x7b725428f712 in bmalloc (/build/libobs/libobs.so.30+0x68f712)
    #2 0x7b72540e7b16 in obs_canvas_insert_source /home/runner/work/obs-studio/obs-studio/libobs/obs-canvas.c.h:330

"""
# The OpenGL driver allocating while a ported Rust function uploads a frame:
# the first OBS frame has no source line, only libobs.so's path (#6025).
RUST_DRIVER_LEAK = """\
Indirect leak of 56 byte(s) in 1 object(s) allocated from:
    #0 0x784546d29bdf in calloc ../../../../src/libsanitizer/asan/asan_malloc_linux.cpp:74
    #1 0x74452e5007a0  (<unknown module>)
    #2 0x74452df7c5cb  (<unknown module>)
    #3 0x744530565687  (<unknown module>)
    #4 0x7845463df163 in _RINvNtCsl2CA9roJFVj_10obs_source14async_textures21update_async_texturesNtNtNtB4_3ffi21source_async_textures6LibobsEB4_ (/build/.sanitize/build-asan/libobs/libobs.so.30+0x3df163)
    #5 0x57103e5e6e8b in ffmpeg_source_activate /build/plugins/obs-ffmpeg/obs-ffmpeg-source.c.h:674

"""
# The same driver leak in the app launch, which loads libobs from the rundir
# (asan.73051 of the nightly of 2026-12-24, shortened).
LAUNCH_DRIVER_LEAK = """\
Direct leak of 128 byte(s) in 1 object(s) allocated from:
    #0 0x7f0fec928e9f in realloc ../../../../src/libsanitizer/asan/asan_malloc_linux.cpp:81
    #1 0x7b0fc2eae666  (<unknown module>)
    #2 0x7b0fc2eaeb46  (<unknown module>)
    #3 0x7f0fe60b15bb in __pthread_once_slow nptl/pthread_once.c:116
    #4 0x7f0fe60b1638 in ___pthread_once nptl/pthread_once.c:143
    #5 0x7b0fc31ef316  (<unknown module>)
    #17 0x7f0fe83b264f in _RINvNtCslekHqWq2DU5_12obs_graphics7context6createNtNtNtB4_3ffi7context4LiveEB4_ (/home/runner/work/obs-studio/obs-studio/.sanitize/build-asan/rundir/RelWithDebInfo/lib/libobs.so.30+0x3b264f)
    #19 0x7f0fe834e59f in obs_init_graphics (/home/runner/work/obs-studio/obs-studio/.sanitize/build-asan/rundir/RelWithDebInfo/lib/libobs.so.30+0x34e59f)
    #22 0x55bfacc74b15 in AttemptToResetVideo /home/runner/work/obs-studio/obs-studio/frontend/widgets/OBSBasic.cpp.hpp:1411

"""
LAUNCH_RUST_LEAK = """\
Direct leak of 32 byte(s) in 1 object(s) allocated from:
    #0 0x7f0fec929ddf in malloc ../../../../src/libsanitizer/asan/asan_malloc_linux.cpp:67
    #1 0x7f0fe834e59f in obs_init_graphics (/home/runner/work/obs-studio/obs-studio/.sanitize/build-asan/rundir/RelWithDebInfo/lib/libobs.so.30+0x34e59f)
    #2 0x55bfacc74b15 in AttemptToResetVideo /home/runner/work/obs-studio/obs-studio/frontend/widgets/OBSBasic.cpp.hpp:1411

"""
UBSAN_ERROR = "/home/runner/work/obs-studio/obs-studio/libobs/obs-canvas.c.h:330:5: runtime error: signed integer overflow\n"
# The *_OPTIONS of sanitize.py each name a log_path that ends in the kind.
SANITIZER_LOGS = ("asan", "ubsan", "tsan")
# A real leak whose allocator sits under a Rust frame in libobs.so.
RUST_OBS_LEAK = """\
Direct leak of 32 byte(s) in 1 object(s) allocated from:
    #0 0x784546d29bdf in malloc ../../../../src/libsanitizer/asan/asan_malloc_linux.cpp:67
    #1 0x7845463df163 in _RNvNtCsl2CA9roJFVj_10obs_source5frame9new_frame (/build/.sanitize/build-asan/libobs/libobs.so.30+0x3df163)
    #2 0x57103e5e6e8b in ffmpeg_source_activate /build/plugins/obs-ffmpeg/obs-ffmpeg-source.c.h:674

"""
ASAN_ERROR = """\
=================================================================
==1==ERROR: AddressSanitizer: heap-use-after-free on address 0x7bf1a8de0011 at pc 0x55d1 bp 0x7ffd sp 0x7ffd
READ of size 1 at 0x7bf1a8de0011 thread T0
    #0 0x55d1c1b2a1f4 in obs_canvas_insert_source /home/runner/work/obs-studio/obs-studio/libobs/obs-canvas.c.h:330

"""
HEADER = "=================================================================\n==1==ERROR: LeakSanitizer: detected memory leaks\n\n"


GLIB_RACE = """\
==================
WARNING: ThreadSanitizer: data race (pid=1)
  Write of size 8 at 0x72080000b280 by thread T4:
    #0 free ../../../../src/libsanitizer/tsan/tsan_interceptors_posix.cpp:735 (libtsan.so.2+0x8ccc3)
    #1 <null> <null> (libglib-2.0.so.0+0x5e9c2)

  Previous write of size 8 at 0x72080000b280 by thread T1:
    #0 malloc ../../../../src/libsanitizer/tsan/tsan_interceptors_posix.cpp:670 (libtsan.so.2+0x8d41c)
    #1 g_malloc <null> (libglib-2.0.so.0+0x679a9)

SUMMARY: ThreadSanitizer: data race (/usr/lib/x86_64-linux-gnu/libglib-2.0.so.0+0x5e9c2)
==================
"""
OBS_RACE = """\
==================
WARNING: ThreadSanitizer: data race (pid=1)
  Read of size 8 at 0x7208000a0000 by thread T2:
    #0 obs_source_video_tick /home/runner/work/obs-studio/obs-studio/libobs/obs-source.c.h:1409 (libobs.so.30+0x1)

  Previous write of size 8 at 0x7208000a0000 by thread T1:
    #0 free ../../../../src/libsanitizer/tsan/tsan_interceptors_posix.cpp:735 (libtsan.so.2+0x8ccc3)
    #1 <null> <null> (libglib-2.0.so.0+0x5e9c2)

SUMMARY: ThreadSanitizer: data race libobs/obs-source.c.h:1409 in obs_source_video_tick
==================
"""

INTERPOSED_RACE = """\
==================
WARNING: ThreadSanitizer: data race (pid=1)
  Write of size 1 at 0x722000010010 by thread T18:
    #0 pthread_mutex_destroy ../../../../src/libsanitizer/tsan/tsan_interceptors_posix.cpp:1415 (libtsan.so.2+0x58f51)
    #1 pthread_mutex_destroy /home/runner/work/obs-studio/obs-studio/test/cmocka/test_pthread_init_failures.c:171 (test_pthread_init_failures+0x5c46)
    #2 <null> <null> (libgallium-26.2.4-1ubuntu1~26.04.1.so+0xa1687f)
    #3 obs_graphics_present_flush /home/runner/work/obs-studio/obs-studio/libobs/graphics/present-entrypoints-fields.c.h:73 (libobs.so.30+0x30e9d9)

  Previous atomic read of size 1 at 0x722000010010 by thread T8:
    #0 pthread_mutex_lock ../../../../src/libsanitizer/tsan/tsan_interceptors_posix.cpp:1424 (libtsan.so.2+0x5c08a)
    #1 <null> <null> (libgallium-26.2.4-1ubuntu1~26.04.1.so+0x6f79ac)

SUMMARY: ThreadSanitizer: data race test/cmocka/test_pthread_init_failures.c:171 in pthread_mutex_destroy
==================
"""
INTERPOSED_OBS_RACE = """\
==================
WARNING: ThreadSanitizer: data race (pid=1)
  Write of size 1 at 0x722000010010 by thread T18:
    #0 pthread_mutex_destroy ../../../../src/libsanitizer/tsan/tsan_interceptors_posix.cpp:1415 (libtsan.so.2+0x58f51)
    #1 pthread_mutex_destroy /home/runner/work/obs-studio/obs-studio/test/cmocka/test_pthread_init_failures.c:171 (test_pthread_init_failures+0x5c46)
    #2 os_event_destroy /home/runner/work/obs-studio/obs-studio/libobs/util/threading-posix.c.h:50 (libobs.so.30+0x1)

  Previous atomic read of size 1 at 0x722000010010 by thread T8:
    #0 pthread_mutex_lock ../../../../src/libsanitizer/tsan/tsan_interceptors_posix.cpp:1424 (libtsan.so.2+0x5c08a)
    #1 os_event_wait /home/runner/work/obs-studio/obs-studio/libobs/util/threading-posix.c.h:62 (libobs.so.30+0x2)

SUMMARY: ThreadSanitizer: data race test/cmocka/test_pthread_init_failures.c:171 in pthread_mutex_destroy
==================
"""
TEST_RACE = """\
==================
WARNING: ThreadSanitizer: data race (pid=1)
  Write of size 8 at 0x7208000a0000 by thread T1:
    #0 apply_gate /home/runner/work/obs-studio/obs-studio/test/cmocka/test_source_muted_volume.c:182 (test_source_muted_volume+0x1)

  Previous read of size 8 at 0x7208000a0000 by thread T2:
    #0 free ../../../../src/libsanitizer/tsan/tsan_interceptors_posix.cpp:735 (libtsan.so.2+0x8ccc3)
    #1 <null> <null> (libglib-2.0.so.0+0x5e9c2)

SUMMARY: ThreadSanitizer: data race test/cmocka/test_source_muted_volume.c:182 in apply_gate
==================
"""


# ThreadSanitizer ending a process by one of its own checks, exit code 0: the
# end-capture thread overlap of #7705 (#7904). Shortened, with the CI checkout path.
TSAN_CRASH = """\
ThreadSanitizer: CHECK failed: sanitizer_thread_registry.cpp:186 "((live_.try_emplace(user_id, tid).second)) != (0)" (0x0, 0x0) (tid=408665)
    #0 __tsan::CheckUnwind() ../../../../src/libsanitizer/tsan/tsan_rtl.cpp:696 (libtsan.so.2+0xaeb9a) (BuildId: 2166df8c8dbf4187aab26ede687581333ee4fcec)
    #1 __sanitizer::CheckFailed(char const*, int, char const*, unsigned long long, unsigned long long) ../../../../src/libsanitizer/sanitizer_common/sanitizer_termination.cpp:86 (libtsan.so.2+0xee350) (BuildId: 2166df8c8dbf4187aab26ede687581333ee4fcec)
    #5 pthread_create ../../../../src/libsanitizer/tsan/tsan_interceptors_posix.cpp:1117 (libtsan.so.2+0x5cc52) (BuildId: 2166df8c8dbf4187aab26ede687581333ee4fcec)
    #6 obs_output_end_data_capture_entry_create_end_thread /home/runner/work/obs-studio/obs-studio/libobs/obs-output-end-data-capture-fields.c.h:162 (libobs.so.30+0x478740) (BuildId: 9e10a2a913ed8814c97183b7210c3de1211277af)

"""
# The same without a stack, as the deadlock detector's checks print it.
TSAN_CRASH_NO_STACK = """\
ThreadSanitizer: CHECK failed: sanitizer_deadlock_detector1.cpp:166 "((!dd.isHeld(&lt->dd, m->id))) != (0)" (0x0, 0x0) (tid=2867161)
"""
# The log of test_ws_batch_order in the nightly of 2026-12-24 (run 51603100553).
CMOCKA_CUT_OFF = """\
[==========] tests: Running 5 test(s).
[ RUN      ] test_parallel_slow_first
[       OK ] test_parallel_slow_first
[ RUN      ] test_parallel_reverse_finish
"""
CMOCKA_DONE = """\
[==========] tests: Running 1 test(s).
[ RUN      ] test_one
[       OK ] test_one
[==========] tests: 1 test(s) run.
[  PASSED  ] 1 test(s).
"""


def log_kind(tool):
    """What sanitize.py names a log after: both TSan passes write `tsan`."""
    return "tsan" if tool == "tsan-rust" else tool


def triage_run(*leaks, tool="asan", text=None, test="test_x", summary=None, log=None, app=None, app_exit=None):
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp) / tool
        (out / "tests").mkdir(parents=True)
        (out / "tests" / "summary.txt").write_text(summary if summary is not None else f"{test} exit=0\n")
        if leaks or text is not None:
            (out / "tests" / f"{test}.{log_kind(tool)}.1").write_text(text if text is not None else HEADER + "".join(leaks))
        if log is not None:
            (out / "tests" / f"{test}.log").write_text(log)
        if app is not None:
            (out / ("app.vg.log" if tool == "valgrind" else f"{log_kind(tool)}.1")).write_text(app)
        if app_exit is not None:
            (out / "app-exit.txt").write_text(app_exit + "\n")
        return subprocess.run(
            ["uv", "run", "--no-project", str(TRIAGE), str(out), "--fail-on-findings"],
            capture_output=True, text=True,
        )


def triage(*leaks, tool="asan", text=None, test="test_x", summary=None):
    run = triage_run(*leaks, tool=tool, text=text, test=test, summary=summary)
    return run.returncode, run.stdout


# Entries of each tracked kind, so their rules stay tested whatever the real
# list holds (its goal is zero entries).
SYNTHETIC_KNOWN = {
    ("asan", "test_known_bug"): ("bug", "a synthetic OBS bug (#1)"),
    ("asan", "test_known_upstream"): ("third-party", "a synthetic library leak (#2)"),
}


def load_triage():
    spec = importlib.util.spec_from_file_location("triage", TRIAGE)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def triage_with(known, *leaks, tool="asan", test="test_x", summary=None, text=None):
    """triage() in this process, with `known` added to the module's KNOWN."""
    module = load_triage()
    module.KNOWN = {**module.KNOWN, **known}
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp) / tool
        (out / "tests").mkdir(parents=True)
        (out / "tests" / "summary.txt").write_text(summary if summary is not None else f"{test} exit=0\n")
        if leaks or text is not None:
            (out / "tests" / f"{test}.{log_kind(tool)}.1").write_text(text if text is not None else HEADER + "".join(leaks))
        stdout = io.StringIO()
        code = 0
        with mock.patch.object(sys, "argv", ["triage.py", str(out), "--fail-on-findings"]), \
                contextlib.redirect_stdout(stdout):
            try:
                module.main()
            except SystemExit as exit_:
                code = exit_.code
        return code, stdout.getvalue()


class IncompleteRunTest(unittest.TestCase):
    """A pass that the job's time limit stopped reports what it ran (#7001)."""

    def test_an_incomplete_run_says_so(self):
        summary = "# incomplete: 5 tests to run\ntest_x exit=0\ntest_y exit=1\n"
        _, text = triage(summary=summary)
        self.assertIn("**Unit tests:** 1/2 clean", text)
        self.assertIn("The run stopped early: 2 of 5 tests have a result.", text)

    def test_a_complete_run_does_not(self):
        _, text = triage()
        self.assertNotIn("stopped early", text)


class AnnotationTest(unittest.TestCase):
    """A failing triage names the report it acted on (#6128)."""

    def test_a_finding_gets_a_titled_error(self):
        run = triage_run(OBS_LEAK)
        self.assertEqual(run.returncode, 1, run.stdout)
        self.assertIn("::error title=asan: 1 finding::", run.stderr)
        self.assertIn("LeakSanitizer", run.stderr)
        self.assertIn("libobs/obs-canvas.c.h:330", run.stderr)

    def test_a_failed_unit_test_gets_a_titled_error(self):
        run = triage_run(summary="test_canvas exit=1\n")
        self.assertEqual(run.returncode, 1)
        self.assertIn("::error title=asan: 1 finding::", run.stderr)
        self.assertIn("test_canvas exited 1", run.stderr)

    def test_the_title_names_the_tool_and_count(self):
        module = load_triage()
        self.assertEqual(
            module.error_annotation("tsan", ["a", "b"], 2),
            "::error title=tsan: 2 findings::a; b. See the step summary and uploaded logs.",
        )

    def test_clean_triage_has_no_annotation(self):
        run = triage_run()
        self.assertEqual(run.returncode, 0, run.stdout)
        self.assertNotIn("::error", run.stderr)


class LeakTriageTest(unittest.TestCase):
    def test_unloaded_library_init_leak_is_external(self):
        code, md = triage(DRIVER_LEAK)
        self.assertEqual(code, 0, md)
        self.assertIn("External", md)
        self.assertIn("libobs/graphics/graphics.c.h:232", md)

    def test_obs_leak_next_to_it_still_counts(self):
        code, md = triage(DRIVER_LEAK, OBS_LEAK)
        self.assertEqual(code, 1, md)
        self.assertIn("libobs/obs-canvas.c.h:330", md)

    def test_driver_leak_under_a_rust_frame_is_external(self):
        code, md = triage(RUST_DRIVER_LEAK)
        self.assertEqual(code, 0, md)
        self.assertIn("External", md)

    def test_leak_allocated_by_a_rust_frame_still_counts(self):
        code, md = triage(RUST_DRIVER_LEAK, RUST_OBS_LEAK)
        self.assertEqual(code, 1, md)
        self.assertIn("Sanitizer reports in unit tests", md)


class DiedTest(unittest.TestCase):
    """TSan runs with exitcode=0 (#3701), and it also exits 0 when one of its
    own checks fails. Such a test counted as clean (#7904)."""

    def assert_one_finding(self, run, *messages):
        self.assertEqual(run.returncode, 1, run.stdout)
        self.assertIn("0/1 clean", run.stdout)
        self.assertIn(": 1 finding::", run.stderr)
        for message in messages:
            self.assertIn(message, run.stderr)

    def test_a_tsan_crash_counts(self):
        self.assert_one_finding(
            triage_run(tool="tsan", text=TSAN_CRASH),
            "test_x: killed by ThreadSanitizer (CHECK failed: sanitizer_thread_registry.cpp:186)",
            "libobs/obs-output-end-data-capture-fields.c.h:162",
        )

    def test_a_crash_without_a_stack_counts(self):
        """It follows an external race, which stays external."""
        run = triage_run(tool="tsan", text=GLIB_RACE + TSAN_CRASH_NO_STACK)
        self.assert_one_finding(run, "CHECK failed: sanitizer_deadlock_detector1.cpp:166")
        self.assertIn("External", run.stdout)

    def test_a_crash_right_after_a_race_counts(self):
        """No separator line between the two."""
        race = GLIB_RACE.rstrip("\n").removesuffix("=" * 18)
        self.assert_one_finding(triage_run(tool="tsan", text=race + TSAN_CRASH), "killed by ThreadSanitizer")

    def test_a_known_entry_does_not_hide_a_crash(self):
        known = {("tsan", "test_x"): ("bug", "a synthetic race (#1)")}
        code, md = triage_with(known, tool="tsan", text=TSAN_CRASH)
        self.assertEqual(code, 1, md)
        self.assertIn("killed by ThreadSanitizer", md)

    def test_an_app_crash_counts(self):
        run = triage_run(tool="tsan", app=TSAN_CRASH)
        self.assertEqual(run.returncode, 1, run.stdout)
        self.assertIn("app launch: killed by ThreadSanitizer", run.stderr)

    def test_a_test_that_ends_before_cmocka_is_done_counts(self):
        self.assert_one_finding(
            triage_run(tool="tsan", log=CMOCKA_CUT_OFF),
            "test_x ended with exit code 0 before cmocka was done, in test_parallel_reverse_finish",
        )

    def test_a_crash_that_cut_cmocka_off_counts_once(self):
        self.assert_one_finding(triage_run(tool="tsan", text=TSAN_CRASH, log=CMOCKA_CUT_OFF), "killed by ThreadSanitizer")

    def test_a_finished_test_is_clean(self):
        for log in (CMOCKA_DONE, CMOCKA_DONE * 2, "test_gpu_status_dialog: ok\n", ""):
            with self.subTest(log=log):
                run = triage_run(tool="tsan", log=log)
                self.assertEqual(run.returncode, 0, run.stdout)
                self.assertIn("1/1 clean", run.stdout)

    def test_a_death_by_signal_names_the_signal(self):
        """subprocess gives -11; xvfb-run and shells give 128 + 11."""
        for code in ("-11", "139"):
            with self.subTest(code=code):
                run = triage_run(tool="tsan", summary=f"test_x exit={code}\n", log=CMOCKA_CUT_OFF)
                self.assert_one_finding(run, f"test_x killed by SIGSEGV (exit {code})")

    def test_other_exits_read_as_before(self):
        for code in ("1", "124", "255"):
            with self.subTest(code=code):
                self.assert_one_finding(triage_run(tool="tsan", summary=f"test_x exit={code}\n"), f"test_x exited {code}")


class AppLaunchExitTest(unittest.TestCase):
    """A launch that failed without a sanitizer report had no finding (#7910)."""

    def assert_findings(self, run, count, *messages):
        self.assertEqual(run.returncode, 1 if count else 0, run.stdout)
        if count:
            self.assertIn(f": {count} finding{'s' if count > 1 else ''}::", run.stderr)
        for message in messages:
            self.assertIn(message, run.stderr)

    def test_a_failed_launch_counts(self):
        for tool in ("asan", "tsan", "valgrind"):
            for line, text in (
                ("app exit=1 (exited)", "app launch exited 1"),
                ("app exit=139 (exited)", "app launch killed by SIGSEGV (exit 139)"),
                ("app exit=-6 (closed)", "app launch killed by SIGABRT (exit -6)"),
            ):
                with self.subTest(tool=tool, line=line):
                    self.assert_findings(triage_run(tool=tool, app_exit=line), 1, text)

    def test_a_clean_launch_or_none_is_clean(self):
        for line in ("app exit=0 (exited)", None):
            with self.subTest(line=line):
                self.assert_findings(triage_run(app_exit=line), 0)

    def test_a_hang_counts_once(self):
        run = triage_run(app_exit="app exit=-9 (killed)")
        self.assert_findings(run, 1, "app launch hung (killed)")

    def test_an_exit_code_that_repeats_a_report_counts_once(self):
        """ASan exits 1 after a memory error, valgrind has its own code."""
        self.assert_findings(triage_run(app=ASAN_ERROR, app_exit="app exit=1 (exited)"), 1, "heap-use-after-free")
        self.assert_findings(triage_run(tool="valgrind", app=VG_STRMEM_FROM_OBS, app_exit="app exit=99 (exited)"), 1)
        self.assert_findings(triage_run(tool="tsan", app=TSAN_CRASH, app_exit="app exit=66 (exited)"), 1)

    def test_a_leak_does_not_explain_an_exit_code(self):
        """With halt_on_error=0 a leak report leaves the exit code at 0, so a
        harmless one must not hide a failed launch."""
        self.assert_findings(triage_run(app=HEADER + DRIVER_LEAK, app_exit="app exit=0 (exited)"), 0)
        self.assert_findings(triage_run(app=HEADER + DRIVER_LEAK, app_exit="app exit=1 (exited)"), 1, "app launch exited 1")
        self.assert_findings(triage_run(app=HEADER + OBS_LEAK, app_exit="app exit=1 (exited)"), 2, "app launch exited 1")

    def test_an_external_valgrind_error_stays_uncounted(self):
        run = triage_run(tool="valgrind", app=VG_STRMEM, app_exit="app exit=99 (exited)")
        self.assert_findings(run, 0)

    def test_a_signal_or_a_tsan_exit_is_not_a_report(self):
        """TSan runs with exitcode=0, so its races do not set an exit code. The
        race here has GLib on one side: not counted for the launch."""
        self.assert_findings(
            triage_run(app=HEADER + DRIVER_LEAK, app_exit="app exit=139 (exited)"), 1, "killed by SIGSEGV"
        )
        self.assert_findings(triage_run(tool="tsan", app=OBS_RACE, app_exit="app exit=1 (exited)"), 1, "app launch exited 1")


class AppLaunchLogTest(unittest.TestCase):
    """The triage read ubsan.<pid> of the launch, but not asan.<pid> (#7911)."""

    def test_a_leak_in_the_app_launch_counts(self):
        run = triage_run(app=HEADER + OBS_LEAK)
        self.assertEqual(run.returncode, 1, run.stdout)
        self.assertIn("libobs/obs-canvas.c.h:330", run.stderr)

    def test_the_driver_leak_of_the_launch_is_external(self):
        run = triage_run(app=HEADER + LAUNCH_DRIVER_LEAK)
        self.assertEqual(run.returncode, 0, run.stdout)
        self.assertIn("External", run.stdout)

    def test_an_obs_leak_in_an_installed_library_counts(self):
        """The path of the module alone must not make a leak external."""
        run = triage_run(app=HEADER + LAUNCH_RUST_LEAK)
        self.assertEqual(run.returncode, 1, run.stdout)

    def test_every_sanitizer_log_of_the_launch_is_read(self):
        reports = {"asan": HEADER + OBS_LEAK, "ubsan": UBSAN_ERROR, "tsan": TSAN_CRASH}
        for kind in SANITIZER_LOGS:
            with self.subTest(kind=kind), tempfile.TemporaryDirectory() as tmp:
                out = Path(tmp) / ("tsan" if kind == "tsan" else "asan")
                out.mkdir()
                (out / f"{kind}.73051").write_text(reports[kind])
                command = ["uv", "run", "--no-project", str(TRIAGE), str(out), "--fail-on-findings"]
                run = subprocess.run(command, capture_output=True, text=True)
                self.assertEqual(run.returncode, 1, run.stdout)


class RaceTriageTest(unittest.TestCase):
    """A race with no OBS frame on either side (uninstrumented glib, Mesa) is
    listed as external; one OBS side is enough to count it."""

    def test_race_entirely_outside_obs_is_external(self):
        code, md = triage(tool="tsan", text=GLIB_RACE)
        self.assertEqual(code, 0, md)
        self.assertIn("External", md)

    def test_race_with_one_obs_side_counts(self):
        code, md = triage(tool="tsan", text=GLIB_RACE + OBS_RACE)
        self.assertEqual(code, 1, md)
        self.assertIn("libobs/obs-source.c.h:1409", md)

    def test_counted_report_with_exit_zero_is_not_clean(self):
        """TSan runs with exitcode=0, so the exit code alone does not show a
        counted report (#3701)."""
        code, md = triage(tool="tsan", text=OBS_RACE, summary="test_x exit=0\ntest_y exit=0\n")
        self.assertEqual(code, 1, md)
        self.assertIn("1/2 clean", md)

    def test_external_report_with_exit_zero_is_clean(self):
        code, md = triage(tool="tsan", text=GLIB_RACE, summary="test_x exit=0\ntest_y exit=0\n")
        self.assertEqual(code, 0, md)
        self.assertIn("2/2 clean", md)

    def test_test_interposer_frame_is_not_an_obs_frame(self):
        """A test that interposes a libc pthread function (test_pthread_init_failures)
        is on the stack of every driver race under it: the interposer is libc's
        function, not OBS code, so the race stays external (#7020)."""
        code, md = triage(tool="tsan", text=INTERPOSED_RACE)
        self.assertEqual(code, 0, md)
        self.assertIn("External", md)

    def test_obs_frame_under_an_interposer_still_counts(self):
        code, md = triage(tool="tsan", text=INTERPOSED_OBS_RACE)
        self.assertEqual(code, 1, md)
        self.assertIn("libobs/util/threading-posix.c.h:50", md)

    def test_test_function_frame_still_counts(self):
        code, md = triage(tool="tsan", text=TEST_RACE)
        self.assertEqual(code, 1, md)
        self.assertIn("test_source_muted_volume.c:182", md)


# From the tsan-rust pass on Ubuntu 26.04 (#7940): rust_race_check, Rust on both
# sides, then C against Rust.
RUST_RACE = """\
==================
WARNING: ThreadSanitizer: data race (pid=43038)
  Read of size 1 at 0x555555558090 by thread T2:
    #0 with_reader<u8, obs_util::ffi::bitstream::bitstream_reader_read_bits::{closure_env#0}> rust/obs-util/src/ffi/bitstream.rs:42 (libobs.so.30+0x33b577) (BuildId: 286c38d0d48e3fd3b23c8b56c7d469871ec7528d)
    #1 bitstream_reader_read_bits rust/obs-util/src/ffi/bitstream.rs:79 (libobs.so.30+0x33b577)
    #2 run /out/src/rust/tools/sanitize/rust_race_check.c:25 (rust_race_check+0x1394) (BuildId: 705d3c66cc9fc91a51a7d4d8865725f200940634)

  Previous write of size 1 at 0x555555558090 by thread T1:
    #0 with_reader<u8, obs_util::ffi::bitstream::bitstream_reader_read_bits::{closure_env#0}> rust/obs-util/src/ffi/bitstream.rs:46 (libobs.so.30+0x33b5eb) (BuildId: 286c38d0d48e3fd3b23c8b56c7d469871ec7528d)
    #1 bitstream_reader_read_bits rust/obs-util/src/ffi/bitstream.rs:79 (libobs.so.30+0x33b5eb)
    #2 run /out/src/rust/tools/sanitize/rust_race_check.c:25 (rust_race_check+0x1394) (BuildId: 705d3c66cc9fc91a51a7d4d8865725f200940634)

SUMMARY: ThreadSanitizer: data race rust/obs-util/src/ffi/bitstream.rs:42 in with_reader<u8, obs_util::ffi::bitstream::bitstream_reader_read_bits::{closure_env#0}>
==================
"""
C_RUST_RACE = """\
==================
WARNING: ThreadSanitizer: data race (pid=43043)
  Write of size 1 at 0x555555558090 by thread T2:
    #0 run /out/src/rust/tools/sanitize/rust_race_check.c:23 (rust_race_check+0x13b9) (BuildId: 705d3c66cc9fc91a51a7d4d8865725f200940634)

  Previous write of size 1 at 0x555555558090 by thread T1:
    #0 with_reader<u8, obs_util::ffi::bitstream::bitstream_reader_read_bits::{closure_env#0}> rust/obs-util/src/ffi/bitstream.rs:46 (libobs.so.30+0x33b5eb) (BuildId: 286c38d0d48e3fd3b23c8b56c7d469871ec7528d)
    #1 bitstream_reader_read_bits rust/obs-util/src/ffi/bitstream.rs:79 (libobs.so.30+0x33b5eb)
    #2 run /out/src/rust/tools/sanitize/rust_race_check.c:25 (rust_race_check+0x1394) (BuildId: 705d3c66cc9fc91a51a7d4d8865725f200940634)

==================
"""
# From test_lifecycle_stress in the same run: #7746 with the write first and
# with the read first, and #7765.
FILTER_TARGET_RACE = """\
==================
WARNING: ThreadSanitizer: data race (pid=60258)
  Write of size 8 at 0x727c00137598 by thread T61 (mutexes: write M0):
    #0 obs_source_filter_set_order_target <null> (libobs.so.30+0x449715) (BuildId: 286c38d0d48e3fd3b23c8b56c7d469871ec7528d)
    #1 set_target rust/obs-source/src/ffi/source_filter_set_order.rs:47 (libobs.so.30+0x2e9fb8) (BuildId: 286c38d0d48e3fd3b23c8b56c7d469871ec7528d)
    #2 set_target<obs_source::ffi::source_filter_set_order::Live> rust/obs-source/src/filter_set_order.rs:223 (libobs.so.30+0x2e9fb8)
    #3 reorder_filter_targets<obs_source::filter_set_order::Targets<obs_source::ffi::source_filter_set_order::Live>> rust/obs-source/src/filter_targets.rs:51 (libobs.so.30+0x2e9fb8)

  Previous read of size 8 at 0x727c00137598 by thread T17 (mutexes: write M1, write M2, write M3):
    #0 copied<*mut core::ffi::c_void> /root/.rustup/toolchains/nightly-2026-11-13-x86_64-unknown-linux-gnu/lib/rustlib/src/rust/library/core/src/option.rs:2142 (libobs.so.30+0x2dd2dc) (BuildId: 286c38d0d48e3fd3b23c8b56c7d469871ec7528d)
    #1 obs_filter_get_target rust/obs-source/src/ffi/source_filter_relationship_getters.rs:47 (libobs.so.30+0x2dd2dc)
    #2 obs_source_process_filter_end_get_target /out/src/libobs/obs-source-process-filter-end-fields.c.h:29 (libobs.so.30+0x44d500) (BuildId: 286c38d0d48e3fd3b23c8b56c7d469871ec7528d)
    #3 target rust/obs-source/src/ffi/source_process_filter_end.rs:119 (libobs.so.30+0x2e0c16) (BuildId: 286c38d0d48e3fd3b23c8b56c7d469871ec7528d)

==================
"""
FILTER_LIST_RACE = """\
==================
WARNING: ThreadSanitizer: data race (pid=60258)
  Read of size 8 at 0x727c001471a8 by thread T17 (mutexes: write M0, write M1, write M2):
    #0 obs_source_video_render_has_filters <null> (libobs.so.30+0x451474) (BuildId: 286c38d0d48e3fd3b23c8b56c7d469871ec7528d)
    #1 has_filters rust/obs-source/src/ffi/source_video_render.rs:136 (libobs.so.30+0x2f2a37) (BuildId: 286c38d0d48e3fd3b23c8b56c7d469871ec7528d)
    #2 draw_route<obs_source::ffi::source_video_render::Libobs> rust/obs-source/src/video_render.rs:214 (libobs.so.30+0x2f2a37)
    #3 render_video<obs_source::ffi::source_video_render::Libobs> rust/obs-source/src/video_render.rs:190 (libobs.so.30+0x2f2a37)

  Previous write of size 8 at 0x727c001471a8 by thread T77 (mutexes: write M3):
    #0 darray_insert /out/src/libobs/util/darray.h:238 (libobs.so.30+0x448024) (BuildId: 286c38d0d48e3fd3b23c8b56c7d469871ec7528d)
    #1 obs_source_filter_add_insert_front /out/src/libobs/obs-source-filter-add-fields.c.h:73 (libobs.so.30+0x448024)
    #2 insert_front rust/obs-source/src/ffi/source_filter_add.rs:89 (libobs.so.30+0x2d3c05) (BuildId: 286c38d0d48e3fd3b23c8b56c7d469871ec7528d)
    #3 add<obs_source::ffi::source_filter_add::Live, fn(&core::ffi::c_str::CStr, &core::ffi::c_str::CStr)> rust/obs-source/src/filter_add.rs:141 (libobs.so.30+0x2d3c05)

==================
"""
SCENE_ID_RACE = """\
==================
WARNING: ThreadSanitizer: data race (pid=61063)
  Read of size 8 at 0x7230000124d0 by thread T21:
    #0 obs_scene_add_internal_next_id /out/src/libobs/obs-scenes-add-internal-fields.c.h:135 (libobs.so.30+0x435b76) (BuildId: 286c38d0d48e3fd3b23c8b56c7d469871ec7528d)
    #1 _RNvXNtNtCsaaM5tabyZws_9obs_scene3ffi12add_internalNtB2_4LiveNtNtB6_12add_internal11AddInternal7next_id <null> (libobs.so.30+0x2a2966) (BuildId: 286c38d0d48e3fd3b23c8b56c7d469871ec7528d)
    #2 add_internal<obs_scene::ffi::add_internal::Live> rust/obs-scene/src/add_internal.rs:171 (libobs.so.30+0x2b689c) (BuildId: 286c38d0d48e3fd3b23c8b56c7d469871ec7528d)
    #3 obs_scene_add_internal_run rust/obs-scene/src/ffi/add_internal.rs:306 (libobs.so.30+0x2a3927) (BuildId: 286c38d0d48e3fd3b23c8b56c7d469871ec7528d)

  Previous write of size 8 at 0x7230000124d0 by thread T24:
    #0 obs_scene_add_internal_next_id /out/src/libobs/obs-scenes-add-internal-fields.c.h:135 (libobs.so.30+0x435b89) (BuildId: 286c38d0d48e3fd3b23c8b56c7d469871ec7528d)
    #1 _RNvXNtNtCsaaM5tabyZws_9obs_scene3ffi12add_internalNtB2_4LiveNtNtB6_12add_internal11AddInternal7next_id <null> (libobs.so.30+0x2a2966) (BuildId: 286c38d0d48e3fd3b23c8b56c7d469871ec7528d)
    #2 add_internal<obs_scene::ffi::add_internal::Live> rust/obs-scene/src/add_internal.rs:171 (libobs.so.30+0x2b689c) (BuildId: 286c38d0d48e3fd3b23c8b56c7d469871ec7528d)
    #3 obs_scene_add_internal_run rust/obs-scene/src/ffi/add_internal.rs:306 (libobs.so.30+0x2a3927) (BuildId: 286c38d0d48e3fd3b23c8b56c7d469871ec7528d)

==================
"""


class TrackedRaceTest(unittest.TestCase):
    """A race that an open issue tracks goes under that issue, whatever line
    each report names, so nobody files it again (#7940). It still counts."""

    def test_reports_of_one_issue_are_one_line(self):
        code, md = triage(tool="tsan-rust", text=FILTER_TARGET_RACE + FILTER_LIST_RACE + SCENE_ID_RACE)
        self.assertEqual(code, 1, md)
        self.assertIn("0/1 clean", md)
        tracked = md.split("#### Races that an issue tracks (counted)")[1].split("####")[0]
        self.assertIn("- 2× **#7746: ", tracked)
        self.assertIn("- 1× **#7765: ", tracked)
        self.assertIn("test_x", tracked)
        self.assertNotIn("test_x: data race", md)

    def test_another_race_is_not_put_under_an_issue(self):
        """Also not when one side is the code of a tracked race."""
        other = FILTER_TARGET_RACE.replace("obs_filter_get_target", "obs_filter_get_parent")
        for text in (RUST_RACE, OBS_RACE, other):
            code, md = triage(tool="tsan-rust", text=text)
            self.assertEqual(code, 1, md)
            self.assertNotIn("Races that an issue tracks", md)
            self.assertIn("test_x: data race", md)

    def test_the_app_launch_names_the_issue(self):
        run = triage_run(tool="tsan-rust", app=FILTER_LIST_RACE)
        self.assertEqual(run.returncode, 1, run.stdout)
        self.assertIn("**data race (#7746)**", run.stdout)


class RustRaceTriageTest(unittest.TestCase):
    """The tsan-rust pass reports races in Rust code (#7940)."""

    def test_a_race_between_two_rust_accesses_counts(self):
        code, md = triage(tool="tsan-rust", text=RUST_RACE)
        self.assertEqual(code, 1, md)
        self.assertIn("('rust/obs-util/src/ffi/bitstream.rs:42', 'rust/obs-util/src/ffi/bitstream.rs:46')", md)
        self.assertNotIn("External", md)

    def test_a_race_between_c_and_rust_counts(self):
        code, md = triage(tool="tsan-rust", text=C_RUST_RACE)
        self.assertEqual(code, 1, md)
        self.assertIn("('rust/tools/sanitize/rust_race_check.c:23', 'rust/obs-util/src/ffi/bitstream.rs:46')", md)

    def test_the_app_launch_is_read_as_a_tsan_report(self):
        run = triage_run(tool="tsan-rust", app=RUST_RACE)
        self.assertEqual(run.returncode, 1, run.stdout)
        self.assertIn("bitstream.rs:42 ↔ rust/obs-util/src/ffi/bitstream.rs:46", run.stdout)

    def test_frames_of_the_standard_library_do_not_hide_the_caller(self):
        """An inlined core::ptr or alloc function is not the code that races."""
        module = load_triage()
        for path in ("library/core/src/ptr/mod.rs:1912", "/root/.rustup/toolchains/x/lib/rustlib/src/rust/library/core/src/ptr/mod.rs:1912"):
            with self.subTest(path=path):
                inlined = "".join(f"    #{i} core::ptr::read {path} (libobs.so.30+0x1)\n" for i in range(3))
                report = RUST_RACE.replace("    #0 with_reader", inlined + "    #3 with_reader")
                _, sites, is_obs = module.tsan_finding(report.splitlines())
                self.assertTrue(is_obs)
                self.assertEqual(sites, ("rust/obs-util/src/ffi/bitstream.rs:42", "rust/obs-util/src/ffi/bitstream.rs:46"))


VG_STRMEM = """\
==1== Conditional jump or move depends on uninitialised value(s)
==1==    at 0x4860EF7: memmove (/usr/src/valgrind-1:3.26.0-0ubuntu1/memcheck/../shared/vg_replace_strmem.c:1415)
==1==    by 0xBCC5D02: ??? (in /usr/lib/x86_64-linux-gnu/libSvtAv1Enc.so.2.3.0)
==1==    by 0xBDAA4CB: ??? (in /usr/lib/x86_64-linux-gnu/libSvtAv1Enc.so.2.3.0)
==1==    by 0x4BC7E6A: start_thread (nptl/./nptl/pthread_create.c:454)
==1==  Uninitialised value was created by a stack allocation
==1==    at 0xBCC24E0: ??? (in /usr/lib/x86_64-linux-gnu/libSvtAv1Enc.so.2.3.0)
==1==
"""
VG_STRMEM_FROM_OBS = """\
==1== Conditional jump or move depends on uninitialised value(s)
==1==    at 0x4860EF7: memmove (/usr/src/valgrind-1:3.26.0-0ubuntu1/memcheck/../shared/vg_replace_strmem.c:1415)
==1==    by 0x4A0C2CC: do_encode (/home/runner/work/obs-studio/obs-studio/libobs/obs-encoder.c.h:1535)
==1==
"""


def triage_valgrind(text, test="test_x"):
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp) / "valgrind"
        (out / "tests").mkdir(parents=True)
        (out / "tests" / "summary.txt").write_text(f"{test} exit=0\n")
        (out / "tests" / f"{test}.vg.log").write_text(text)
        run = subprocess.run(
            ["uv", "run", "--no-project", str(TRIAGE), str(out), "--fail-on-findings"],
            capture_output=True, text=True,
        )
        return run.returncode, run.stdout


class ValgrindOwnFrameTest(unittest.TestCase):
    """Valgrind names its own replacement functions with their source path,
    `.../memcheck/../shared/vg_replace_strmem.c`. That `shared/` is not OBS's
    (#4045)."""

    def test_valgrind_replacement_frame_is_not_an_obs_frame(self):
        code, md = triage_valgrind(VG_STRMEM)
        self.assertEqual(code, 0, md)
        self.assertNotIn("vg_replace_strmem", md)

    def test_obs_frame_under_it_still_counts(self):
        code, md = triage_valgrind(VG_STRMEM_FROM_OBS)
        self.assertEqual(code, 1, md)
        self.assertIn("libobs/obs-encoder.c.h:1535", md)


class SkipAndKnownTest(unittest.TestCase):
    """Known bugs and tool limitations are listed separately from failures."""

    def test_skip_exit_is_not_a_finding(self):
        code, md = triage(summary="test_pipewire_camera_nv12 exit=77\n")
        self.assertEqual(code, 0, md)
        self.assertIn("skipped: test_pipewire_camera_nv12", md)
        self.assertIn("0/0 clean", md)

    def test_known_test_failure_is_listed_not_counted(self):
        code, md = triage_with(SYNTHETIC_KNOWN, summary="test_known_bug exit=6\ntest_y exit=0\n")
        self.assertEqual(code, 0, md)
        self.assertIn("1/1 clean", md)
        self.assertIn("**test_known_bug**", md)

    def test_known_test_reports_are_listed_not_counted(self):
        code, md = triage_with(SYNTHETIC_KNOWN, OBS_LEAK, test="test_known_bug")
        self.assertEqual(code, 0, md)
        self.assertNotIn("libobs/obs-canvas.c.h:330", md)
        self.assertIn("**test_known_bug**", md)

    def test_known_test_that_ran_clean_is_listed(self):
        code, md = triage(tool="valgrind", summary="test_pipe exit=0\n")
        self.assertEqual(code, 0, md)
        self.assertIn("Known entries that ran clean", md)
        self.assertIn("test_pipe", md)

    def test_known_bug_that_ran_clean_is_a_finding(self):
        """A known bug that ran clean is fixed, so the entry has to go, and the
        job says so instead of passing."""
        code, md = triage_with(SYNTHETIC_KNOWN, summary="test_known_bug exit=0\n")
        self.assertEqual(code, 1, md)
        self.assertIn("ran clean: drop the entry", md)
        self.assertIn("test_known_bug", md)

    def test_third_party_entry_that_ran_clean_is_a_finding(self):
        """A third-party entry tracks an upstream fix: once its test runs clean
        the library is fixed, and the entry goes like a bug entry (#3365)."""
        code, md = triage_with(SYNTHETIC_KNOWN, summary="test_known_upstream exit=0\n")
        self.assertEqual(code, 1, md)
        self.assertIn("ran clean: drop the entry", md)
        self.assertIn("test_known_upstream", md)

    def test_third_party_entry_reports_are_listed_not_counted(self):
        code, md = triage_with(SYNTHETIC_KNOWN, OBS_LEAK, test="test_known_upstream")
        self.assertEqual(code, 0, md)
        self.assertIn("**test_known_upstream** (third-party)", md)

    def test_media_alpha_network_leaks_count(self):
        """The FFmpeg 8.0.1 VP9-alpha probe leak is suppressed in lsan.supp, so
        the test is no longer exempt: any other leak in it counts (#3365)."""
        code, md = triage(OBS_LEAK, test="test_media_alpha_network")
        self.assertEqual(code, 1, md)
        self.assertIn("libobs/obs-canvas.c.h:330", md)
        self.assertNotIn("#### Known", md)

    def test_known_list_comes_first(self):
        code, md = triage_with(SYNTHETIC_KNOWN, summary="test_known_bug exit=6\ntest_y exit=1\n")
        self.assertEqual(code, 1, md)
        self.assertLess(md.index("#### Known"), md.index("#### Unit tests with a non-zero exit"), md)

    def test_async_delay_audio_failure_is_not_exempt(self):
        code, md = triage(summary="test_async_delay_audio exit=6\n")
        self.assertEqual(code, 1, md)
        self.assertIn("Unit tests with a non-zero exit", md)
        self.assertNotIn("#### Known", md)

    def test_unknown_test_failure_still_counts(self):
        code, md = triage(summary="test_y exit=1\n")
        self.assertEqual(code, 1, md)


# The goal is zero. Adding an entry raises this number, so the reviewer sees it;
# see docs/knowledge/asan-pr-failure.md. Fix the test first.
KNOWN_ENTRIES = 3


class KnownListTest(unittest.TestCase):
    """Only known bugs, third-party bugs and tool limitations can be exempt;
    bugs and third-party bugs name an issue."""

    def test_every_entry_has_a_kind_and_an_issue(self):
        self.assert_valid_entries(load_triage().KNOWN)

    def assert_valid_entries(self, entries):
        for (tool, test), (kind, why) in entries.items():
            self.assertIn(kind, {"bug", "third-party", "tool"}, (tool, test))
            if kind != "tool":
                self.assertRegex(why, r"#\d+", (tool, test))

    def test_synthetic_entries_are_valid(self):
        self.assert_valid_entries(SYNTHETIC_KNOWN)

    def test_third_party_entry_needs_an_issue(self):
        with self.assertRaises(AssertionError):
            self.assert_valid_entries({("asan", "test_synthetic"): ("third-party", "a library leak")})

    def test_flaky_entries_are_rejected(self):
        """#3370: a future exemption cannot bring the retired kind back."""
        with self.assertRaises(AssertionError):
            self.assert_valid_entries({("asan", "test_synthetic"): ("flaky", "timing failure (#3370)")})

    def test_the_list_does_not_grow_unseen(self):
        self.assertEqual(
            len(load_triage().KNOWN),
            KNOWN_ENTRIES,
            "the known list changed: lower KNOWN_ENTRIES when an entry goes; "
            "to add one, read docs/knowledge/asan-pr-failure.md first",
        )


if __name__ == "__main__":
    unittest.main()
