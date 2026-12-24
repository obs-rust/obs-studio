#!/usr/bin/env -S uv run --script
"""config_close_fault.c interposes close$NOCANCEL on x86_64 macOS (#7646).

    uv run --no-project -m unittest ci/test_config_close_fault_macos.py

On x86_64-apple-darwin, Rust's libc::close binds to `_close$NOCANCEL` while
C's unistd.h `close` binds to `_close`. Without interposing `_close$NOCANCEL`
in `__DATA,__interpose`, `test_config_close_fault` never intercepts
`obs_util::platform::unix::close_file` under `ENABLE_RUST_LIBOBS=ON`.
"""

from __future__ import annotations

import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SHIM = ROOT / "test/cmocka/config_close_fault.c"


class ConfigCloseFaultMacosTest(unittest.TestCase):
    def test_interposes_close_nocancel_on_x86_64_macos(self) -> None:
        source = SHIM.read_text(encoding="utf-8")
        self.assertIn("_close$NOCANCEL", source)
        self.assertRegex(
            source,
            r"(?s)__DATA,__interpose.*fault_close_nocancel.*close_nocancel",
            "x86_64 macOS __DATA,__interpose table must interpose _close$NOCANCEL (#7646)",
        )


if __name__ == "__main__":
    unittest.main()
