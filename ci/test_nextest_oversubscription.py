#!/usr/bin/env -S uv run --script
"""Fast Gate oversubscribes nextest, with native_build capped (#3071).

    uv run python -m unittest discover -s ci -p test_nextest_oversubscription.py

The Fast Gate test binaries are I/O and subprocess bound, so the 4-vCPU runner
idles some of its four slots at `--test-threads 4` (326 s of test time took
about 82 s of wall in merge-queue run 41042404269). `native_build::*` is the
exception: those tests drive cmake and a compiler, so they stay in one group of
two concurrent tests while the rest of the run oversubscribes.
"""

from __future__ import annotations

import importlib.util
import tomllib
import unittest
from pathlib import Path
from unittest import mock

CI = Path(__file__).resolve().parent
CONFIG = CI / "nextest.toml"

spec = importlib.util.spec_from_file_location("oversubscription_gate", CI / "local_gate.py")
assert spec is not None and spec.loader is not None
gate = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gate)


class FastGateOversubscriptionTest(unittest.TestCase):
    def setUp(self) -> None:
        self.cfg = tomllib.loads(CONFIG.read_text(encoding="utf-8"))

    def test_native_build_group_is_capped_at_two(self):
        groups = self.cfg.get("test-groups", {})
        self.assertIn("native-build", groups, "the native_build test group is missing")
        self.assertEqual(groups["native-build"].get("max-threads"), 2)

    def test_both_profiles_put_native_build_in_the_group(self):
        for profile in ("default", "full", "ci", "ci-full"):
            self.assertIn(profile, self.cfg["profile"], f"missing profile {profile}")
            overrides = list(self.cfg["profile"][profile].get("overrides", []))
            if profile == "ci":
                overrides += self.cfg["profile"]["default"].get("overrides", [])
            grouped = [o for o in overrides if o.get("test-group") == "native-build"]
            self.assertTrue(grouped, f"profile {profile} has no native-build group override")
            self.assertTrue(
                any("native_build" in o["filter"] for o in grouped),
                f"profile {profile}: the grouped override does not name native_build",
            )

    def test_default_threads_oversubscribe_the_ci_runner(self):
        self.assertEqual(gate.DEFAULT_TEST_THREADS, 6)
        with (
            mock.patch.object(gate, "cpu_limit", return_value=4),
            mock.patch.object(gate.host_platform, "is_linux", return_value=True),
            mock.patch.object(gate, "linux_available_memory_bytes", return_value=13 * 1024**3, create=True),
            mock.patch.dict(gate.os.environ, {}, clear=False),
        ):
            gate.os.environ.pop("OBS_GATE_TEST_THREADS", None)
            self.assertEqual(gate.test_threads(), 6)

    def test_high_core_runners_scale_up_to_auto_max(self):
        self.assertEqual(gate.AUTO_MAX_TEST_THREADS, 16)
        for cpus, avail_gib, expected in ((8, 16, 8), (16, 32, 16), (32, 64, 16), (64, 96, 16)):
            with (
                self.subTest(cpus=cpus, avail_gib=avail_gib),
                mock.patch.object(gate, "cpu_limit", return_value=cpus),
                mock.patch.object(gate.host_platform, "is_linux", return_value=True),
                mock.patch.object(gate, "linux_available_memory_bytes", return_value=avail_gib * 1024**3, create=True),
                mock.patch.dict(gate.os.environ, {}, clear=False),
            ):
                gate.os.environ.pop("OBS_GATE_TEST_THREADS", None)
                self.assertEqual(gate.test_threads(), expected)

    def test_memory_pressure_throttles_below_cpu_target(self):
        for cpus, avail_mib, expected in (
            (16, 4096, 4),
            (4, 4096, 4),
            (16, 3072, 2),
            (16, 2048, 1),
            (16, 1024, 1),
        ):
            with (
                self.subTest(cpus=cpus, avail_mib=avail_mib),
                mock.patch.object(gate, "cpu_limit", return_value=cpus),
                mock.patch.object(gate.host_platform, "is_linux", return_value=True),
                mock.patch.object(gate, "linux_available_memory_bytes", return_value=avail_mib * 1024**2, create=True),
                mock.patch.dict(gate.os.environ, {}, clear=False),
            ):
                gate.os.environ.pop("OBS_GATE_TEST_THREADS", None)
                self.assertEqual(gate.test_threads(), expected)

    def test_unobservable_memory_or_non_linux_falls_back_to_cpu_target(self):
        for is_linux, avail_bytes, cpus, expected in (
            (True, 0, 16, 16),
            (True, 0, 4, 6),
            (False, 1024**3, 16, 16),
            (False, 1024**3, 4, 6),
        ):
            with (
                self.subTest(is_linux=is_linux, avail_bytes=avail_bytes, cpus=cpus),
                mock.patch.object(gate, "cpu_limit", return_value=cpus),
                mock.patch.object(gate.host_platform, "is_linux", return_value=is_linux),
                mock.patch.object(gate, "linux_available_memory_bytes", return_value=avail_bytes, create=True),
                mock.patch.dict(gate.os.environ, {}, clear=False),
            ):
                gate.os.environ.pop("OBS_GATE_TEST_THREADS", None)
                self.assertEqual(gate.test_threads(), expected)

    def test_host_override_still_wins(self):
        with (
            mock.patch.object(gate, "cpu_limit", return_value=4),
            mock.patch.object(gate.host_platform, "is_linux", return_value=True),
            mock.patch.object(gate, "linux_available_memory_bytes", return_value=1024**3, create=True),
            mock.patch.dict(gate.os.environ, {"OBS_GATE_TEST_THREADS": "16"}, clear=False),
        ):
            self.assertEqual(gate.test_threads(), 16)
        for bad in ("0", "-2", "not-an-int"):
            with (
                self.subTest(bad=bad),
                mock.patch.dict(gate.os.environ, {"OBS_GATE_TEST_THREADS": bad}, clear=False),
                self.assertRaises(SystemExit),
            ):
                gate.test_threads()

    def test_slow_groups_start_before_the_bulk_queue(self):
        # #4896: the native compiler group and pipe spawn stress tests formed
        # a long tail after most tests finished. Non-default profiles inherit
        # default's per-setting overrides; none should leave them at priority 0.
        for profile in ("default", "full", "ci", "ci-full"):
            self.assertIn(profile, self.cfg["profile"], f"missing profile {profile}")
            rules = list(self.cfg["profile"][profile].get("overrides", []))
            if profile != "default":
                rules += self.cfg["profile"]["default"].get("overrides", [])
            for pattern in ("native_build::", "pipe_parity::"):
                with self.subTest(profile=profile, pattern=pattern):
                    priorities = [rule["priority"] for rule in rules
                                  if "priority" in rule and f"test(/{pattern}/)" in rule.get("filter", "")]
                    self.assertTrue(priorities and priorities[0] > 0,
                                    f"{profile}: {pattern} must start before ordinary tests")


if __name__ == "__main__":
    unittest.main()
