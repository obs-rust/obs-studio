#!/usr/bin/env -S uv run --script
"""libobs-d3d11 falls back to the high GPU scheduling class without admin.

    uv run python -m unittest ci/test_d3d11_gpu_priority.py

With hardware-accelerated GPU scheduling off, set_priority asked only for
the realtime class, which needs administrator rights, and gave up when it
was refused: a game in the foreground then starved rendering and encoding
(2.6% rendering lag, 2.8% encoding lag in one user's log). It now retries
with the high class, keeps the class when SetGPUThreadPriority is refused,
and logs which class and thread priority took effect.
"""

import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "libobs-d3d11/d3d11-subsystem.cpp.hpp"


class D3D11GpuPriority(unittest.TestCase):
    def body(self) -> str:
        text = SOURCE.read_text()
        start = text.index("static bool set_priority(ID3D11Device *device, bool hags_enabled)")
        return text[start : text.index("\n}\n", start)]

    def test_realtime_refused_falls_back_to_high(self):
        body = self.body()
        retry = body.index("status != 0 && wanted == D3DKMT_SCHEDULINGPRIORITYCLASS_REALTIME")
        self.assertLess(retry, body.index("used = D3DKMT_SCHEDULINGPRIORITYCLASS_HIGH;"))
        self.assertEqual(body.count("D3DKMTSetProcessSchedulingPriorityClass(GetCurrentProcess()"), 2)

    def test_thread_priority_refusal_keeps_the_class(self):
        body = self.body()
        thread = body[body.index("SetGPUThreadPriority(GPU_PRIORITY_VAL)") :]
        self.assertNotIn("return false;", thread)
        self.assertIn('SUCCEEDED(hr) ? "set" : "not set"', thread)


if __name__ == "__main__":
    unittest.main()
