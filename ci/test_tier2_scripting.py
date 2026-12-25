#!/usr/bin/env -S uv run --script
"""Tier 2 builds and runs the tests that load a real script (#7978).

tests.d/ registers them only when the obs-scripting targets exist. Tier 2
configured with ENABLE_SCRIPTING=OFF, and only plugins/frontend-tools added
shared/obs-scripting, which needs the frontend: the tests dropped out of the
suite without a message.

    uv run python -m unittest ci/test_tier2_scripting.py
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
VALIDATE = ROOT / "rust" / "tools" / "linux-validate" / "validate.sh"
CMOCKA = ROOT / "test" / "cmocka" / "CMakeLists.txt"
PACKAGES = ROOT / "rust" / "tools" / "linux-validate" / "apt-packages.txt"


def configure_with_tests(text: str) -> str:
    """The validate.sh command that configures the tree with the unit tests."""
    commands = re.findall(r"^ *(?:tier2_configure|cmake) -S (?:.*\\\n)+.*$", text, re.MULTILINE)
    found = [command for command in commands if "-DENABLE_UNIT_TESTS=ON" in command]
    assert len(found) == 1, f"expected one configure with the unit tests, found {len(found)}"
    return found[0]


class Tier2ScriptingTest(unittest.TestCase):
    def test_the_test_tree_enables_scripting(self) -> None:
        command = configure_with_tests(VALIDATE.read_text(encoding="utf-8"))
        self.assertIn("-DENABLE_SCRIPTING=ON", command)
        self.assertNotIn("-DENABLE_SCRIPTING=OFF", command)
        for language in ("PYTHON", "LUA"):
            self.assertNotIn(f"-DENABLE_SCRIPTING_{language}=OFF", command)

    def test_scripting_exists_before_the_tests_look_for_it(self) -> None:
        text = CMOCKA.read_text(encoding="utf-8")
        added = re.search(
            r"^if\(ENABLE_SCRIPTING AND NOT TARGET OBS::scripting\)\n"
            r'  add_subdirectory\("\$\{CMAKE_SOURCE_DIR\}/shared/obs-scripting"',
            text,
            re.MULTILINE,
        )
        assert added is not None, "test/cmocka must add shared/obs-scripting when nothing else did"
        self.assertLess(added.start(), text.index('include("${_fragment}")'))

    def test_the_image_has_what_scripting_needs(self) -> None:
        packages = PACKAGES.read_text(encoding="utf-8").split()
        for package in ("swig", "python3-dev", "libluajit-5.1-dev"):
            self.assertIn(package, packages)


if __name__ == "__main__":
    unittest.main()
