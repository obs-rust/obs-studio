#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = []
# ///
"""The virtual camera reaches a signed app whole or not at all (#7997, #7999 M1 and M8).

Everything Apple would supply is a fixture: a made-up team, a made-up certificate and a .provisionprofile with the
layout of a real one (a CMS envelope around an XML property list). FakeMac stands in for codesign and writes real
signature blobs, so the checks that read the signed app run on Linux.

    uv run --no-project ci/test_macos_camera.py
"""
from __future__ import annotations

import base64
import contextlib
import datetime
import hashlib
import io
import plistlib
import subprocess
import tarfile
import tempfile
import unittest
from pathlib import Path

import macos_app_bundle as bundle
import macos_camera as camera
import macos_sign as sign
from test_macos_app_bundle import EXECUTE, macho, make_app, write
from test_macos_sign import write as write_manifest

TEAM = "TEAM123456"
IDENT = f"Developer ID Application: Example ({TEAM})"
APP_ID = "io.github.obs_rust.OBSStudioRust"
EXTENSION_ID = f"{APP_ID}.mac-camera-extension"
GROUP = f"{TEAM}.{APP_ID}"
CERTIFICATE = b"fixture certificate"
EXECUTABLE = "Contents/MacOS/OBS-Studio-Rust"
MANIFEST = [
    {"path": "Contents/Frameworks/libfoo.dylib", "entitlements": "", "options": ""},
    {"path": ".", "entitlements": "frontend/cmake/macos/entitlements.plist", "options": ""},
]


def profile(identifier: str = APP_ID, *, team: str = TEAM, install: bool = True, all_devices: bool = True,
            days: int = 1000, certificate: bytes = CERTIFICATE) -> str:
    granted: dict[str, object] = {"com.apple.application-identifier": f"{team}.{identifier}",
                                  "com.apple.developer.team-identifier": team}
    if install:
        granted[bundle.INSTALL_ENTITLEMENT] = True
    now = datetime.datetime.now(datetime.timezone.utc).replace(tzinfo=None, microsecond=0)
    body = plistlib.dumps({"Name": "fixture", "TeamIdentifier": [team], "Entitlements": granted,
                           "ProvisionsAllDevices": all_devices, "DeveloperCertificates": [certificate],
                           "ExpirationDate": now + datetime.timedelta(days=days)})
    return base64.encodebytes(b"0\x82\x10\x00\x06\x09*\x86H\x86\xf7\x0d\x01\x07\x02" + body + b"\xa0\x82\x0c").decode()


def make_extension(parent: Path, **changes) -> Path:
    """The extension as the Linux build leaves it: ad-hoc signed, with the team still a build variable."""
    root = parent / f"{EXTENSION_ID}.systemextension"
    info = {"CFBundleIdentifier": EXTENSION_ID, "CFBundleExecutable": EXTENSION_ID, "CFBundlePackageType": "SYSX",
            "NSSystemExtensionUsageDescription": "camera",
            "CMIOExtension": {"CMIOExtensionMachServiceName": f"$(TeamIdentifierPrefix){EXTENSION_ID}"},
            **{key: "00000000-0000-4000-8000-000000000000" for key in bundle.CAMERA_UUID_KEYS}, **changes}
    write(root, "Contents/Info.plist", plistlib.dumps({key: value for key, value in info.items() if value is not None}))
    write(root, f"Contents/MacOS/{EXTENSION_ID}", macho("arm64", EXECUTE, deps=("/usr/lib/libSystem.B.dylib",)), True)
    write(root, "Contents/Resources/placeholder.png", b"png")
    return root


def files(root: Path) -> dict[str, bytes]:
    return {str(path.relative_to(root)): path.read_bytes() for path in sorted(root.rglob("*")) if path.is_file()}


class FakeMac(sign.Runner):
    """codesign for the calls sign_app makes: it writes the entitlements it was given into the signature."""

    def __init__(self, certificate: bytes = CERTIFICATE, drop_profile: bool = False) -> None:
        super().__init__(dry_run=False)
        self.certificate = certificate
        self.drop_profile = drop_profile

    def run(self, argv, *, capture=False, check=True, cwd=None, redact=()):
        argv = [str(part) for part in argv]
        self.commands.append(argv)
        target, out = Path(argv[-1]), ""
        if "--force" in argv and target.is_dir():
            granted = None
            if "--entitlements" in argv:
                granted = sign.read_entitlements(Path(argv[argv.index("--entitlements") + 1]))
            info = plistlib.loads((target / "Contents/Info.plist").read_bytes())
            image = macho("arm64", EXECUTE, deps=("/usr/lib/libSystem.B.dylib",), entitlements=granted)
            write(target, f"Contents/MacOS/{info['CFBundleExecutable']}", image, True)
            if self.drop_profile:
                (target / bundle.PROFILE).unlink(missing_ok=True)
        elif "--entitlements" in argv:
            root = target if target.is_dir() else target.parents[2]
            out = plistlib.dumps(bundle.bundle_entitlements(root)).decode()
        elif any(part.startswith("--extract-certificates=") for part in argv):
            Path(argv[2].split("=", 1)[1] + "0").write_bytes(self.certificate)
        return subprocess.CompletedProcess(argv, 0, out, "")


class CameraTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name)
        self.app = make_app(self.work)
        self.manifest = write_manifest(self.work, MANIFEST)
        self.extension = make_extension(self.work / sign.EXTENSION_FOLDER)

    def sign(self, runner: sign.Runner | None = None, **env: str) -> sign.Runner:
        runner = runner or FakeMac()
        with contextlib.redirect_stdout(io.StringIO()):
            sign.sign_app(runner, self.app, self.manifest, IDENT, env=env)
        return runner

    def refuse(self, pattern: str, **env: str) -> None:
        runner = FakeMac()
        before = files(self.app)
        with self.assertRaisesRegex(sign.SignError, pattern):
            self.sign(runner, **env)
        self.assertEqual(runner.commands, [], "nothing is signed before the refusal")
        self.assertEqual(files(self.app), before, "the app is untouched")

    # --- without a profile ---------------------------------------------------

    def test_without_a_profile_the_release_is_exactly_what_it_was(self):
        before = files(self.app)
        runner = self.sign(**{camera.APP_PROFILE: "", camera.EXTENSION_PROFILE: ""})
        after = files(self.app)
        self.assertEqual(sorted(after), sorted(before), "no file is added")
        self.assertEqual([name for name in after if after[name] != before[name]], [EXECUTABLE], "only the signature")
        self.assertEqual(bundle.bundle_entitlements(self.app), sign.required_entitlements())
        self.assertNotIn(bundle.INSTALL_ENTITLEMENT, bundle.bundle_entitlements(self.app))
        entitled = [argv for argv in runner.commands if "--force" in argv and "--entitlements" in argv]
        self.assertEqual(len(entitled), 1)
        self.assertTrue(Path(entitled[0][entitled[0].index("--entitlements") + 1]).samefile(sign.ENTITLEMENTS))
        self.assertFalse(any("systemextension" in " ".join(argv) for argv in runner.commands))

    # --- with a profile ------------------------------------------------------

    def test_with_the_app_profile_the_camera_is_complete(self):
        encoded = profile()
        runner = self.sign(**{camera.APP_PROFILE: encoded})
        self.assertEqual(bundle.check_camera(self.app), [])
        self.assertEqual((self.app / bundle.PROFILE).read_bytes(), base64.b64decode(encoded))
        self.assertEqual(bundle.bundle_entitlements(self.app), {
            **sign.required_entitlements(), bundle.INSTALL_ENTITLEMENT: True, bundle.APP_GROUPS: [GROUP],
            "com.apple.application-identifier": f"{TEAM}.{APP_ID}", "com.apple.developer.team-identifier": TEAM})
        root = self.app / bundle.EXTENSIONS_DIR / f"{EXTENSION_ID}.systemextension"
        self.assertEqual(bundle.bundle_entitlements(root), {bundle.SANDBOX: True, bundle.APP_GROUPS: [GROUP]})
        info = plistlib.loads((root / "Contents/Info.plist").read_bytes())
        self.assertEqual(info["CMIOExtension"]["CMIOExtensionMachServiceName"], f"{TEAM}.{EXTENSION_ID}")
        self.assertFalse((root / bundle.PROFILE).exists())
        signed = [argv[-1] for argv in runner.commands if "--force" in argv]
        self.assertLess(signed.index(str(root)), signed.index(str(self.app)), "the extension is signed first")
        self.assertEqual(signed[-1], str(self.app))

    def test_an_extension_profile_is_embedded_in_the_extension(self):
        encoded = profile(EXTENSION_ID, install=False)
        self.sign(**{camera.APP_PROFILE: profile(), camera.EXTENSION_PROFILE: encoded})
        root = self.app / bundle.EXTENSIONS_DIR / f"{EXTENSION_ID}.systemextension"
        self.assertEqual((root / bundle.PROFILE).read_bytes(), base64.b64decode(encoded))
        granted = bundle.bundle_entitlements(root)
        self.assertEqual(granted["com.apple.application-identifier"], f"{TEAM}.{EXTENSION_ID}")
        self.assertNotIn(bundle.INSTALL_ENTITLEMENT, granted, "only the app installs extensions")

    def test_unusable_profiles_are_refused_before_signing(self):
        cases = {
            "not base64": "%%%",
            "no property list": base64.b64encode(b"junk").decode(),
            "cannot be read": base64.b64encode(b"<?xml version='1.0'?><plist><dict></plist>").decode(),
            "another team": profile(team="OTHER12345"),
            "not for the App ID": profile(EXTENSION_ID),
            "not for the App ID io": profile("*"),
            "does not grant": profile(install=False),
            "not a Developer ID profile": profile(all_devices=False),
            "expired": profile(days=-1),
        }
        for pattern, encoded in cases.items():
            with self.subTest(pattern):
                self.refuse(pattern, **{camera.APP_PROFILE: encoded})

    def test_an_extension_profile_alone_is_refused(self):
        self.refuse("without", **{camera.EXTENSION_PROFILE: profile(EXTENSION_ID, install=False)})

    def test_an_extension_profile_for_the_app_is_refused(self):
        self.refuse(camera.EXTENSION_PROFILE, **{camera.APP_PROFILE: profile(), camera.EXTENSION_PROFILE: profile()})

    def test_a_profile_without_a_delivered_extension_is_refused(self):
        """Also the state of a release whose workflow does not hand the extension over yet."""
        self.extension.rename(self.work / "elsewhere")
        self.refuse("no camera extension", **{camera.APP_PROFILE: profile()})

    def test_a_profile_made_with_another_certificate_fails(self):
        with self.assertRaisesRegex(sign.SignError, "certificate"):
            self.sign(FakeMac(certificate=b"a newer certificate"), **{camera.APP_PROFILE: profile()})

    def test_the_entitlement_never_leaves_the_job_without_its_profile(self):
        with self.assertRaisesRegex(sign.SignError, "incomplete"):
            self.sign(FakeMac(drop_profile=True), **{camera.APP_PROFILE: profile()})

    def test_a_dry_run_changes_nothing(self):
        before = files(self.app)
        self.sign(sign.Runner(dry_run=True), **{camera.APP_PROFILE: profile()})
        self.assertEqual(files(self.app), before)

    def test_errors_do_not_quote_the_profile(self):
        encoded = profile(team="OTHER12345")
        with self.assertRaises(sign.SignError) as caught:
            self.sign(**{camera.APP_PROFILE: encoded})
        self.assertNotIn("OTHER12345", str(caught.exception))
        self.assertNotIn(encoded.split()[0], str(caught.exception))

    # --- the release check ---------------------------------------------------

    def test_every_partial_camera_is_refused(self):
        """Any one or two of the three parts: all six are broken releases."""
        for mask in range(1, 7):
            with self.subTest(mask=mask):
                app = make_app(self.work / f"partial{mask}")
                if mask & 1:
                    make_extension(app / bundle.EXTENSIONS_DIR)
                if mask & 2:
                    write(app, EXECUTABLE, macho(entitlements={bundle.INSTALL_ENTITLEMENT: True}), True)
                if mask & 4:
                    write(app, bundle.PROFILE, b"profile")
                self.assertRegex("; ".join(bundle.check_camera(app)), "incomplete")
                with contextlib.redirect_stdout(io.StringIO()):
                    self.assertEqual(bundle.main(["camera", str(app)]), 1)
        self.assertEqual(bundle.check_camera(self.app), [], "none of the parts is today's release")

    def test_verify_refuses_an_unsigned_app_that_already_holds_the_extension(self):
        reference = bundle.inventory(bundle.Tree(self.app))
        make_extension(self.app / bundle.EXTENSIONS_DIR)
        self.assertTrue(any("incomplete" in line for line in bundle.verify(self.app, "arm64", reference)))

    def test_extension_checks(self):
        self.assertEqual(bundle.check_extension(self.extension, APP_ID, signed=False, arch="arm64"), [])
        cases = {"CFBundlePackageType": "APPL", "CFBundleIdentifier": "other", "OBSCameraSinkUUID": None,
                 "NSSystemExtensionUsageDescription": None, "CMIOExtension": {}}
        for index, (key, value) in enumerate(cases.items()):
            with self.subTest(key):
                broken = make_extension(self.work / f"broken{index}", **{key: value})
                self.assertEqual(len(bundle.check_extension(broken, APP_ID, signed=False, arch="arm64")), 1)
        write(self.extension, "Contents/MacOS/x.dSYM/Contents/Resources/DWARF/x", macho(), True)
        self.assertTrue(any("one Mach-O" in line for line in bundle.check_extension(self.extension, APP_ID, signed=False)))

    # --- handover from the Linux build ----------------------------------------

    def test_unpack_keeps_the_extension_outside_the_app(self):
        artifacts = self.work / "artifacts"
        artifacts.mkdir()
        for name, root in (("app", self.app), ("systemextension", self.extension)):
            archive = artifacts / f"OBS-Studio-Rust-arm64.{name}.tar.gz"
            with tarfile.open(archive, "w:gz") as tar:
                tar.add(root, root.name)
            digest = hashlib.sha256(archive.read_bytes()).hexdigest()
            Path(f"{archive}.sha256").write_text(f"{digest}  {archive.name}\n")
        write_manifest(artifacts, MANIFEST)

        class TarOnly(sign.Runner):
            def run(self, argv, **options):
                if argv[0] == "tar":
                    return super().run(argv, **options)
                return subprocess.CompletedProcess(argv, 0, "", "")

        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(sign.unpack(TarOnly(), artifacts, self.work / "out"), ["arm64"])
        out = self.work / "out/arm64"
        self.assertEqual(files(out / sign.APP), files(self.app))
        self.assertEqual(files(out / sign.EXTENSION_FOLDER / self.extension.name), files(self.extension))
        Path(f"{archive}.sha256").write_text("0" * 64 + "  x\n")
        with contextlib.redirect_stdout(io.StringIO()), self.assertRaisesRegex(sign.SignError, "sha256"):
            sign.unpack(TarOnly(), artifacts, self.work / "out")


if __name__ == "__main__":
    unittest.main()
