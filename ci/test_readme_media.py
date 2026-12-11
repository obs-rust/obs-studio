#!/usr/bin/env -S uv run --script
"""Verify README/docs visual media hygiene, demo GIF budget, and SVG viewBox rules (#6425, #6426, #6429).

Uses Python stdlib only (no PIL/third-party deps) per ci/test_ci_tests_stdlib_only.py.

    uv run --no-project ci/test_readme_media.py
"""

from __future__ import annotations

import re
import struct
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
IMAGES = ROOT / "docs" / "images"
README = ROOT / "README.md"


def _png_size(raw: bytes) -> tuple[int, int]:
    if raw[:8] != b"\x89PNG\r\n\x1a\n" or raw[12:16] != b"IHDR":
        raise ValueError("not a PNG")
    return struct.unpack(">II", raw[16:24])


def _jpeg_size(raw: bytes) -> tuple[int, int]:
    if raw[:2] != b"\xff\xd8":
        raise ValueError("not a JPEG")
    i = 2
    while i + 9 < len(raw):
        if raw[i] != 0xFF:
            i += 1
            continue
        while i < len(raw) and raw[i] == 0xFF:
            i += 1
        if i >= len(raw):
            break
        marker = raw[i]
        i += 1
        if marker in (0xD8, 0xD9, 0x01) or 0xD0 <= marker <= 0xD7:
            continue
        if i + 2 > len(raw):
            break
        seg_len = struct.unpack(">H", raw[i : i + 2])[0]
        if marker in (0xC0, 0xC1, 0xC2) and i + 7 < len(raw):
            h, w = struct.unpack(">HH", raw[i + 3 : i + 7])
            return w, h
        i += seg_len
    raise ValueError("no SOF marker in JPEG")


def _skip_subblocks(raw: bytes, pos: int) -> int:
    while pos < len(raw):
        n = raw[pos]
        pos += 1
        if n == 0:
            return pos
        pos += n
    return pos


def _read_gif_ext(
    raw: bytes, pos: int, delays_cs: list[int], gce_records: list[tuple[int, bool]]
) -> tuple[int, bool]:
    label = raw[pos]
    pos += 1
    if label == 0xF9 and pos + 5 <= len(raw):
        blk_size = raw[pos]
        packed = raw[pos + 1]
        disposal = (packed >> 2) & 0x07
        has_transparency = bool(packed & 0x01)
        delays_cs.append(struct.unpack("<H", raw[pos + 2 : pos + 4])[0])
        gce_records.append((disposal, has_transparency))
        return pos + 1 + blk_size + 1, False
    if label == 0xFF and pos + 12 <= len(raw):
        blk_size = raw[pos]
        app = raw[pos + 1 : pos + 1 + blk_size]
        pos += 1 + blk_size
        loop0 = (
            app in (b"NETSCAPE2.0", b"ANIMEXTS1.0")
            and pos + 4 <= len(raw)
            and raw[pos] == 3
            and struct.unpack("<H", raw[pos + 2 : pos + 4])[0] == 0
        )
        return _skip_subblocks(raw, pos), loop0
    return _skip_subblocks(raw, pos), False


def _gif_info(raw: bytes) -> tuple[int, int, int, list[int], bool, int, list[tuple[int, bool, int, int]]]:
    """Return (width, height, n_frames, delays_cs, has_netscape_loop0, aspect_byte, frame_meta)."""
    if raw[:6] not in (b"GIF87a", b"GIF89a"):
        raise ValueError("not a GIF")
    w, h = struct.unpack("<HH", raw[6:10])
    aspect_byte = raw[12]
    pos = 13 + (3 * (1 << ((raw[10] & 0x07) + 1)) if raw[10] & 0x80 else 0)
    frames = 0
    delays_cs: list[int] = []
    gce_records: list[tuple[int, bool]] = []
    frame_meta: list[tuple[int, bool, int, int]] = []
    loop0 = False

    while pos < len(raw):
        b = raw[pos]
        pos += 1
        if b == 0x3B:
            break
        if b == 0x2C:
            frames += 1
            fw, fh = struct.unpack("<HH", raw[pos + 4 : pos + 8])
            disposal, has_trans = gce_records[-1] if len(gce_records) >= frames else (0, False)
            frame_meta.append((disposal, has_trans, fw, fh))
            lpacked = raw[pos + 8]
            pos += 10 + (3 * (1 << ((lpacked & 0x07) + 1)) if lpacked & 0x80 else 0)
            pos = _skip_subblocks(raw, pos)
        elif b == 0x21:
            pos, got_loop = _read_gif_ext(raw, pos, delays_cs, gce_records)
            loop0 = loop0 or got_loop
        else:
            break
    return w, h, frames, delays_cs, loop0, aspect_byte, frame_meta


