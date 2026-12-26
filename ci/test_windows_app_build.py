#!/usr/bin/env -S uv run --script
"""The Linux driver for the Windows x64 app and the check of what it installs (#7840).

    uv run python -m unittest ci/test_windows_app_build.py
"""

from __future__ import annotations

import re
import struct
import sys
import tempfile
import unittest
from pathlib import Path

import windows_app_build as build
import windows_app_verify as verify
from test_plugin_staticlib_adapters import UNDEFINED, record

ROOT = Path(__file__).resolve().parent.parent


def pe(*exports: str) -> bytes:
    """A minimal 64-bit PE file whose export table names `exports`."""
    raw, va = 0x400, 0x1000
    names = b"".join(name.encode() + b"\0" for name in exports)
    pointers = 40 + 4 * len(exports)
    table = struct.pack("<IIHHIIIIIII", 0, 0, 0, 0, 0, 1, len(exports), len(exports), 0, va + 40, 0)
    at, rvas = pointers, b""
    for name in exports:
        rvas += struct.pack("<I", va + at)
        at += len(name) + 1
    section = table + rvas + names
    head = bytearray(raw)
    head[:2] = b"MZ"
    struct.pack_into("<I", head, 0x3C, 0x80)
    head[0x80:0x84] = b"PE\0\0"
    struct.pack_into("<HHIIIHH", head, 0x84, 0x8664, 1, 0, 0, 0, 240, 0)
    struct.pack_into("<H", head, 0x98, 0x20B)
    struct.pack_into("<I", head, 0x98 + 108, 16)
    if exports:
        struct.pack_into("<II", head, 0x98 + 112, va, len(section))
    struct.pack_into("<8sIIII", head, 0x98 + 240, b".rdata", len(section), va, len(section), raw)
    return bytes(head) + section


class Tree(unittest.TestCase):
    def setUp(self) -> None:
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)

    def add(self, name: str, *exports: str) -> None:
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(pe(*exports))


class PackageTest(Tree):
    INVENTORY = {
        "bin/64bit/obs.dll": ["obs_startup", "obs_shutdown"],
        "bin/64bit/zlib.dll": None,
        "core/win-capture/data/graphics-hook32.dll": ["dummy_debug_proc"],
    }

    def problems(self, release: bool = False) -> list[str]:
        return verify.package_problems(self.root, self.INVENTORY, release=release)

    def complete(self) -> None:
        self.add("bin/64bit/obs.dll", "obs_startup", "obs_shutdown")
        self.add("bin/64bit/zlib.dll", "inflate")
        self.add("core/win-capture/data/graphics-hook32.dll", "dummy_debug_proc")

    def test_the_native_files_and_names_pass(self) -> None:
        self.complete()
        self.assertEqual(self.problems(release=True), [])

    def test_a_missing_export_fails(self) -> None:
        self.complete()
        self.add("bin/64bit/obs.dll", "obs_startup")
        self.assertEqual(self.problems(), ["bin/64bit/obs.dll does not export obs_shutdown"])

    def test_a_missing_or_unknown_file_fails(self) -> None:
        self.complete()
        (self.root / "bin/64bit/zlib.dll").unlink()
        self.add("bin/64bit/stray.dll")
        self.assertEqual(
            self.problems(),
            ["bin/64bit/zlib.dll is missing", "bin/64bit/stray.dll is not in the native package"],
        )

    def test_missing_32_bit_helpers_pass_a_test_build_and_fail_a_release(self) -> None:
        self.complete()
        (self.root / "core/win-capture/data/graphics-hook32.dll").unlink()
        self.assertEqual(self.problems(), [])
        self.assertEqual(
            self.problems(release=True),
            ["core/win-capture/data/graphics-hook32.dll is missing: the 32-bit helpers are not built on Linux (#7841)"],
        )

    def test_a_file_that_is_no_program_fails(self) -> None:
        self.complete()
        (self.root / "bin/64bit/obs.dll").write_bytes(b"")
        self.assertEqual(self.problems(), ["bin/64bit/obs.dll is not a PE file"])

    def test_a_batch_file_without_crlf_fails(self) -> None:
        # cmd.exe can miss a goto label in a file with LF line ends; a Linux checkout has those.
        self.complete()
        script = self.root / "core/win-dshow/data/virtualcam-install.bat"
        script.parent.mkdir(parents=True)
        script.write_bytes(b"goto end\r\n:end\n")
        self.assertEqual(self.problems(), ["core/win-dshow/data/virtualcam-install.bat has LF line ends"])
        script.write_bytes(b"goto end\r\n:end\r\n")
        self.assertEqual(self.problems(), [])

    def test_the_build_writes_batch_files_with_crlf(self) -> None:
        text = (ROOT / "plugins/win-dshow/virtualcam-module/CMakeLists.txt").read_text(encoding="utf-8")
        calls = re.findall(r"configure_file\(([^)]*\.bat)\s*([^)]*)\)", text)
        self.assertEqual([style.strip() for _, style in calls], ["NEWLINE_STYLE CRLF"] * 2)

    def test_an_empty_package_fails(self) -> None:
        self.assertIn("bin/64bit/obs.dll is missing", self.problems())


