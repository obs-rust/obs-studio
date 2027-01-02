#!/usr/bin/env -S uv run --script
"""The sanitizer harness builds, tests and launches OBS for one tool (#962), in Python.

    uv run python -m unittest ci/test_sanitize_harness.py

The rule lives in rust/tools/sanitize/sanitize.py since the port off the
178-line shell script, and sanitizers.yaml runs it through
`uv run --no-project`. This drives the port's decisions over a canned
`ctest --show-only=json-v1` payload and stub paths: the per-tool build flags
and build type, the argument check, the ctest-to-per-test mapping (a wrapper in
front of the binary is dropped, an unregistered command or a non-executable
binary is not run), the two tests only the asan pass may run, the per-test
sanitizer log paths, which tests keep ASan's slow allocation unwinder (#3249),
the configure line's zccache launcher and libobs backend, the asan pass's one
uncached rebuild when zccache's daemon fails a compile, and the valgrind
launch window.
"""

from __future__ import annotations

import importlib.util
import io
import json
import os
import shutil
import stat
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from contextlib import redirect_stderr, redirect_stdout
from dataclasses import replace
from pathlib import Path
from unittest.mock import patch

from host_platform import is_linux
from native_test_graph import load_graph

ROOT = Path(__file__).resolve().parent.parent
SANITIZE = ROOT / "rust" / "tools" / "sanitize"
MODULE = SANITIZE / "sanitize.py"
SHELL_SCRIPT = SANITIZE / "sanitize.sh"
DEPS_SHELL_SCRIPT = SANITIZE / "install-ubuntu-deps.sh"

# `ctest --show-only=json-v1`, trimmed: the properties list, a test with no
# command (not runnable), and a wrapper (xvfb-run) in front of the binary.
CTEST_JSON = json.dumps(
    {
        "tests": [
            {
                "name": "test_utf8",
                "command": ["/b/test/cmocka/test_utf8", "--verbose"],
                "properties": [{"name": "WORKING_DIRECTORY", "value": "/b/test/cmocka"}],
            },
            {
                "name": "test_core",
                "command": ["xvfb-run", "-a", "/b/test/cmocka/test_core"],
                "properties": [{"name": "WORKING_DIRECTORY", "value": "/b/test/cmocka"}],
            },
            {"name": "test_no_command", "properties": []},
            {"name": "test_no_workdir", "command": ["/b/test/cmocka/test_no_workdir"]},
        ]
    }
)


def load_module():
    """rust/tools/sanitize/sanitize.py by path: `uv run python -m unittest
    ci/test_sanitize_harness.py` does not put that directory on sys.path, and no
    file in this repo edits sys.path (ci/test_no_sys_path_edits.py)."""
    spec = importlib.util.spec_from_file_location("sanitize_harness", MODULE)
    assert spec is not None and spec.loader is not None, f"cannot load {MODULE}"
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def write_stub(directory: Path, name: str, body: str) -> Path:
    """A stub for one tool the harness shells out to."""
    path = directory / name
    path.write_text(f"#!/bin/sh\n{body}", encoding="utf-8")
    path.chmod(0o755)
    return path


# `cmake --build <build> -- -k 0` leaves the app and libobs where the shell
# expected them; the configure call needs nothing.
CMAKE_STUB = """\
if [ "$1" = "--build" ]; then
  d="$2/rundir/RelWithDebInfo"
  mkdir -p "$d/bin" "$d/lib"
  printf '#!/bin/sh\\nexit 0\\n' > "$d/bin/obs"
  chmod +x "$d/bin/obs"
  : > "$d/lib/libobs.so.1"
fi
exit 0
"""
# `ctest --show-only=json-v1`: one registered test, run from the stub dir.
CTEST_STUB = """\
cat <<'JSON'
{"tests": [{"name": "test_core", "command": ["@BINARY@"],
            "properties": [{"name": "WORKING_DIRECTORY", "value": "@WORKDIR@"}]}]}
JSON
exit 0
"""


# zccache gives up when its daemon dies and leaves this in build.log; CI hit it
# on 2026-10-30 (run 41097086538, asan) and failed the pass for it.
ZCCACHE_REFUSAL = (
    "FAILED: [code=125] test/cmocka/CMakeFiles/test_core.dir/test_core.c.o \n"
    "zccache[err][D]: daemon unavailable at /b/zccache/daemon.sock (cannot start daemon at "
    "/b/zccache/daemon.sock: daemon recovery already failed on this cache root and is in its "
    "cool-down: daemon process 8981 exists but not accepting connections after retrying); "
    "refusing to run /usr/bin/cc uncached. Run 'zccache status'; set ZCCACHE_DISABLE=1 to "
    "compile without the daemon.\n"
)

# zccache exits 1 when its daemon drops a compile in flight, with no compiler
# output; CI hit both forms on PR #3454 (run 41355493181, #3463). Tier 2's
# validate.sh already rebuilds on them (#1545, #3346).
ZCCACHE_DROPPED = (
    "zccache[err][R]: daemon response failure (closed-connection): lost connection to daemon "
    "(no response). The requested tool returned no status; run 'zccache status' then retry.\n"
    "FAILED: [code=1] frontend/api/CMakeFiles/obs-frontend-api.dir/cmake_pch.hxx.gch \n"
)
ZCCACHE_RESET = (
    "zccache[err][R]: broken connection to daemon: I/O error: Connection reset by peer (os error 104)\n"
    "FAILED: [code=1] libobs/CMakeFiles/libobs.dir/build/libobs.rust-variadic+.h.c.o \n"
)


# Tests whose checks depend on wall-clock timing and fail when four ASan
# processes share four cores (dispatch 41242258179, #3238). They hold the
# ctest RESOURCE_LOCK "timing", so the asan pool runs them alone after the
# others; in Tier 2, ctest only keeps them from overlapping each other.
TIMING_TESTS_D = (
    "test_slideshow_mem_cap",
    "test_image_source_async",
)
TIMING_TESTS_GRAPH = ("test_media_cover_art_monitor", "test_media_sync_offset_restart", "test_async_delay_audio", "test_dock_proportions", "test_dock_state_restart", "test_deinterlace_mode_load", "test_source_deinterlace", "test_hotkey_capture_mnemonic", "test_volume_meter_ticker", "test_source_transition_video", "test_raw_output_resume_audio", "test_pulse_monitor_latency")
TEST_GRAPH = ROOT / "test" / "cmocka" / "build" / "test-graph.d"


class TimingLockTest(unittest.TestCase):
    def test_graph_reader_load_preserves_import_path(self):
        before = list(sys.path)
        module = load_module()
        self.assertEqual(sys.path, before)
        graph = ROOT / "test/cmocka/build/test-graph.d"
        self.assertEqual(module.load_graph(graph), load_graph(graph))

    def test_timing_tests_hold_the_timing_lock(self):
        for name in TIMING_TESTS_D:
            text = (ROOT / "test" / "cmocka" / "tests.d" / f"{name}.cmake").read_text(encoding="utf-8")
            self.assertRegex(text, rf"set_tests_properties\(\s*{name}\s[^)]*RESOURCE_LOCK\s+timing", name)
        tests = load_graph(TEST_GRAPH)["tests"]
        for name in TIMING_TESTS_GRAPH:
            self.assertIn("timing", tests[name].get("resource_locks", []), name)

    def test_transition_video_has_exclusive_ctest_scheduling(self):
        # Its frame-bound callback assertions race a background texture trylock
        # under competing native-graphics load (#4468).
        test = load_graph(TEST_GRAPH)["tests"]["test_source_transition_video"]
        self.assertTrue(test.get("run_serial"), "transition video must not compete with other CTest processes")

    def test_a_resource_lock_runs_alone_in_the_pool(self):
        payload = json.dumps(
            {"tests": [{"name": "t", "command": ["/b/t"], "properties": [{"name": "RESOURCE_LOCK", "value": ["timing"]}]}]}
        )
        self.assertTrue(load_module().ctest_tests(payload)[0].serial)


