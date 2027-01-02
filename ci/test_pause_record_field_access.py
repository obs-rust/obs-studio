#!/usr/bin/env -S uv run --script
"""A pause record has one Rust owner (#7706): its lock and its times.

    uv run --no-project python -m unittest ci/test_pause_record_field_access.py

Every encoder and every output has a `struct pause_data`. It stays in the C
structs, because the unchanged C tests read and write it. The code that uses its
mutex and its times is `rust/obs-core/src/ffi/pause_record.rs`, which reaches
them through `libobs/obs-pause-record-fields.c.h`. The files listed below are
the other ones that name them:

- REFERENCE: the original C, compiled for `libobs-c-reference` and the Tier 3
  oracle, never in the hybrid build.
- LIFECYCLE: C that creates the mutex with the encoder or output and destroys it
  after the last thread used it.
- QUERIES: C that hands a getter the address of the offset or the mutex.
- CMOCKA_FIELD_USERS: the C tests that name the fields. They are why the fields
  are C-stored.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

FIELD = re.compile(
    r"\bpause(?:->|\.)(?:mutex|last_video_ts|ts_start|ts_end|ts_offset)\b"
)

OWNER = "libobs/obs-pause-record-fields.c.h"

REFERENCE = (
    "libobs/obs-encoder-counter-getters.c.h",
    "libobs/obs-encoder-destroy.c.h",
    "libobs/obs-encoder-init.c.h",
    "libobs/obs-encoder-pause-check.c.h",
    "libobs/obs-encoder-send-packets.c.h",
    "libobs/obs-output-create.c.h",
    "libobs/obs-output-destroy.c.h",
    "libobs/obs-output-pause-bodies.c.h",
    "libobs/obs-output-pause-queries.c.h",
    "libobs/obs-output-prepare-audio.c.h",
    "libobs/obs-output-raw-audio-callback.c.h",
)

LIFECYCLE = (
    "libobs/obs-encoder-destroy-fields.c.h",
    "libobs/obs-encoder-init-fields.c.h",
    "libobs/obs-output-create-fields.c.h",
    "libobs/obs-output-destroy-fields.c.h",
)

QUERIES = (
    "libobs/obs-encoder-counter-fields.c.h",
    "libobs/obs-output-pause-queries-fields.c.h",
)

CMOCKA_FIELD_USERS = (
    "test/cmocka/test_encoder_async_audio_offload.c",
    "test/cmocka/test_encoder_counter_getters.c",
    "test/cmocka/test_encoder_init.c",
    "test/cmocka/test_encoder_start.c",
    "test/cmocka/test_output_pause.c",
    "test/cmocka/test_output_pause_queries.c",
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


class PauseRecordFieldAccess(unittest.TestCase):
    maxDiff = None

    def test_only_the_owner_and_the_listed_c_name_the_fields(self) -> None:
        sources = [p for p in (ROOT / "libobs").rglob("*.[ch]*") if p.is_file()]
        self.assertEqual(
            sorted((OWNER, *REFERENCE, *LIFECYCLE, *QUERIES)),
            users(sources),
            "a pause record is Rust-owned: go through "
            "rust/obs-core/src/ffi/pause_record.rs (issue #7706)",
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
            "a cmocka test names a pause record's lock or times: list it here "
            "(issue #7706)",
        )


if __name__ == "__main__":
    unittest.main()
