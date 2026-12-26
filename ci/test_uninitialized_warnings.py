#!/usr/bin/env -S uv run --script
"""Clang reports on Linux what stops cl.exe with C4701 and C4703 (#7998)."""

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


class UninitializedWarningsTest(unittest.TestCase):
    def test_the_c_reference_stops_on_it(self) -> None:
        text = (ROOT / "rust/obs-c-oracle/build.rs").read_text(encoding="utf-8")
        block = re.search(r"if oracle\.get_compiler\(\)\.is_like_clang\(\) \|\| "
                          r"oracle\.get_compiler\(\)\.is_like_clang_cl\(\) \{(.*?)\n    \}", text, re.S)
        assert block, "no flags for both clang and clang-cl"
        self.assertIn('oracle.flag("-Wconditional-uninitialized")', block[1])

    def test_tier_2_stops_on_it(self) -> None:
        text = (ROOT / "test/cmocka/CMakeLists.txt").read_text(encoding="utf-8")
        self.assertIn(
            "add_compile_options($<$<COMPILE_LANG_AND_ID:C,AppleClang,Clang>:-Werror=conditional-uninitialized>)", text
        )


if __name__ == "__main__":
    unittest.main()