class SanitizeHarnessTest(unittest.TestCase):
    def setUp(self):
        self.module = load_module()
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.out = Path(self.tmp.name)

    def invoke(self, *argv: str) -> tuple[int, str, str]:
        out, err = io.StringIO(), io.StringIO()
        with redirect_stdout(out), redirect_stderr(err):
            code = self.module.main(["sanitize.py", *argv])
        return code, out.getvalue(), err.getvalue()

    def executable(self, name: str) -> Path:
        path = self.out / name
        path.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
        path.chmod(path.stat().st_mode | stat.S_IXUSR)
        return path

    def test_toolchain_failure_reports_installer_exit_and_stderr_tail(self):
        stubs = self.out / "stubs"
        stubs.mkdir()
        body = "echo quiet-stdout\n" + "".join(f"echo diagnostic-{i} >&2\n" for i in range(50)) + "exit 23\n"
        write_stub(stubs, "uv", body)
        env = dict(os.environ, SAN_OUT=str(self.out / "out"), PATH=f"{stubs}{os.pathsep}{os.environ['PATH']}")
        with patch.dict(os.environ, env, clear=True), patch.object(self.module, "build_obs") as build:
            code, out, err = self.invoke("asan", "1")
        self.assertEqual(code, 1)
        build.assert_not_called()
        self.assertIn("toolchain preparation failed", err)
        self.assertIn("install_zccache.py", err)
        self.assertIn("exit code 23", err)
        self.assertEqual(
            [line for line in err.splitlines() if line.startswith("diagnostic-")],
            [f"diagnostic-{i}" for i in range(10, 50)],
        )
        self.assertNotIn("quiet-stdout", out + err)

    def test_successful_toolchain_install_is_quiet(self):
        stubs = self.out / "stubs"
        stubs.mkdir()
        write_stub(stubs, "uv", "echo quiet-stdout\necho quiet-stderr >&2\nexit 0\n")
        printed, errors = io.StringIO(), io.StringIO()
        with patch.dict(os.environ, PATH=f"{stubs}{os.pathsep}{os.environ['PATH']}"):
            with redirect_stdout(printed), redirect_stderr(errors):
                self.assertTrue(self.module.prepare_toolchain(self.layout()))
        self.assertEqual(printed.getvalue() + errors.getvalue(), "")

    def test_tool_flags_and_build_type(self):
        # -ffp-contract=off (#3362): the runner's gcc fuses a multiply and a
        # subtract into one FMA when nothing forbids it, the Tier 2 image's
        # gcc does not, and Rust never does.
        self.assertEqual(
            self.module.TOOL_FLAGS["asan"],
            ("-fsanitize=address,undefined -fno-omit-frame-pointer -ffp-contract=off", "RelWithDebInfo"),
        )
        self.assertEqual(
            self.module.TOOL_FLAGS["tsan"],
            ("-fsanitize=thread -fno-omit-frame-pointer -ffp-contract=off", "RelWithDebInfo"),
        )
        self.assertEqual(self.module.TOOL_FLAGS["valgrind"], ("-fno-omit-frame-pointer -ffp-contract=off", "Debug"))

    def test_missing_or_unknown_tool_is_a_usage_error(self):
        for argv in ((), ("bogus",), ("ASAN",)):
            with self.subTest(argv=argv):
                code, out, err = self.invoke(*argv)
                self.assertEqual(code, 2, out + err)
                self.assertIn("asan|tsan|valgrind", err)

    def test_ctest_payload_becomes_the_test_list(self):
        tests = self.module.ctest_tests(CTEST_JSON)
        self.assertEqual([t.name for t in tests], ["test_core", "test_no_workdir", "test_utf8"])
        by_name = {t.name: t for t in tests}
        self.assertEqual(by_name["test_utf8"].workdir, "/b/test/cmocka")
        self.assertEqual(by_name["test_utf8"].command, ("/b/test/cmocka/test_utf8", "--verbose"))
        # No command: ctest cannot run it, so the harness never runs it.
        self.assertNotIn("test_no_command", by_name)
        # No WORKING_DIRECTORY property: the harness falls back to the build's
        # test/cmocka, the same way the shell did.
        self.assertEqual(by_name["test_no_workdir"].workdir, "")

    def test_a_wrapper_in_front_of_the_binary_is_dropped(self):
        binary = self.executable("test_core")
        wrapped = self.module.Test(name="test_core", workdir="", command=("xvfb-run", "-a", str(binary)))
        self.assertEqual(self.module.test_command(wrapped), [str(binary)])
        self.assertEqual(self.module.test_command(self.module.Test("test_none", "", ())), [])
        # The binary the test names never appears in the command line.
        self.assertEqual(self.module.test_command(self.module.Test("test_other", "", (str(binary),))), [])

    def test_only_the_display_wrapper_is_dropped(self):
        """The private sound server wrapper stays in front of the binary, or
        the pulse tests exit 77 under every tool (#7889)."""
        binary = self.executable("test_pulse_monitor_device")
        wrapper = ("/usr/bin/uv", "run", "--script", "/src/test/cmocka/test_pulse_monitor_device.py")
        cases = {
            # ctest's own forms of the display wrappers (ctest --show-only).
            "no display wrapper": (),
            "xvfb-run -a": ("/usr/bin/xvfb-run", "-a"),
            "xvfb-run -s <screen>": ("/usr/bin/xvfb-run", "-a", "-s", "-screen 0 1280x1024x24 -noreset"),
            "xvfb-run --server-args=": ("/usr/bin/xvfb-run", "-a", "--server-args=-screen 0 1280x1024x24 -noreset"),
            "xvfb-run-or-display.sh": ("/src/test/cmocka/xvfb-run-or-display.sh", "-a"),
        }
        for label, display in cases.items():
            with self.subTest(label):
                test = self.module.Test(
                    name="test_pulse_monitor_device", workdir="", command=(*display, *wrapper, str(binary), "--verbose")
                )
                self.assertEqual(self.module.test_command(test), [*wrapper, str(binary), "--verbose"])

    def test_valgrind_runs_the_binary_without_its_wrappers(self):
        """valgrind in front of uv would check uv and python, not the test, and
        the pipewire wrappers take the binary as their only argument (#7889).
        ASan and TSan keep the wrapper."""
        binary = self.executable("test_pulse_monitor_device")
        wrapper = ["/usr/bin/uv", "run", "--script", "/src/test/cmocka/test_pulse_monitor_device.py"]
        test = self.module.Test(name="test_pulse_monitor_device", workdir=str(self.out), command=())
        layout = self.module.Layout(root=self.out, out=self.out, build=self.out, inst=self.out, bin_dir=self.out)
        (self.out / "tests").mkdir()
        for tool in ("valgrind", "asan", "tsan"):
            with self.subTest(tool), patch.object(self.module.subprocess, "Popen") as popen:
                popen.return_value.wait.return_value = 0
                popen.return_value.returncode = 0
                self.assertEqual(self.module.run_one_test(tool, test, [*wrapper, str(binary), "-v"], layout), 0)
                command = popen.call_args.args[0]
                if tool == "valgrind":
                    self.assertEqual(command[: len(self.module.VALGRIND)], list(self.module.VALGRIND))
                    self.assertEqual(command[len(self.module.VALGRIND) + 1 :], [str(binary), "-v"])
                else:
                    self.assertEqual(command, [*wrapper, str(binary), "-v"])

    def test_a_non_executable_binary_is_not_run(self):
        missing = self.out / "test_missing"
        self.assertEqual(self.module.test_command(self.module.Test("test_missing", "", (str(missing),))), [])
        plain = self.out / "test_plain"
        plain.write_text("", encoding="utf-8")
        self.assertEqual(self.module.test_command(self.module.Test("test_plain", "", (str(plain),))), [])

    def test_only_the_asan_pass_skips_the_hardcoded_tests(self):
        # test_formatted_filename and test_utf8 hardcode
        # -fsanitize=address,undefined, so tsan and valgrind skip them (#159).
        for name in ("test_utf8", "test_formatted_filename"):
            self.assertFalse(self.module.is_skipped("asan", name), name)
            self.assertTrue(self.module.is_skipped("tsan", name), name)
            self.assertTrue(self.module.is_skipped("valgrind", name), name)
        for tool in ("asan", "tsan", "valgrind"):
            self.assertFalse(self.module.is_skipped(tool, "test_core"), tool)

    def test_per_test_sanitizer_logs(self):
        options = self.module.sanitizer_options(self.out / "tests", "test_core.")
        self.assertTrue(options["ASAN_OPTIONS"].startswith("detect_leaks=1:"), options)
        self.assertIn("halt_on_error=0", options["TSAN_OPTIONS"])
        for key, kind in (("ASAN_OPTIONS", "asan"), ("UBSAN_OPTIONS", "ubsan"), ("TSAN_OPTIONS", "tsan")):
            self.assertTrue(options[key].endswith(f"log_path={self.out / 'tests' / f'test_core.{kind}'}"), options[key])
        # The app's own run writes to <out>/asan, <out>/ubsan and <out>/tsan.
        app = self.module.sanitizer_options(self.out)
        self.assertTrue(app["ASAN_OPTIONS"].endswith(f"log_path={self.out / 'asan'}"), app)

    def test_tsan_exit_code_does_not_depend_on_reports(self):
        """triage.py decides from the reports. TSan's exit code 66 also comes
        from reports with no OBS frame, and a test that forks a child asserts
        on the child's exit code (#3701)."""
        self.assertIn("exitcode=0", self.module.sanitizer_options(self.out)["TSAN_OPTIONS"])

    def test_tsan_does_not_sleep_at_exit(self):
        """TSan sleeps atexit_sleep_ms (default 1000) at exit while another
        thread runs. GLib's GDBus worker thread runs until exit in every
        process whose audio thread asked D-Bus for real-time priority, so
        each such test waited 1 s (#5814)."""
        options = self.module.sanitizer_options(self.out)["TSAN_OPTIONS"].split(":")
        self.assertIn("atexit_sleep_ms=0", options)

    def test_tsan_suppressions_are_glib_and_the_wait_functor_only(self):
        """called_from_lib removes the reports from uninstrumented glib. For
        Mesa it makes more reports, because TSan does not see Mesa's mutexes
        then (#3701). The Qt exception matches only allocation of the wait
        functor, leaving races on application state visible (#3809)."""
        options = self.module.sanitizer_options(self.out)["TSAN_OPTIONS"]
        path = next(o.split("=", 1)[1] for o in options.split(":") if o.startswith("suppressions="))
        lines = [line for line in Path(path).read_text().splitlines() if line and not line.startswith("#")]
        self.assertEqual(
            sorted(lines),
            [
                "called_from_lib:libgio-2.0.so",
                "called_from_lib:libglib-2.0.so",
                "called_from_lib:libgobject-2.0.so",
                "race:invokeMethodCallableHelper<WaitForOutputToStop",
            ],
        )

    def test_the_log_kinds_are_the_ones_the_triage_reads(self):
        from test_sanitize_triage import SANITIZER_LOGS

        self.assertEqual(set(self.module.SANITIZER_OPTIONS), set(SANITIZER_LOGS))

    def test_lsan_suppressions_are_ffmpeg_fontconfig_and_pipewire_only(self):
        """FFmpeg 8.0.1 leaks while probing a VP9-alpha WebM that starts
        between keyframes, with no OBS frame below avformat_find_stream_info
        (#3365). One entry point, never a module: libavcodec.so would also
        hide an AVPacket OBS forgets to free. LSAN_OPTIONS names no log_path,
        so the reports stay in the log ASAN_OPTIONS names. fontconfig keeps
        its own configuration until FcFini(), which Qt does not call (#7911);
        OBS does not call FcConfigGetFonts(). PipeWire 1.6.2's client-node
        export leaks a port mix when a stream is destroyed before the server
        sent its transport (pipewire#5348, #8177); OBS does not call
        pw_core_export(), and a pw_stream OBS forgets is still reported from
        pw_stream_new()."""
        for options in (self.module.sanitizer_options(self.out),
                        self.module.sanitizer_options(self.out / "tests", "test_core.", fast_unwind=True)):
            lsan = options["LSAN_OPTIONS"]
            self.assertNotIn("log_path", lsan)
            path = Path(next(o.split("=", 1)[1] for o in lsan.split(":") if o.startswith("suppressions=")))
            lines = [line for line in path.read_text().splitlines() if line and not line.startswith("#")]
            self.assertEqual(lines, ["leak:avformat_find_stream_info", "leak:FcConfigGetFonts", "leak:pw_core_export"])

    def test_valgrind_suppressions_are_the_mesa_draw_leak_only(self):
        """Mesa's llvmpipe keeps one block it allocates during the first draw
        call, with no OBS frame between calloc and OBS's draw call into Mesa
        (#6012). The suppression matches only allocations under device_draw,
        never a GL object OBS creates and does not free. Mesa and
        libobs-opengl are unloaded before the leak check at exit, so valgrind
        keeps their debug info: a suppression cannot match a ??? frame."""
        self.assertIn("--keep-debuginfo=yes", self.module.VALGRIND)
        paths = [o.split("=", 1)[1] for o in self.module.VALGRIND if o.startswith("--suppressions=")]
        self.assertEqual(len(paths), 1)
        lines = [line.strip() for line in Path(paths[0]).read_text().splitlines()]
        lines = [line for line in lines if line and not line.startswith("#")]
        self.assertEqual(lines.count("{"), 1)
        entry = lines[lines.index("{") + 2 : lines.index("}")]
        self.assertEqual(
            entry,
            [
                "Memcheck:Leak",
                "match-leak-kinds: definite",
                "fun:calloc",
                "...",
                "obj:*/libgallium-*.so",
                "...",
                "fun:device_draw",
                "fun:obs_graphics_present_draw",
            ],
        )

    def test_configure_names_zccache_and_the_libobs_backend(self):
        command = self.module.configure_command(
            src=Path("/src"),
            build=Path("/b"),
            build_type="RelWithDebInfo",
            flags="-fsanitize=address,undefined",
            backend="C",
            version="30.0.0",
        )
        self.assertEqual(command[:2], ["cmake", "-S"])
        for flag in (
            "-DCMAKE_BUILD_TYPE=RelWithDebInfo",
            "-DCMAKE_C_COMPILER_LAUNCHER=zccache",
            "-DCMAKE_CXX_COMPILER_LAUNCHER=zccache",
            "-DCMAKE_C_FLAGS=-fsanitize=address,undefined",
            "-DOBS_LIBOBS_BACKEND=C",
            "-DOBS_VERSION_OVERRIDE=30.0.0",
            "-DENABLE_UNIT_TESTS=ON",
            "-DENABLE_BROWSER=OFF",
            # The conversion ratchet's clang replay reads this tree (#3118).
            "-DCMAKE_EXPORT_COMPILE_COMMANDS=ON",
        ):
            self.assertIn(flag, command, flag)
        without = self.module.configure_command(
            src=Path("/src"),
            build=Path("/b"),
            build_type="Debug",
            flags="-fno-omit-frame-pointer",
            backend="HYBRID",
            version="",
        )
        self.assertFalse([a for a in without if a.startswith("-DOBS_VERSION_OVERRIDE")], without)

    def test_configure_builds_line_tables_only(self):
        """-g1 in place of the build type's -g (#3457): the reports only need
        file:line frames. CMake puts CMAKE_<LANG>_FLAGS_<CONFIG> after
        CMAKE_<LANG>_FLAGS, so the build type's flags carry it."""
        for tool, (flags, build_type) in self.module.TOOL_FLAGS.items():
            with self.subTest(tool=tool):
                command = self.module.configure_command(
                    src=Path("/src"), build=Path("/b"), build_type=build_type, flags=flags, backend="HYBRID", version=""
                )
                config = build_type.upper()
                want = "-O2 -g1 -DNDEBUG" if build_type == "RelWithDebInfo" else "-g1"
                self.assertIn(f"-DCMAKE_C_FLAGS_{config}={want}", command)
                self.assertIn(f"-DCMAKE_CXX_FLAGS_{config}={want}", command)
                self.assertNotIn("-g", flags.split())

    def test_configure_writes_each_archive_once(self):
        """`ar qcs` writes the symbol index, with no `ranlib` step after it.
        `ranlib` rewrites the archive in place, and zccache's daemon dies with
        SIGBUS when it hashes the mapped file at that moment (#3485)."""
        for tool, (flags, build_type) in self.module.TOOL_FLAGS.items():
            with self.subTest(tool=tool):
                command = self.module.configure_command(
                    src=Path("/src"), build=Path("/b"), build_type=build_type, flags=flags, backend="HYBRID", version=""
                )
                for lang in ("C", "CXX"):
                    self.assertIn(f"-DCMAKE_{lang}_ARCHIVE_CREATE=<CMAKE_AR> qcs <TARGET> <LINK_FLAGS> <OBJECTS>", command)
                    self.assertIn(f"-DCMAKE_{lang}_ARCHIVE_FINISH=", command)

    def test_workflow_compiles_four_at_once_for_asan_only(self):
        """The runners have 4 cores and zccache's default is 3 compiles. Only
        the asan pass is measured at 4; the others keep the default."""
        text = (ROOT / ".github" / "workflows" / "sanitizers.yaml").read_text(encoding="utf-8")
        self.assertIn("ZCCACHE_MAX_PARALLEL_COMPILES: ${{ matrix.tool == 'asan' && '4' || '3' }}", text)

    def test_harness_leaves_the_compile_limit_to_the_environment(self):
        """A local machine has more cores than a runner, so the limit stays in
        the workflow and the environment overrides it locally."""
        self.assertNotIn("ZCCACHE_MAX_PARALLEL_COMPILES", MODULE.read_text(encoding="utf-8"))

    def test_valgrind_builds_no_per_target_asan(self):
        """valgrind can't run an ASan binary, so its build turns off the cmocka
        tests' own ASan/UBSan (obs_test_sanitize, #159); asan and tsan already
        have -fsanitize= in the build flags, which turns it off for them (#3238)."""
        self.assertIn("-DOBS_TEST_SANITIZE_PER_TARGET=OFF", self.module.tool_cmake_args("valgrind"))
        self.assertEqual(self.module.tool_cmake_args("asan"), [])
        self.assertNotIn("-DOBS_TEST_SANITIZE_PER_TARGET=OFF", self.module.tool_cmake_args("tsan"))

    def test_only_the_tsan_pass_annotates_the_rust_hand_offs(self):
        """TSan does not see a Rust lock, so the hybrid build tells it about the
        hand-offs (#3507). No other pass or build links the __tsan_* calls."""
        self.assertIn("-DOBS_RUST_TSAN=ON", self.module.tool_cmake_args("tsan"))
        self.assertNotIn("-DOBS_RUST_TSAN=ON", self.module.tool_cmake_args("asan"))
        self.assertNotIn("-DOBS_RUST_TSAN=ON", self.module.tool_cmake_args("valgrind"))
        rust_cmake = (ROOT / "libobs/cmake/rust.cmake").read_text(encoding="utf-8")
        self.assertIn("option(OBS_RUST_TSAN", rust_cmake)
        self.assertIn("corrosion_set_features(libobs_rust FEATURES tsan)", rust_cmake)
        self.assertIn('tsan = ["obs-util/tsan"]', (ROOT / "rust/libobs-rust/Cargo.toml").read_text(encoding="utf-8"))
        default = (ROOT / "rust/libobs-rust/Cargo.toml").read_text(encoding="utf-8").split("default = ")[1].split("\n")[0]
        self.assertNotIn("tsan", default)

    def test_the_tsan_rust_pass_instruments_rust_and_its_standard_library(self):
        """tsan stays as it is; tsan-rust builds Rust with TSan (#7940). Without
        an instrumented standard library every Rust lock gives false reports."""
        self.assertEqual(self.module.TOOL_FLAGS["tsan-rust"], self.module.TOOL_FLAGS["tsan"])
        with patch.dict(os.environ, {"RUSTFLAGS": "-Cforce-frame-pointers=yes"}):
            env = self.module.rust_environment("tsan-rust")
        self.assertEqual(env["RUSTFLAGS"], "-Cforce-frame-pointers=yes -Zsanitizer=thread")
        self.assertEqual(env["CARGO_UNSTABLE_BUILD_STD"], "std,panic_abort")
        # soldr's Forge backend ignores the sanitizer with a warning and exit 0.
        self.assertEqual(env["SOLDR_CODEGEN_BACKEND"], "llvm")
        # Else a Rust frame in a report has no file and line.
        self.assertEqual(env["CARGO_PROFILE_RELEASE_DEBUG"], "line-tables-only")
        for tool in ("asan", "tsan", "valgrind"):
            self.assertEqual(self.module.rust_environment(tool), {}, tool)

    def test_the_tsan_rust_pass_does_not_annotate(self):
        """TSan sees the Rust locks itself there, so an annotation could only
        hide a race (#7940)."""
        self.assertNotIn("-DOBS_RUST_TSAN=ON", self.module.tool_cmake_args("tsan-rust"))

    def test_the_tsan_rust_pass_runs_like_the_tsan_pass(self):
        self.assertTrue(self.module.is_skipped("tsan-rust", "test_utf8"))
        self.assertEqual(self.module.launch_timing("tsan-rust", 45), (45, 60))
        self.assertEqual(self.module.test_timeout("tsan-rust", "test_core"), 600)
        self.assertTrue(self.module.private_displays("tsan-rust"))
        with patch.dict(os.environ, {}):
            os.environ.pop("SANITIZE_JOBS", None)
            self.assertEqual(self.module.unit_test_jobs("tsan-rust"), os.cpu_count() or 1)

    def test_valgrind_stretches_the_launch_window(self):
        self.assertEqual(self.module.launch_timing("asan", 45), (45, 60))
        self.assertEqual(self.module.launch_timing("tsan", 45), (45, 60))
        self.assertEqual(self.module.launch_timing("valgrind", 45), (180, 240))
        binary = "/b/rundir/RelWithDebInfo/bin/obs"
        obs = [binary, "--disable-shutdown-check", "--disable-updater", "--verbose"]
        self.assertEqual(self.module.launch_command("asan", binary, self.out), obs)
        valgrind = self.module.launch_command("valgrind", binary, self.out)
        self.assertEqual(valgrind[0], "valgrind")
        self.assertIn("--track-origins=yes", valgrind)
        # valgrind runs OBS: its log comes first, the app's arguments after.
        self.assertEqual(valgrind[valgrind.index(f"--log-file={self.out / 'app.vg.log'}") + 1 :], obs)

    def test_workflow_gives_a_pass_three_hours(self):
        """Valgrind reached 150 minutes on every night from 12-16 (#7001)."""
        text = (ROOT / ".github" / "workflows" / "sanitizers.yaml").read_text(encoding="utf-8")
        job = text[text.index("\n  sanitize:\n") :]
        self.assertIn("\n    timeout-minutes: 180\n", job[: job.index("    steps:")])

    def hang(self, sudo: str) -> str:
        """capture_hang() with a stub `sudo`; the backtrace it leaves."""
        stubs = self.out / "stubs"
        stubs.mkdir()
        write_stub(stubs, "sudo", sudo)
        write_stub(stubs, "gdb", "echo second gdb\n")
        layout = self.module.Layout(root=self.out, out=self.out, build=self.out, inst=self.out, bin_dir=self.out)
        path = f"{stubs}{os.pathsep}{os.environ['PATH']}"
        with patch.dict(os.environ, {"PATH": path}), patch.object(self.module, "signal_pid") as signalled:
            self.module.capture_hang(layout, 11, 12)
        self.assertEqual([call.args[0] for call in signalled.call_args_list], [11, 12])
        return (self.out / "hang-backtrace.txt").read_text(encoding="utf-8")

    def test_the_hang_backtrace_has_a_time_limit(self):
        """gdb on valgrind ran until the job was cancelled (run 50303390210,
        #7001). `timeout` runs below sudo, because a limit on sudo leaves the
        root gdb alive, and gdb keeps OBS stopped."""
        # Not `echo`: the sh of Linux takes the leading -n as an option.
        command = self.hang("printf '%s\\n' \"$*\"\n")
        self.assertRegex(command, r"^-n timeout -k \d+ \d+ gdb -batch ")

    def test_a_backtrace_that_timed_out_is_kept(self):
        """124 is a slow gdb, not one that may not attach: a second gdb takes
        as long and overwrites what the first one wrote."""
        self.assertEqual(self.hang("echo partial\nexit 124\n"), "partial\n")

    def test_a_refused_sudo_still_gets_a_backtrace(self):
        self.assertEqual(self.hang("echo refused\nexit 1\n"), "second gdb\n")

    def test_a_whole_run_writes_what_the_triage_reads(self):
        stubs = self.out / "stubs"
        stubs.mkdir()
        write_stub(stubs, "rustup", "exit 0\n")
        write_stub(stubs, "zccache", "exit 0\n")
        write_stub(stubs, "Xvfb", "exec sleep 30\n")
        # The asan pass runs each test under its own xvfb-run (#3238).
        write_stub(stubs, "xvfb-run", 'shift 6\nexec "$@"\n')
        write_stub(stubs, "dbus-run-session", "exit 0\n")
        # No OBS child of the session: the launch is a clean "exited".
        write_stub(stubs, "pgrep", "exit 1\n")
        write_stub(stubs, "cmake", CMAKE_STUB)
        write_stub(stubs, "test_core", "exit 0\n")
        ctest = CTEST_STUB.replace("@BINARY@", str(stubs / "test_core")).replace("@WORKDIR@", str(stubs))
        write_stub(stubs, "ctest", ctest)
        out = self.out / "out"
        env = dict(
            os.environ,
            SAN_OUT=str(out),
            OBS_VERSION_OVERRIDE="30.0.0",
            PATH=f"{stubs}{os.pathsep}{os.environ['PATH']}",
        )
        # prepare_toolchain installs the pinned zccache from the network; the
        # rest of the run is the stub toolchain above.
        printed = io.StringIO()
        with patch.dict(os.environ, env, clear=True), patch.object(self.module, "prepare_toolchain", return_value=True):
            with redirect_stdout(printed):
                code = self.module.main(["sanitize.py", "asan", "1"])
        self.assertEqual(code, 0, printed.getvalue())
        self.assertIn("== [asan] app launch (1s)", printed.getvalue())
        result = out / "asan"
        self.assertIn("test_core exit=0", (result / "tests" / "summary.txt").read_text(encoding="utf-8"))
        self.assertTrue((result / "tests" / "ctest.tsv").exists())
        self.assertEqual((result / "app-exit.txt").read_text(encoding="utf-8"), "app exit=0 (exited)\n")
        for name in ("rustup.log", "configure.log", "build.log", "app.log"):
            self.assertTrue((result / name).exists(), name)

    def test_build_only_runs_no_test_and_no_launch(self):
        stubs = self.out / "stubs"
        stubs.mkdir()
        write_stub(stubs, "rustup", "exit 0\n")
        # main() ends with `zccache stop`, which must not reach the user's daemon.
        write_stub(stubs, "zccache", "exit 0\n")
        write_stub(stubs, "cmake", CMAKE_STUB)
        out = self.out / "out"
        env = dict(
            os.environ,
            SAN_OUT=str(out),
            OBS_VERSION_OVERRIDE="30.0.0",
            SANITIZE_BUILD_ONLY="1",
            PATH=f"{stubs}{os.pathsep}{os.environ['PATH']}",
        )
        printed = io.StringIO()
        with patch.dict(os.environ, env, clear=True), patch.object(self.module, "prepare_toolchain", return_value=True):
            with redirect_stdout(printed):
                code = self.module.main(["sanitize.py", "asan", "1"])
        self.assertEqual(code, 0, printed.getvalue())
        self.assertIn("== [asan] configure + build", printed.getvalue())
        self.assertNotIn("unit tests", printed.getvalue())
        self.assertNotIn("app launch", printed.getvalue())

    def test_the_shell_scripts_are_gone(self):
        for script in (SHELL_SCRIPT, DEPS_SHELL_SCRIPT):
            self.assertFalse(script.exists(), f"{script.name} still exists")

    def test_zccache_daemon_refusal_is_recognised(self):
        log = self.out / "build.log"
        log.write_text(ZCCACHE_REFUSAL, encoding="utf-8")
        self.assertTrue(self.module.zccache_refused_uncached(log))
        log.write_text(
            "FAILED: [code=1] libobs/CMakeFiles/libobs-objects.dir/foo.c.o\n"
            "foo.c:1:1: error: conversion from 'long long int' to 'int' may change value [-Werror=conversion]\n",
            encoding="utf-8",
        )
        self.assertFalse(self.module.zccache_refused_uncached(log))

    def test_a_compile_the_zccache_daemon_dropped_is_recognised(self):
        log = self.out / "build.log"
        for failure in (ZCCACHE_DROPPED, ZCCACHE_RESET):
            with self.subTest(failure=failure.splitlines()[0]):
                log.write_text(failure, encoding="utf-8")
                self.assertTrue(self.module.zccache_refused_uncached(log))

    def layout(self):
        return self.module.Layout(
            root=self.out,
            out=self.out / "asan",
            build=self.out / "build-asan",
            inst=self.out / "build-asan" / "rundir" / "RelWithDebInfo",
            bin_dir=self.out / "bin",
        )

    def drive_build(self, failure: str, recover: bool):
        """build_obs with a stubbed run_logged: the build fails once with
        `failure`, then succeeds only when ZCCACHE_DISABLE=1 and `recover`."""
        layout = self.layout()
        layout.out.mkdir(parents=True, exist_ok=True)
        calls = []

        def fake_run_logged(command, log, cwd=None):
            calls.append((command, os.environ.get("ZCCACHE_DISABLE")))
            if command[:2] == ["cmake", "--build"]:
                if os.environ.get("ZCCACHE_DISABLE") == "1" and recover:
                    (layout.inst / "bin").mkdir(parents=True, exist_ok=True)
                    obs = layout.inst / "bin" / "obs"
                    obs.write_text("#!/bin/sh\n", encoding="utf-8")
                    obs.chmod(0o755)
                    (layout.inst / "lib").mkdir(parents=True, exist_ok=True)
                    (layout.inst / "lib" / "libobs.so.1").write_text("", encoding="utf-8")
                    return True
                log.write_text(failure, encoding="utf-8")
                return False
            return True

        with patch.object(self.module, "run_logged", fake_run_logged), patch.object(
            self.module, "git_describe", lambda: "30.0.0"
        ):
            libdir = self.module.build_obs("asan", "", "RelWithDebInfo", layout)
        return libdir, calls

    def test_asan_rebuilds_uncached_when_the_zccache_daemon_is_dead(self):
        self.addCleanup(os.environ.pop, "ZCCACHE_DISABLE", None)
        builds_before = len(os.environ)
        libdir, calls = self.drive_build(ZCCACHE_REFUSAL, recover=True)
        self.assertIsNotNone(libdir, "the dead-daemon build must be retried uncached")
        builds = [zccache for command, zccache in calls if command[:2] == ["cmake", "--build"]]
        self.assertEqual(builds, [None, "1"], "one rebuild, with ZCCACHE_DISABLE=1")
        self.assertEqual(len(os.environ), builds_before + 1, "nothing but ZCCACHE_DISABLE is exported")

    def test_asan_rebuilds_uncached_when_the_zccache_daemon_drops_a_compile(self):
        for failure in (ZCCACHE_DROPPED, ZCCACHE_RESET):
            with self.subTest(failure=failure.splitlines()[0]):
                self.addCleanup(os.environ.pop, "ZCCACHE_DISABLE", None)
                os.environ.pop("ZCCACHE_DISABLE", None)
                libdir, calls = self.drive_build(failure, recover=True)
                self.assertIsNotNone(libdir, "the dropped compile must be retried uncached")
                builds = [zccache for command, zccache in calls if command[:2] == ["cmake", "--build"]]
                self.assertEqual(builds, [None, "1"], "one rebuild, with ZCCACHE_DISABLE=1")

    def test_a_real_compile_error_is_not_retried(self):
        self.addCleanup(os.environ.pop, "ZCCACHE_DISABLE", None)
        libdir, calls = self.drive_build(
            "FAILED: [code=1] libobs/CMakeFiles/libobs-objects.dir/foo.c.o\n"
            "foo.c:1:1: error: 'x' undeclared\n",
            recover=True,
        )
        self.assertIsNone(libdir)
        builds = [zccache for command, zccache in calls if command[:2] == ["cmake", "--build"]]
        self.assertEqual(builds, [None], "a source error must not be retried")

    def test_a_failed_build_prints_the_diagnostic_not_targets_named_error(self):
        # #4870: targets such as encoder-error-ownership-link-support.c fill
        # the first 40 lines containing "error" ahead of the real failure,
        # and compile commands carry -Werror=return-type.
        progress = "".join(
            f"[{n}/7346] Building C object test/cmocka/CMakeFiles/test_{n}.dir/encoder-error-ownership-link-support.c.o\n"
            for n in range(1, 51)
        )
        log = self.out / "build.log"
        log.write_text(
            progress + "FAILED: [code=1] libobs/CMakeFiles/libobs.dir/obs.c.o\n"
            "/usr/bin/cc -Werror=return-type -c libobs/obs.c\n"
            "libobs/obs.c:12:3: error: 'x' undeclared\n"
            "ninja: build stopped: cannot make progress due to previous errors.\n",
            encoding="utf-8",
        )
        printed = self.module.error_lines(log).splitlines()
        self.assertIn("FAILED: [code=1] libobs/CMakeFiles/libobs.dir/obs.c.o", printed)
        self.assertIn("libobs/obs.c:12:3: error: 'x' undeclared", printed)
        self.assertFalse([line for line in printed if line.startswith("[")], "no ninja progress lines")
        self.assertNotIn("/usr/bin/cc -Werror=return-type -c libobs/obs.c", printed)

    def test_a_failed_build_with_no_diagnostic_prints_the_log_tail(self):
        log = self.out / "build.log"
        log.write_text("".join(f"line {n}\n" for n in range(100)) + "Killed\n", encoding="utf-8")
        printed = self.module.error_lines(log).splitlines()
        self.assertEqual(printed[-1], "Killed", "the tail shows how the build ended")


