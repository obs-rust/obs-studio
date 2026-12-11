#!/usr/bin/env -S uv run --script
"""Per-stage latency breakdown tests for ci/vcam_av_sync.py (#4119)."""

from __future__ import annotations

import importlib.util
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

spec = importlib.util.spec_from_file_location("vcam_probe_stages", Path(__file__).with_name("vcam_av_sync.py"))
probe = importlib.util.module_from_spec(spec)
with patch.dict(sys.modules, {"numpy": Mock()}):
    spec.loader.exec_module(probe)


class VcamStageBreakdownTest(unittest.TestCase):
    def test_stage_breakdown_splits_sync_hold_write_lead_and_residual(self) -> None:
        stats = {
            "vcam_min_ns": 62_000_000,
            "vcam_max_ns": 78_000_000,
            "vcam_sync_hold_min_ns": 40_000_000,
            "vcam_sync_hold_max_ns": 45_000_000,
            "vcam_write_min_ns": 500_000,
            "vcam_write_max_ns": 1_500_000,
            "vcam_lead_ns": 42_666_666,
            "vmic_min_ns": 12_000_000,
            "vmic_max_ns": 22_000_000,
            "audio_max_buffering_ms": 42,
        }
        stages = probe.stage_breakdown(
            video_latency_ms=145.0,
            audio_latency_ms=144.0,
            stats=stats,
            video_probe_ms=85.0,
        )
        self.assertAlmostEqual(stages["vcam_render_to_write_min_ms"], 62.0, places=2)
        self.assertAlmostEqual(stages["vcam_render_to_write_max_ms"], 78.0, places=2)
        self.assertAlmostEqual(stages["vcam_sync_hold_min_ms"], 40.0, places=2)
        self.assertAlmostEqual(stages["vcam_sync_hold_max_ms"], 45.0, places=2)
        self.assertAlmostEqual(stages["vcam_write_max_ms"], 1.5, places=2)
        self.assertAlmostEqual(stages["vmic_lead_ms"], 42.7, places=1)
        self.assertAlmostEqual(stages["vmic_audio_path_max_ms"], 22.0, places=2)
        self.assertEqual(stages["audio_max_buffering_ms"], 42)
        self.assertAlmostEqual(stages["media_decode_plus_restart_ms"], 60.0, places=2)
        self.assertAlmostEqual(stages["residual_video_ms"], 67.0, places=2)

    def test_stage_breakdown_handles_missing_optional_fields(self) -> None:
        stages = probe.stage_breakdown(video_latency_ms=100.0, audio_latency_ms=101.0, stats={})
        self.assertEqual(stages["video_latency_ms"], 100.0)
        self.assertEqual(stages["audio_latency_ms"], 101.0)
        self.assertIsNone(stages["vcam_sync_hold_max_ms"])
        self.assertIsNone(stages["media_decode_plus_restart_ms"])

    def test_stages_cli_subcommand_prints_json(self) -> None:
        payload = {
            "video_latency_ms": 120.0,
            "audio_latency_ms": 119.5,
            "stats": {"vcam_max_ns": 50_000_000, "vcam_lead_ns": 42_666_666},
        }
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "measure.json"
            path.write_text(json.dumps(payload), encoding="utf-8")
            rc = probe.main(["stages", str(path)])
            self.assertEqual(rc, 0)


if __name__ == "__main__":
    unittest.main()
