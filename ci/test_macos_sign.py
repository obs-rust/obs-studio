#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = []
# ///
"""ci/macos_sign.py signs the Linux-built app with Apple's tools; dry-run argv on Linux (#7124).

    uv run --no-project ci/test_macos_sign.py
"""
from __future__ import annotations

import json
import plistlib
import subprocess
import tempfile
import unittest
from pathlib import Path

import macos_sign as sign

ROOT = Path(__file__).resolve().parents[1]
ENTS = str(ROOT / "frontend/cmake/macos/entitlements.plist")
IDENT = "Developer ID Application: Example (TEAM123456)"

MANIFEST = [
    {"path": ".", "entitlements": ENTS, "options": ""},
    {"path": "Contents/PlugIns/obs-mcp.plugin", "entitlements": "", "options": ""},
    {"path": "Contents/Frameworks/Sparkle.framework", "entitlements": "", "options": "preserve-entitlements"},
    {"path": "Contents/Frameworks/Sparkle.framework/Versions/B/Updater.app", "entitlements": "",
     "options": "preserve-entitlements"},
    {"path": "Contents/Frameworks/libobs.framework", "entitlements": ENTS, "options": ""},
]


def write(directory: Path, entries: list[dict]) -> Path:
    path = directory / "sign-manifest.json"
    path.write_text(json.dumps({"schema": "obs-macos-sign-manifest/1", "entries": entries}))
    return path


class SignTest(unittest.TestCase):
    def setUp(self):
        self._temp = tempfile.TemporaryDirectory()
        self.dir = Path(self._temp.name)
        self.app = self.dir / sign.APP
        self.addCleanup(self._temp.cleanup)

    def plan(self, entries=MANIFEST):
        return sign.sign_plan(self.app, sign.load_manifest(write(self.dir, entries)), IDENT)

    def test_signs_inside_out_with_the_app_last_whatever_the_manifest_order(self):
        for entries in (MANIFEST, MANIFEST[::-1]):
            targets = [argv[-1] for argv in self.plan(entries)]
            self.assertEqual(targets[-1], str(self.app))
            self.assertLess(targets.index(str(self.app / "Contents/Frameworks/Sparkle.framework/Versions/B/Updater.app")),
                            targets.index(str(self.app / "Contents/Frameworks/Sparkle.framework")))

    def test_every_entry_gets_a_secure_timestamp_and_the_hardened_runtime(self):
        for argv in self.plan():
            with self.subTest(target=argv[-1]):
                self.assertEqual(argv[:7], ["codesign", "--force", "--timestamp", "--options", "runtime", "--sign", IDENT])

    def test_entitlements_only_where_the_manifest_lists_one(self):
        for argv in self.plan():
            target = argv[-1]
            listed = target in (str(self.app), str(self.app / "Contents/Frameworks/libobs.framework"))
            with self.subTest(target=target):
                self.assertEqual("--entitlements" in argv, listed)
                if listed:
                    self.assertEqual(argv[argv.index("--entitlements") + 1], ENTS)

    def test_sparkle_and_cef_keep_the_entitlements_they_were_signed_with(self):
        for argv in self.plan():
            with self.subTest(target=argv[-1]):
                self.assertEqual("--preserve-metadata=entitlements" in argv, "Sparkle" in argv[-1])

    def test_a_foreign_absolute_entitlements_path_resolves_inside_the_checkout(self):
        found = sign.resolve_entitlements("/home/runner/work/obs/obs/frontend/cmake/macos/entitlements.plist")
        self.assertEqual(found, ROOT / "frontend/cmake/macos/entitlements.plist")
        with self.assertRaises(sign.SignError):
            sign.resolve_entitlements("/nowhere/at/all.plist")

    def test_fails_when_the_app_lists_no_entitlements(self):
        entries = [dict(e, entitlements="") if e["path"] == "." else e for e in MANIFEST]
        with self.assertRaisesRegex(sign.SignError, "no entitlements"):
            sign.check_plan(sign.load_manifest(write(self.dir, entries)))

    def test_fails_when_a_required_entitlement_is_missing(self):
        text = Path(ENTS).read_text().replace("<key>com.apple.security.device.camera</key>\n        <true/>", "")
        (self.dir / "thin.plist").write_text(text)
        entries = [dict(e, entitlements=str(self.dir / "thin.plist")) if e["path"] == "." else e for e in MANIFEST]
        with self.assertRaisesRegex(sign.SignError, "device.camera"):
            sign.check_plan(sign.load_manifest(write(self.dir, entries)))

    def test_fails_on_an_unexpanded_xcode_variable(self):
        (self.dir / "var.plist").write_text(Path(ENTS).read_text().replace(
            "<true/>", "<string>$(TeamIdentifierPrefix)x</string>", 1))
        entries = MANIFEST + [{"path": "Contents/PlugIns/x.plugin", "entitlements": str(self.dir / "var.plist"),
                               "options": ""}]
        with self.assertRaisesRegex(sign.SignError, r"\$\("):
            sign.check_plan(sign.load_manifest(write(self.dir, entries)))

    def test_fails_when_the_configured_provisioning_profile_is_unusable(self):
        """ci/test_macos_camera.py covers usable profiles and each reason to refuse one (#7997)."""
        (self.app / "Contents").mkdir(parents=True)
        (self.app / "Contents/Info.plist").write_bytes(plistlib.dumps({"CFBundleIdentifier": "io.example"}))
        runner = sign.Runner(dry_run=True)
        name = sign.macos_camera.APP_PROFILE
        with self.assertRaisesRegex(sign.SignError, name):
            sign.sign_app(runner, self.app, write(self.dir, MANIFEST), IDENT, env={name: "abc"})
        self.assertEqual(runner.commands, [], "nothing is signed before the refusal")

    def test_refuses_an_ad_hoc_identity(self):
        with self.assertRaises(sign.SignError):
            sign.sign_app(sign.Runner(dry_run=True), self.app, write(self.dir, MANIFEST), "-", env={})

    def test_sign_dry_run_verifies_after_signing(self):
        runner = sign.Runner(dry_run=True)
        sign.sign_app(runner, self.app, write(self.dir, MANIFEST), IDENT, env={})
        verbs = [argv[1] for argv in runner.commands]
        self.assertEqual(verbs.count("--force"), len(MANIFEST))
        verify = [argv for argv in runner.commands if "--verify" in argv]
        self.assertEqual(verify[0][:5], ["codesign", "--verify", "--strict", "--deep", "--verbose=2"])
        self.assertGreater(runner.commands.index(verify[0]), len(MANIFEST) - 1)

    def test_dmg_is_staged_like_the_zsh_packager_and_signed(self):
        runner = sign.Runner(dry_run=True)
        dmg = sign.make_dmg(runner, self.dir, "arm64", IDENT, "1.2.3-beta.20261217")
        flat = [" ".join(map(str, argv)) for argv in runner.commands]
        self.assertTrue(any(line.startswith("ln -s /Applications") for line in flat))
        self.assertTrue(any("create_diskimage obs-studio 'OBS-Studio-Rust 1.2.3-beta.20261217 (Apple)'" in line for line in flat))
        self.assertEqual(runner.commands[-1][:4], ["codesign", "--timestamp", "--sign", IDENT])
        self.assertEqual(runner.commands[-1][-1], str(dmg))

    def test_team_comes_from_the_identity(self):
        self.assertEqual(sign.team_of(IDENT), "TEAM123456")
        with self.assertRaises(sign.SignError):
            sign.team_of("-")


