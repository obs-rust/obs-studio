#!/usr/bin/env -S uv run --script
"""Fast-path Linux Qt frontend build (obs-rust/obs-studio#992).

Configures and links the OBS Qt frontend (the obs-studio target) against the
PREBUILT Qt prefix from obs-studio-libs (never compiles Qt), then builds and
runs the Qt-linked cmocka tests (tests.d fragments that find Qt6).

    uv run --no-project ci/linux_qt_frontend.py QT_PREFIX FFMPEG_PREFIX BUILD_DIR

Env: CCACHE_DIR (optional), CTEST_JOBS (default 4).

The build's -Wshadow warnings show the names MSVC rejects in the Windows app
(C4458, #7804); ci/linux_qt_frontend_shadow.py picks them out and fails the job.

After the tests it runs the C++ lint report (ci/cpp_lint.py, #5453) on the
build's compile DB. The report never fails the job.
"""

from __future__ import annotations

import os
import re
import subprocess
import sys
import time
from pathlib import Path

import linux_qt_frontend_shadow

SRC = Path(__file__).resolve().parent.parent
FRAGMENTS = SRC / "test" / "cmocka" / "tests.d"
USAGE = "usage: {name} QT_PREFIX FFMPEG_PREFIX BUILD_DIR"
# Test execution reads the build tree; keep it short and explicit.
ENABLE_FLAGS = [
    "-DENABLE_UNIT_TESTS=ON",
    "-DENABLE_RUST_LIBOBS=OFF",
    "-DENABLE_FRONTEND=ON",
    "-DENABLE_SCRIPTING=OFF",
    "-DENABLE_BROWSER=OFF",
    "-DENABLE_WEBSOCKET=OFF",
    "-DENABLE_AJA=OFF",
    "-DENABLE_WEBRTC=OFF",
    "-DENABLE_NVENC=OFF",
    "-DENABLE_QSV11=OFF",
    "-DENABLE_VST=OFF",
    "-DENABLE_VST3=ON",
    "-DENABLE_WAYLAND=OFF",
    "-DENABLE_VLC=OFF",
    "-DENABLE_NEW_MPEGTS_OUTPUT=OFF",
    "-DENABLE_NATIVE_NVENC=OFF",
    "-DOBS_SHADOW_WARNINGS=ON",
]
# The app, and the Qt plugin whose changes start this lane.
APP_TARGETS = ["obs-studio", "frontend-tools"]
# The shared Qt facade, exercised against the same real prefix, offscreen.
# Supplying the prefix makes missing Qt a failure rather than a local skip.
# The command the real-Qt facade tests run with (ci/ on PYTHONPATH, #2311).
UNITTEST = "uv run python -m unittest"
REAL_QT_TESTS = [
    "ci.test_shared_qt_platform.SharedQtPlatformTest.test_real_qt_offscreen",
    "ci.test_obsapp_theme_platform.OBSAppThemePlatformTest.test_real_qt_signal_delivery",
    "ci.test_theme_base_font.ThemeBaseFontTest.test_real_qt_theme_base_font",
    "ci.test_dialog_platform_facade.DialogPlatformFacadeTest.test_real_qt_display_notifications",
    "ci.test_vst_platform_facade.VstPlatformFacadeTest.test_real_qt_policy",
    "ci.test_widget_platform_facade.WidgetPlatformFacadeTest.test_live_x11_wayland_window_handles",
]
# The C++ lint report (#5453): only its gate code (new findings) fails the
# job; any other exit code and a timeout are printed, never raised. It has
# its own time budget; this is the stop.
# clazy is installed with apt only when there are groups to lint.
CPP_LINT = ["uv", "run", "--no-project", "ci/cpp_lint.py", "--build"]
CPP_LINT_TIMEOUT = 600
# ci/cpp_lint.py's GATE_FAILED: new findings in a PR or merge group (#5453
# step 3). The only exit code of the report that fails the job.
CPP_LINT_GATE_FAILED = 3
# The two forms `ninja -t targets all` gives a built executable: phony (from
# the cmocka test fragment) and the linker rule.
TARGET = re.compile(r"^([A-Za-z0-9_]*): phony$|^([A-Za-z0-9_]*): CXX_EXECUTABLE_LINKER")