class ReadmeMediaTest(unittest.TestCase):
    def test_no_bare_user_attachments_video_url_in_readme(self) -> None:
        readme = README.read_text(encoding="utf-8")
        self.assertNotIn("github.com/user-attachments/assets/", readme)
        self.assertIn("docs/images/ai-vs-obs-bugs-poster.jpg", readme)
        self.assertIn("https://obs-rust.github.io/propaganda/", readme)

    def test_poster_thumbnails_exist_and_are_compact(self) -> None:
        for name, max_bytes in (
            ("ai-vs-obs-bugs-poster.jpg", 100_000),
            ("techfren-endorsement-poster.jpg", 120_000),
        ):
            path = IMAGES / name
            with self.subTest(name=name):
                self.assertTrue(path.is_file(), f"missing {path}")
                self.assertLessEqual(path.stat().st_size, max_bytes)
                w, _h = _jpeg_size(path.read_bytes())
                self.assertGreaterEqual(w, 800)

    def test_demo_gif_meets_budget_and_animation_specs(self) -> None:
        readme = README.read_text(encoding="utf-8")
        self.assertIn("docs/images/obs-rust-demo.gif", readme)
        gif = IMAGES / "obs-rust-demo.gif"
        self.assertTrue(gif.is_file(), f"missing {gif}")
        self.assertLessEqual(gif.stat().st_size, 2_000_000, "demo GIF exceeds 2.0 MB cap")
        w, h, n_frames, delays_cs, loop0, aspect_byte, frame_meta = _gif_info(gif.read_bytes())
        self.assertGreaterEqual(n_frames, 20)
        self.assertTrue(loop0, "demo GIF must loop infinitely (NETSCAPE2.0 loop=0)")
        self.assertTrue(800 <= w <= 1000, f"unexpected GIF width: {w}")
        self.assertEqual(aspect_byte, 0, f"demo GIF pixel aspect ratio byte must be 0 (1:1), got {aspect_byte}")
        bad_disposals = [
            i
            for i in range(len(frame_meta) - 1)
            if frame_meta[i][0] == 2
            and (frame_meta[i + 1][1] or frame_meta[i + 1][2] < w or frame_meta[i + 1][3] < h)
        ]
        self.assertEqual(
            bad_disposals,
            [],
            f"demo GIF has disposal=2 (restore-to-background) before delta/transparent frames: {bad_disposals} (#6588)",
        )
        avg_cs = sum(delays_cs) / max(len(delays_cs), 1)
        self.assertGreater(avg_cs, 0)
        fps = 100.0 / avg_cs
        self.assertTrue(4.0 <= fps <= 8.0, f"expected 4-8 FPS, got {fps:.2f}")

    def test_logos_are_optimized(self) -> None:
        for rel in ("docs/images/obs-rust-logo.png", "tools/leaderboard/site/logo.png"):
            path = ROOT / rel
            with self.subTest(path=rel):
                self.assertTrue(path.is_file())
                self.assertLessEqual(path.stat().st_size, 50_000, f"{rel} still oversized")
                w, h = _png_size(path.read_bytes())
                self.assertEqual((w, h), (256, 256))

    def test_svgs_have_viewbox_and_no_orphaned_worker_banner(self) -> None:
        self.assertFalse((IMAGES / "worker-skill.svg").exists(), "orphaned worker-skill.svg should be removed")
        readme = README.read_text(encoding="utf-8")
        for social in (
            "social-discord.svg",
            "social-reddit.svg",
            "social-discussions.svg",
            "social-website.svg",
        ):
            with self.subTest(social=social):
                self.assertTrue((IMAGES / social).is_file(), f"missing {social}")
                self.assertIn(f"docs/images/{social}", readme)
        svgs = sorted(IMAGES.glob("*.svg"))
        self.assertGreaterEqual(len(svgs), 9)
        for svg in svgs:
            with self.subTest(svg=svg.name):
                text = svg.read_text(encoding="utf-8")
                self.assertRegex(text, r'\bviewBox="\d+ \d+ \d+ \d+"', f"{svg.name} missing integer viewBox")

    def test_appimage_main_window_is_valid_png(self) -> None:
        src = IMAGES / "appimage-main-window.png"
        self.assertTrue(src.is_file())
        w, h = _png_size(src.read_bytes())
        self.assertGreaterEqual(w, 1000)
        self.assertGreaterEqual(h, 600)


if __name__ == "__main__":
    unittest.main()
