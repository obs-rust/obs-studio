#!/usr/bin/env -S uv run --script
"""Native tests that use obs-websocket files are gated on the submodule.

    uv run python -m unittest ci/test_cmocka_websocket_gate.py

plugins/obs-websocket is a submodule, and some lanes check out without
submodules (Windows Tier 2 under Wine). A test graph target that compiles or
includes anything under it must carry a `requires` naming a
HAVE_WS_*_TEST_OWNER fact, which the CMake reader and the Cargo builders set
only when the submodule file is present. test_source_profiler_vendor had none
and broke that lane: obs-websocket-api.h not found (#5955).
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
GRAPH = ROOT / "test" / "cmocka" / "build" / "test-graph.d"
SUBMODULE = "plugins/obs-websocket"


def ungated(graph: dict) -> list[str]:
    """Targets that name obs-websocket paths without a HAVE_WS_ requirement."""
    found = []
    for name, target in sorted(graph.get("targets", {}).items()):
        uses = json.dumps({k: v for k, v in target.items() if k != "requires"})
        if SUBMODULE not in uses:
            continue
        if "HAVE_WS_" not in json.dumps(target.get("requires")):
            found.append(name)
    return found


class CmockaWebsocketGateTest(unittest.TestCase):
    def test_websocket_targets_require_the_submodule(self):
        from native_test_graph import load_graph
        self.assertEqual(ungated(load_graph(GRAPH)), [])

    def test_check_sees_an_ungated_target(self):
        graph = {"targets": {"t": {"sources": ["t.c"], "watch_inputs": [f"{SUBMODULE}/lib"]}}}
        self.assertEqual(ungated(graph), ["t"])
        graph["targets"]["t"]["requires"] = "HAVE_WS_VENDOR_API_TEST_OWNER"
        self.assertEqual(ungated(graph), [])


if __name__ == "__main__":
    unittest.main()
