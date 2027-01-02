#!/usr/bin/env -S uv run --script
"""An encoder's timebase and frame rate divisor have one Rust owner (#7706).

    uv run --no-project python -m unittest ci/test_encoder_timebase_field_access.py

`timebase_num`, `timebase_den` and `frame_rate_divisor` stay in
`struct obs_encoder`, because the unchanged C tests read and write them. The code
that uses them is `rust/obs-core/src/ffi/encoder_timebase.rs`, which reaches them
through `libobs/obs-encoder-timebase-fields.c.h`. The files listed below are the
other ones that name them:

- REFERENCE: the original C, compiled for `libobs-c-reference` and the Tier 3
  oracle, never in the hybrid build.
- LIVE_C: the GPU encode loop, still C, which only reads them (#7707).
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
    r"\b(?:\w*encoder|enc|e)(?:->|\.)(?:timebase_(?:num|den)|frame_rate_divisor)\b"
)

OWNER = "libobs/obs-encoder-timebase-fields.c.h"

REFERENCE = (
    "libobs/obs-encoder-add-connection.c.h",
    "libobs/obs-encoder-align-frame-rate-divisor.c.h",
    "libobs/obs-encoder-configuration.c.h",
    "libobs/obs-encoder-create.c.h",
    "libobs/obs-encoder-do-encode.c.h",
    "libobs/obs-encoder-frame-rate-divisor.c.h",
    "libobs/obs-encoder-group-reconfigure-request.c.h",
    "libobs/obs-encoder-interleave-info.c.h",
    "libobs/obs-encoder-receive-video.c.h",
    "libobs/obs-encoder-set-audio.c.h",
    "libobs/obs-encoder-set-video.c.h",
    "libobs/obs-gpu-encode-accept.c.h",
)

LIVE_C = ("libobs/obs-video-gpu-encode.c.h",)

CMOCKA_FIELD_USERS = (
    "test/cmocka/output_interleave_fields_stub.c",
    "test/cmocka/test_encoder_align_frame_rate_divisor.c",
    "test/cmocka/test_encoder_align_frame_rate_divisor_rust.c",
    "test/cmocka/test_encoder_bind_steps.c",
    "test/cmocka/test_encoder_create.c",
    "test/cmocka/test_encoder_frame_rate_divisor.c",
    "test/cmocka/test_encoder_gpu_gates_steps.c",
    "test/cmocka/test_encoder_set_audio.c",
    "test/cmocka/test_encoder_set_video.c",
    "test/cmocka/test_encoder_unbind_video.c",
    "test/cmocka/test_output_interleave.c",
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


class EncoderTimebaseFieldAccess(unittest.TestCase):
    maxDiff = None

    def test_only_the_owner_and_the_listed_c_name_the_fields(self) -> None:
        sources = [p for p in (ROOT / "libobs").rglob("*.[ch]*") if p.is_file()]
        self.assertEqual(
            sorted((OWNER, *REFERENCE, *LIVE_C)),
            users(sources),
            "an encoder's timebase and divisor are Rust-owned: go through "
            "rust/obs-core/src/ffi/encoder_timebase.rs (issue #7706)",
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
            "a cmocka test names a field of EncoderTimebase: list it here (issue #7706)",
        )


if __name__ == "__main__":
    unittest.main()