# A stub test: notes how many tests are running when it starts (the files in
# running/), stays a moment, prints a line and exits 0.
ISOLATION_STUB = """\
r="@RUNNING@"
touch "$r/@NAME@"
echo "@NAME@ $(ls "$r" | wc -l | tr -d ' ')" >> "@CONC@"
sleep 0.2
echo "output of @NAME@"
rm -f "$r/@NAME@"
exit 0
"""


class TsanTestCase(unittest.TestCase):
    """Builds small programs with the compiler's own ThreadSanitizer."""

    def setUp(self):
        self.module = load_module()
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = Path(tmp.name)

    def build(self, name: str, *arguments: str) -> subprocess.CompletedProcess[str]:
        command = ["cc", "-O2", "-g1", *arguments, "-o", str(self.tmp / name), "-pthread"]
        return subprocess.run(command, capture_output=True, text=True)

    def run_program(self, name: str) -> subprocess.CompletedProcess[str]:
        env = dict(os.environ, TSAN_OPTIONS="exitcode=66")
        return subprocess.run([str(self.tmp / name)], capture_output=True, text=True, env=env, timeout=120)

    def require_tsan(self) -> None:
        source = self.tmp / "plain_join.c"
        source.write_text(
            "#include <pthread.h>\n"
            "static void *run(void *p) { return p; }\n"
            "int main(void)\n{\n\tpthread_t t;\n"
            "\treturn pthread_create(&t, 0, run, 0) || pthread_join(t, 0);\n}\n",
            encoding="utf-8",
        )
        built = self.build("plain_join", "-fsanitize=thread", str(source))
        if built.returncode:
            self.skipTest("cc has no libtsan")
        ran = self.run_program("plain_join")
        if ran.returncode:
            self.skipTest(f"TSan does not run here: {ran.stderr.strip()[-200:]}")


