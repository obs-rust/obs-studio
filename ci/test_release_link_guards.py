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
    def test_libobs_rust_windows_links_synchronization_lib(self):
        """Rust 1.99+ (`nightly-2026-11-13`) std::sys::sync requires synchronization.lib
        for WaitOnAddress / WakeByAddress* in Windows MSVC libobs builds (#6958, #6952)."""
        text = RUST_OS_WINDOWS_CMAKE.read_text(encoding="utf-8")
        self.assertRegex(
            text,
            r"target_link_libraries\(\s*libobs_rust-static\s+INTERFACE\s+[^\)]*\bsynchronization\b",
            "libobs/cmake/rust-os-windows.cmake must link synchronization for Rust 1.99+ std::sys::sync",
        )

    def test_libobs_rust_windows_links_ntdll(self):
        """Rust 1.99+ (`nightly-2026-11-13`) std calls NtReadFile, NtWriteFile,
        NtQueryVolumeInformationFile and RtlNtStatusToDosError from ntdll.lib; the
        native MSVC libobs link must pass it as the cross and cargo links do (#6974)."""
        text = RUST_OS_WINDOWS_CMAKE.read_text(encoding="utf-8")
        self.assertRegex(
            text,
            r"target_link_libraries\(\s*libobs_rust-static\s+INTERFACE\s+[^\)]*\bntdll\b",
            "libobs/cmake/rust-os-windows.cmake must link ntdll for Rust 1.99+ std",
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