class FakeRunner(sign.Runner):
    def __init__(self, replies):
        super().__init__(dry_run=False)
        self.replies = replies

    def run(self, argv, *, capture=False, check=True, cwd=None, redact=()):
        argv = [str(part) for part in argv]
        self.commands.append(argv)
        key = " ".join(argv[:3])
        stdout, code = self.replies.get(key, ("", 0))
        return subprocess.CompletedProcess(argv, code, stdout, "")


ENV = {"MACOS_NOTARIZATION_USERNAME": "me@example.com", "MACOS_NOTARIZATION_PASSWORD": "secret"}


class NotarizeTest(unittest.TestCase):
    def test_failure_prints_the_notary_log_and_fails(self):
        runner = FakeRunner({"xcrun notarytool submit": (json.dumps({"id": "abc-123", "status": "Invalid"}), 0)})
        with self.assertRaisesRegex(sign.SignError, "abc-123"):
            sign.notarize(runner, {"arm64": Path("w/arm64/dmg/a.dmg")}, IDENT, ENV)
        self.assertIn(["xcrun", "notarytool", "log", "abc-123", "--keychain-profile", sign.KEYCHAIN_PROFILE], runner.commands)
        self.assertFalse(any("staple" in argv for argv in runner.commands), "never staple a rejected DMG")

    def test_a_nonzero_submit_also_fails(self):
        runner = FakeRunner({"xcrun notarytool submit": ("", 1)})
        with self.assertRaises(sign.SignError):
            sign.notarize(runner, {"arm64": Path("w/arm64/dmg/a.dmg")}, IDENT, ENV)

    def test_accepted_staples_validates_and_runs_gatekeeper(self):
        runner = FakeRunner({"xcrun notarytool submit": (json.dumps({"id": "ok", "status": "Accepted"}), 0)})
        sign.notarize(runner, {"arm64": Path("w/arm64/dmg/a.dmg")}, IDENT, ENV)
        flat = [" ".join(argv) for argv in runner.commands]
        for command in ("xcrun stapler staple w/arm64/dmg/a.dmg", "xcrun stapler validate w/arm64/dmg/a.dmg"):
            self.assertIn(command, flat)
        self.assertEqual(sum(line.startswith("spctl --assess") for line in flat), 2)
        self.assertFalse(any(line.startswith("xcrun notarytool log") for line in flat))

    def test_needs_the_notarization_credentials(self):
        with self.assertRaises(sign.SignError):
            sign.notarize(FakeRunner({}), {"arm64": Path("a.dmg")}, IDENT, {})

    def test_the_app_password_is_never_echoed(self):
        runner = sign.Runner(dry_run=True)
        import contextlib
        import io
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            runner.run(["xcrun", "notarytool", "store-credentials", "p", "--password", "secret"], redact=("secret",))
        self.assertNotIn("secret", out.getvalue())


class UnpackTest(unittest.TestCase):
    def test_a_corrupt_archive_is_refused(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            archive = root / "OBS-Studio-Rust-arm64.app.tar.gz"
            archive.write_bytes(b"x")
            Path(f"{archive}.sha256").write_text("0" * 64 + f"  {archive.name}\n")
            with self.assertRaisesRegex(sign.SignError, "sha256"):
                sign.unpack(sign.Runner(dry_run=True), root, root / "work")


if __name__ == "__main__":
    unittest.main()
