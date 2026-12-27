#!/usr/bin/env -S uv run --script
"""The hardware qualification tests a nightly that carries its package (#7320).

    uv run --no-project python -m unittest discover -s ci -p test_vcam_package_run.py

`scheduled.yaml` also runs every six hours for the ci-health check (#7259),
and that run builds nothing. The newest successful run is then a health-only
run with no artifacts, so `vcam-audio-hardware.yaml` must walk back to the
newest one that has the platform's package.
"""

from __future__ import annotations

import hashlib
import io
import tarfile
import tempfile
import unittest
from pathlib import Path

import vcam_package_run

HEALTH = 50485033135
NIGHTLY = 50447739784
OLDER = 50232088116
LINUX_BUILT = 52064712473


def artifacts(*names, expired=False):
    return [{"name": name, "expired": expired} for name in names]


PACKAGES = {
    HEALTH: [],
    NIGHTLY: artifacts("obs-studio-windows-x64-3191d23fc9", "obs-studio-macos-arm64-3191d23fc9",
                       "obs-studio-ubuntu-26.04-x86_64-3191d23fc9"),
    OLDER: artifacts("obs-studio-windows-x64-930bb4bcb1", "obs-studio-macos-arm64-930bb4bcb1"),
}


class PickRunTest(unittest.TestCase):
    def pick(self, runs, platform, packages=PACKAGES):
        return vcam_package_run.pick_run(runs, packages.__getitem__, platform)

    def test_skips_a_health_only_run(self):
        for platform in ("windows-x64", "macos-arm64"):
            with self.subTest(platform=platform):
                run, name = self.pick([HEALTH, NIGHTLY, OLDER], platform)
                self.assertEqual(run, NIGHTLY)
                self.assertEqual(name, f"obs-studio-{platform}-3191d23fc9")

    def test_newest_nightly_wins(self):
        self.assertEqual(self.pick([NIGHTLY, OLDER], "macos-arm64")[0], NIGHTLY)

    def test_expired_package_is_skipped(self):
        packages = dict(PACKAGES)
        packages[NIGHTLY] = artifacts("obs-studio-macos-arm64-3191d23fc9", expired=True)
        self.assertEqual(self.pick([HEALTH, NIGHTLY, OLDER], "macos-arm64", packages),
                         (OLDER, "obs-studio-macos-arm64-930bb4bcb1"))

    def test_other_platforms_do_not_match(self):
        packages = {NIGHTLY: artifacts("obs-studio-macos-x86_64-3191d23fc9",
                                       "obs-studio-windows-x64-3191d23fc9-debug")}
        self.assertIsNone(self.pick([NIGHTLY], "macos-arm64", packages))
        self.assertIsNone(self.pick([NIGHTLY], "windows-x64", packages))

    def test_linux_built_macos_app_is_taken(self):
        # Since #7159 the arm64 app is built on Linux and uploaded as
        # obs-studio-macos-arm64-<sha>-app (#8105); its dSYMs are not a package.
        packages = {LINUX_BUILT: artifacts("obs-studio-macos-arm64-05f09b32a-dSYMs",
                                           "obs-studio-macos-arm64-05f09b32a-app",
                                           "obs-studio-macos-x86_64-05f09b32a")}
        self.assertEqual(self.pick([LINUX_BUILT], "macos-arm64", packages),
                         (LINUX_BUILT, "obs-studio-macos-arm64-05f09b32a-app"))
        self.assertIsNone(self.pick([LINUX_BUILT], "windows-x64", packages))

    def test_windows_app_suffix_is_not_a_package(self):
        packages = {NIGHTLY: artifacts("obs-studio-windows-x64-3191d23fc9-app")}
        self.assertIsNone(self.pick([NIGHTLY], "windows-x64", packages))

    def test_red_nightly_with_a_package_is_listed(self):
        # A nightly that built the app but failed an unrelated test still
        # carries the package, and with a one-day retention it is the only one (#8105).
        seen = []

        def gh(*args):
            seen.append(args)
            return [{"databaseId": LINUX_BUILT}, {"databaseId": HEALTH}]

        self.assertEqual(vcam_package_run.scheduled_runs(gh, "obs-rust/obs-studio", 20), [LINUX_BUILT, HEALTH])
        args = seen[0]
        self.assertEqual(args[args.index("--status") + 1], "completed")
        self.assertEqual(args[args.index("--branch") + 1], "master")
        self.assertEqual(args[args.index("--workflow") + 1], "scheduled.yaml")

    def test_none_when_no_run_has_it(self):
        self.assertIsNone(self.pick([HEALTH], "windows-x64"))
        self.assertIsNone(self.pick([], "windows-x64"))

    def test_unknown_platform_is_refused(self):
        with self.assertRaises(ValueError):
            self.pick([NIGHTLY], "linux-x64")


def app_tarball(path: Path, app: str = "OBS-Studio-Rust.app") -> None:
    with tarfile.open(path, "w:gz") as archive:
        data = b"<plist/>"
        info = tarfile.TarInfo(f"{app}/Contents/Info.plist")
        info.size = len(data)
        archive.addfile(info, io.BytesIO(data))


def checksum(path: Path, name: str | None = None) -> None:
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    Path(f"{path}.sha256").write_text(f"{digest}  {name or path.name}\n")


class UnpackAppTest(unittest.TestCase):
    """The Linux-built `-app` artifact is verified before it is unpacked (#8105)."""

    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.pkg = self.root / "pkg"
        self.pkg.mkdir()
        self.dest = self.root / "obs"
        self.tarball = self.pkg / "OBS-Studio-Rust-arm64.app.tar.gz"
        app_tarball(self.tarball)

    def unpack(self):
        return vcam_package_run.unpack_app(self.pkg, self.dest)

    def assert_refused(self, message):
        with self.assertRaisesRegex(ValueError, message):
            self.unpack()
        self.assertFalse((self.dest / "OBS-Studio-Rust.app").exists())

    def test_valid_tarball_with_json_sidecar_is_unpacked(self):
        checksum(self.tarball)
        (self.pkg / "sign-manifest.json").write_text("{}")
        # Only the verified tarball is extracted, never another archive beside it.
        app_tarball(self.pkg / "other.tar.gz", app="Other.app")
        app = self.unpack()
        self.assertEqual(app, self.dest / "OBS-Studio-Rust.app")
        self.assertTrue((app / "Contents" / "Info.plist").is_file())
        self.assertEqual(sorted(path.name for path in self.dest.iterdir()), ["OBS-Studio-Rust.app"])

    def test_missing_checksum_is_refused(self):
        self.assert_refused("no OBS-Studio-Rust-arm64.app.tar.gz.sha256")

    def test_missing_tarball_is_refused(self):
        checksum(self.tarball)
        self.tarball.unlink()
        self.assert_refused("no OBS-Studio-Rust-arm64.app.tar.gz$")

    def test_mismatched_checksum_is_refused(self):
        checksum(self.tarball)
        app_tarball(self.tarball, app="Changed.app")
        self.assert_refused("sha256 .*, expected")

    def test_checksum_of_another_file_is_refused(self):
        checksum(self.tarball, name="other.tar.gz")
        self.assert_refused("does not name OBS-Studio-Rust-arm64.app.tar.gz")

    def test_tarball_without_the_app_is_refused(self):
        app_tarball(self.tarball, app="Other.app")
        checksum(self.tarball)
        self.assert_refused("has no OBS-Studio-Rust.app")


if __name__ == "__main__":
    unittest.main(verbosity=2)