@unittest.skipUnless(is_linux() and shutil.which("cc"), "needs a Linux C compiler")
class TsanClockjoinTest(TsanTestCase):
    """Qt 6.9 joins its threads with pthread_clockjoin_np(), which GCC's
    libtsan does not know: it stopped a test at its next thread (#7906)."""

    def test_the_program_holds_for_glibc(self):
        """The contract below is glibc's own, not only the forwarder's."""
        built = self.build("glibc", str(SANITIZE / "clockjoin_check.c"))
        self.assertEqual(built.returncode, 0, built.stderr)
        ran = self.run_program("glibc")
        self.assertEqual((ran.returncode, ran.stdout), (0, "ok\n"), ran.stderr)

    def test_tsan_sees_a_clock_join(self):
        self.require_tsan()
        with redirect_stdout(io.StringIO()):
            flags = self.module.tsan_clockjoin_flags(self.tmp)
        built = self.build("tsan", "-fsanitize=thread", str(SANITIZE / "clockjoin_check.c"), *flags)
        self.assertEqual(built.returncode, 0, built.stderr)
        ran = self.run_program("tsan")
        self.assertEqual((ran.returncode, ran.stdout), (0, "ok\n"), ran.stderr)

    def test_an_uninstrumented_library_calls_the_forwarder(self):
        """Qt is such a library, and a test can load it with dlopen()."""
        self.require_tsan()
        library = self.tmp / "library.c"
        library.write_text(
            "#define _GNU_SOURCE\n#include <pthread.h>\n"
            "int join(pthread_t t) { return pthread_clockjoin_np(t, 0, CLOCK_MONOTONIC, 0); }\n",
            encoding="utf-8",
        )
        program = self.tmp / "program.c"
        program.write_text(
            "#include <dlfcn.h>\n#include <pthread.h>\n"
            "static void *run(void *p) { return p; }\n"
            "int main(int argc, char **argv)\n{\n"
            "\tvoid *library = dlopen(argv[argc - 1], RTLD_NOW);\n"
            "\tif (!library) return 2;\n"
            '\tint (*join)(pthread_t) = (int (*)(pthread_t))dlsym(library, "join");\n'
            "\tfor (int i = 0; i < 3; i++) {\n\t\tpthread_t t;\n"
            "\t\tif (pthread_create(&t, 0, run, 0) || join(t)) return 1;\n\t}\n"
            "\treturn 0;\n}\n",
            encoding="utf-8",
        )
        built = self.build("library.so", "-shared", "-fPIC", str(library))
        self.assertEqual(built.returncode, 0, built.stderr)
        with redirect_stdout(io.StringIO()):
            flags = self.module.tsan_clockjoin_flags(self.tmp)
        built = self.build("program", "-fsanitize=thread", str(program), *flags, "-ldl")
        self.assertEqual(built.returncode, 0, built.stderr)
        ran = subprocess.run(
            [str(self.tmp / "program"), str(self.tmp / "library.so")], capture_output=True, text=True, timeout=120
        )
        self.assertEqual(ran.returncode, 0, ran.stderr)

    def test_a_libtsan_that_knows_the_function_gets_no_forwarder(self):
        """GCC may add it, as LLVM did; then tsan_clockjoin.c can go."""
        libtsan = self.tmp / "libtsan.so.2"
        libtsan.write_bytes(b"\0pthread_timedjoin_np\0pthread_clockjoin_np\0")
        printed = io.StringIO()
        with redirect_stdout(printed):
            self.assertEqual(self.module.tsan_clockjoin_flags(self.tmp, libtsan), [])
        self.assertIn("tsan_clockjoin.c can go", printed.getvalue())
        self.assertFalse((self.tmp / "tsan_clockjoin.o").exists())

    def test_only_executables_link_it(self):
        def linker_flags(exe_flags: str) -> dict[str, str]:
            command = self.module.configure_command(
                src=Path("/src"), build=Path("/b"), build_type="RelWithDebInfo", flags="-fx", backend="HYBRID",
                version="", exe_flags=exe_flags,
            )
            return dict(a[2:].split("=", 1) for a in command if "_LINKER_FLAGS=" in a)

        plain, linked = linker_flags(""), linker_flags("/b/tsan_clockjoin.o")
        self.assertEqual(linked.pop("CMAKE_EXE_LINKER_FLAGS"), plain.pop("CMAKE_EXE_LINKER_FLAGS") + " /b/tsan_clockjoin.o")
        self.assertEqual(linked, plain)

    def test_only_the_tsan_pass_links_it(self):
        for tool, wanted in (("tsan", True), ("tsan-rust", True), ("asan", False), ("valgrind", False)):
            with self.subTest(tool=tool):
                layout = self.module.Layout.for_tool(tool, "RelWithDebInfo")
                layout = replace(layout, out=self.tmp, build=self.tmp / tool)
                with (
                    patch.dict(os.environ),
                    patch.object(self.module, "run_logged", side_effect=lambda command, **_: command[0] == "rustup") as logged,
                    patch.object(self.module, "tail", return_value=""),
                    patch.object(self.module, "tsan_clockjoin_flags", return_value=["/x/tsan_clockjoin.o"]),
                    redirect_stdout(io.StringIO()),
                ):
                    self.module.build_obs(tool, "-fx", "RelWithDebInfo", layout)
                self.assertEqual("/x/tsan_clockjoin.o" in " ".join(logged.call_args.args[0]), wanted)


