"""RED -> GREEN tests for automatic xmllint resolution/installation (#7556).

Ensures ci/qt_xml_validate.ensure_xmllint() auto-installs xmllint on Nix and
Homebrew hosts (preserving apt-get support) and that ci/client_checks.py calls
ensure_xmllint() before probing xmllint --version so ./push does not silently
fall back to unattested slow-path PR CI.
"""

from __future__ import annotations

import importlib.util
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent
QT_XML_PATH = ROOT / "ci" / "qt_xml_validate.py"
CLIENT_CHECKS_PATH = ROOT / "ci" / "client_checks.py"


def _load(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, path)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class XmllintAutoInstallTest(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory(prefix="xmllint-auto-")
        self.addCleanup(self.tmp.cleanup)
        self.bin = Path(self.tmp.name) / "bin"
        self.bin.mkdir()
        self.home = Path(self.tmp.name) / "home"
        self.home.mkdir()
        self.calls = Path(self.tmp.name) / "calls.txt"

    def _stub(self, name: str, body: str) -> Path:
        script = self.bin / name
        script.write_text(f"#!/bin/sh\n{body}", encoding="utf-8")
        script.chmod(0o755)
        return script

    def test_ensure_xmllint_installs_via_nix_when_absent(self) -> None:
        qt_xml = _load("qt_xml_validate_nix_test", QT_XML_PATH)
        nix_profile_bin = self.home / ".nix-profile" / "bin"
        nix_profile_bin.mkdir(parents=True)
        # Stub `nix` creates an xmllint binary in ~/.nix-profile/bin when called
        self._stub(
            "nix",
            f'printf "%s\\n" "$@" >> "{self.calls}"\n'
            f'cat <<\'EOF\' > "{nix_profile_bin}/xmllint"\n'
            "#!/bin/sh\necho 'xmllint: using libxml version 21503'\nEOF\n"
            f'chmod +x "{nix_profile_bin}/xmllint"\n'
            "exit 0\n",
        )
        env = {"PATH": f"{self.bin}{os.pathsep}{nix_profile_bin}", "HOME": str(self.home)}
        with mock.patch.dict(os.environ, env, clear=True):
            found = qt_xml.ensure_xmllint()

        self.assertIsNotNone(found, "ensure_xmllint() failed to install xmllint via nix")
        self.assertEqual(Path(found).name, "xmllint")
        self.assertTrue(self.calls.is_file(), "nix was never invoked")
        logged = self.calls.read_text(encoding="utf-8")
        self.assertIn("libxml2", logged)

    def test_ensure_xmllint_installs_via_brew_when_absent(self) -> None:
        qt_xml = _load("qt_xml_validate_brew_test", QT_XML_PATH)
        self._stub(
            "brew",
            f'printf "%s\\n" "$@" >> "{self.calls}"\n'
            f'cat <<\'EOF\' > "{self.bin}/xmllint"\n'
            "#!/bin/sh\necho 'xmllint: using libxml version 21503'\nEOF\n"
            f'chmod +x "{self.bin}/xmllint"\n'
            "exit 0\n",
        )
        env = {"PATH": str(self.bin), "HOME": str(self.home)}
        with mock.patch.dict(os.environ, env, clear=True):
            found = qt_xml.ensure_xmllint()

        self.assertIsNotNone(found, "ensure_xmllint() failed to install xmllint via brew")
        self.assertEqual(Path(found).name, "xmllint")
        self.assertTrue(self.calls.is_file(), "brew was never invoked")
        self.assertIn("libxml2", self.calls.read_text(encoding="utf-8"))

    def test_client_checks_tool_versions_resolves_xmllint_via_ensure_xmllint(self) -> None:
        if str(ROOT / "ci") not in sys.path:
            sys.path.insert(0, str(ROOT / "ci"))
        client_checks = _load("client_checks_xmllint_test", CLIENT_CHECKS_PATH)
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
