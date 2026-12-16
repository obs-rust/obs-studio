#!/usr/bin/env -S uv run --script
"""Build the variable-shift loop tests at MSVC's /O2 (obs-rust/obs-studio#4893).

MSVC 19.51 at /O2 miscompiled a nested loop whose inner bound is a shift of
the outer loop's variable (`mask < (1U << count)`): it read the bound before
it computed the shift, so the first pass used an uninitialized stack slot as
its bound and every later pass the previous one (#4815). #4892 and #6003 built
the tests with that loop at /O1 on MSVC. MSVC 19.52.37029 compiles the loop
correctly, and the windows-2025-vs2026 image has it since 20261207.

The tests now build at the default /O2 again, so they are the canary: if a
runner image ships a compiler with the bug again, they fail on Windows. The C
tests stay unchanged, and each keeps the loop shape that the canary needs.
"""
import json
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[1]
GRAPH = ROOT / "test/cmocka/build/test-graph.d"

# The test source, its loop line, and the targets that build it.
CANARIES = (
    (
        "test/cmocka/test_video_stop_requested.c",
        "for (unsigned mask = 0; mask < (1U << count); mask++)",
        ("test_video_stop_requested", "test_video_stop_requested_rust"),
    ),
    (
        "test/cmocka/test_nsgif_decode.c",
        "for (unsigned v = 0; v < (1u << min); v++)",
        ("test_nsgif_decode", "test_nsgif_decode_rust"),
    ),
    (
        "test/cmocka/test_source_filter_set_order.c",
        "for (unsigned async = 0; async < (1u << count); async++)",
        ("test_source_filter_set_order",),
    ),
)


def lowered_optimization(options):
    """The MSVC options that replace /O2 for the whole target."""
    return [
        option
        for option in options
        if (option.get("name") if isinstance(option, dict) else option) in ("/O1", "/Od")
    ]


class MsvcShiftLoopCanary(unittest.TestCase):
    def test_canary_targets_build_at_o2_on_msvc(self):
        for _, _, targets in CANARIES:
            for name in targets:
                with self.subTest(target=name):
                    graph = json.loads((GRAPH / f"{name}.json").read_text())
                    options = graph["targets"][name].get("compile_options", [])
                    self.assertEqual(lowered_optimization(options), [])

    def test_the_c_tests_keep_their_loops(self):
        # The canary is the unchanged C test; it needs its loop shape.
        for source, loop, _ in CANARIES:
            with self.subTest(source=source):
                self.assertIn(loop, (ROOT / source).read_text())


if __name__ == "__main__":
    unittest.main()