class InventoryTest(unittest.TestCase):
    def test_the_checked_in_inventory_has_the_whole_package(self) -> None:
        inventory = verify.read_inventory()
        helpers = {name for name in inventory if verify.is_32_bit_helper(name)}
        self.assertEqual(
            {Path(name).name for name in helpers},
            {"graphics-hook32.dll", "get-graphics-offsets32.exe", "inject-helper32.exe", "obs-virtualcam-module32.dll"},
        )
        exports = inventory["bin/64bit/obs.dll"]
        assert exports is not None
        self.assertIn("obs_startup", exports)
        self.assertGreater(len(exports), 1700)
        for name in ("bin/64bit/obs64.exe", "bin/64bit/obs-frontend-api.dll", "data/obs-scripting/64bit/_obspython.pyd"):
            self.assertIsNotNone(inventory[name], name)


class LinkedArchiveTest(unittest.TestCase):
    NINJA = """\
build libobs/obs.dll libobs/obs.lib: C_SHARED_LIBRARY_LINKER__libobs_Release a.obj | x
  LINK_LIBRARIES = /WHOLEARCHIVE:libobs/libobs_rust.lib  /deps/lib/zlib.lib  kernel32.lib
  TARGET_FILE = libobs/obs.dll

build plugins/p/p.dll: C_MODULE_LIBRARY_LINKER__p_Release b.obj | libobs/obs.lib
  LINK_LIBRARIES = libobs/obs.lib  plugins/p/p_plugin.lib
  TARGET_FILE = plugins/p/p.dll

build plugins/p/unused.lib: CUSTOM_COMMAND
"""

    def test_only_archives_a_link_names_are_read(self) -> None:
        self.assertEqual(
            verify.linked_archives(self.NINJA),
            {"libobs/obs.dll": ["libobs/libobs_rust.lib"], "plugins/p/p.dll": ["plugins/p/p_plugin.lib"]},
        )

    def test_a_second_dllmain_fails(self) -> None:
        dump = record("obs_util-1.cgu.0.rcgu.o", "DllMain", ".text (3)") + record("m.o", "blog", UNDEFINED)
        self.assertEqual(verify.archive_problems("libobs/libobs_rust.lib", dump), [])
        self.assertEqual(
            verify.archive_problems("plugins/p/p_plugin.lib", dump),
            ["plugins/p/p_plugin.lib: obs_util-1.cgu.0.rcgu.o: DllMain"],
        )

    def test_a_libobs_adapter_in_a_plugin_fails(self) -> None:
        dump = record("a-1.cgu.0.rcgu.o", "wasapi_enum_friendly_name", UNDEFINED)
        self.assertEqual(
            verify.archive_problems("plugins/p/p_plugin.lib", dump),
            ["plugins/p/p_plugin.lib: a-1.cgu.0.rcgu.o: wasapi_enum_friendly_name"],
        )

    def test_a_graph_without_rust_archives_is_an_error(self) -> None:
        with self.assertRaisesRegex(ValueError, "no Rust archive"):
            verify.build_problems(Path("/nowhere"), "build a.dll: C_SHARED_LIBRARY_LINKER__a_Release a.obj\n", str)


