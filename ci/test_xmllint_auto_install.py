"""RED -> GREEN tests for automatic xmllint resolution/installation (#7556).

Ensures ci/qt_xml_validate.ensure_xmllint() auto-installs xmllint on Nix and
Homebrew hosts (preserving apt-get support) and that ci/client_checks.py calls
ensure_xmllint() before probing xmllint --version so ./push does not silently
fall back to unattested slow-path PR CI.
"""

from __future__ import annotations

import contextlib
import io
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import client_checks

from client_checks import qt_xml_validate as qt_xml


class XmllintAutoInstallTest(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory(prefix="xmllint-auto-")
        self.addCleanup(self.tmp.cleanup)
        self.bin = Path(self.tmp.name) / "bin"
        self.bin.mkdir()
        self.home = Path(self.tmp.name) / "home"
        self.home.mkdir()
        self.calls = Path(self.tmp.name) / "calls.txt"
        self.keg = Path(self.tmp.name) / "opt/libxml2/bin/xmllint"
        self.enterContext(mock.patch.dict(os.environ, {"PATH": str(self.bin), "HOME": str(self.home)}, clear=True))
        self.enterContext(mock.patch.object(qt_xml, "_EXTRA_XMLLINT_CANDIDATES", (str(self.keg),)))

    def _stub_installer(self, name: str, target_xmllint: Path) -> Path:
        script = self.bin / name
        script.write_text(
            f"#!{sys.executable}\n"
            "import pathlib, sys\n"
            f"pathlib.Path({str(self.calls)!r}).write_text(' '.join(sys.argv[1:]) + '\\n', encoding='utf-8')\n"
            f"out = pathlib.Path({str(target_xmllint)!r})\n"
            "out.parent.mkdir(parents=True, exist_ok=True)\n"
            "out.write_text('#!/bin/sh\\necho \"xmllint: using libxml version 21503\"\\n', encoding='utf-8')\n"
            "out.chmod(0o755)\n",
            encoding="utf-8",
        )
        script.chmod(0o755)
        return script

    def test_ensure_xmllint_installs_via_nix_when_absent(self) -> None:
        profile = self.home / ".nix-profile/bin/xmllint"
        self._stub_installer("nix", profile)
        self.assertEqual(qt_xml.ensure_xmllint(), str(profile))
        self.assertTrue(self.calls.is_file(), "nix was never invoked")
        logged = self.calls.read_text(encoding="utf-8")
        self.assertIn("libxml2", logged)

    def test_ensure_xmllint_installs_via_brew_when_absent(self) -> None:
        self._stub_installer("brew", self.keg)
        self.assertEqual(qt_xml.ensure_xmllint(), str(self.keg))
        self.assertEqual(self.calls.read_text().strip(), "install libxml2")
        self.calls.unlink()
        self.assertEqual(qt_xml.ensure_xmllint(), str(self.keg))
        self.assertFalse(self.calls.exists(), "existing keg should not be reinstalled")

    def test_unusable_nix_does_not_mask_brew(self) -> None:
        nix = self.bin / "nix"
        nix.write_text("#!/bin/sh\nexit 1\n")
        nix.chmod(0o755)
        self._stub_installer("brew", self.keg)
        with contextlib.redirect_stdout(io.StringIO()) as output:
            self.assertEqual(qt_xml.ensure_xmllint(), str(self.keg))
        self.assertIn("via nix", output.getvalue())
        self.assertNotIn("::error::", output.getvalue())

    def test_pacman_never_refreshes_or_upgrades_on_failure(self) -> None:
        pacman = self.bin / "pacman"
        pacman.touch(mode=0o755)
        with mock.patch.object(qt_xml.subprocess, "run", return_value=mock.Mock(returncode=1)) as run:
            with contextlib.redirect_stdout(io.StringIO()) as output:
                self.assertIsNone(qt_xml.ensure_xmllint())
        run.assert_called_once_with(
            ["sudo", "-n", str(pacman), "-S", "--needed", "--noconfirm", "libxml2"], check=False
        )
        self.assertIn("pacman", output.getvalue())

    def test_failed_resolution_stops_before_version_probes(self) -> None:
        with mock.patch.object(qt_xml, "ensure_xmllint", return_value=None), mock.patch.object(
            client_checks.subprocess, "run"
        ) as run:
            with self.assertRaisesRegex(FileNotFoundError, "xmllint"):
                client_checks.tool_versions(swift=False)
        run.assert_not_called()

    def test_client_checks_tool_versions_resolves_xmllint_via_ensure_xmllint(self) -> None:
        alt_dir = Path(self.tmp.name) / "alt-bin"
        alt_dir.mkdir()
        alt_xml = alt_dir / "xmllint"
        alt_xml.write_text("#!/bin/sh\necho 'xmllint: test-auto 21503'\n", encoding="utf-8")
        alt_xml.chmod(0o755)

        self.assertTrue(
            hasattr(client_checks, "qt_xml_validate"),
            "client_checks must import qt_xml_validate to auto-ensure xmllint",
        )
        with mock.patch.object(
            client_checks.qt_xml_validate, "ensure_xmllint", return_value=str(alt_xml)
        ) as mocked:
            # Also stub subprocess.run for uv / schema-dependencies so the test is offline
            real_run = client_checks.subprocess.run

            def fake_run(argv, **kwargs):
                if argv[0] == str(alt_xml):
                    return real_run(argv, **kwargs)
                return mock.Mock(stdout="stub-version\n", stderr="", returncode=0)

            with mock.patch.object(client_checks.subprocess, "run", side_effect=fake_run):
                versions = client_checks.tool_versions(swift=False)

        mocked.assert_called_once()
        self.assertIn("test-auto 21503", versions["xmllint"])


if __name__ == "__main__":
    unittest.main()
