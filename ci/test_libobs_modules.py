#!/usr/bin/env -S uv run --script
"""libobs compiles in its lib-modules (#3259).

    uv run python -m unittest ci/test_libobs_modules.py

libobs/cmake/modules.cmake moves each unity group off libobs-objects into
libobs-mod-<module>, the module libobs/build/modules.d assigns it
(ci/test_build_groups.py checks the manifest itself). These tests check
the CMake side:

- CMake's translation of the manifest's fnmatch patterns puts every libobs
  group in the same module as Python's fnmatch (run with `cmake -P`).
- Each module is a static archive linked whole into the shared libraries
  (#3261), and an OBJECT library it links is compile-only, so its objects
  are not linked twice.
- libobs/CMakeLists.txt splits last, after the host files that add sources to
  libobs-objects, and links the modules into the shared libraries.
"""

from __future__ import annotations

import fnmatch
import json
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MODULES = ROOT / "libobs" / "build" / "modules.d"
CMAKELISTS = ROOT / "libobs" / "CMakeLists.txt"


def groups() -> list[str]:
    names = []
    for path in sorted((ROOT / "libobs" / "build").iterdir()):
        match = re.fullmatch(r"libobs\.([^+]+)\+\.h\.(c|m)", path.name)
        if match:
            names.append(match.group(1))
    return names


def python_assignment() -> dict[str, str]:
    modules = {p.stem: json.loads(p.read_text(encoding="utf-8"))["groups"] for p in sorted(MODULES.glob("*.json"))}
    out = {}
    for group in groups():
        owners = [name for name, patterns in modules.items() if any(fnmatch.fnmatchcase(group, p) for p in patterns)]
        out[group] = owners[0] if len(owners) == 1 else "?"
    return out


@unittest.skipUnless(shutil.which("cmake"), "cmake is not installed")
class CmakeAssignmentTest(unittest.TestCase):
    def test_cmake_and_python_agree_on_every_group(self):
        script = (
            f'include("{(ROOT / "libobs" / "cmake" / "modules.cmake").as_posix()}")\n'
            "_libobs_read_modules(_names)\n"
            f'foreach(_group IN ITEMS {" ".join(groups())})\n'
            '  _libobs_module_of("${_group}" "${_names}" _module)\n'
            '  message(STATUS "${_group}=${_module}")\n'
            "endforeach()\n"
        )
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "assign.cmake"
            path.write_text(script, encoding="utf-8")
            done = subprocess.run(
                ["cmake", f"-DLIBOBS_MODULES_DIR={MODULES.as_posix()}", "-P", str(path)],
                capture_output=True,
                text=True,
            )
        self.assertEqual(done.returncode, 0, done.stderr)
        cmake = dict(
            line.removeprefix("-- ").split("=", 1)
            for line in (done.stdout + done.stderr).splitlines()
            if "=" in line and line.startswith("-- ")
        )
        self.assertEqual(cmake, python_assignment())


class SplitPlacementTest(unittest.TestCase):
    def test_split_runs_after_the_host_files_and_links_the_shared_libraries(self):
        text = CMAKELISTS.read_text(encoding="utf-8")
        split = text.find("libobs_split_modules(${LIBOBS_SHARED_TARGETS})")
        self.assertNotEqual(split, -1, "libobs/CMakeLists.txt does not split libobs-objects into modules")
        for host in ("os-windows", "os-macos", "os-linux", "os-freebsd"):
            self.assertLess(text.find(f"include(cmake/{host}.cmake)"), split, f"{host} adds sources after the split")
        self.assertNotIn("target_sources(libobs-objects", text[split:], "a source added after the split stays unsplit")

    def test_the_c_targets_ported_groups_split_first(self):
        # The C reference compiles the ported groups itself; they are the
        # `ported` module, split before its links gain the other modules (#7261).
        text = CMAKELISTS.read_text(encoding="utf-8")
        c_split = text.find("libobs_split_c_modules(${OBS_LIBOBS_C_TARGETS})")
        self.assertNotEqual(c_split, -1, "the C targets' ported groups are not a module")
        self.assertLess(c_split, text.find("libobs_split_modules(${LIBOBS_SHARED_TARGETS})"))



class ArchiveTest(unittest.TestCase):
    def test_modules_are_static_archives_linked_whole(self):
        text = (ROOT / "libobs" / "cmake" / "modules.cmake").read_text(encoding="utf-8")
        self.assertRegex(text, r"add_library\(\$\{_target\} STATIC ", "a module is not a static archive (#3261)")
        self.assertIn('"$<LINK_LIBRARY:WHOLE_ARCHIVE,${_target}>"', text, "a module archive is not linked whole")
        self.assertIn('_type STREQUAL "OBJECT_LIBRARY"', text, "a module would absorb a linked object library's objects")

if __name__ == "__main__":
    unittest.main()


class GraphicsPchTest(unittest.TestCase):
    """The graphics module compiles against graphics and util headers only (#3260)."""

    def test_graphics_groups_do_not_include_the_core_headers(self):
        graphics = json.loads((MODULES / "graphics.json").read_text(encoding="utf-8"))["groups"]
        build = ROOT / "libobs" / "build"
        checked = 0
        for group_file in sorted(build.glob("libobs.*+.h.c")):
            name = re.fullmatch(r"libobs\.([^+]+)\+\.h\.c", group_file.name).group(1)
            if not any(fnmatch.fnmatchcase(name, pattern) for pattern in graphics):
                continue
            pch = re.search(r'#include "(libobs/build/[^"]+\.pch\.h)"', group_file.read_text(encoding="utf-8"))
            self.assertIsNotNone(pch, group_file.name)
            text = (ROOT / pch.group(1)).read_text(encoding="utf-8")
            for core in ('"obs-internal.h"', '"obs.h"', '"obs-output-stop.h"'):
                self.assertNotIn(core, text, f"{group_file.name} reaches {core} through {pch.group(1)}")
            checked += 1
        self.assertGreater(checked, 0, "no graphics group found")
