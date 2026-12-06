#!/usr/bin/env -S uv run --script
"""Tier 4 checks that open on a fresh OBS wait out 207 NotReady (#6224).

    uv run python -m unittest ci/test_tier4_not_ready.py

obs-websocket accepts connections before the frontend finishes loading and
answers every request with 207 NotReady until then. The live RecFormat2
check sent its SetProfileParameter as the first request on a freshly started
OBS without waiting that out, so on a slow start the scheduled Ubuntu run
failed it, and the restart check that needs the saved mkv value failed too.
This drives the check against a fake client that answers 207 first.
"""

from __future__ import annotations

import asyncio
import importlib
import importlib.util
import sys
import tempfile
import types
import unittest
from pathlib import Path

TIER4 = Path(__file__).resolve().parent.parent / "test" / "websocket-tier4"


def load_tier4():
    """Import run_tier4 without needing the websockets package installed."""
    try:
        importlib.import_module("websockets")
    except ImportError:
        sys.modules.setdefault("websockets", types.ModuleType("websockets"))
    # run_tier4 imports its sibling obsws by name: load both by path.
    for name in ("obsws", "run_tier4"):
        if name not in sys.modules:
            spec = importlib.util.spec_from_file_location(name, TIER4 / f"{name}.py")
            module = importlib.util.module_from_spec(spec)
            sys.modules[name] = module
            spec.loader.exec_module(module)
    return sys.modules["run_tier4"]


class NotReadyFirst:
    """Answers each request type 207 a few times, then succeeds."""

    def __init__(self, not_ready=3):
        self.not_ready = not_ready
        self.calls: list[str] = []

    async def request(self, request_type, request_data=None, timeout=None):
        self.calls.append(request_type)
        code = 207 if self.calls.count(request_type) <= self.not_ready else 100
        return {"op": 7, "d": {"requestType": request_type,
                               "requestStatus": {"code": code, "result": code == 100}}}


class LiveRecFormatWaitsForReady(unittest.TestCase):
    def setUp(self):
        self.t4 = load_tier4()
        self.t4.RESULTS.clear()
        self.saved = (self.t4.record_once, self.t4.ffprobe_format_name, self.t4.asyncio.sleep)
        self.rec_dir = tempfile.TemporaryDirectory()

        async def record_once(c, seconds=2.0):
            Path(self.rec_dir.name, "take.mp4").write_bytes(b"")
            return {"op": 7, "d": {"requestStatus": {"code": 100, "result": True}}}, True

        async def no_sleep(_seconds):
            return None

        self.t4.record_once = record_once
        self.t4.ffprobe_format_name = lambda _path: "mov,mp4,m4a,3gp,3g2,mj2"
        self.t4.asyncio.sleep = no_sleep

    def tearDown(self):
        self.t4.record_once, self.t4.ffprobe_format_name, self.t4.asyncio.sleep = self.saved
        self.t4.RESULTS.clear()
        self.rec_dir.cleanup()

    def test_set_profile_parameter_retries_not_ready(self):
        client = NotReadyFirst()
        asyncio.run(self.t4.test_live_recformat_matches_container(client, self.rec_dir.name))
        failed = [name for name, ok, _ in self.t4.RESULTS if not ok]
        self.assertEqual(failed, [])
        self.assertEqual(client.calls.count("SetProfileParameter"), client.not_ready + 1)


if __name__ == "__main__":
    unittest.main()
