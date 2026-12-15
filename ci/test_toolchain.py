#!/usr/bin/env -S uv run --script
"""The Rust toolchain is pinned and every crate declares the MSRV
(obs-rust/obs-studio#136).

    uv run python -m unittest ci/test_toolchain.py
"""

from __future__ import annotations

import re
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


# The one place the expected Rust channel lives. It is the dated nightly pin
# shared across root `rust-toolchain.toml` and `dylints/*/rust-toolchain.toml`
# that the CI soldr version supports with Forge v0.2.0 and Dylint 6.6.0
# (obs-rust/obs-studio#6876, #6883). Change it only together with a soldr bump
# that supports the new pin.
SOLDR_SUPPORTED_RUST = "nightly-2026-11-13"
EXPECTED_MSRV = "1.98"
DATED_NIGHTLY_RE = r"^nightly-\d{4}-\d{2}-\d{2}$"

# Active build/CI files where a hardcoded Rust toolchain pin could drift.
PIN_SCAN = ("rust/tools/**/Dockerfile*", "rust/tools/**/*.sh", ".github/workflows/*.y*ml")
PIN_RE = re.compile(r"(?:toolchain|channel|rustc|rust)[\s:=\"'@-]+v?(nightly-\d{4}-\d{2}-\d{2}|\d+\.\d+\.\d+)\b", re.I)


def version(text: str) -> tuple[int, ...]:
    return tuple(int(part) for part in text.split("."))


class ToolchainTest(unittest.TestCase):
    def setUp(self):
        self.toolchain = tomllib.loads((ROOT / "rust-toolchain.toml").read_text())["toolchain"]
        self.workspace = tomllib.loads((ROOT / "Cargo.toml").read_text())

    def test_channel_is_a_dated_nightly(self):
        # "nightly" floats: a new nightly can change clippy -D warnings, Dylint
        # drivers, or Forge codegen availability for everyone at once.
        self.assertRegex(self.toolchain["channel"], DATED_NIGHTLY_RE)

    def test_channel_is_the_soldr_supported_version(self):
        self.assertEqual(
            self.toolchain["channel"],
            SOLDR_SUPPORTED_RUST,
            "rust-toolchain.toml must pin the dated nightly the CI soldr supports (SOLDR_SUPPORTED_RUST in ci/test_toolchain.py); bump only after a soldr bump",
        )

    def test_dylint_libraries_share_the_root_nightly(self):
        manifests = sorted((ROOT / "dylints").glob("*/rust-toolchain.toml"))
        self.assertTrue(manifests, "no dylints/*/rust-toolchain.toml found")
        for manifest in manifests:
            with self.subTest(manifest=str(manifest.relative_to(ROOT))):
                channel = tomllib.loads(manifest.read_text())["toolchain"]["channel"]
                self.assertRegex(channel, DATED_NIGHTLY_RE)
                self.assertEqual(
                    channel,
                    self.toolchain["channel"],
                    "root and Dylint toolchains must share one dated nightly for Forge + shared zccache (#6883)",
                )

    def test_workspace_forbids_unstable_features(self):
        soldr_meta = self.workspace["workspace"].get("metadata", {}).get("soldr", {})
        self.assertEqual(
            soldr_meta.get("allow_features"),
            [],
            "[workspace.metadata.soldr] allow_features = [] must guard stable compatibility on nightly (#6883)",
        )

    def test_msrv_matches_pin(self):
        msrv = self.workspace["workspace"]["package"]["rust-version"]
        self.assertEqual(msrv, EXPECTED_MSRV)

    def test_no_other_pin_disagrees(self):
        bad = []
        for pattern in PIN_SCAN:
            for path in sorted(ROOT.glob(pattern)):
                for m in PIN_RE.finditer(path.read_text(errors="ignore")):
                    if m.group(1) != SOLDR_SUPPORTED_RUST:
                        bad.append(f"{path.relative_to(ROOT)}: {m.group(0).strip()}")
        self.assertEqual(bad, [])

    def test_workspace_declares_msrv(self):
        msrv = self.workspace["workspace"]["package"].get("rust-version")
        self.assertIsNotNone(msrv, "[workspace.package] rust-version is missing")
        # A dated nightly reports X.Y.0-nightly; a two-component MSRV stays valid.
        self.assertRegex(msrv, r"^\d+\.\d+$")

    def test_crates_inherit_msrv(self):
        for manifest in sorted(ROOT.glob("rust/*/Cargo.toml")):
            package = tomllib.loads(manifest.read_text())["package"]
            with self.subTest(crate=manifest.parent.name):
                self.assertEqual(package.get("rust-version"), {"workspace": True})


if __name__ == "__main__":
    unittest.main()
