#!/usr/bin/env -S uv run --script
"""Rust test threads get 8 MB of stack (#7585).

    uv run python -m unittest ci/test_rust_test_stack.py

glibc takes a thread's thread-local storage from its stack. The C oracle
fixtures linked into obs-tests-core hold more than 1 MB of it, and each new
fixture adds some, so Rust's default of 2 MB let unrelated tests overflow.
"""

from __future__ import annotations

import tomllib
import unittest
from pathlib import Path

CONFIG = Path(__file__).resolve().parent.parent / ".cargo" / "config.toml"


class RustTestStackTest(unittest.TestCase):
    def test_cargo_and_nextest_give_test_threads_8_mb(self):
        self.assertTrue(CONFIG.is_file(), f"{CONFIG} sets RUST_MIN_STACK for all Rust tests")
        value = tomllib.loads(CONFIG.read_text(encoding="utf-8"))["env"]["RUST_MIN_STACK"]
        # A plain string: cargo then keeps a value that the caller has set.
        self.assertIsInstance(value, str)
        self.assertGreaterEqual(int(value), 8 * 1024 * 1024)


if __name__ == "__main__":
    unittest.main()
