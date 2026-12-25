#!/usr/bin/env -S uv run --script
"""The Windows dependency DLLs are found on a host that has execute permissions (#7840).

    uv run python -m unittest ci/test_windows_dll_finders.py

The finders and `_check_library_location` look up each import library's DLL to
bundle it with the app. `find_program` skips a file without the execute bit,
and the DLLs in the obs-deps archives have none once a Linux host extracts
them. The finder then fell back to the import library, so a Windows package
built on Linux missed FFmpeg, x264 and CEF without any error.
"""

from __future__ import annotations

import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# DLL and import library of each finder, below the prefix it searches.
FILES = {
    "bin/avutil-60.dll": "",
    "lib/avutil.lib": "",
    "include/libavutil/avutil.h": "",
    "include/libavutil/version.h": "#define LIBAVUTIL_VERSION_MAJOR  60\n"
                                   "#define LIBAVUTIL_VERSION_MINOR  1\n#define LIBAVUTIL_VERSION_MICRO 2\n",
    "bin/libx264-164.dll": "",
    "lib/libx264.lib": "",
    "include/x264.h": "",
    "include/x264_config.h": '#define X264_POINTVER "0.164.3106"\n',
    "bin/detours.dll": "",
    "lib/detours.lib": "",
    "include/detours.h": "",
    "bin/qrcodegencpp.dll": "",
    "lib/qrcodegencpp.lib": "",
    "include/qrcodegen.hpp": "",
    "bin/srt.dll": "",
    "lib/srt.lib": "",
    "cef/include/cef_version.h": "#define CEF_VERSION_MAJOR 150\n#define CEF_VERSION_MINOR 0\n"
                                 "#define CEF_VERSION_PATCH 20\n",
    "cef/Release/libcef.dll": "",
    "cef/Release/libcef.lib": "",
    "cef/build/libcef_dll_wrapper/Release/libcef_dll_wrapper.lib": "",
}
# What must be found, by the variable that holds it.
EXPECTED = {
    "FFmpeg_avutil_LIBRARY": "bin/avutil-60.dll",
    "Libx264_LIBRARY": "bin/libx264-164.dll",
    "Detours_LIBRARY": "bin/detours.dll",
    "qrcodegencpp_LIBRARY": "bin/qrcodegencpp.dll",
    "CEF_LIBRARY_RELEASE": "cef/Release/libcef.dll",
    "library_paths_RELEASE": "bin/srt.dll",
}
PROJECT = """cmake_minimum_required(VERSION 3.28...3.30)
project(finders LANGUAGES NONE)
set(CMAKE_FIND_LIBRARY_PREFIXES "")
set(CMAKE_FIND_LIBRARY_SUFFIXES .lib)
set(CMAKE_DISABLE_FIND_PACKAGE_PkgConfig TRUE)
list(APPEND CMAKE_MODULE_PATH @ROOT@/cmake/finders @ROOT@/cmake/common @ROOT@/cmake/windows)
set(CEF_ROOT_DIR ${PREFIX}/cef)
find_package(FFmpeg REQUIRED COMPONENTS avutil)
find_package(Libx264 REQUIRED)
find_package(Detours REQUIRED)
find_package(qrcodegencpp REQUIRED)
find_package(CEF REQUIRED)
include(helpers)
# A static import library, as find_dependencies passes it.
set(library_type UNKNOWN_LIBRARY)
set(config RELEASE)
_check_library_location("${PREFIX}/lib/srt.lib")
foreach(name IN ITEMS @NAMES@)
  message(STATUS "FOUND ${name}=${${name}}")
endforeach()
"""


@unittest.skipUnless(shutil.which("cmake") and shutil.which("ninja"), "requires CMake and Ninja")
class WindowsDllFinders(unittest.TestCase):
    def test_dlls_without_the_execute_bit_are_found(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            scratch = Path(directory).resolve()
            prefix = scratch / "prefix"
            for name, text in FILES.items():
                path = prefix / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text)
                path.chmod(0o644)
            source = scratch / "source"
            source.mkdir()
            (source / "CMakeLists.txt").write_text(
                PROJECT.replace("@ROOT@", ROOT.as_posix()).replace("@NAMES@", " ".join(EXPECTED)))
            result = subprocess.run(
                ["cmake", "-G", "Ninja", "-S", source, "-B", scratch / "build", "-DCMAKE_SYSTEM_NAME=Windows",
                 f"-DPREFIX={prefix.as_posix()}", f"-DCMAKE_PREFIX_PATH={prefix.as_posix()}"],
                capture_output=True, text=True, timeout=120, check=False)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            found = dict(line.removeprefix("-- FOUND ").split("=", 1)
                         for line in result.stdout.splitlines() if line.startswith("-- FOUND "))
        self.assertEqual(found, {name: (prefix / path).as_posix() for name, path in EXPECTED.items()})


if __name__ == "__main__":
    unittest.main()
