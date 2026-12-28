#!/usr/bin/env -S uv run --script
"""obs-core owns the reference-counted control block (#7689).

    uv run --no-project python -m unittest ci/test_control_block_access.py

One Rust type, `obs_core::ffi::control_block::ControlBlock`, allocates, counts
and frees the block of every source, output, encoder, service and canvas. The
counts stay in `struct obs_weak_ref`, because C tests write them on live
objects, and `context.control` stays in the C context until the context itself
moves. So live C may reach them only through the exports, with these
exceptions, each a one-field accessor:

- `obs-object-ref-fields.c.h` reads `context.control` for every type.
- `obs-source-refs-fields.c.h` reads it for the strong source entries, which
  the Tier 3 view tests hook.
- `obs-service-state-adapter.c.h` hands out the service's state fields.
- `obs-context-setup-fields.c.h` stores the block obs-core allocated.

"Live C" is what the `libobs/build/libobs.core*+.h.c` groups compile. The
original bodies, which only the C reference compiles, are not checked. The
second check lists the unchanged C tests that use the counts directly: they are
why the counts stay at their C offsets.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

INCLUDE = re.compile(r'^#include "(libobs/[^"]+\.c\.h)"', re.M)
CONTROL = r"(?:\bcontext(?:\.|->)|\bobject->|\balive->)control\b"
COUNTS = r"(?:\bref|->ref|\.ref)\.(?:weak_)?refs\b|\bobs_(?:weak_)?ref_(?:addref|release|get_ref|expired)\("
FIELD = re.compile(f"{CONTROL}|{COUNTS}")
TEST_COUNTS = re.compile(r"\bref\.(?:weak_)?refs\b")

ALLOWED = {
    "libobs/obs-context-setup-fields.c.h",
    "libobs/obs-object-ref-fields.c.h",
    "libobs/obs-service-state-adapter.c.h",
    "libobs/obs-source-refs-fields.c.h",
}

CMOCKA_COUNT_USERS = (
    "test/cmocka/test_canvas_channel_getter.c",
    "test/cmocka/test_canvas_clear_mix.c",
    "test/cmocka/test_canvas_public_constructors.c",
    "test/cmocka/test_canvas_release.c",
    "test/cmocka/test_canvas_remove_lifecycle.c",
    "test/cmocka/test_canvas_render.c",
    "test/cmocka/test_encoder_add_connection.c",
    "test/cmocka/test_encoder_destroy.c",
    "test/cmocka/test_encoder_set_group.c",
    "test/cmocka/test_encoder_shutdown.c",
    "test/cmocka/test_encoder_stop.c",
    "test/cmocka/test_encoder_weak_refs.c",
    "test/cmocka/test_enum_scenes.c",
    "test/cmocka/test_enum_sources.c",
    "test/cmocka/test_get_main_canvas.c",
    "test/cmocka/test_get_main_texture.c",
    "test/cmocka/test_get_output_source.c",
    "test/cmocka/test_get_video.c",
    "test/cmocka/test_lookup_unnamed_source.c",
    "test/cmocka/test_object_ref.c",
    "test/cmocka/test_output_audio_encoder_setter.c",
    "test/cmocka/test_output_destroy.c",
    "test/cmocka/test_output_remove_encoder.c",
    "test/cmocka/test_output_strong_ref.c",
    "test/cmocka/test_output_video_encoder_setters.c",
    "test/cmocka/test_output_video_getter.c",
    "test/cmocka/test_output_weak_lifetime.c",
    "test/cmocka/test_scene_duplicate.c",
    "test/cmocka/test_sceneitem_release.c",
    "test/cmocka/test_service_state.c",
    "test/cmocka/test_set_output_source.c",
    "test/cmocka/test_source_canvas_getter.c",
    "test/cmocka/test_source_destroy_state.c",
    "test/cmocka/test_source_enum_filters.c",
    "test/cmocka/test_source_get_filter_by_name.c",
    "test/cmocka/test_source_get_filter_by_name_unnamed.c",
    "test/cmocka/test_source_get_weak.c",
    "test/cmocka/test_source_refs.c",
    "test/cmocka/test_source_video_render.c",
    "test/cmocka/test_source_video_render_draws.c",
    "test/cmocka/test_source_weak_refs.c",
    "test/cmocka/test_weak_object_expired.c",
    "test/cmocka/test_weak_object_refs.c",
)


def strip_comments(text: str) -> str:
    """Blank out C comments, keeping each newline so line numbers stay right."""
    text = re.sub(r"/\*.*?\*/", lambda m: "\n" * m.group(0).count("\n"), text, flags=re.S)
    return re.sub(r"//[^\n]*", "", text)


def live_files() -> list[str]:
    """Every file the hybrid's own unity groups include."""
    names: set[str] = set()
    for group in (ROOT / "libobs/build").glob("libobs.core*+.h.c"):
        names.update(INCLUDE.findall(group.read_text(encoding="utf-8")))
    return sorted(names)


class ControlBlockAccess(unittest.TestCase):
    def test_live_c_uses_the_exports(self) -> None:
        files = live_files()
        self.assertGreater(len(files), 100, "the unity groups were not found")
        offending: list[str] = []
        used: set[str] = set()
        for name in files:
            code = strip_comments((ROOT / name).read_text(encoding="utf-8", errors="replace"))
            for line_number, line in enumerate(code.splitlines(), 1):
                if not FIELD.search(line):
                    continue
                used.add(name)
                if name not in ALLOWED:
                    offending.append(f"{name}:{line_number}: {line.strip()}")
        self.assertEqual(
            [],
            offending,
            "obs-core owns the control block; use the obs_*_get_ref(), "
            "obs_*_release() and obs_weak_*() exports (issue #7689)\n" + "\n".join(offending),
        )
        self.assertEqual(ALLOWED, used, "an accessor is gone: drop it from ALLOWED")

    def test_the_unchanged_c_tests_that_use_the_counts_are_listed(self) -> None:
        users = [
            path.relative_to(ROOT).as_posix()
            for path in sorted((ROOT / "test/cmocka").glob("*.c"))
            if TEST_COUNTS.search(strip_comments(path.read_text(encoding="utf-8", errors="replace")))
        ]
        self.assertEqual(
            list(CMOCKA_COUNT_USERS),
            users,
            "a cmocka test uses struct obs_weak_ref's counts directly. That is "
            "allowed, but the counts must then stay in place; list the test here "
            "(issue #7689)",
        )


if __name__ == "__main__":
    unittest.main()
