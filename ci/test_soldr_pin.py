#!/usr/bin/env -S uv run --script
"""The shared soldr bootstrap record matches CI's pins (#8148).

ci/soldr-bootstrap.json is the single source of truth for the soldr version and
per-target SHA-256 (#8148). cmake/common/soldr.cmake reads that record and
downloads its version when soldr is not on PATH (the cross-compile check,
cmake/cross/). The record's version must be the version every
zackees/setup-soldr step in .github/workflows/ installs, with a SHA256 and an
archive for each host it can download for.

    uv run python -m unittest ci/test_soldr_pin.py
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RECORD = ROOT / "ci" / "soldr-bootstrap.json"
HOSTS = {
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "x86_64-apple-darwin",
    "aarch64-apple-darwin",
    "x86_64-pc-windows-msvc",
    "aarch64-pc-windows-msvc",
}


VERSION_PATTERN = r"[0-9.]+(?:\+[0-9A-Za-z.-]+)?"


def record() -> dict:
    """The checked-in bootstrap record."""
    return json.loads(RECORD.read_text(encoding="utf-8"))


def record_pin() -> str:
    version = record()["version"]
    assert version, "soldr bootstrap record: missing version"
    return version


def version_core_tuple(version: str) -> tuple[int, ...]:
    return tuple(map(int, version.split("+", 1)[0].split(".")))


def workflow_pins() -> dict[str, set[str]]:
    """version: under each zackees/setup-soldr step, per workflow file."""
    pins: dict[str, set[str]] = {}
    for wf in sorted((ROOT / ".github/workflows").glob("*.y*ml")):
        lines = wf.read_text(encoding="utf-8").splitlines()
        for i, line in enumerate(lines):
            if "uses: zackees/setup-soldr@" not in line:
                continue
            # The step's keys (uses:, with:) share this indent; the step ends at
            # a shallower line (the next "- " step or the next job).
            indent = len(line) - len(line.lstrip())
            version = "implicit action default"
            for follow in lines[i + 1 :]:
                if follow.strip() and len(follow) - len(follow.lstrip()) < indent:
                    break
                m = re.match(rf"\s+version:\s*['\"]?({VERSION_PATTERN})", follow)
                if m:
                    version = m.group(1)
            pins.setdefault(wf.name, set()).add(version)
    return pins


class SoldrPinTest(unittest.TestCase):
    def test_soldr_with_clippy_inside_dylint_is_pinned(self):
        self.assertGreaterEqual(
            version_core_tuple(record_pin()), (0, 9, 73),
            "Issue #7828: `soldr lint` needs soldr >= 0.9.73 (Clippy inside the Dylint driver, soldr#6015; hyphenated CARGO_BIN_EXE_* under dash, soldr#6047)",
        )

    def test_soldr_0_9_70_is_pinned(self):
        self.assertGreaterEqual(
            version_core_tuple(record_pin()), (0, 9, 70),
            "Issue #8225 requires soldr >= 0.9.70 (soldr#5239 dep-info escape fix, soldr#5278 Dylint Clippy dep sharing, Forge v0.2.3)",
        )

    def test_forge_and_dylint_6_6_0_soldr_is_pinned(self):
        self.assertGreaterEqual(
            version_core_tuple(record_pin()), (0, 9, 68),
            "Meta #6876 / #6882 requires soldr >= 0.9.68 (Forge v0.2.0, Dylint 6.6.0, MemDecoder fix)",
        )

    def test_linux_hosted_darwin_toolchain_is_available(self):
        self.assertGreaterEqual(
            version_core_tuple(record_pin()), (0, 9, 54),
            "macOS run-only preparation requires soldr toolchain darwin (soldr#4168)",
        )

    def test_source_mtimes_keep_nanosecond_precision(self):
        self.assertGreaterEqual(
            version_core_tuple(record_pin()), (0, 9, 38),
            "Older Soldr source manifests truncate mtimes to milliseconds (#1359)",
        )

    def test_record_pin_matches_every_setup_soldr_step(self):
        pins = workflow_pins()
        self.assertTrue(pins, "no setup-soldr version: pins found")
        for wf, versions in pins.items():
            with self.subTest(workflow=wf):
                self.assertEqual(versions, {record_pin()})

    def test_every_downloadable_host_has_a_sha256_and_archive(self):
        targets = record()["targets"]
        self.assertEqual(set(targets), HOSTS)
        for host, spec in targets.items():
            with self.subTest(host=host):
                self.assertRegex(spec["sha256"], r"^[0-9a-f]{64}$")
                self.assertRegex(spec["archive"], r"^soldr-v[0-9.]+-.+\.tar\.zst$")


if __name__ == "__main__":
    unittest.main()