# What bitstream_reader_init() and _read_bits() of libobs-rust do, in C: built
# with TSan it stands for an instrumented archive, without for any other.
FAKE_RUST = """
#include <util/bitstream.h>
void bitstream_reader_init(struct bitstream_reader *r, uint8_t *data, size_t len)
{ r->pos = 0; r->subPos = 0x80; r->buf = data; r->len = len; }
uint8_t bitstream_reader_read_bits(struct bitstream_reader *r, int bits)
{ r->pos = (uint8_t)(r->pos + bits); return r->pos; }
"""


@unittest.skipUnless(is_linux() and all(map(shutil.which, ("cc", "ar", "nm", "objdump"))), "needs a Linux C toolchain")
class RustIsInstrumentedTest(TsanTestCase):
    """The tsan-rust pass stops when its Rust code is not instrumented: with
    soldr's Forge backend it would build, run and report nothing (#7940)."""

    def tree(self, archive: str, library: str) -> Path:
        """A build tree with a Rust archive and a libobs, each instrumented or not."""
        self.require_tsan()
        build = self.tmp / "build"
        archives = build / "cargo/build/x86_64-unknown-linux-gnu/release"
        (build / "libobs").mkdir(parents=True)
        archives.mkdir(parents=True)
        source = self.tmp / "fake_rust.c"
        source.write_text(FAKE_RUST, encoding="utf-8")
        compile_command = ["cc", "-O2", "-fPIC", f"-I{ROOT / 'libobs'}", str(source)]
        flags = {"instrumented": ["-fsanitize=thread"], "plain": []}
        obj = self.tmp / "fake_rust.o"
        subprocess.run([*compile_command, *flags[archive], "-c", "-o", str(obj)], check=True)
        subprocess.run(["ar", "qcs", str(archives / "liblibobs_rust.a"), str(obj)], check=True)
        output = build / "libobs/libobs.so.30"
        subprocess.run([*compile_command, *flags[library], "-shared", "-Wl,-soname,libobs.so.30", "-o", str(output)], check=True)
        return build

    def failures(self, build: Path) -> list[str]:
        return self.module.rust_check_failures(build, build / "libobs/libobs.so.30")

    def test_an_instrumented_build_passes(self):
        self.assertEqual(self.failures(self.tree("instrumented", "instrumented")), [])

    def test_a_plain_archive_fails(self):
        found = self.failures(self.tree("plain", "instrumented"))
        self.assertEqual(len(found), 1, found)
        self.assertIn("liblibobs_rust.a", found[0])

    def test_a_plain_library_fails_and_misses_the_race(self):
        found = "\n".join(self.failures(self.tree("instrumented", "plain")))
        self.assertIn("libobs.so.30: bitstream_reader_read_bits has no __tsan_ call", found)
        self.assertIn("rust race: not reported", found)
        self.assertIn("c race: not reported", found)
        self.assertNotIn("locked", found)

    def test_a_missing_archive_fails(self):
        build = self.tree("instrumented", "instrumented")
        (build / "cargo/build/x86_64-unknown-linux-gnu/release/liblibobs_rust.a").unlink()
        self.assertIn("no liblibobs_rust.a", "\n".join(self.failures(build)))

    def test_a_report_under_the_lock_fails(self):
        """An uninstrumented lock would be reported in every correct program."""
        build = self.tree("instrumented", "instrumented")
        source = (SANITIZE / "rust_race_check.c").read_text(encoding="utf-8")
        broken = self.tmp / "no_lock.c"
        broken.write_text(source.replace("if (locked)", "if (0)"), encoding="utf-8")
        with patch.object(self.module, "RUST_RACE_CHECK", broken):
            found = "\n".join(self.failures(build))
        self.assertIn("rust locked: reported", found)

    def test_a_race_that_one_run_misses_is_tried_again(self):
        """One unlucky schedule must not cost a nightly its pass."""
        build = self.tree("instrumented", "instrumented")
        source = (SANITIZE / "rust_race_check.c").read_text(encoding="utf-8")
        locked = 'locked = strcmp(argv[2], "locked") == 0;'
        self.assertIn(locked, source)
        # Every run adds a byte; the first two of the unlocked case take the lock.
        runs = self.tmp / "runs"
        late = self.tmp / "late_race.c"
        late.write_text(source.replace(locked, f"""{locked}
	if (!locked) {{
		FILE *runs = fopen("{runs}", "a+");
		fputc('x', runs);
		fseek(runs, 0, SEEK_END);
		locked = ftell(runs) < 3;
		fclose(runs);
	}}"""), encoding="utf-8")
        with patch.object(self.module, "RUST_RACE_CHECK", late):
            self.assertEqual(self.failures(build), [])
        self.assertGreaterEqual(runs.stat().st_size, 3)

    def test_the_c_backend_has_no_tsan_rust_pass(self):
        with patch.dict(os.environ, RUST_LIBOBS="OFF", SAN_OUT=str(self.tmp / "out")), patch.object(self.module, "build_obs") as build:
            printed = io.StringIO()
            with redirect_stderr(printed), redirect_stdout(io.StringIO()):
                self.assertEqual(self.module.main(["sanitize.py", "tsan-rust"]), 2)
        build.assert_not_called()
        self.assertIn("RUST_LIBOBS=OFF", printed.getvalue())

    def test_only_the_tsan_rust_pass_checks_and_a_failure_stops_it(self):
        for tool, wanted in (("tsan-rust", True), ("tsan", False), ("asan", False)):
            with self.subTest(tool=tool):
                layout = replace(self.module.Layout.for_tool(tool, "RelWithDebInfo"), out=self.tmp, build=self.tmp / tool, inst=self.tmp / tool)
                (layout.inst / "bin").mkdir(parents=True)
                (layout.inst / "libobs.so.30").touch()
                write_stub(layout.inst / "bin", "obs", "exit 0\n")
                printed = io.StringIO()
                with (
                    patch.dict(os.environ),
                    patch.object(self.module, "run_logged", return_value=True),
                    patch.object(self.module, "tsan_clockjoin_flags", return_value=[]),
                    patch.object(self.module, "rust_check_failures", return_value=["not instrumented"]) as check,
                    redirect_stdout(printed),
                ):
                    built = self.module.build_obs(tool, "-fx", "RelWithDebInfo", layout)
                self.assertEqual((check.called, built is None), (wanted, wanted))
                self.assertEqual("not instrumented" in printed.getvalue(), wanted)


