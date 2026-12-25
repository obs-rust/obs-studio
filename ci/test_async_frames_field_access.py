#!/usr/bin/env -S uv run --script
"""A source's async frames have one Rust owner (#7690).

    uv run --no-project python -m unittest ci/test_async_frames_field_access.py

The queue (`async_frames`), the cache (`async_cache`) and its key, the current
and previous slots and `async_mutex` stay in `struct obs_source`, because the
unchanged C tests write them on live sources. The code that uses them is
`rust/obs-source/src/ffi/async_frames.rs`, which gets their addresses from
`libobs/obs-source-async-frames-fields.c.h`. The files listed below are the
other ones that name them:

- REFERENCE: the original C, compiled for `libobs-c-reference` and the Tier 3
  oracle, never in the hybrid build.
- NOT_MOVED: live C that still reaches the fields itself, because its unit has
  not moved to the owner yet. This list may only get shorter.
- CMOCKA_FIELD_USERS: the unchanged C tests that read or write the queue, the
  cache or the slots. They are why the fields are C-stored.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

FIELD = re.compile(
    r"(?:->|\.)(?:async_frames|async_cache|cur_async_frame|prev_async_frame|async_mutex"
    r"|async_cache_(?:width|height|format|full_range|trc))\b"
)
# What a C test pins: async_mutex is also named by tests that only lock it.
TEST_FIELD = re.compile(r"(?:->|\.)(?:async_frames|async_cache|cur_async_frame|prev_async_frame)\b")

OWNER = "libobs/obs-source-async-frames-fields.c.h"

REFERENCE = (
    "libobs/obs-source-async-cache.c.h",
    "libobs/obs-source-async-tick.c.h",
    "libobs/obs-source-async-update.c.h",
    "libobs/obs-source-deinterlace.c.h",
    "libobs/obs-source-destroy-defer.c.h",
    "libobs/obs-source-get-release-frame.c.h",
    "libobs/obs-source-init.c.h",
    "libobs/obs-source-output-video-internal.c.h",
    "libobs/obs-source-preload-video-internal.c.h",
    "libobs/obs-source-set-video-frame-internal.c.h",
    "libobs/obs-source-show-preloaded-video.c.h",
)

NOT_MOVED = (
    "libobs/obs-source-deinterlace-seam.c.h",  # the queue, the slots and the lock
    "libobs/obs-source-destroy-defer-fields.c.h",  # destroys the mutex
    "libobs/obs-source-init-fields.c.h",  # initializes the mutex
    "libobs/obs-source-preload-video-internal-fields.c.h",  # the lock
    "libobs/obs-source-show-preloaded-video-fields.c.h",  # the lock
)

CMOCKA_FIELD_USERS = (
    "test/cmocka/test_async_overflow_clock.c",
    "test/cmocka/test_deinterlace_select_steps.c",
    "test/cmocka/test_source_async_cache.c",
    "test/cmocka/test_source_async_texture_size.c",
    "test/cmocka/test_source_async_tick_entry.c",
    "test/cmocka/test_source_async_tick_lock_order.c",
    "test/cmocka/test_source_async_update_video.c",
    "test/cmocka/test_source_deinterlace.c",
    "test/cmocka/test_source_deinterlace_seam.c",
    "test/cmocka/test_source_frame_wrappers.c",
    "test/cmocka/test_source_get_release_frame.c",
    "test/cmocka/test_source_output_video_internal.c",
    "test/cmocka/test_source_preload_video_internal.c",
    "test/cmocka/test_source_preloaded_render_size.c",
    "test/cmocka/test_source_set_video_frame_internal.c",
)


def strip_comments(text: str) -> str:
    """Blank out C comments, keeping each newline so line numbers stay right."""
    text = re.sub(r"/\*.*?\*/", lambda m: "\n" * m.group(0).count("\n"), text, flags=re.S)
    return re.sub(r"//[^\n]*", "", text)


def users(paths: list[Path], field: re.Pattern[str]) -> list[str]:
    """The files among `paths` whose code names `field`, sorted."""
    return sorted(
        path.relative_to(ROOT).as_posix()
        for path in paths
        if field.search(strip_comments(path.read_text(encoding="utf-8", errors="replace")))
    )


class AsyncFramesFieldAccess(unittest.TestCase):
    maxDiff = None

    def test_only_the_owner_and_the_listed_c_name_the_fields(self) -> None:
        sources = [p for d in ("libobs", "plugins", "frontend") for p in (ROOT / d).rglob("*.[ch]*") if p.is_file()]
        self.assertEqual(
            sorted((OWNER, *REFERENCE, *NOT_MOVED)),
            users(sources, FIELD),
            "a source's async frames are Rust-owned: go through "
            "rust/obs-source/src/ffi/async_frames.rs, and take a file off the "
            "lists when it no longer names the fields (issue #7690)",
        )

    def test_the_reference_files_are_not_in_the_hybrid_build(self) -> None:
        groups = ROOT / "libobs/build"
        for name in REFERENCE:
            include = f'#include "{name}"'
            compiled = [p.name for p in groups.glob("*.h.c") if include in p.read_text(encoding="utf-8")]
            self.assertTrue(compiled, name)
            self.assertTrue(all(".ported-" in group for group in compiled), f"{name}: {compiled}")

    def test_the_unchanged_c_tests_that_pin_the_fields_are_listed(self) -> None:
        self.assertEqual(
            sorted(CMOCKA_FIELD_USERS),
            users(sorted((ROOT / "test/cmocka").glob("*.c")), TEST_FIELD),
            "a cmocka test reads or writes the async frame fields: list it here (issue #7690)",
        )


if __name__ == "__main__":
    unittest.main()
