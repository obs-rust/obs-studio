#!/usr/bin/env -S uv run --script
"""A scene item's removed, active_refs and user_visible are Rust-owned (#7704).

    uv run --no-project python -m unittest ci/test_scene_item_state_access.py

The three values live in the Rust `ItemState` behind the `state` slot appended
to `struct obs_scene_item` (`rust/obs-scene/src/ffi/item_state.rs`). The C
fields stay as its one-way mirror, because unchanged C tests read them on
items libobs made, and as the only store of an item a C test builds by hand.

So the only C that may name the fields is the C reference: the original files
the hybrid does not compile, listed below. Live C reaches the state through
the Rust owner, and the slot through `libobs/obs-scene-item-state-fields.c.h`.
A new live file that reads or writes the fields would bypass the state, or
read the mirror, which the owner never does.

The second check lists the unchanged cmocka tests that touch the fields, so a
new one shows up here instead of silently depending on the mirror.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

FIELD = re.compile(r"\b(?:item|group|si|src)->(?:removed|active_refs|user_visible)\b")
TEST_FIELD = re.compile(r"(?:->|\.)(?:active_refs|user_visible)\b|\bitem(?:s\[[^]]*\])?(?:->|\.)removed\b")

# The original files of the C reference; the hybrid compiles their Rust ports.
REFERENCE = (
    "libobs/obs-scene-enum-items.c.h",
    "libobs/obs-scene-enum-sources.c.h",
    "libobs/obs-scene-item-audio-actions.c.h",
    "libobs/obs-scene-item-hotkeys.c.h",
    "libobs/obs-scene-item-set-visibility.c.h",
    "libobs/obs-scene-item-set-visible.c.h",
    "libobs/obs-scene-item-visible.c.h",
    "libobs/obs-scene-save.c.h",
    "libobs/obs-sceneitem-remove-internal.c.h",
    "libobs/obs-sceneitem-remove.c.h",
    "libobs/obs-scenes-add-internal.c.h",
    "libobs/obs-scenes-duplicate-item-data.c.h",
    "libobs/obs-scenes-item-render.c.h",
    "libobs/obs-scenes-move-item-state.c.h",
    "libobs/obs-scenes-video-render.c.h",
)

# The Tier 2 tests that read or write the fields directly. Most build items
# by hand (no state: the fields are the store); the others read the mirror of
# an item libobs made, test_scene_item_state_threads.c on purpose (#7704). The
# policy forbids editing the unchanged ones, so they are expected here.
CMOCKA_FIELD_USERS = (
    "test/cmocka/test_group_active_refs.c",
    "test/cmocka/test_group_hide_transition_audio.c",
    "test/cmocka/test_scene_add.c",
    "test/cmocka/test_scene_add_internal.c",
    "test/cmocka/test_scene_audio_action_steps.c",
    "test/cmocka/test_scene_audio_actions.c",
    "test/cmocka/test_scene_duplicate.c",
    "test/cmocka/test_scene_enum_sources.c",
    "test/cmocka/test_scene_group_queries.c",
    "test/cmocka/test_scene_item_blending_method.c",
    "test/cmocka/test_scene_item_group_scene.c",
    "test/cmocka/test_scene_item_id.c",
    "test/cmocka/test_scene_item_parent_getter.c",
    "test/cmocka/test_scene_item_render_getters.c",
    "test/cmocka/test_scene_item_set_visibility.c",
    "test/cmocka/test_scene_item_state_getters.c",
    "test/cmocka/test_scene_item_state_threads.c",
    "test/cmocka/test_scene_item_visible.c",
    "test/cmocka/test_sceneitem_addref.c",
    "test/cmocka/test_sceneitem_get_group.c",
    "test/cmocka/test_sceneitem_order_position.c",
    "test/cmocka/test_sceneitem_remove.c",
    "test/cmocka/test_sceneitem_remove_internal.c",
    "test/cmocka/test_transition_load_steps.c",
    "test/cmocka/test_transition_start_steps.c",
)


def strip_comments(text: str) -> str:
    """Blank out C comments, keeping each newline so line numbers stay right."""
    text = re.sub(r"/\*.*?\*/", lambda m: "\n" * m.group(0).count("\n"), text, flags=re.S)
    return re.sub(r"//[^\n]*", "", text)


def scene_files() -> list[Path]:
    libobs = ROOT / "libobs"
    return sorted({*libobs.glob("obs-scene*.c.h"), *libobs.glob("obs-sceneitem*.c.h"), *libobs.glob("obs-scenes*.c.h")})


class SceneItemStateAccess(unittest.TestCase):
    def test_only_the_c_reference_touches_the_fields(self) -> None:
        offending: list[str] = []
        for path in scene_files():
            name = path.relative_to(ROOT).as_posix()
            if name in REFERENCE:
                continue
            code = strip_comments(path.read_text(encoding="utf-8", errors="replace"))
            for line_number, line in enumerate(code.splitlines(), 1):
                if FIELD.search(line):
                    offending.append(f"{name}:{line_number}: {line.strip()}")

        self.assertEqual(
            [],
            offending,
            "a scene item's removed, active_refs and user_visible are Rust-owned; "
            "call the Rust owner (rust/obs-scene/src/ffi/item_state.rs, issue #7704)\n"
            + "\n".join(offending),
        )

    def test_the_reference_files_still_exist(self) -> None:
        for name in REFERENCE:
            with self.subTest(name=name):
                self.assertTrue((ROOT / name).is_file(), f"{name} is gone: drop it from REFERENCE")

    def test_the_unchanged_c_tests_that_touch_the_fields_are_listed(self) -> None:
        users = [
            path.relative_to(ROOT).as_posix()
            for path in sorted((ROOT / "test/cmocka").glob("*.c"))
            if TEST_FIELD.search(strip_comments(path.read_text(encoding="utf-8", errors="replace")))
        ]

        self.assertEqual(
            list(CMOCKA_FIELD_USERS),
            users,
            "a cmocka test reads a scene item's removed, active_refs or user_visible "
            "directly. Items built by hand keep them in the C fields; on items libobs "
            "made they are the Rust state's mirror. Add a new one here with its "
            "reason (issue #7704)",
        )


if __name__ == "__main__":
    unittest.main()
