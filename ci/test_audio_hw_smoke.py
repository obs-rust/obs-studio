#!/usr/bin/env -S uv run --script
"""Unit tests for ci/audio_hw_smoke.py (#6435)."""
from __future__ import annotations

import json
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "ci" / "audio_hw_smoke.py"


class AudioHwSmokeTest(unittest.TestCase):
    def _run_dry(self, platform_name: str) -> dict:
        proc = subprocess.run(
            ["uv", "run", "--no-project", "--script", str(SCRIPT), "--platform", platform_name, "--dry-run"],
            cwd=ROOT,
            text=True,
            capture_output=True,
            check=True,
        )
        return json.loads(proc.stdout)

    def test_windows_dry_run_plan(self) -> None:
        plan = self._run_dry("windows")
        self.assertEqual(plan["platform"], "windows")
        ids = {check["id"] for check in plan["checks"]}
        self.assertIn("wasapi_iaudioclient3_period", ids)
        self.assertIn("wasapi_exclusive_mode_fallback", ids)
        self.assertIn("asio_device_enum", ids)
        self.assertIn("vmic_wasapi_low_latency", ids)

    def test_macos_dry_run_plan(self) -> None:
        plan = self._run_dry("macos")
        self.assertEqual(plan["platform"], "macos")
        ids = {check["id"] for check in plan["checks"]}
        self.assertIn("coreaudio_hal_monitoring_ioproc", ids)
        self.assertIn("mac_capture_buffer_frame_size", ids)
        self.assertIn("apple_silicon_os_workgroup", ids)
        self.assertIn("vmic_coreaudio_hal_128f", ids)

    def test_linux_dry_run_plan(self) -> None:
        plan = self._run_dry("linux")
        self.assertEqual(plan["platform"], "linux")
        ids = {check["id"] for check in plan["checks"]}
        self.assertIn("pipewire_memfd_audio", ids)
        self.assertIn("jack2_rt_and_output", ids)
        self.assertIn("alsa_mmap_capture", ids)


if __name__ == "__main__":
    unittest.main()
