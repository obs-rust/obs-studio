#!/usr/bin/env -S uv run --script
"""No build file lets the linker accept a symbol that is defined twice (#8383).

    uv run python -m unittest ci/test_forced_links.py

With /FORCE:MULTIPLE a function defined in both C and Rust links, the linker
chooses which one runs, and CMake drops the warning. Without such a flag every
linker rejects the duplicate, so the link itself is the check.
"""

from __future__ import annotations

import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# The /FORCE of link.exe and lld-link, not CMake's FORCE keyword or --force.
FORCED = re.compile(r"(?<![\w-])[/-]FORCE(?::\w+)?(?![\w-])|/IGNORE:4006\b|--allow-multiple-definition\b"
                    r"|\bmuldefs\b|-multiply_defined\b", re.I)
BUILD_FILES = ("*.cmake", "*CMakeLists.txt", "CMakePresets.json", "test/cmocka/**/*.json",
               "rust/obs-build/tests/**/*.json", "*build.rs", "*.cargo/config.toml", "*Cargo.toml")
# Path: why it still needs the flag.
ALLOWED = {
    "cmake/cross/CMakeLists.txt": "soldr puts the compiler builtins before the inputs (forge-ci/soldr#5291)",
}


def forced(text: str) -> bool:
    return any(FORCED.search(line) for line in text.splitlines() if not line.lstrip().startswith(("#", "//")))


class ForcedLinksTest(unittest.TestCase):
    def test_the_flags_are_recognized(self) -> None:
        for text in ('"LINKER:/FORCE:MULTIPLE"', '"name": "/force"', "-Wl,/Force:Unresolved", "-FORCE:MULTIPLE",
                     "/IGNORE:4006", "-Wl,--allow-multiple-definition", "-Wl,-z,muldefs", "-multiply_defined suppress"):
            self.assertTrue(forced(text), text)
        for text in ("# no /FORCE here", 'set(X 1 CACHE STRING "" FORCE)', "cmake/FORCED", "install --force",
                     "--force-exclude", "/FORCEINTEGRITY", "-force_load", "/IGNORE:4099"):
            self.assertFalse(forced(text), text)

    def test_no_build_file_accepts_duplicate_symbols(self) -> None:
        names = subprocess.run(["git", "ls-files", "-z", "--", *BUILD_FILES], cwd=ROOT, capture_output=True, text=True,
                               check=True).stdout.split("\0")
        files = [name for name in names if name and (ROOT / name).is_file()]
        self.assertGreater(len(files), 100)
        found = {name for name in files if forced((ROOT / name).read_text(encoding="utf-8", errors="replace"))}
        self.assertEqual(found - ALLOWED.keys(), set(),
                         "this flag hides symbols that are defined twice; remove the second definition (#8383)")
        self.assertEqual(ALLOWED.keys() - found, set(), "the flag is gone; remove the ALLOWED entry")

    def test_the_linker_rejects_a_function_defined_in_c_and_in_a_whole_archive(self) -> None:
        tools = {name: shutil.which(name) for name in ("clang", "lld-link", "llvm-lib")}
        if not all(tools.values()):
            self.skipTest("COFF tools unavailable")
        with tempfile.TemporaryDirectory(prefix="obs-forced-link-") as directory:
            def run(name: str, *args: str) -> subprocess.CompletedProcess[str]:
                return subprocess.run([str(tools[name]), *args], cwd=directory, capture_output=True, text=True,
                                      timeout=30, check=False)

            for name, value in (("c_side", 1), ("rust_side", 2)):
                (Path(directory) / f"{name}.c").write_text(f"int obs_twice(void) {{ return {value}; }}\n")
                built = run("clang", "--target=x86_64-pc-windows-msvc", "-c", f"{name}.c", "-o", f"{name}.obj")
                self.assertEqual(built.returncode, 0, built.stderr)
            self.assertEqual(run("llvm-lib", "/out:rust.lib", "rust_side.obj").returncode, 0)
            link = run("lld-link", "/dll", "/noentry", "/nodefaultlib", "/out:obs.dll", "c_side.obj",
                       "/wholearchive:rust.lib")
            self.assertNotEqual(link.returncode, 0)
            self.assertIn("duplicate symbol: obs_twice", link.stdout + link.stderr)


if __name__ == "__main__":
    unittest.main()
