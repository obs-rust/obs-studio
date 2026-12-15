#!/usr/bin/env -S uv run --script
"""obs-nvenc caches obs-nvenc-test's answer on Windows too.

    uv run python -m unittest ci/test_nvenc_caps_cache_windows.py

The Linux key (test/cmocka/test_nvenc_caps_cache.c) names the driver, the
NVIDIA GPUs and the test program. Windows had no key, so obs-nvenc-test ran
at every start: 0.3-0.46 s on an RTX 2060. The Windows key names the same
things: the driver's NVENC and CUDA libraries in System32 (sys_root's
Windows/System32 when given, as the tests root it), each NVIDIA display
adapter once, and the test program. Without the driver or an NVIDIA adapter
there is no key, so the test runs as before. EnumDisplayDevices cannot be
rooted in a fake tree, so this checks the source.
"""

import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "plugins/obs-nvenc/nvenc-caps-cache-windows.c.h"


class NvencCapsCacheWindows(unittest.TestCase):
    def body(self) -> str:
        text = SOURCE.read_text()
        start = text.index("char *nvenc_caps_cache_key(")
        return text[start : text.index("\n}\n", start)]

    def test_key_names_driver_gpus_and_test(self):
        body = self.body()
        for part in ('"nvenc", nvenc_dll', '"cuda", cuda_dll', '"test", test_exe', '"VEN_10DE"'):
            with self.subTest(part=part):
                self.assertIn(part, body)
        self.assertIn('"%s\\\\nvEncodeAPI64.dll"', body)
        self.assertIn('"%s\\\\nvcuda.dll"', body)

    def test_sys_root_roots_system32(self):
        self.assertIn('"%s/Windows/System32", sys_root', self.body())

    def test_no_driver_or_no_nvidia_gpu_means_no_key(self):
        body = self.body()
        self.assertIn("if (!ok)\n\t\treturn NULL;", body)
        self.assertIn("return found ? bstrdup(key) : NULL;", body)
        self.assertNotIn("UNUSED_PARAMETER", body)


if __name__ == "__main__":
    unittest.main()
