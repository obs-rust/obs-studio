#!/usr/bin/env -S uv run --script
"""Test the cross-platform script installers installer/install.sh and installer/install.ps1 (#6427).

    uv run --script ci/test_installers.py
"""

from __future__ import annotations

import functools
import hashlib
import http.server
import os
import re
import stat
import subprocess
import tempfile
import threading
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
INSTALL_SH = ROOT / "installer" / "install.sh"
INSTALL_PS1 = ROOT / "installer" / "install.ps1"


class _QuietHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, format: str, *args: object) -> None:
        return


def _start_fixture_server(directory: Path) -> tuple[http.server.ThreadingHTTPServer, str]:
    handler = functools.partial(_QuietHandler, directory=str(directory))
    srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
    thread = threading.Thread(target=srv.serve_forever, daemon=True)
    thread.start()
    return srv, f"http://127.0.0.1:{srv.server_port}"


class InstallerHygieneTest(unittest.TestCase):
    def test_install_sh_exists_is_lf_and_passes_sh_n(self) -> None:
        self.assertTrue(INSTALL_SH.is_file(), "missing installer/install.sh")
        raw = INSTALL_SH.read_bytes()
        self.assertTrue(raw.startswith(b"#!/bin/sh\n"), "install.sh must start with LF #!/bin/sh")
        self.assertNotIn(b"\r", raw, "install.sh must not contain CR bytes")
        text = raw.decode("utf-8")
        self.assertIn("https://obs-rust.com/install.sh", text)
        res = subprocess.run(["sh", "-n", str(INSTALL_SH)], capture_output=True, text=True)
        self.assertEqual(res.returncode, 0, res.stderr)

    def test_install_ps1_exists_is_pure_ascii_and_session_safe(self) -> None:
        self.assertTrue(INSTALL_PS1.is_file(), "missing installer/install.ps1")
        raw = INSTALL_PS1.read_bytes()
        # PowerShell 5.1 interprets UTF-8 without BOM as Windows-1252; pure 7-bit ASCII avoids mojibake.
        text = raw.decode("ascii")
        self.assertIn("https://obs-rust.com/install.ps1", text)
        self.assertIn("Set-StrictMode", text)
        self.assertIn("$ErrorActionPreference = 'Stop'", text)
        self.assertIn("Get-FileHash", text)
        # Never call bare `exit` (kills the caller's PowerShell window under `irm ... | iex`).
        for line in text.splitlines():
            stripped = line.strip()
            if stripped.startswith("#"):
                continue
            self.assertNotRegex(stripped, r"(?i)^exit(\s+\d+)?$", f"bare exit in install.ps1: {stripped}")


