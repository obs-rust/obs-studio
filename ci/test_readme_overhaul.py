#!/usr/bin/env -S uv run --script
"""Verify the README.md overhaul invariants (#6428, #6424).

Uses Python stdlib only per ci/test_ci_tests_stdlib_only.py.

    uv run --no-project ci/test_readme_overhaul.py
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
README = ROOT / "README.md"
DOCS_INSTALL = ROOT / "docs" / "install.md"
ROOT_INSTALL = ROOT / "INSTALL"


class ReadmeOverhaulTest(unittest.TestCase):
    def setUp(self) -> None:
        self.text = README.read_text(encoding="utf-8")

    def test_links_obs_rust_website_and_script_installers(self) -> None:
        for needle in (
            "https://obs-rust.com/#download",
            "https://obs-rust.com/websocket/",
            "https://obs-rust.com/mcp/",
            "https://obs-rust.com/security/",
            "curl -fsSL https://obs-rust.com/install.sh | sh",
            "irm https://obs-rust.com/install.ps1 | iex",
        ):
            with self.subTest(needle=needle):
                self.assertIn(needle, self.text)

    def test_top_sections_and_consistent_os_order(self) -> None:
        install_pos = self.text.index("# Install")
        endorsement_pos = self.text.index("docs/images/techfren-endorsement-poster.jpg")
        leaderboard_pos = self.text.index("leaderboard/leaderboard.jpg")
        worker_pos = self.text.index("Want to help port OBS to Rust?")
        self.assertLess(endorsement_pos, install_pos, "Endorsement video should appear near the top before Install")
        self.assertLess(leaderboard_pos, install_pos, "Contributors leaderboard should appear near the top before Install")
        self.assertLess(worker_pos, install_pos, "Worker skill step-by-step guide should appear near the top before Install")
        self.assertIn("OBS Project User Abuse Hall of Fame", self.text)

        win_pos = self.text.index("## Windows (x64, arm64)")
        mac_pos = self.text.index("## macOS (arm64, x86_64)")
        lnx_pos = self.text.index("## Linux (x86_64)")
        self.assertLess(win_pos, mac_pos)
        self.assertLess(mac_pos, lnx_pos)

    def test_no_duplicate_leaderboard_workflow_badge_or_beta_only_claim(self) -> None:
        badge = "actions/workflows/leaderboard.yml/badge.svg?branch=master"
        self.assertEqual(self.text.count(badge), 1, "leaderboard workflow badge should appear only once")
        self.assertNotIn("OBS-Studio-Rust is a **beta**", self.text)
        self.assertNotIn("&nbsp;&nbsp;", self.text, "avoid &nbsp;&nbsp; asymmetric mobile wrapping")

    def test_docs_install_and_root_install_exist_and_align(self) -> None:
        self.assertTrue(DOCS_INSTALL.is_file(), "missing docs/install.md for NixOS and AppImage plugin deep-dives")
        doc = DOCS_INSTALL.read_text(encoding="utf-8")
        self.assertIn("programs.nix-ld.libraries", doc)
        self.assertIn("~/.local/share/obs-studio/plugins/", doc)
        root_install = ROOT_INSTALL.read_text(encoding="utf-8")
        self.assertIn("https://obs-rust.com/#download", root_install)
        self.assertIn(".msi", root_install)

    def test_preserves_obs_rust_com_limits_and_endorsement_assets(self) -> None:
        # Must keep all 6 regexes required by obs-rust.github.io/tools/build.py:LIMITS.
        for pat in (
            r"SmartScreen warns on the first start",
            r"signed and notarized when the project's release credentials are\s+configured",
            r"does not update itself yet",
            r"The AppImage is tested on AlmaLinux 8",
            r"later upstream changes are\s+not imported again",
            r"the OS may\s+ask for capture permissions again",
        ):
            with self.subTest(pattern=pat):
                self.assertRegex(self.text, pat)
        self.assertIn("docs/images/techfren-endorsement-poster.jpg", self.text)
        self.assertIn("CONSTITUTION.md", self.text)
        self.assertIn("not affiliated", self.text.lower())


if __name__ == "__main__":
    unittest.main()
