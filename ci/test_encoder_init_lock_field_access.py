#!/usr/bin/env -S uv run --script
"""An encoder's init_mutex has one Rust guard (#7706).

    uv run --no-project python -m unittest ci/test_encoder_init_lock_field_access.py

The mutex stays in `struct obs_encoder`, because the unchanged C tests use it there.
The code that locks it is `rust/obs-core/src/ffi/encoder_init_lock.rs`, which reaches it
through `libobs/obs-encoder-init-lock-fields.c.h`. The files listed below are the other
ones that name it:

- REFERENCE: the original C, compiled for `libobs-c-reference` and the Tier 3
  oracle, never in the hybrid build.
- LIFECYCLE: C that creates the mutex with the encoder and destroys it with it.
- CMOCKA_FIELD_USERS: the C tests that name it. They are why it is C-stored.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

FIELD = re.compile(r"\b(?:\w*encoder|video|audio|enc|e)(?:->|\.)init_mutex\b")
OWNER = "libobs/obs-encoder-init-lock-fields.c.h"

REFERENCE = (
    "libobs/obs-encoder-destroy.c.h",
    "libobs/obs-encoder-init.c.h",
    "libobs/obs-encoder-initialize.c.h",
    "libobs/obs-encoder-shutdown-unstarted.c.h",
    "libobs/obs-encoder-shutdown.c.h",
    "libobs/obs-encoder-start.c.h",
    "libobs/obs-encoder-stop.c.h",
    "libobs/obs-encoder-unbind-video.c.h",
    "libobs/obs-output-begin-helpers.c.h",
)

LIFECYCLE = (
    "libobs/obs-encoder-destroy-fields.c.h",
    "libobs/obs-encoder-init-fields.c.h",
)

CMOCKA_FIELD_USERS = (
    "test/cmocka/test_encoder_init.c",
    "test/cmocka/test_encoder_initialize.c",
    "test/cmocka/test_encoder_shutdown_unstarted.c",
)


def strip_comments(text: str) -> str:
    """Blank out C comments, keeping each newline so line numbers stay right."""
    text = re.sub(
        r"/\*.*?\*/", lambda m: "\n" * m.group(0).count("\n"), text, flags=re.S
    )
    return re.sub(r"//[^\n]*", "", text)


def users(paths: list[Path]) -> list[str]:
    """The files among `paths` whose code names the mutex, sorted."""
    return sorted(
        path.relative_to(ROOT).as_posix()
        for path in paths
        if FIELD.search(
            strip_comments(path.read_text(encoding="utf-8", errors="replace"))
        )
    )


class EncoderInitLockFieldAccess(unittest.TestCase):
    maxDiff = None

    def test_only_the_owner_and_the_listed_c_name_the_mutex(self) -> None:
        sources = [p for p in (ROOT / "libobs").rglob("*.[ch]*") if p.is_file()]
        self.assertEqual(
            sorted((OWNER, *REFERENCE, *LIFECYCLE)),
            users(sources),
            "an encoder's init_mutex is locked in Rust: go through "
            "rust/obs-core/src/ffi/encoder_init_lock.rs (issue #7706)",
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

    def test_the_c_tests_that_pin_the_mutex_are_listed(self) -> None:
        self.assertEqual(
            sorted(CMOCKA_FIELD_USERS),
            users(sorted((ROOT / "test/cmocka").glob("*.c"))),
            "a cmocka test names an encoder's init_mutex: list it here (issue #7706)",
        )


if __name__ == "__main__":
    unittest.main()
