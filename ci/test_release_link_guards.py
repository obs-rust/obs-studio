#!/usr/bin/env -S uv run --script
"""Guards for release-rust.yaml Windows link and macOS QJsonArray regressions.

    uv run python -m unittest ci/test_release_link_guards.py
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RUST_OS_WINDOWS_CMAKE = ROOT / "libobs/cmake/rust-os-windows.cmake"
FRONTEND_DIR = ROOT / "frontend"


class ReleaseLinkGuardsTest(unittest.TestCase):
    def test_libobs_rust_windows_links_synchronization_and_ntdll_libs(self):
        """Rust 1.99+ (`nightly-2026-11-13`) std requires synchronization.lib
        (WaitOnAddress / WakeByAddress*) and ntdll.lib (NtReadFile / NtWriteFile /
        RtlNtStatusToDosError / NtQueryVolumeInformationFile) in Windows MSVC libobs builds."""
        text = RUST_OS_WINDOWS_CMAKE.read_text(encoding="utf-8")
        for lib in ("synchronization", "ntdll"):
            with self.subTest(lib=lib):
                self.assertRegex(
                    text,
                    rf"target_link_libraries\(\s*libobs_rust-static\s+INTERFACE\s+[^\)]*\b{lib}\b",
                    f"libobs/cmake/rust-os-windows.cmake must link {lib} for Rust 1.99+ std",
                )

    def test_frontend_qjsonarray_loops_bind_by_value(self):
        """Qt 6 QJsonArray const iterators yield QJsonValueConstRef by value; binding
        `const auto &` triggers Apple Clang -Werror,-Wrange-loop-bind-reference (#6955, #6952)."""
        offenders: list[str] = []
        for path in sorted(FRONTEND_DIR.rglob("*")):
            if path.suffix not in (".cpp", ".hpp", ".h", ".c"):
                continue
            lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
            for idx, line in enumerate(lines):
                if "QJsonArray" in line:
                    for nxt in range(idx + 1, min(idx + 5, len(lines))):
                        if re.search(r"for\s*\(\s*const\s+auto\s*&", lines[nxt]):
                            offenders.append(f"{path.relative_to(ROOT)}:{nxt + 1}: {lines[nxt].strip()}")
        self.assertEqual(offenders, [], "Bind QJsonArray loop elements by value (`const auto`), not `const auto &`")


if __name__ == "__main__":
    unittest.main()
