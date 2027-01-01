#!/usr/bin/env -S uv run --script
"""An encoder's regions of interest have one Rust owner (#7706).

    uv run --no-project python -m unittest ci/test_encoder_regions_field_access.py

The list `roi`, the count of its changes `roi_increment` and their mutex
`roi_mutex` stay in `struct obs_encoder`, because the unchanged C tests read and
write them. The code that uses them is
`rust/obs-output/src/ffi/encoder_regions.rs`, which reaches them through
`libobs/obs-encoder-regions-fields.c.h`. The files listed below are the other
ones that name them:

- REFERENCE: the original C, compiled for `libobs-c-reference` and the Tier 3
  oracle, never in the hybrid build.
- LIFECYCLE: C that creates the mutex with the encoder, and destroys it and frees
  the list after the last thread used them.
- CMOCKA_FIELD_USERS: the C tests that name the fields. They are why the fields
  are C-stored.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

FIELD = re.compile(r"(?:->|\.)roi(?:_mutex|_increment)?\b")

OWNER = "libobs/obs-encoder-regions-fields.c.h"

REFERENCE = (
    "libobs/obs-encoder-clear-roi.c.h",
    "libobs/obs-encoder-destroy.c.h",
    "libobs/obs-encoder-init.c.h",
    "libobs/obs-encoder-roi-state.c.h",
)

LIFECYCLE = (
    "libobs/obs-encoder-destroy-fields.c.h",
    "libobs/obs-encoder-init-fields.c.h",
)

CMOCKA_FIELD_USERS = (
    "test/cmocka/test_encoder_init.c",
    "test/cmocka/test_encoder_roi_state_getters.c",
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


class EncoderRegionsFieldAccess(unittest.TestCase):
    maxDiff = None

    def test_only_the_owner_and_the_listed_c_name_the_fields(self) -> None:
        sources = [p for p in (ROOT / "libobs").rglob("*.[ch]*") if p.is_file()]
        self.assertEqual(
            sorted((OWNER, *REFERENCE, *LIFECYCLE)),
            users(sources),
            "an encoder's regions are Rust-owned: go through "
            "rust/obs-output/src/ffi/encoder_regions.rs (issue #7706)",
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
            "a cmocka test names an encoder's regions or their lock: list it here "
            "(issue #7706)",
        )


if __name__ == "__main__":
    unittest.main()
