"""Regression guards for AMD AMF low-latency drain and C audio filter fast paths (#6571, #6572).

Usage:
    uv run python -m unittest ci/test_amf_and_audio_filters.py
"""

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


class AmfAndAudioFiltersTest(unittest.TestCase):
    def test_amf_drains_output_before_sleeping_on_input_full(self):
        text = (ROOT / "plugins/obs-ffmpeg/texture-amf.cpp.hpp").read_text(encoding="utf-8")
        # Must NOT unconditionally call os_sleep_ms(1) right inside `else if (res == AMF_INPUT_FULL)`
        # before draining QueryOutput().
        self.assertIsNone(
            re.search(r"else if \(res == AMF_INPUT_FULL\)\s*\{\s*os_sleep_ms\(1\);", text),
            "AMF_INPUT_FULL must drain QueryOutput() before sleeping os_sleep_ms(1)",
        )
        self.assertIn("bool drained = false;", text)

    def test_amf_encode_tex_drops_redundant_flush_before_release_sync(self):
        text = (ROOT / "plugins/obs-ffmpeg/texture-amf.cpp.hpp").read_text(encoding="utf-8")
        self.assertIsNone(
            re.search(r"context->Flush\(\);\s*km->ReleaseSync\(", text),
            "IDXGIKeyedMutex::ReleaseSync already flushes; redundant context->Flush() stalls D3D11",
        )

    def test_compressor_guards_sidechain_mutex_with_atomic_flag(self):
        text = (ROOT / "plugins/obs-filters/compressor-filter.c.h").read_text(encoding="utf-8")
        self.assertIn("os_atomic_load_bool(&cd->has_sidechain)", text)
        self.assertIn("os_atomic_set_bool(&cd->has_sidechain", text)

    def test_limiter_skips_compression_pass_when_max_envelope_below_threshold(self):
        text = (ROOT / "plugins/obs-filters/limiter-filter.c.h").read_text(encoding="utf-8")
        self.assertIn("max_env < cd->below_threshold && cd->output_gain == 1.0f", text)

    def test_noise_gate_hoists_state_and_skips_duplicate_channel_zero_scan(self):
        # The C reference; the hybrid build runs rust/obs-filters/src/noise_gate.rs (#7696).
        text = (ROOT / "plugins/obs-filters/filters-dsp-c-reference.c.h").read_text(encoding="utf-8")
        text = text[text.index("void obs_filters_noise_gate_apply(") :]
        self.assertIn("for (size_t j = 1; j < channels; j++)", text)
        self.assertIn("bool is_open = state->is_open;", text)
        self.assertIn("if (attenuation != 1.0f)", text)


if __name__ == "__main__":
    unittest.main()
