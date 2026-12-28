#!/usr/bin/env -S uv run --script
"""The Windows x64 app configures on Linux with soldr's clang-cl toolchain (#7840).

    uv run python -m unittest ci/test_windows_cross_configure.py

Small CMake projects with stand-in tools check each step that used to need
Visual Studio or a Windows program. Nothing here compiles the app, downloads a
file or runs soldr. The native Windows route is checked beside each step: it
must stay as it was.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import subprocess
import tempfile
import unittest
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WINDOWS = ROOT / "cmake" / "windows"
# The 32-bit helpers a Linux build does not make yet (#7841).
HELPERS_32BIT = ("graphics-hook32", "get-graphics-offsets32", "inject-helper32", "obs-virtualcam-module32")
# The Visual C++ runtime the native package ships beside obs64.exe.
RUNTIME = {"concrt140.dll", "msvcp140.dll", "msvcp140_1.dll", "msvcp140_2.dll", "msvcp140_atomic_wait.dll",
           "msvcp140_codecvt_ids.dll", "vcruntime140.dll", "vcruntime140_1.dll"}
MODULE_PATH = f"list(APPEND CMAKE_MODULE_PATH {ROOT}/cmake/common {ROOT}/cmake/windows {ROOT}/cmake/finders)\n"
CROSS = ("-DCMAKE_SYSTEM_NAME=Windows", "-DCMAKE_SYSTEM_PROCESSOR=AMD64")


def run(*command: object, env: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
    return subprocess.run([str(part) for part in command], capture_output=True, text=True, timeout=120, check=False,
                          env={**os.environ, **(env or {})})


def program(path: Path, body: str) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("#!/bin/sh\n" + body)
    path.chmod(0o755)
    return path


class Scratch(unittest.TestCase):
    def setUp(self) -> None:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.scratch = Path(directory.name).resolve()

    def configure(self, text: str, *options: str) -> subprocess.CompletedProcess[str]:
        source = self.scratch / "source"
        source.mkdir(exist_ok=True)
        (source / "CMakeLists.txt").write_text("cmake_minimum_required(VERSION 3.28...3.30)\n" + text)
        return run("cmake", "-G", "Ninja", "-S", source, "-B", self.scratch / "build", *options)

    def script(self, text: str, env: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
        file = self.scratch / "script.cmake"
        file.write_text(MODULE_PATH + text)
        return run("cmake", "-P", file, env=env)

    def assertOk(self, result: subprocess.CompletedProcess[str]) -> None:
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)


class Presets(unittest.TestCase):
    def setUp(self) -> None:
        data = json.loads((ROOT / "CMakePresets.json").read_text(encoding="utf-8"))
        self.presets = {preset["name"]: preset for preset in data["configurePresets"]}

    def test_the_cross_presets_use_ninja_and_the_soldr_toolchain(self) -> None:
        self.assertIn("windows-cross-x64", self.presets)
        preset = self.presets["windows-cross-x64"]
        self.assertEqual(preset["generator"], "Ninja")
        self.assertEqual(preset["binaryDir"], "${sourceDir}/build_x64")
        self.assertEqual(preset["toolchainFile"], "${sourceDir}/cmake/windows/toolchain-soldr-x64.cmake")
        self.assertTrue((WINDOWS / "toolchain-soldr-x64.cmake").is_file())
        # osconfig.cmake runs before project() reads the toolchain file.
        self.assertEqual(preset["cacheVariables"]["CMAKE_SYSTEM_NAME"]["value"], "Windows")
        ci = self.presets["windows-cross-ci-x64"]
        self.assertEqual(ci["inherits"], ["windows-cross-x64"])
        self.assertIs(ci["cacheVariables"]["CMAKE_COMPILE_WARNING_AS_ERROR"], True)
        self.assertIs(ci["cacheVariables"]["OBS_RELWITHDEBINFO_IPO"], True)

    def test_the_cross_app_has_the_features_of_the_native_one(self) -> None:
        self.assertIn("windows-cross-x64", self.presets)
        native = self.presets["windows-x64"]["cacheVariables"]
        cross = self.presets["windows-cross-x64"]["cacheVariables"]
        self.assertEqual({name: cross.get(name) for name in native}, native)

    def test_the_native_presets_are_unchanged(self) -> None:
        preset = self.presets["windows-x64"]
        self.assertEqual(preset["generator"], "Visual Studio 18 2026")
        self.assertEqual(preset["architecture"], "x64,version=10.0.26100.0")
        self.assertEqual(preset["condition"]["rhs"], "Windows")
        self.assertNotIn("toolchainFile", preset)


@unittest.skipUnless(shutil.which("cmake") and shutil.which("ninja"), "requires CMake and Ninja")
class Toolchain(Scratch):
    def generate(self, *mode: str) -> tuple[str, str]:
        """The toolchain file obs_soldr_cross_toolchain() writes, and the calls it made to soldr."""
        log = self.scratch / "calls"
        fake = program(self.scratch / "bin" / "soldr", f'echo "$@" >> "{log}"\nfor last; do :; done\n'
                       'case "$last" in --print-*) echo "/tools/$(echo "$*" | tr " " "_")";; esac\n')
        out = self.scratch / "toolchain.cmake"
        result = self.script(f'set(OBS_SOLDR_EXECUTABLE "{fake}")\ninclude(soldr)\n'
                             f'obs_soldr_cross_toolchain(win-x64 "{out}" {" ".join(mode)})\n')
        self.assertOk(result)
        return out.read_text(), log.read_text()

    def test_the_app_toolchain_asks_soldr_for_clang_cl_and_its_linker(self) -> None:
        text, calls = self.generate("DRIVER_MODE", "cl")
        for tool in ("cc", "cxx", "linker", "ar", "rc"):
            self.assertIn(f"--driver-mode cl --print-{tool}", calls)
        for variable, tool in (("C_COMPILER", "cc"), ("CXX_COMPILER", "cxx"), ("LINKER", "linker"), ("AR", "ar"),
                               ("RC_COMPILER", "rc")):
            self.assertRegex(text, rf'set\(CMAKE_{variable} "/tools/\S*--driver-mode_cl_--print-{tool}"\)')
        # The app links, so CMake's own checks have to link too, without the debug CRT the SDK on Linux lacks.
        self.assertNotIn("CMAKE_TRY_COMPILE_TARGET_TYPE", text)
        self.assertIn("set(CMAKE_TRY_COMPILE_CONFIGURATION Release)", text)

    def test_the_compile_check_keeps_its_toolchain(self) -> None:
        text, calls = self.generate()
        self.assertNotIn("--driver-mode", calls)
        self.assertIn("set(CMAKE_TRY_COMPILE_TARGET_TYPE STATIC_LIBRARY)", text)


@unittest.skipUnless(shutil.which("cmake") and shutil.which("ninja"), "requires CMake and Ninja")
class Architecture(Scratch):
    # compilerconfig.cmake needs a real compiler; its part is not what this checks.
    PROJECT = """project(arch LANGUAGES NONE)
