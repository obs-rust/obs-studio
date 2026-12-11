"""Regression guards for zero-stall capture paths across macOS, Windows, and X11 (#6567, #6568).

Usage:
    uv run python -m unittest ci/test_capture_zero_stall.py
"""

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


class CaptureZeroStallTest(unittest.TestCase):
    def test_mac_sck_does_not_lock_pixel_buffer_around_get_iosurface(self):
        text = (ROOT / "plugins/mac-capture/mac-sck-common.m.h").read_text(encoding="utf-8")
        self.assertIsNone(
            re.search(
                r"CVPixelBufferLockBaseAddress\([^)]*\);\s*IOSurfaceRef\s+\w+\s*=\s*CVPixelBufferGetIOSurface",
                text,
            ),
            "CVPixelBufferGetIOSurface must not be wrapped in CVPixelBufferLockBaseAddress(0) GPU->CPU sync",
        )

    def test_mac_avcapture_fastpath_does_not_lock_pixel_buffer_around_get_iosurface(self):
        text = (ROOT / "plugins/mac-avcapture/OBSAVCapture.m.h").read_text(encoding="utf-8")
        self.assertIsNone(
            re.search(
                r"CVPixelBufferLockBaseAddress\([^)]*\);\s*IOSurfaceRef\s+\w+\s*=\s*CVPixelBufferGetIOSurface",
                text,
            ),
            "OBSAVCapture fast path must not wrap CVPixelBufferGetIOSurface in CVPixelBufferLockBaseAddress(0)",
        )

    def test_mac_sck_queue_depth_is_bounded_to_four(self):
        text = (ROOT / "plugins/mac-capture/mac-sck-video-capture.m.h").read_text(encoding="utf-8")
        self.assertIn("setQueueDepth:4", text)
        self.assertNotIn("setQueueDepth:8", text)

    def test_d3d11_duplicator_skips_copy_when_no_present_or_accumulated_frames(self):
        text = (ROOT / "libobs-d3d11/d3d11-duplicator.cpp.hpp").read_text(encoding="utf-8")
        self.assertIn("info.LastPresentTime.QuadPart == 0", text)
        self.assertIn("info.AccumulatedFrames == 0", text)

    def test_winrt_capture_drains_to_latest_frame(self):
        text = (ROOT / "libobs-winrt/winrt-capture.cpp.hpp").read_text(encoding="utf-8")
        self.assertRegex(text, r"while\s*\([^)]*sender\.TryGetNextFrame\(\)")

    def test_xcursor_compares_width_to_width_and_height_to_height(self):
        text = (ROOT / "plugins/linux-capture/xcursor-xcb.c.h").read_text(encoding="utf-8")
        self.assertNotIn("data->last_height == xc->width", text)
        self.assertIn("data->last_width == xc->width && data->last_height == xc->height", text)


if __name__ == "__main__":
    unittest.main()