class DriverTest(unittest.TestCase):
    def test_the_steps(self) -> None:
        steps = [" ".join(step) for step in build.steps(build.parse(["--jobs", "8"]))]
        self.assertEqual(len(steps), 4)
        self.assertTrue(steps[0].startswith("cmake --preset windows-cross-ci-x64"))
        self.assertIn("--parallel 8", steps[1])
        self.assertIn("--install", steps[2])
        self.assertIn("windows_app_verify.py", steps[3])
        self.assertNotIn("--release", steps[3])
        self.assertIn("--release", " ".join(build.steps(build.parse(["--release"]))[-1]))

    def test_the_install_starts_empty(self) -> None:
        # A file of an earlier build would hide one that is no longer installed.
        with tempfile.TemporaryDirectory() as tmp:
            old = Path(tmp) / "install" / "bin" / "old.dll"
            old.parent.mkdir(parents=True)
            old.touch()
            seen: list[bool] = []

            def run(step: list[str]) -> int:
                if "--install" in step:
                    seen.append(old.exists())
                return 0

            self.assertEqual(build.build(build.parse([]), Path(tmp), run), 0)
            self.assertEqual(seen, [False])

    def test_a_soldr_that_cannot_link_the_app_is_refused(self) -> None:
        for version in ("soldr 0.9.70", "soldr 0.9.70+patch.5db2398b2225", "soldr 0.9.9", "soldr 0.8.72\n"):
            with self.subTest(version=version):
                problem = build.soldr_problem(version) or ""
                for part in ("at least 0.9.71", "forge-ci/soldr#5291", "forge-ci/soldr#5293", version.strip()):
                    self.assertIn(part, problem)
        for version in ("soldr 0.9.71", "soldr 0.10.0", "soldr 1.0.0"):
            self.assertIsNone(build.soldr_problem(version), version)
        self.assertIn("unknown", build.soldr_problem("") or "")

    def test_cargo_output_stays_raw(self) -> None:
        self.assertEqual(build.environment({"SOLDR_PORCELAIN": "1"})["SOLDR_PORCELAIN"], "0")

    def test_the_host_library_path_does_not_reach_the_link(self) -> None:
        self.assertNotIn("LIB", build.environment({"LIB": "/usr/lib"}))


class CrateImportTest(unittest.TestCase):
    def test_every_import_names_one_crate(self) -> None:
        # Corrosion runs cargo once per import. Two crates in one import share their features, which put a second
        # DllMain in every plugin that links them (#7840).
        found = 0
        for area in ("cmake", "deps", "frontend", "libobs", "plugins", "shared"):
            files = [*(ROOT / area).rglob("CMakeLists.txt"), *(ROOT / area).rglob("*.cmake")]
            for path in files:
                text = re.sub(r"#.*", "", path.read_text(encoding="utf-8", errors="replace"))
                for call in re.findall(r"corrosion_import_crate\(([^)]*)\)", text):
                    found += 1
                    crates = re.search(r"\bCRATES\s+(.*?)(?=\s[A-Z_]{4,}\b|$)", call, re.S)
                    with self.subTest(file=str(path.relative_to(ROOT))):
                        assert crates, "CRATES is missing: every workspace member would be built together"
                        self.assertEqual(len(crates[1].split()), 1, crates[1])
        self.assertGreater(found, 10)


if __name__ == "__main__":
    unittest.main()
