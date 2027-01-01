#!/usr/bin/env -S uv run --script
"""Native GNU Linux CI jobs pin SOLDR_CODEGEN_BACKEND=forge (fail-fast), while
macOS, Windows, and cross-compile jobs leave it unset/auto (#6884, #6876).

    uv run python -m unittest ci/test_forge_backend_policy.py
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BUILD_PROJECT = ROOT / ".github/workflows/build-project.yaml"
RELEASE_RUST = ROOT / ".github/workflows/release-rust.yaml"
CI_TOOLING_DOC = ROOT / "docs/ci-tooling.md"

NATIVE_LINUX_FORGE_JOBS = (
    "ubuntu-build",
    "rust-tests-linux",
    "rust-lint-linux",
    "rust-linux-tier2-build",
)

NON_FORGE_SOLDR_JOBS = (
    "macos-build",
    "windows-build",
    "cross-compile",
    "rust-cross-lint",
    "rust-windows-link",
    "rust-tests-windows-wine",
    "cmocka-link",
    "rust-tier2-windows-wine",
    "rust-cross-lint-release",
    "rust-tests-macos-build",
    "rust-tests-windows",
    "rust-tier2-macos-build",
    "rust-tier2-macos-asan",
    "rust-tier2-windows",
)


def job_block(path: Path, name: str) -> str:
    text = path.read_text(encoding="utf-8")
    m = re.search(rf"^  {re.escape(name)}:\s*$", text, re.M)
    assert m, f"job {name!r} not found in {path.name}"
    rest = text[m.start() :]
    nxt = re.search(r"^  [a-zA-Z0-9_-]+:\s*$", rest[len(m.group(0)) :], re.M)
    return rest[: len(m.group(0)) + nxt.start()] if nxt else rest


class ForgeCodegenBackendPolicyTest(unittest.TestCase):
    def test_native_linux_jobs_pin_forge_fail_fast(self):
        for job in NATIVE_LINUX_FORGE_JOBS:
            with self.subTest(job=job):
                block = job_block(BUILD_PROJECT, job)
                self.assertRegex(
                    block,
                    r"(?m)^    env:\n(?:      .*\n)*?      SOLDR_CODEGEN_BACKEND:\s*forge\s*$",
                    f"{job} must set job-level SOLDR_CODEGEN_BACKEND: forge (#6884)",
                )

    def test_macos_windows_and_cross_jobs_do_not_pin_forge(self):
        for job in NON_FORGE_SOLDR_JOBS:
            with self.subTest(job=job):
                block = job_block(BUILD_PROJECT, job)
                self.assertNotIn(
                    "SOLDR_CODEGEN_BACKEND",
                    block,
                    f"cross/non-Linux job {job} must not pin SOLDR_CODEGEN_BACKEND=forge (#6884)",
                )

    def test_release_workflow_pins_llvm_on_linux_and_auto_elsewhere(self):
        block = job_block(RELEASE_RUST, "build")
        self.assertRegex(
            block,
            r"(?m)^    env:\n(?:      .*\n)*?      SOLDR_CODEGEN_BACKEND:\s*\$\{\{\s*matrix\.os == 'linux' && 'llvm' \|\| 'auto'\s*\}\}\s*$",
            "release-rust.yaml build job must set SOLDR_CODEGEN_BACKEND=llvm on Linux and auto elsewhere (empty string is invalid in soldr)",
        )
        self.assertNotRegex(
            block,
            r"SOLDR_CODEGEN_BACKEND:.*\|\|\s*''",
            "Never pass empty SOLDR_CODEGEN_BACKEND='' to soldr (rejected as invalid on macOS/Windows)",
        )

    def test_docs_document_llvm_fallback(self):
        doc = CI_TOOLING_DOC.read_text(encoding="utf-8")
        self.assertIn("SOLDR_CODEGEN_BACKEND=llvm", doc)
        self.assertIn("SOLDR_CODEGEN_BACKEND=forge", doc)


if __name__ == "__main__":
    unittest.main()