file(WRITE "${CMAKE_BINARY_DIR}/modules/compilerconfig.cmake" "")
list(PREPEND CMAKE_MODULE_PATH "${CMAKE_BINARY_DIR}/modules")
include(@ROOT@/cmake/windows/architecture.cmake)
message(STATUS "platform=${CMAKE_VS_PLATFORM_NAME} parent=${OBS_PARENT_ARCHITECTURE} sdk=${CMAKE_VS_WINDOWS_TARGET_PLATFORM_VERSION}")
""".replace("@ROOT@", str(ROOT))

    def test_a_cross_build_names_the_platform_and_the_missing_32_bit_helpers(self) -> None:
        result = self.configure(self.PROJECT, *CROSS)
        self.assertOk(result)
        self.assertIn("platform=x64 parent=x64 sdk=10.0.26100.0", result.stdout)
        self.assertFalse((self.scratch / "source" / "build_x86").exists())
        warning = " ".join(result.stderr.split())
        self.assertIn("CMake Warning", warning)
        self.assertIn("#7841", warning)
        for helper in HELPERS_32BIT:
            self.assertIn(helper, warning)

    def test_a_cross_build_does_not_copy_32_bit_files_nobody_built(self) -> None:
        # Without build_x86 the copy after each helper's link failed the build of a fresh checkout.
        project = f"""project(copy LANGUAGES NONE)
{MODULE_PATH}include(helpers)
set(OBS_SOURCE_DIR "${{CMAKE_CURRENT_SOURCE_DIR}}")
set(OBS_OUTPUT_DIR "${{CMAKE_BINARY_DIR}}/rundir")
add_custom_target(inject-helper ALL)
_target_install_obs(inject-helper DESTINATION data x86)
"""
        self.assertOk(self.configure(project, *CROSS))
        self.assertOk(run("cmake", "--build", self.scratch / "build"))
        # The native build still needs its 32-bit helpers.
        shutil.rmtree(self.scratch / "build")
        self.assertOk(self.configure(project))
        native = run("cmake", "--build", self.scratch / "build")
        self.assertNotEqual(native.returncode, 0)
        self.assertIn("inject-helper32.dll", native.stdout + native.stderr)

    def test_another_processor_is_refused(self) -> None:
        result = self.configure(self.PROJECT, "-DCMAKE_SYSTEM_NAME=Windows", "-DCMAKE_SYSTEM_PROCESSOR=ARM64")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("ARM64", result.stderr)

    def test_the_top_level_and_the_helpers_ask_for_the_target_not_the_host(self) -> None:
        text = (ROOT / "CMakeLists.txt").read_text(encoding="utf-8")
        self.assertRegex(text, r"if\(OS_WINDOWS\)\s+include\([^)]*cmake/windows/architecture\.cmake")
        for name in ("win-capture/get-graphics-offsets", "win-capture/graphics-hook", "win-capture/inject-helper",
                     "win-dshow/virtualcam-module"):
            with self.subTest(name):
                text = (ROOT / "plugins" / name / "CMakeLists.txt").read_text(encoding="utf-8")
                blocks = re.findall(r'if\((CMAKE_VS_PLATFORM_NAME MATCHES "\(ARM64\|x64\)"[^\n]*)\)\n', text)
                self.assertEqual(blocks, ['CMAKE_VS_PLATFORM_NAME MATCHES "(ARM64|x64)" AND NOT CMAKE_CROSSCOMPILING'])


@unittest.skipUnless(shutil.which("cmake") and shutil.which("ninja"), "requires CMake and Ninja")
class IdlCompiler(Scratch):
    PROJECT = """project(idl LANGUAGES NONE)