def checked(argv: list[str], **kwargs) -> subprocess.CompletedProcess:
    """Run a command like `set -e` would: a failure keeps its exit code."""
    result = subprocess.run(argv, capture_output=True, text=True, **kwargs)
    if result.returncode != 0:
        sys.stdout.write(result.stdout)
        sys.stderr.write(result.stderr)
        sys.exit(result.returncode)
    return result


def logged(argv: list[str], log: Path) -> None:
    """Run a command with its output in both the log file and this console."""
    result = checked(argv)
    log.write_text(result.stdout, encoding="utf-8")
    sys.stdout.write(result.stdout)
    sys.stderr.write(result.stderr)


def qt_fragments() -> list[str]:
    """The cmocka fragments that find Qt6, as the shell's glob and grep gave them."""
    return sorted(
        path.stem for path in FRAGMENTS.glob("*.cmake") if "Qt6" in path.read_text(encoding="utf-8")
    )


# A test a fragment names in add_test(). A fragment can register several, e.g.
# test_vst3_host.cmake's C++/Rust comparisons (#5539).
REGISTERED = re.compile(r"\bNAME\s+(test_\w+)")


def registered_tests(built: list[str]) -> list[str]:
    """The built fragments' own names, then the other tests they register."""
    extra = {
        name
        for fragment in built
        for name in REGISTERED.findall((FRAGMENTS / f"{fragment}.cmake").read_text(encoding="utf-8"))
    }
    return [*built, *sorted(extra - set(built))]


# Qt fragments that may have no target, with the reason. Any other fragment
# without a target fails the job: a missing Qt module (QtTest) hid 8 tests
# while the job passed (#4837). A listed fragment that builds fails the job
# too, so the list cannot go stale. Empty since the pinned Qt asset has QtTest.
KNOWN_SKIPS: dict[str, str] = {}


def existing(tests: list[str], targets: set[str]) -> tuple[list[str], list[str]]:
    """(built, skipped): a fragment can skip its target when a Qt module is
    missing from the prebuilt archive (Qt6::Test is: test_hotkey_capture_mnemonic
    is not built, #992)."""
    built = [test for test in tests if test in targets]
    return built, [test for test in tests if test not in targets]


def skip_errors(built: list[str], skipped: list[str]) -> list[str]:
    """Unlisted skips and listed tests that build (#4837)."""
    errors = [f"{test}: no target (missing Qt module?), not in KNOWN_SKIPS" for test in skipped
              if test not in KNOWN_SKIPS]
    errors += [f"{test}: builds now, remove it from KNOWN_SKIPS" for test in built if test in KNOWN_SKIPS]
    return errors


def report_skips(built: list[str], skipped: list[str]) -> None:
    """Print the known skips; exit 1 on an unlisted skip or a stale entry."""
    for test in skipped:
        if test in KNOWN_SKIPS:
            print(f"== skipped (known: {KNOWN_SKIPS[test]}): {test}")
    errors = skip_errors(built, skipped)
    for error in errors:
        print(error, file=sys.stderr)
    if errors:
        sys.exit(1)


def ctest_regex(tests: list[str]) -> str:
    return "^(" + "|".join(tests) + ")$"


def phase(name: str, start: float) -> None:
    """Literal phase wall times distinguish compilation from test execution in
    overlap measurements (#1581)."""
    print(f"qt-phase phase={name} seconds={int(time.monotonic() - start)}", flush=True)