class TestIsolationTest(unittest.TestCase):
    """What a pooled test shares (#3238, after #3251). On the one shared Xvfb
    display, tests side by side broke test_xshm_monitor_late in its setup
    ("cannot add RandR monitors", dispatch 41238464885): each asan test gets
    its own X server, as Tier 2 gives each test its own through xvfb-run.
    tsan runs in the same pool; valgrind runs two at a time (measured)."""

    def setUp(self):
        self.module = load_module()
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        (self.root / "running").mkdir()
        build = self.root / "build"
        self.layout = self.module.Layout(
            root=self.root, out=self.root / "asan", build=build, inst=build / "rundir", bin_dir=self.root / "bin"
        )

    def stub(self, name: str, serial: bool = False):
        body = (
            ISOLATION_STUB.replace("@RUNNING@", str(self.root / "running"))
            .replace("@CONC@", str(self.root / "concurrency.log"))
            .replace("@NAME@", name)
        )
        path = write_stub(self.root, name, body)
        return self.module.Test(name=name, workdir=str(self.root), command=(str(path),), serial=serial)

    def test_each_test_gets_its_own_x_server(self):
        fake = self.root / "fake-bin"
        fake.mkdir()
        record = self.root / "xvfb-run.log"
        # xvfb-run -n <number> -f <auth file> -s <screen> <command...>
        write_stub(fake, "xvfb-run", f'echo "$1|$2|$3|$4|${{DISPLAY:-none}}|$5|$6" >> "{record}"\nshift 6\nexec "$@"\n')
        tests = [self.stub(f"test_p{i}") for i in range(4)] + [self.stub("test_serial", serial=True)]
        env = {"PATH": f"{fake}{os.pathsep}{os.environ['PATH']}", "DISPLAY": ":99"}
        with patch.dict(os.environ, env), redirect_stdout(io.StringIO()):
            summary = self.module.run_tests("asan", tests, self.layout, jobs=2, private_displays=True)
        self.assertEqual(summary, [f"test_p{i} exit=0" for i in range(4)] + ["test_serial exit=0"])
        self.assertEqual((self.layout.out / "tests" / "test_p0.log").read_text(encoding="utf-8"), "output of test_p0\n")
        rows = [line.split("|") for line in record.read_text(encoding="utf-8").splitlines()]
        self.assertEqual(len(rows), 5, "every test, serial ones too, runs under its own xvfb-run")
        self.assertTrue(all(row[0] == "-n" and row[2] == "-f" and row[5] == "-s" for row in rows))
        self.assertEqual(len({row[1] for row in rows}), 5, "two tests got the same server number")
        self.assertEqual({row[4] for row in rows}, {"none"}, "a test inherited the shared DISPLAY")
        # Each case can disconnect the last X client at obs_shutdown; the next
        # obs_startup must not race an Xvfb reset (#3520, as in #1684).
        for row in rows:
            self.assertIn("-noreset", row[6].split())
            self.assertIn("1920x1080x24", row[6].split())
        # Each server has its own auth file in the build tree, not in
        # xvfb-run's temporary directory, so its cleanup only removes an empty
        # directory: a file left there (xauth's lock files, most likely) made
        # the cleanup fail, and xvfb-run's exit 5 replaced the test's (tsan
        # pool run 41275822723: test_xshm_monitor_move, test_media_cover_art_monitor).
        files = [Path(row[3]) for row in rows]
        self.assertEqual(len(set(files)), 5, "two servers share an auth file")
        self.assertTrue(all(f.parent == self.layout.build / "xauth" for f in files), files)

    def test_shared_display_does_not_reset_between_clients(self):
        # Serial runs and the app launch use this server rather than xvfb-run.
        with patch.dict(os.environ), patch.object(self.module.subprocess, "Popen") as popen, patch.object(
            self.module.time, "sleep"
        ):
            server = self.module.start_display()
        self.assertIs(server, popen.return_value)
        command = popen.call_args.args[0]
        self.assertEqual(command[0], "Xvfb")
        self.assertIn("-noreset", command)
        self.assertIn("1920x1080x24", command)

    def test_a_timed_out_test_leaves_no_process(self):
        """The limit stopped xvfb-run only: the valgrind below it ran on beside
        the later tests and the app launch (#7001)."""
        pid_file = self.root / "child.pid"
        path = write_stub(self.root, "test_stuck", f'sleep 60 &\necho $! > "{pid_file}"\nwait\n')
        test = self.module.Test(name="test_stuck", workdir=str(self.root), command=(str(path),))
        (self.layout.out / "tests").mkdir(parents=True)
        with patch.object(self.module, "TEST_TIMEOUT", 2):
            code = self.module.run_one_test("asan", test, [str(path)], self.layout)
        self.assertEqual(code, 124)
        child = int(pid_file.read_text(encoding="utf-8"))
        deadline = time.monotonic() + 10
        while self.module.pid_alive(child) and time.monotonic() < deadline:
            time.sleep(0.05)
        alive = self.module.pid_alive(child)
        if alive:
            os.kill(child, 9)
        self.assertFalse(alive, "the test's child process outlived the limit")

    def test_the_two_endless_valgrind_tests_stop_early(self):
        """Both used the full 600 s on every night that ran them (#7001)."""
        limit = self.module.test_timeout
        for name in ("test_audio_clock_drift", "test_slideshow_mem_cap"):
            self.assertEqual(limit("valgrind", name), 120)
            self.assertEqual(limit("asan", name), 600)
            self.assertEqual(limit("tsan", name), 600)
        self.assertEqual(limit("valgrind", "test_core"), 600)

    def test_private_displays_and_pool_size_per_tool(self):
        # tsan measured in a pool (41275822723): unit tests 20.3 -> 8.2 min.
        # valgrind with 4 jobs (41275824985) broke 9 tests on timing; with 2
        # jobs on 4 cores the pool part ran 1.78x faster and broke none, and
        # serial no longer fits the job's 150 minutes with every test built
        # without ASan (143 min and not done, 41281819710).
        self.assertTrue(self.module.private_displays("asan"))
        self.assertTrue(self.module.private_displays("tsan"))
        self.assertTrue(self.module.private_displays("valgrind"))
        with patch.dict(os.environ, {}):
            os.environ.pop("SANITIZE_JOBS", None)
            self.assertEqual(self.module.unit_test_jobs("asan"), os.cpu_count() or 1)
            self.assertEqual(self.module.unit_test_jobs("tsan"), os.cpu_count() or 1)
            self.assertEqual(self.module.unit_test_jobs("valgrind"), 2)
        with patch.dict(os.environ, {"SANITIZE_JOBS": "1"}):
            self.assertEqual(self.module.unit_test_jobs("valgrind"), 1)

    def test_run_unit_tests_uses_the_tool_settings(self):
        seen = {}

        def fake_run_tests(tool, tests, layout, runner=None, jobs=None, private_displays=False):
            seen.update(tool=tool, jobs=jobs, private_displays=private_displays)
            return []

        with patch.object(self.module, "run_tests", fake_run_tests), patch.object(
            self.module.subprocess, "run", return_value=self.module.subprocess.CompletedProcess([], 0, stdout='{"tests": []}')
        ):
            os.environ.pop("SANITIZE_JOBS", None)
            self.module.run_unit_tests("valgrind", self.layout)
        self.assertEqual(seen, {"tool": "valgrind", "jobs": 2, "private_displays": True})


