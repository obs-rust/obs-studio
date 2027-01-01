#!/usr/bin/env -S uv run --script
"""The video that an encoder asks for has one Rust owner (#7706).

    uv run --no-project python -m unittest ci/test_encoder_video_request_field_access.py

`scaled_width`, `scaled_height`, `gpu_scale_type`, `preferred_format`,
`preferred_space` and `preferred_range` stay in `struct obs_encoder`, because the
unchanged C tests read and write them. The code that uses them is
`rust/obs-core/src/ffi/encoder_video_request.rs`, which reaches them through
`libobs/obs-encoder-video-request-fields.c.h`. The files listed below are the other
ones that name them:

- REFERENCE: the original C, compiled for `libobs-c-reference` and the Tier 3
  oracle, never in the hybrid build.
- CMOCKA_FIELD_USERS: the C tests that name the fields, or fields of a model with
  the same names. They are why the fields are C-stored.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# Other structs have such fields too, so they count only on something called an
# encoder.
FIELD = re.compile(
    r"\b(?:\w*encoder|enc|e)(?:->|\.)"
    r"(?:scaled_(?:width|height)|gpu_scale_type|preferred_(?:format|space|range))\b"
)

OWNER = "libobs/obs-encoder-video-request-fields.c.h"

REFERENCE = (
    "libobs/obs-encoder-configuration.c.h",
    "libobs/obs-encoder-dimensions.c.h",
    "libobs/obs-encoder-gpu-rescale-setup.c.h",
    "libobs/obs-encoder-gpu-scaling-getters.c.h",
    "libobs/obs-encoder-preferred-color-setters.c.h",
    "libobs/obs-encoder-preferred-color-space.c.h",
    "libobs/obs-encoder-preferred-format.c.h",
    "libobs/obs-encoder-preferred-range.c.h",
    "libobs/obs-encoder-scaling-enabled.c.h",
    "libobs/obs-encoder-set-preferred-format.c.h",
)

CMOCKA_FIELD_USERS = (
    "test/cmocka/test_encoder_dimensions.c",
    "test/cmocka/test_encoder_frame_rate_divisor.c",
    "test/cmocka/test_encoder_gpu_scaling_getters.c",
    "test/cmocka/test_encoder_preferred_color_setters.c",
    "test/cmocka/test_encoder_preferred_color_space.c",
    "test/cmocka/test_encoder_preferred_range.c",
    "test/cmocka/test_encoder_scaling_enabled.c",
    "test/cmocka/test_encoder_set_video.c",
    "test/cmocka/test_output_preferred_size2.c",
    "test/cmocka/test_output_size_getters.c",
    "test/cmocka/test_output_slot_stored_encoder.c",
)


def strip_comments(text: str) -> str:
    """Blank out C comments, keeping each newline so line numbers stay right."""
    text = re.sub(
        r"/\*.*?\*/", lambda m: "\n" * m.group(0).count("\n"), text, flags=re.S
    )
    return re.sub(r"//[^\n]*", "", text)


def users(paths: list[Path]) -> list[str]:
    """The files among `paths` whose code names one of the fields, sorted."""
    return sorted(
        path.relative_to(ROOT).as_posix()
        for path in paths
        if FIELD.search(
            strip_comments(path.read_text(encoding="utf-8", errors="replace"))
        )
    )


class EncoderVideoRequestFieldAccess(unittest.TestCase):
    maxDiff = None

    def test_only_the_owner_and_the_listed_c_name_the_fields(self) -> None:
        sources = [p for p in (ROOT / "libobs").rglob("*.[ch]*") if p.is_file()]
        self.assertEqual(
            sorted((OWNER, *REFERENCE)),
            users(sources),
            "the video an encoder asks for is Rust-owned: go through "
            "rust/obs-core/src/ffi/encoder_video_request.rs (issue #7706)",
        )

    def test_the_reference_files_are_not_in_the_hybrid_build(self) -> None:
        groups = ROOT / "libobs/build"
        for name in REFERENCE:
            include = f'#include "{name}"'
            compiled = [
                p.name
                for p in groups.glob("*.h.c")
                if include in p.read_text(encoding="utf-8")
            ]
            self.assertTrue(compiled, name)
            self.assertTrue(
                all(".ported-" in group for group in compiled), f"{name}: {compiled}"
            )

    def test_the_c_tests_that_pin_the_fields_are_listed(self) -> None:
        self.assertEqual(
            sorted(CMOCKA_FIELD_USERS),
            users(sorted((ROOT / "test/cmocka").glob("*.c"))),
            "a cmocka test names a field of EncoderVideoRequest: list it here (issue #7706)",
        )


if __name__ == "__main__":
    unittest.main()
