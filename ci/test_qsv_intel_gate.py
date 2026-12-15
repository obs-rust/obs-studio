#!/usr/bin/env -S uv run --script
"""obs-qsv11 skips obs-qsv-test.exe on a PC without an Intel GPU.

    uv run python -m unittest ci/test_qsv_intel_gate.py

QuickSync only runs on Intel GPUs. Without one (an Intel CPU with its iGPU
off behind another card, or an AMD CPU), starting obs-qsv-test.exe cost about
70 ms of every launch to report no adapters. check_adapters asks DXGI for an
adapter with Intel's vendor id first; when DXGI itself fails, the test
process still decides.
"""

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "plugins/obs-qsv11/common_utils_windows.cpp.hpp"


def function(text: str, signature: str) -> str:
    start = text.index(signature)
    return text[start : text.index("\n}\n", start)]


class QsvIntelGate(unittest.TestCase):
    def test_check_adapters_returns_before_the_test_process_without_intel(self):
        body = function(SOURCE.read_text(), "void check_adapters(")
        gate = body.index("if (!has_intel_adapter())")
        self.assertLess(gate, body.index('os_get_executable_path_ptr("obs-qsv-test.exe")'))
        early = body[gate : body.index("return;", gate)]
        self.assertIn("*adapter_count_out = 0;", early)

    def test_intel_adapter_check(self):
        body = function(SOURCE.read_text(), "static bool has_intel_adapter()")
        self.assertIn("CreateDXGIFactory1", body)
        self.assertIn("desc.VendorId == INTEL_VENDOR_ID", body)
        # DXGI failing is not "no Intel GPU": the test process decides.
        self.assertRegex(body, r"FAILED\(CreateDXGIFactory1[^\n]*\{\s*return true;")


if __name__ == "__main__":
    unittest.main()