class ParallelUnitTestsTest(unittest.TestCase):
    """Unit tests run concurrently, serial-marked ones alone (#3251)."""

    def setUp(self):
        self.module = load_module()

    def layout(self, root: Path):
        out = root / "out"
        return self.module.Layout(root=root, out=out, build=root / "build", inst=root / "inst", bin_dir=root / "bin")

    def stub_tests(self, root: Path, prefix: str, count: int, serial: bool = False):
        """`count` tests whose commands are real executables, as ctest lists them."""
        bin_dir = root / "stubs"
        bin_dir.mkdir(exist_ok=True)
        return [
            self.module.Test(
                name=f"{prefix}{i}",
                workdir="",
                command=(str(write_stub(bin_dir, f"{prefix}{i}", "exit 0\n")),),
                serial=serial,
            )
            for i in range(count)
        ]

    def test_independent_tests_overlap_and_keep_their_order(self):
        # Each test waits until all four run. A time limit instead of this
        # failed on a loaded machine.
        all_running = threading.Barrier(4, timeout=60)

        def runner(tool, test, command, layout):
            all_running.wait()
            return 0

        with tempfile.TemporaryDirectory() as tmp:
            tests = self.stub_tests(Path(tmp), "test_", 4)
            summary = self.module.run_tests("asan", tests, self.layout(Path(tmp)), runner=runner, jobs=4)
            durations = (Path(tmp) / "out" / "tests" / "durations.tsv").read_text(encoding="utf-8")
        self.assertEqual(summary, [f"test_{i} exit=0" for i in range(4)])
        self.assertEqual([line.split("\t")[0] for line in durations.splitlines()], [f"test_{i}" for i in range(4)])

    def test_the_summary_is_written_as_tests_finish(self):
        """The job's time limit stops the run between two tests, and the triage
        then reported "not run" for 1318 finished tests (#7001)."""
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            tests = self.stub_tests(root, "test_", 3)
            summary = root / "out" / "tests" / "summary.txt"
            seen = []

            def runner(tool, test, command, layout):
                seen.append(summary.read_text(encoding="utf-8").splitlines())
                return 0

            self.module.run_tests("asan", tests, self.layout(root), runner=runner, jobs=1)
            final = summary.read_text(encoding="utf-8").splitlines()
        marker = "# incomplete: 3 tests to run"
        self.assertEqual(
            seen, [[marker], [marker, "test_0 exit=0"], [marker, "test_0 exit=0", "test_1 exit=0"]]
        )
        self.assertEqual(final, [f"test_{i} exit=0" for i in range(3)])

    def test_serial_tests_never_overlap(self):
        running, peak = [0], [0]
        lock = threading.Lock()

        def runner(tool, test, command, layout):
            with lock:
                running[0] += 1
                peak[0] = max(peak[0], running[0])
            time.sleep(0.05)
            with lock:
                running[0] -= 1
            return 0

        with tempfile.TemporaryDirectory() as tmp:
            tests = self.stub_tests(Path(tmp), "test_s", 3, serial=True)
            self.module.run_tests("asan", tests, self.layout(Path(tmp)), runner=runner, jobs=4)
        self.assertEqual(peak[0], 1)

    def test_run_serial_and_resource_lock_mark_a_test_serial(self):
        payload = json.dumps({"tests": [
            {"name": "a", "command": ["/a"], "properties": [{"name": "RUN_SERIAL", "value": True}]},
            {"name": "b", "command": ["/b"], "properties": [{"name": "RESOURCE_LOCK", "value": ["x"]}]},
            {"name": "c", "command": ["/c"], "properties": []},
        ]})
        serial = {t.name: t.serial for t in self.module.ctest_tests(payload)}
        self.assertEqual(serial, {"a": True, "b": True, "c": False})


