#!/usr/bin/env -S uv run --script
"""A source's queue of audio actions has one Rust owner (#7708).

    uv run --no-project python -m unittest ci/test_audio_actions_field_access.py

The queue (`audio_actions`) and `audio_actions_mutex` stay in
`struct obs_source`, because the unchanged C tests read and write them on live
sources. The code that uses them is
`rust/obs-core/src/ffi/source_audio_actions.rs`, which reaches them through
`libobs/obs-source-audio-actions-fields.c.h`. The files listed below are the
other ones that name them:

- REFERENCE: the original C, compiled for `libobs-c-reference` and the Tier 3
  oracle, never in the hybrid build.
- LIFECYCLE: C that creates the mutex with the source, or destroys it and frees
  the queue after the last thread used them.
- SCENE_ITEMS: `struct obs_scene_item` has a queue of the same name, guarded by
  its `actions_mutex`.
- CMOCKA_FIELD_USERS: the unchanged C tests that name a source's queue or its
  mutex. They are why both are C-stored.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

FIELD = re.compile(r"(?:->|\.)audio_actions(?:_mutex)?\b")

OWNER = "libobs/obs-source-audio-actions-fields.c.h"

REFERENCE = (
    "libobs/obs-source-audio-settings.c.h",
    "libobs/obs-source-audio-volume-apply.c.h",
    "libobs/obs-source-destroy-defer.c.h",
    "libobs/obs-source-init.c.h",
    "libobs/obs-source-push-hotkeys.c.h",
)

LIFECYCLE = (
    "libobs/obs-source-destroy-defer-fields.c.h",
    "libobs/obs-source-init-fields.c.h",
)

SCENE_ITEMS = re.compile(r"(?:libobs/obs-scene|test/cmocka/test_scene)[^/]*")

CMOCKA_FIELD_USERS = (
    "test/cmocka/test_source_audio_ranges.c",
    "test/cmocka/test_source_audio_volume_apply.c",
    "test/cmocka/test_source_mute_monitor_hotkeys.c",
    "test/cmocka/test_source_push_hotkeys.c",
)


def strip_comments(text: str) -> str:
    """Blank out C comments, keeping each newline so line numbers stay right."""
    text = re.sub(r"/\*.*?\*/", lambda m: "\n" * m.group(0).count("\n"), text, flags=re.S)
    return re.sub(r"//[^\n]*", "", text)


def users(paths: list[Path]) -> list[str]:
    """The files among `paths` whose code names a source's queue, sorted."""
    names = (
        path.relative_to(ROOT).as_posix()
        for path in paths
        if FIELD.search(strip_comments(path.read_text(encoding="utf-8", errors="replace")))
    )
    return sorted(name for name in names if not SCENE_ITEMS.fullmatch(name))


class AudioActionsFieldAccess(unittest.TestCase):
    maxDiff = None

    def test_only_the_owner_and_the_listed_c_name_the_queue(self) -> None:
        roots = ("libobs", "plugins", "frontend", "shared")
        sources = [p for d in roots for p in (ROOT / d).rglob("*.[ch]*") if p.is_file()]
        self.assertEqual(
            sorted((OWNER, *REFERENCE, *LIFECYCLE)),
            users(sources),
            "a source's queue of audio actions is Rust-owned: go through "
            "rust/obs-core/src/ffi/source_audio_actions.rs (issue #7708)",
        )

    def test_scene_files_do_not_reach_a_source(self) -> None:
        source_queue = re.compile(r"\b(?:source|src)->audio_actions(?:_mutex)?\b|(?:->|\.)audio_actions_mutex\b")
        named = [
            path.name
            for path in (ROOT / "libobs").glob("obs-scene*")
            if source_queue.search(strip_comments(path.read_text(encoding="utf-8")))
        ]
        self.assertEqual([], named)

    def test_the_reference_files_are_not_in_the_hybrid_build(self) -> None:
        groups = ROOT / "libobs/build"
        for name in REFERENCE:
            include = f'#include "{name}"'
            compiled = [p.name for p in groups.glob("*.h.c") if include in p.read_text(encoding="utf-8")]
            self.assertTrue(compiled, name)
            self.assertTrue(all(".ported-" in group for group in compiled), f"{name}: {compiled}")

    def test_the_unchanged_c_tests_that_pin_the_queue_are_listed(self) -> None:
        self.assertEqual(
            sorted(CMOCKA_FIELD_USERS),
            users(sorted((ROOT / "test/cmocka").glob("*.c"))),
            "a cmocka test names a source's queue of audio actions: list it here (issue #7708)",
        )


if __name__ == "__main__":
    unittest.main()