include(@ROOT@/cmake/windows/idlfilehelper.cmake)
file(WRITE "${CMAKE_CURRENT_SOURCE_DIR}/api/Card.idl" "")
add_custom_target(card)
target_add_idl_files(card api/Card.idl)
""".replace("@ROOT@", str(ROOT))

    def test_a_cross_build_runs_widl(self) -> None:
        widl = program(self.scratch / "widl", 'echo "$@" >> calls\nwhile [ $# -gt 1 ]; do [ "$1" = -o ] && : > "$2"; '
                       'shift; done\n')
        self.assertOk(self.configure(self.PROJECT, *CROSS, f"-DOBS_WIDL={widl}"))
        self.assertOk(run("ninja", "-C", self.scratch / "build", "card"))
        build = self.scratch / "build"
        self.assertTrue((build / "Card.h").is_file() and (build / "Card_i.c").is_file())
        idl = self.scratch / "source" / "api" / "Card.idl"
        self.assertEqual((build / "calls").read_text().splitlines(),
                         [f"--win64 -h -o Card.h {idl}", f"--win64 -u -o Card_i.c {idl}"])

    def test_a_native_build_still_runs_midl(self) -> None:
        self.assertOk(self.configure(self.PROJECT))
        ninja = (self.scratch / "build" / "build.ninja").read_text()
        self.assertIn("midl /h Card.h /iid Card_i.c", ninja)


@unittest.skipUnless(shutil.which("cmake"), "requires CMake")
class Downloads(Scratch):
    def fetch(self, digest: str) -> subprocess.CompletedProcess[str]:
        return self.script(f'set(OBS_WINDOWS_CROSS_DIR "{self.scratch}/deps")\ninclude(cross-dependencies)\n'
                           f'obs_windows_cross_fetch(out sample "file://{self.scratch}/sample.vsix" {digest})\n'
                           'message(STATUS "out=${out}")\n')

    def archive(self) -> str:
        with zipfile.ZipFile(self.scratch / "sample.vsix", "w") as file:
            file.writestr("Contents/a.txt", "content")
        return hashlib.sha256((self.scratch / "sample.vsix").read_bytes()).hexdigest()

    def test_a_pinned_archive_is_unpacked_once(self) -> None:
        digest = self.archive()
        result = self.fetch(digest)
        self.assertOk(result)
        found = re.search(r"out=(\S+)", result.stdout)
        assert found
        self.assertEqual((Path(found[1]) / "Contents" / "a.txt").read_text(), "content")
        (self.scratch / "sample.vsix").unlink()
        self.assertOk(self.fetch(digest))

    def test_a_wrong_hash_or_a_missing_file_stops_the_configure(self) -> None:
        self.archive()
        result = self.fetch("0" * 64)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("sample", result.stderr)
        self.assertFalse(list(self.scratch.glob("deps/**/a.txt")))
        (self.scratch / "sample.vsix").unlink()
        self.assertNotEqual(self.fetch("0" * 64).returncode, 0)

    def test_microsoft_files_come_from_microsoft_and_every_file_is_pinned(self) -> None:
        text = (WINDOWS / "cross-dependencies.cmake").read_text(encoding="utf-8")
        pins = re.findall(r"obs_windows_cross_fetch\(\s*\w+\s+(\S+)\s+\"(https://[^\"]+)\"\s+([0-9a-f]{64})\s*\)", text)
        calls = re.findall(r"^\s*obs_windows_cross_fetch\(", text, re.M)
        self.assertEqual(len(pins), len(calls), "every download needs a literal https address and a SHA-256")
        hosts = {name: url.split("/")[2] for name, url, _ in pins}
        self.assertEqual(hosts, {
            "atl-headers": "download.visualstudio.microsoft.com",
            "atl-x64": "download.visualstudio.microsoft.com",
            "vc-runtime": "download.visualstudio.microsoft.com",
            "widl": "media.githubusercontent.com",
            "swig": "files.pythonhosted.org",
        })


class Packaging(unittest.TestCase):
    def test_the_cross_package_ships_the_runtime_of_the_native_one(self) -> None:
        text = (WINDOWS / "cpackconfig.cmake").read_text(encoding="utf-8")
        listed = re.search(r"if\(CMAKE_CROSSCOMPILING\)(.*?)else\(\)\s+include\(InstallRequiredSystemLibraries\)", text, re.S)
        self.assertIsNotNone(listed, "a Linux host has no Visual Studio for InstallRequiredSystemLibraries")
        assert listed
        self.assertEqual(set(re.findall(r"\b\w+140\w*\.dll", listed[1])), RUNTIME)
        self.assertNotIn("GLOB", listed[1])

    def test_python_scripting_keeps_the_stable_abi_with_stock_swig(self) -> None:
        # The patched SWIG of obs-deps defines Py_LIMITED_API itself; stock SWIG leaves it to the build.
        text = (ROOT / "shared/obs-scripting/obspython/CMakeLists.txt").read_text(encoding="utf-8")
        self.assertRegex(text, r"if\(OS_WINDOWS AND CMAKE_CROSSCOMPILING\)\s+target_compile_definitions\("
                               r"obspython PRIVATE Py_LIMITED_API=0x03080000\)")
        text = (ROOT / "shared/obs-scripting/cmake/python.cmake").read_text(encoding="utf-8")
        self.assertIn("if((OS_WINDOWS AND NOT CMAKE_CROSSCOMPILING) OR XCODE)", text)

    def test_a_cross_build_can_use_the_soldr_cache(self) -> None:
        text = (WINDOWS / "compilerconfig.cmake").read_text(encoding="utf-8")
        self.assertRegex(text, r"if\(CMAKE_CROSSCOMPILING\)\s+(#[^\n]*\s+)*include\(zccache\)")


if __name__ == "__main__":
    unittest.main()
