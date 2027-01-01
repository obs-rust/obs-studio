#!/usr/bin/env -S uv run --script
"""The outputs that an encoder is bound to have one Rust owner (#7706).

    uv run --no-project python -m unittest ci/test_encoder_media_field_access.py

`media` and `original_video` stay in `struct obs_encoder`, because the unchanged C
tests read and write them. The code that uses them is
`rust/obs-core/src/ffi/encoder_media.rs`, which reaches them through
`libobs/obs-encoder-media-fields.c.h` and makes every access atomic. The files
listed below are the other ones that name them:

- REFERENCE: the original C, compiled for `libobs-c-reference` and the Tier 3
  oracle, never in the hybrid build.
- HELPERS: `get_audio_info()`, `get_video_info()` and `gpu_encode_available()`,
  which are still C and read `media`.
- CMOCKA_FIELD_USERS: the C tests that name the pointers, or fields of a model with
  the same names. They are why the pointers are C-stored.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# Other structs have such fields too, so they count only on something called an
# encoder.
FIELD = re.compile(r"\b(?:\w*encoder|enc|e)(?:->|\.)(?:media|original_video)\b")

OWNER = "libobs/obs-encoder-media-fields.c.h"

REFERENCE = (
    "libobs/obs-encoder-add-connection.c.h",
    "libobs/obs-encoder-align-frame-rate-divisor.c.h",
    "libobs/obs-encoder-audio-getters.c.h",
    "libobs/obs-encoder-configuration.c.h",
    "libobs/obs-encoder-dimensions.c.h",
    "libobs/obs-encoder-gpu-rescale-setup.c.h",
    "libobs/obs-encoder-initialize.c.h",
    "libobs/obs-encoder-media-getters.c.h",
    "libobs/obs-encoder-remove-connection.c.h",
    "libobs/obs-encoder-set-audio.c.h",
    "libobs/obs-encoder-set-video.c.h",
    "libobs/obs-encoder-shutdown.c.h",
    "libobs/obs-encoder-start.c.h",
    "libobs/obs-encoder-unbind-video.c.h",
    "libobs/obs-encoder-video-tex-active.c.h",
    "libobs/obs-gpu-encode-start-stop.c.h",
    "libobs/obs-view-detach-outputs.c.h",
)

HELPERS = ("libobs/obs-encoder.c.h",)

CMOCKA_FIELD_USERS = (
    "test/cmocka/test_encoder_align_frame_rate_divisor.c",
    "test/cmocka/test_encoder_align_frame_rate_divisor_rust.c",
    "test/cmocka/test_encoder_audio_getters.c",
    "test/cmocka/test_encoder_bind_steps.c",
    "test/cmocka/test_encoder_dimensions.c",
    "test/cmocka/test_encoder_media_getters.c",
    "test/cmocka/test_encoder_set_audio.c",
    "test/cmocka/test_encoder_set_video.c",
    "test/cmocka/test_encoder_unbind_video.c",
    "test/cmocka/test_encoder_video_tex_active.c",
    "test/cmocka/test_output_audio.c",
    "test/cmocka/test_output_size_getters.c",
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


class EncoderMediaFieldAccess(unittest.TestCase):
    maxDiff = None

    def test_only_the_owner_and_the_listed_c_name_the_fields(self) -> None:
        sources = [p for p in (ROOT / "libobs").rglob("*.[ch]*") if p.is_file()]
        self.assertEqual(
            sorted((OWNER, *REFERENCE, *HELPERS)),
            users(sources),
            "the outputs of an encoder are Rust-owned: go through "
            "rust/obs-core/src/ffi/encoder_media.rs (issue #7706)",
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
            "a cmocka test names an encoder's media: list it here (issue #7706)",
        )


if __name__ == "__main__":
    unittest.main()
