#!/usr/bin/env -S uv run --script
"""The hardware qualification tests a nightly that carries its package (#7320).

    uv run --no-project python -m unittest discover -s ci -p test_vcam_package_run.py

`scheduled.yaml` also runs every six hours for the ci-health check (#7259),
and that run builds nothing. The newest successful run is then a health-only
run with no artifacts, so `vcam-audio-hardware.yaml` must walk back to the
newest one that has the platform's package.
"""

from __future__ import annotations

import unittest

import vcam_package_run

HEALTH = 50485033135
NIGHTLY = 50447739784
OLDER = 50232088116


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

    def test_none_when_no_run_has_it(self):
        self.assertIsNone(self.pick([HEALTH], "windows-x64"))
        self.assertIsNone(self.pick([], "windows-x64"))

    def test_unknown_platform_is_refused(self):
        with self.assertRaises(ValueError):
            self.pick([NIGHTLY], "linux-x64")


if __name__ == "__main__":
    unittest.main(verbosity=2)
