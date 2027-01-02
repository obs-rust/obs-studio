#!/usr/bin/env -S uv run --script
"""An encoder's state flags have one Rust owner (#7706).

    uv run --no-project python -m unittest ci/test_encoder_state_field_access.py

`active`, `paused` and `initialized` stay in `struct obs_encoder`, because the
unchanged C tests read and write them. The code that uses them is
`rust/obs-core/src/ffi/encoder_state.rs`, which reaches them through
`libobs/obs-encoder-state-fields.c.h` and makes every access atomic. The files
listed below are the other ones that name them:

- REFERENCE: the original C, compiled for `libobs-c-reference` and the Tier 3
  oracle, never in the hybrid build.
- MACROS: `encoder_active()` and `set_encoder_active()` of the original, which only
  the reference C uses.
- CMOCKA_FIELD_USERS: the C tests that name the flags, or fields of a model with the
  same names. They are why the flags are C-stored.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# Other structs have such flags too, so they count only on something called an
# encoder.
FIELD = re.compile(r"\b(?:\w*encoder|enc|e)(?:->|\.)(?:active|paused|initialized)\b")

OWNER = "libobs/obs-encoder-state-fields.c.h"

REFERENCE = (
    "libobs/obs-encoder-add-connection.c.h",
    "libobs/obs-encoder-configuration.c.h",
    "libobs/obs-encoder-initialize.c.h",
    "libobs/obs-encoder-remove-connection.c.h",
    "libobs/obs-encoder-set-audio.c.h",
    "libobs/obs-encoder-set-video.c.h",
    "libobs/obs-encoder-shutdown-unstarted.c.h",
    "libobs/obs-encoder-start.c.h",
    "libobs/obs-encoder-state-queries.c.h",
    "libobs/obs-encoder-unbind-video.c.h",
    "libobs/obs-encoder-update.c.h",
)

MACROS = ("libobs/obs-encoder.c.h",)

CMOCKA_FIELD_USERS = (
    "test/cmocka/test_encoder_add_connection.c",
    "test/cmocka/test_encoder_bind_steps.c",
    "test/cmocka/test_encoder_create.c",
    "test/cmocka/test_encoder_full_stop.c",
    "test/cmocka/test_encoder_gpu_gates_steps.c",
    "test/cmocka/test_encoder_initialize.c",
    "test/cmocka/test_encoder_lifecycle_steps.c",
    "test/cmocka/test_encoder_media_getters.c",
    "test/cmocka/test_encoder_remove_connection.c",
    "test/cmocka/test_encoder_set_audio.c",
    "test/cmocka/test_encoder_set_group.c",
    "test/cmocka/test_encoder_set_video.c",
    "test/cmocka/test_encoder_shutdown.c",
    "test/cmocka/test_encoder_shutdown_unstarted.c",
    "test/cmocka/test_encoder_start.c",
    "test/cmocka/test_encoder_state_queries.c",
    "test/cmocka/test_encoder_stop.c",
    "test/cmocka/test_encoder_unbind_video.c",
    "test/cmocka/test_encoder_update.c",
    "test/cmocka/test_gpu_offload_e2e.c",
    "test/cmocka/test_linux_encoder_offload.c",
    "test/cmocka/test_output_preferred_size2.c",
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


class EncoderStateFieldAccess(unittest.TestCase):
    maxDiff = None

    def test_only_the_owner_and_the_listed_c_name_the_fields(self) -> None:
        sources = [p for p in (ROOT / "libobs").rglob("*.[ch]*") if p.is_file()]
        self.assertEqual(
            sorted((OWNER, *REFERENCE, *MACROS)),
            users(sources),
            "an encoder's state flags are Rust-owned: go through "
            "rust/obs-core/src/ffi/encoder_state.rs (issue #7706)",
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
            "a cmocka test names an encoder's state flags: list it here (issue #7706)",
        )


if __name__ == "__main__":
    unittest.main()