class InstallShBehaviorTest(unittest.TestCase):
    def _run_sh(self, args: list[str], env: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
        run_env = os.environ.copy()
        if env:
            run_env.update(env)
        return subprocess.run(["sh", str(INSTALL_SH), *args], capture_output=True, text=True, env=run_env)

    def test_help_and_dry_run(self) -> None:
        res = self._run_sh(["--help"])
        self.assertEqual(res.returncode, 0, res.stderr)
        self.assertIn("https://obs-rust.com/install.sh", res.stdout)

        dry = self._run_sh(["--dry-run", "--version", "1.0.0"])
        self.assertEqual(dry.returncode, 0, dry.stderr)
        self.assertIn("obs-studio-rust-v1.0.0", dry.stdout)
        self.assertIn("SHA256SUMS", dry.stdout)

    def test_rejects_invalid_version_tag(self) -> None:
        res = self._run_sh(["--dry-run", "--version", "1.0.0;rm -rf /"])
        self.assertNotEqual(res.returncode, 0)
        self.assertIn("invalid version", res.stderr.lower())

    def test_unsupported_arch_fails_cleanly(self) -> None:
        res = self._run_sh(
            ["--dry-run", "--version", "1.0.0"],
            env={"OBS_RUST_TEST_UNAME_S": "Linux", "OBS_RUST_TEST_UNAME_M": "aarch64"},
        )
        self.assertNotEqual(res.returncode, 0)
        self.assertIn("aarch64", res.stderr)

    def test_windows_shell_points_to_ps1(self) -> None:
        res = self._run_sh(
            ["--dry-run", "--version", "1.0.0"],
            env={"OBS_RUST_TEST_UNAME_S": "MINGW64_NT-10.0", "OBS_RUST_TEST_UNAME_M": "x86_64"},
        )
        self.assertNotEqual(res.returncode, 0)
        self.assertIn("irm https://obs-rust.com/install.ps1 | iex", res.stderr)

    def test_linux_appimage_valid_install_and_tampered_sha256_fail_closed(self) -> None:
        asset_name = "OBS-Studio-Rust-1.0.0-linux-x86_64.AppImage"
        payload = b"#!/bin/sh\necho fake-obs-appimage\n"
        good_sha = hashlib.sha256(payload).hexdigest()

        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            serve = root / "serve" / "obs-studio-rust-v1.0.0"
            serve.mkdir(parents=True)
            (serve / asset_name).write_bytes(payload)
            (serve / "SHA256SUMS").write_text(f"{good_sha}  {asset_name}\n", encoding="utf-8")

            srv, base_url = _start_fixture_server(root / "serve")
            try:
                home = root / "home"
                home.mkdir()
                env = {
                    "HOME": str(home),
                    "XDG_DATA_HOME": str(home / ".local" / "share"),
                    "OBS_RUST_TEST_UNAME_S": "Linux",
                    "OBS_RUST_TEST_UNAME_M": "x86_64",
                    "OBS_RUST_TEST_BASE_URL": base_url,
                }
                ok = self._run_sh(["--version", "1.0.0"], env=env)
                self.assertEqual(ok.returncode, 0, ok.stdout + ok.stderr)

                installed = home / ".local" / "share" / "obs-studio-rust" / "OBS-Studio-Rust.AppImage"
                symlink = home / ".local" / "bin" / "obs-studio-rust-gui"
                cli_bin = home / ".local" / "bin" / "obs-studio-rust"
                desktop = home / ".local" / "share" / "applications" / "io.github.obs_rust.OBSStudioRust.desktop"

                self.assertTrue(installed.is_file())
                self.assertEqual(installed.read_bytes(), payload)
                self.assertTrue(bool(installed.stat().st_mode & stat.S_IXUSR))
                self.assertTrue(symlink.is_symlink())
                self.assertEqual(symlink.resolve(), installed.resolve())
                self.assertFalse(cli_bin.exists(), "must not overwrite obs-studio-rust CLI binary")
                self.assertTrue(desktop.is_file())
                desktop_text = desktop.read_text(encoding="utf-8")
                self.assertIn("StartupWMClass=obs-studio-rust-gui", desktop_text)
                self.assertIn(str(installed), desktop_text)

                # Now tamper SHA256SUMS -> must fail closed and write zero files into fresh home
                (serve / "SHA256SUMS").write_text(f"{'0' * 64}  {asset_name}\n", encoding="utf-8")
                bad_home = root / "bad_home"
                bad_home.mkdir()
                bad_env = {**env, "HOME": str(bad_home), "XDG_DATA_HOME": str(bad_home / ".local" / "share")}
                fail = self._run_sh(["--version", "1.0.0"], env=bad_env)
                self.assertNotEqual(fail.returncode, 0)
                self.assertRegex(fail.stderr, re.compile(r"sha-?256|checksum|mismatch", re.I))
                self.assertFalse(
                    (bad_home / ".local" / "share" / "obs-studio-rust" / "OBS-Studio-Rust.AppImage").exists()
                )

                # Missing entry in SHA256SUMS -> must fail closed
                (serve / "SHA256SUMS").write_text(f"{good_sha}  other-file.AppImage\n", encoding="utf-8")
                miss = self._run_sh(["--version", "1.0.0"], env=bad_env)
                self.assertNotEqual(miss.returncode, 0)
            finally:
                srv.shutdown()
                srv.server_close()

    def test_linux_appimage_without_the_browser_source_says_so(self) -> None:
        """The AppImage can lack the browser source; the installer asks the file itself (#1865)."""
        module = "usr/lib/obs-studio-rust/obs-modules/core/obs-browser.so"
        extract = f'[ "$1 $2" = "--appimage-extract {module}" ] || exit 0\n'
        # What the AppImage runtime does: exit 0 either way, and write the file only when it has it.
        cases = {
            "without": ("#!/bin/sh\n" + extract + "exit 0\n", True),
            "with": ("#!/bin/sh\n" + extract + f"mkdir -p squashfs-root/{module.rsplit('/', 1)[0]}\n"
                     f": >squashfs-root/{module}\n", False),
            # An AppImage that cannot be read says nothing about its contents.
            "unreadable": ("#!/bin/sh\nexit 1\n", False),
        }
        for name, (script, expect_note) in cases.items():
            for extra in ([], ["--no-desktop"]):
                with self.subTest(name=name, extra=extra), tempfile.TemporaryDirectory() as td:
                    root = Path(td)
                    serve = root / "serve" / "obs-studio-rust-v1.0.0"
                    serve.mkdir(parents=True)
                    asset_name = "OBS-Studio-Rust-1.0.0-linux-x86_64.AppImage"
                    (serve / asset_name).write_text(script, encoding="utf-8")
                    digest = hashlib.sha256(script.encode()).hexdigest()
                    (serve / "SHA256SUMS").write_text(f"{digest}  {asset_name}\n", encoding="utf-8")
                    srv, base_url = _start_fixture_server(root / "serve")
                    try:
                        res = self._run_sh(["--version", "1.0.0", *extra], env={
                            "HOME": str(root / "home"),
                            "XDG_DATA_HOME": str(root / "home" / ".local" / "share"),
                            "OBS_RUST_TEST_UNAME_S": "Linux",
                            "OBS_RUST_TEST_UNAME_M": "x86_64",
                            "OBS_RUST_TEST_BASE_URL": base_url,
                        })
                    finally:
                        srv.shutdown()
                        srv.server_close()
                    self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
                    if expect_note:
                        self.assertIn("no browser source", res.stdout)
                        self.assertIn("sh -s -- --format flatpak", res.stdout)
                    else:
                        self.assertNotIn("browser source", res.stdout)

    def test_linux_rpm_dry_run_detects_fedora_version(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            os_rel = Path(td) / "os-release"
            os_rel.write_text('ID=fedora\nVERSION_ID=43\n', encoding="utf-8")
            dry = self._run_sh(
                ["--dry-run", "--format", "rpm", "--version", "1.1.0"],
                env={
                    "OBS_RUST_TEST_UNAME_S": "Linux",
                    "OBS_RUST_TEST_UNAME_M": "x86_64",
                    "OBS_RUST_TEST_OS_RELEASE": str(os_rel),
                },
            )
            self.assertEqual(dry.returncode, 0, dry.stdout + dry.stderr)
            self.assertIn("OBS-Studio-Rust-1.1.0-fedora-43-x86_64.rpm", dry.stdout)
            self.assertIn("system dnf/rpm package", dry.stdout)

    def test_linux_rpm_valid_install_and_fail_closed(self) -> None:
        asset_name = "OBS-Studio-Rust-1.1.0-fedora-43-x86_64.rpm"
        payload = b"fake-rpm-payload"
        good_sha = hashlib.sha256(payload).hexdigest()

        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            serve = root / "serve" / "obs-studio-rust-v1.1.0"
            serve.mkdir(parents=True)
            (serve / asset_name).write_bytes(payload)
            (serve / "SHA256SUMS").write_text(f"{good_sha}  {asset_name}\n", encoding="utf-8")

            os_rel = root / "os-release"
            os_rel.write_text('ID=fedora\nVERSION_ID=43\n', encoding="utf-8")

            # Fake dnf and sudo in a dedicated bin dir so no root or system changes happen.
            fake_bin = root / "bin"
            fake_bin.mkdir()
            log_file = root / "dnf.log"
            dnf_shim = fake_bin / "dnf"
            dnf_shim.write_text(f'#!/bin/sh\nprintf "%s\\n" "$*" >> "{log_file}"\n', encoding="utf-8")
            dnf_shim.chmod(0o755)
            sudo_shim = fake_bin / "sudo"
            sudo_shim.write_text('#!/bin/sh\nexec "$@"\n', encoding="utf-8")
            sudo_shim.chmod(0o755)

            srv, base_url = _start_fixture_server(root / "serve")
            try:
                env = {
                    "PATH": f"{fake_bin}:{os.environ.get('PATH', '')}",
                    "OBS_RUST_TEST_UNAME_S": "Linux",
                    "OBS_RUST_TEST_UNAME_M": "x86_64",
                    "OBS_RUST_TEST_OS_RELEASE": str(os_rel),
                    "OBS_RUST_TEST_BASE_URL": base_url,
                }
                ok = self._run_sh(["--format", "rpm", "--version", "1.1.0"], env=env)
                self.assertEqual(ok.returncode, 0, ok.stdout + ok.stderr)
                self.assertIn("install -y", log_file.read_text(encoding="utf-8"))
                self.assertIn(asset_name, log_file.read_text(encoding="utf-8"))

                # Missing RPM entry fails closed and points to local Fedora builder.
                log_file.unlink()
                (serve / "SHA256SUMS").write_text(f"{good_sha}  other-file.AppImage\n", encoding="utf-8")
                miss = self._run_sh(["--format", "rpm", "--version", "1.1.0"], env=env)
                self.assertNotEqual(miss.returncode, 0)
                self.assertIn("build-aux/fedora/install-fedora.sh", miss.stderr)
                self.assertFalse(log_file.exists())
            finally:
                srv.shutdown()
                srv.server_close()


if __name__ == "__main__":
    unittest.main()