class UnwindPolicyTest(unittest.TestCase):
    """Only the tests that can reach FFmpeg keep the slow allocation
    unwinder; the rest take the fast one (#3249). The selection comes from
    the build's own test declarations, so this pins it against them."""

    def setUp(self):
        self.module = load_module()
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.out = Path(self.tmp.name)

    def layout(self, root: Path):
        return self.module.Layout(
            root=root, out=root / "out", build=root / "build", inst=root / "inst", bin_dir=root / "bin"
        )

    def test_ffmpeg_linked_tests_keep_the_slow_unwinder(self):
        policy = self.module.unwind_policy()
        # Declared with FFmpeg:: or OBS::media-playback in tests.d/*.cmake and
        # build/test-graph.d: a leak inside FFmpeg must still name its OBS
        # caller, which the fast unwinder cannot (#2035).
        for name in ("test_media_alpha_network", "test_media_remux", "test_svt_av1", "test_ffmpeg_mux_unwritable_path"):
            self.assertIn(name, policy.ffmpeg, name)
            self.assertFalse(policy.fast_unwind("asan", name), name)
        # The hand-kept exception: no FFmpeg library, but it dlopens every
        # plugin module, and it was unstable under the fast unwinder.
        self.assertIn("test_core_module_load", policy.declared)
        self.assertNotIn("test_core_module_load", policy.ffmpeg)
        self.assertFalse(policy.fast_unwind("asan", "test_core_module_load"))

    def test_the_rest_take_the_fast_unwinder(self):
        policy = self.module.unwind_policy()
        # The four tests #3249 measured the gain on, plus a pure-libobs one.
        for name in (
            "test_context_names",
            "test_canvas_destroy_scene_refs",
            "test_video_output_formats",
            "test_dock_proportions",
            "test_bmem",
        ):
            self.assertIn(name, policy.declared, name)
            self.assertNotIn(name, policy.ffmpeg, name)
            self.assertTrue(policy.fast_unwind("asan", name), name)
        # Most of the pass gets the fast unwinder, or the change buys nothing.
        fast = [name for name in policy.declared if policy.fast_unwind("asan", name)]
        self.assertGreater(len(fast), 500, len(fast))

    def test_an_undeclared_test_and_the_other_tools_keep_todays_option(self):
        policy = self.module.unwind_policy()
        # A test the scan cannot see falls back to what the pass did before.
        self.assertNotIn("test_declared_nowhere", policy.declared)
        self.assertFalse(policy.fast_unwind("asan", "test_declared_nowhere"))
        # fast_unwind_on_malloc is an ASan setting: the other passes are untouched.
        for tool in ("tsan", "valgrind"):
            self.assertFalse(policy.fast_unwind(tool, "test_bmem"), tool)

    def test_only_the_unwinder_differs_between_the_two_option_sets(self):
        slow = self.module.sanitizer_options(self.out, "t.")
        fast = self.module.sanitizer_options(self.out, "t.", fast_unwind=True)
        self.assertIn("fast_unwind_on_malloc=0", slow["ASAN_OPTIONS"])
        self.assertIn("fast_unwind_on_malloc=1", fast["ASAN_OPTIONS"])
        self.assertEqual(
            slow["ASAN_OPTIONS"].replace("fast_unwind_on_malloc=0", "fast_unwind_on_malloc=1"),
            fast["ASAN_OPTIONS"],
        )
        for key in ("UBSAN_OPTIONS", "TSAN_OPTIONS"):
            self.assertEqual(slow[key], fast[key], key)

    def test_a_run_puts_the_right_option_in_each_test_environment(self):
        """The selection reaches the test process, and the run records it."""
        root = self.out
        bin_dir = root / "stubs"
        bin_dir.mkdir()
        names = ("test_bmem", "test_media_remux")
        tests = [
            self.module.Test(
                name=name,
                workdir=str(bin_dir),
                command=(str(write_stub(bin_dir, name, 'printf "%s\\n" "$ASAN_OPTIONS"\n')),),
            )
            for name in names
        ]
        layout = self.layout(root)
        summary = self.module.run_tests("asan", tests, layout, jobs=2)
        tests_dir = layout.out / "tests"
        logs = {name: (tests_dir / f"{name}.log").read_text(encoding="utf-8") for name in names}
        self.assertEqual(summary, [f"{name} exit=0" for name in names])
        self.assertIn("fast_unwind_on_malloc=1", logs["test_bmem"])
        self.assertIn("fast_unwind_on_malloc=0", logs["test_media_remux"])
        self.assertEqual(
            (tests_dir / "unwind.tsv").read_text(encoding="utf-8"),
            "test_bmem\tfast_unwind_on_malloc=1\ntest_media_remux\tfast_unwind_on_malloc=0\n",
        )

    def test_list_unwind_prints_the_selection_without_a_build(self):
        out, err = io.StringIO(), io.StringIO()
        with redirect_stdout(out), redirect_stderr(err):
            code = self.module.main(["sanitize.py", "--list-unwind"])
        printed = out.getvalue()
        self.assertEqual(code, 0, err.getvalue())
        self.assertIn("fast_unwind_on_malloc=0\ttest_media_remux", printed)
        self.assertIn("fast_unwind_on_malloc=1\ttest_bmem", printed)
        self.assertIn("link FFmpeg", printed)

    def test_a_generator_expression_does_not_end_a_cmake_call(self):
        bodies = self.module.cmake_call_bodies(
            "target_link_libraries(\n  test_x\n  PRIVATE\n    FFmpeg::avutil\n    $<$<NOT:$<PLATFORM_ID:Windows>>:m>\n)\n"
            "target_link_libraries(test_y PRIVATE OBS::libobs)\n",
            "target_link_libraries",
        )
        self.assertEqual([self.module.first_word(body) for body in bodies], ["test_x", "test_y"])
        self.assertIn("FFmpeg::avutil", bodies[0])
        self.assertNotIn("FFmpeg", bodies[1])


if __name__ == "__main__":
    unittest.main()