def run(qt: Path, ff: Path, build: Path) -> None:
    os.environ["PKG_CONFIG_PATH"] = f"{ff}/lib/pkgconfig" + (
        f":{os.environ['PKG_CONFIG_PATH']}" if os.environ.get("PKG_CONFIG_PATH") else ""
    )
    os.environ["LD_LIBRARY_PATH"] = f"{ff}/lib" + (
        f":{os.environ['LD_LIBRARY_PATH']}" if os.environ.get("LD_LIBRARY_PATH") else ""
    )

    start = time.monotonic()
    log = build / "build.configure.log"
    logged(
        ["cmake", "-S", str(SRC), "-B", str(build), "-G", "Ninja",
         "-DCMAKE_BUILD_TYPE=RelWithDebInfo",
         f"-DCMAKE_PREFIX_PATH={qt};{ff}", f"-DQt6_DIR={qt}/lib/cmake/Qt6",
         "-DCMAKE_C_COMPILER_LAUNCHER=ccache", "-DCMAKE_CXX_COMPILER_LAUNCHER=ccache",
         # compile_commands.json for the C++ lint report (#5453).
         "-DCMAKE_EXPORT_COMPILE_COMMANDS=ON",
         *ENABLE_FLAGS],
        log,
    )
    phase("configure", start)

    # The distro Qt must not be what got linked (#992).
    configure = log.read_text(encoding="utf-8")
    for line in configure.splitlines():
        if re.search(r"^-- Found Qt6|Qt6_DIR", line):
            print(line)
    cache = build / "CMakeCache.txt"
    cache_text = cache.read_text(encoding="utf-8") if cache.exists() else ""
    if not any(line.startswith(f"Qt6Widgets_DIR:PATH={qt}/") for line in cache_text.splitlines()):
        print("Qt6Widgets_DIR is not in the prebuilt prefix:", file=sys.stderr)
        for line in cache_text.splitlines():
            if re.match(r"^Qt6.*_DIR", line):
                print(line, file=sys.stderr)
        sys.exit(1)

    for line in [l for l in configure.splitlines() if re.search(r"FFmpeg|avcodec", l, re.IGNORECASE)][:5]:
        print(line)
    prefix = checked(["pkg-config", "--variable=prefix", "libavcodec"]).stdout.strip()
    if prefix != str(ff):
        print(f"libavcodec is not from {ff} ({prefix})", file=sys.stderr)
        sys.exit(1)
    print(checked(["pkg-config", "--modversion", "libavcodec"]).stdout.strip())

    # Qt-linked tests: tests.d fragments that find Qt6.
    targets = checked(["ninja", "-C", str(build), "-t", "targets", "all"]).stdout.splitlines()
    have = {next(group for group in match.groups() if group) for match in map(TARGET.match, targets) if match}
    built, skipped = existing(qt_fragments(), have)
    report_skips(built, skipped)
    print(f"== Qt-linked tests: {' '.join(built)}")

    start = time.monotonic()
    output = checked(["ninja", "-C", str(build), *APP_TARGETS, *built]).stdout
    phase("build", start)
    shadow_check(output, build)

    os.environ["LD_LIBRARY_PATH"] = f"{qt}/lib:{os.environ['LD_LIBRARY_PATH']}"
    os.environ["QT_PLUGIN_PATH"] = f"{qt}/plugins"
    # The tests import their ci/ siblings by name (#2311).
    checked([*UNITTEST.split(), *REAL_QT_TESTS],
            env=dict(os.environ, OBS_QT_TEST_PREFIX=str(qt), PYTHONPATH="ci"))

    start = time.monotonic()
    checked([
        "xvfb-run", "-a", "ctest", "--test-dir", str(build), "--output-on-failure",
        "-j", os.environ.get("CTEST_JOBS") or "4", "-R", ctest_regex(registered_tests(built)),
    ])
    phase("test", start)

    start = time.monotonic()
    cpp_lint(build)
    phase("lint", start)


def shadow_check(output: str, build: Path) -> None:
    """Exit 1 on a name the Windows app build rejects (#7804)."""
    start = time.monotonic()
    problems = linux_qt_frontend_shadow.problems(output, build, SRC)
    phase("shadow", start)
    if problems:
        print("\n".join(problems), file=sys.stderr)
        sys.exit(1)


def cpp_lint(build: Path) -> None:
    """The C++ lint report (#5453): only new findings (the gate code) fail the job."""
    try:
        result = subprocess.run([*CPP_LINT, str(build), "--install-clazy", "--gate"], cwd=SRC,
                                timeout=CPP_LINT_TIMEOUT)
    except (OSError, subprocess.SubprocessError) as error:
        print(f"== C++ lint report did not run: {error}", flush=True)
        return
    if result.returncode == CPP_LINT_GATE_FAILED:
        print("== new C++ lint findings: the report above names them and the baseline lines (#5453)",
              flush=True)
        sys.exit(1)
    if result.returncode != 0:
        print(f"== C++ lint report exited {result.returncode} (report only, ignored)", flush=True)


def main(argv: list[str]) -> int:
    if len(argv) != 4:
        print(USAGE.format(name=Path(argv[0]).name), file=sys.stderr)
        return 2
    qt = Path(argv[1]).resolve()
    ff = Path(argv[2]).resolve()
    build = Path(argv[3])
    if not (qt / "lib" / "cmake" / "Qt6" / "Qt6Config.cmake").is_file():
        print(f"no Qt6 in {qt}", file=sys.stderr)
        return 1
    build.mkdir(parents=True, exist_ok=True)
    run(qt, ff, build)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
