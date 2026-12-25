#!/usr/bin/env -S uv run --script
"""A source's audio input buffers have one Rust owner (#7708).

    uv run --no-project python -m unittest ci/test_audio_buffers_field_access.py

The queue of each channel (`audio_input_buf`), the time of its first sample
(`audio_ts`), the timing of the next packet and `audio_buf_mutex` stay in
`struct obs_source`, because the unchanged C tests write them on live sources.
The code that uses them is `rust/obs-core/src/ffi/source_audio_buffers.rs`,
which gets their offsets from
`libobs/obs-source-audio-buffers-fields.c.h`. The files listed below are the
other ones that name them:

- REFERENCE: the original C, compiled for `libobs-c-reference` and the Tier 3
  oracle, never in the hybrid build.
- NOT_MOVED: live C that still reaches the fields itself, because its unit has
  not moved to the owner yet. This list may only get shorter.
- OTHER_STRUCTS: C whose own structs have members of the same names.
- CMOCKA_FIELD_USERS: the unchanged C tests that read or write the fields.
  They are why the fields are C-stored.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

NAMES = (
    "audio_input_buf|last_audio_input_buf_size|audio_ts|timing_set|timing_adjust|next_audio_sys_ts_min"
    "|resample_offset|sync_offset|last_sync_offset|last_output_frame_ts|own_clock_timing_adjust"
    "|own_clock_timing_set|own_clock_compensation|own_clock_drift"
)
FIELD = re.compile(rf"(?:->|\.)(?:{NAMES}|audio_buf_mutex)\b")
# What a C test pins: audio_buf_mutex is also named by tests that only lock it.
TEST_FIELD = re.compile(rf"(?:->|\.)(?:{NAMES})\b")

OWNER = "libobs/obs-source-audio-buffers-fields.c.h"

REFERENCE = (
    "libobs/obs-audio-discard.c.h",
    "libobs/obs-audio.c.h",
    "libobs/obs-source-async-decoupled.c.h",
    "libobs/obs-source-async-update.c.h",
    "libobs/obs-source-audio-buffer-getters.c.h",
    "libobs/obs-source-audio-input-path.c.h",
    "libobs/obs-source-audio-output.c.h",
    "libobs/obs-source-audio-render-steps.c.h",
    "libobs/obs-source-audio-settings.c.h",
    "libobs/obs-source-audio-volume-apply.c.h",
    "libobs/obs-source-destroy-defer.c.h",
    "libobs/obs-source-duplicate-entry.c.h",
    "libobs/obs-source-init.c.h",
    "libobs/obs-source-output-video-internal.c.h",
    "libobs/obs-source-show-preloaded-video.c.h",
)

NOT_MOVED = (
    "libobs/audio-monitoring/monitoring-mix.c.h",  # sync_offset
    "libobs/obs-audio-seam.c.h",  # the audio tick: the buffers, audio_ts and the lock
    "libobs/obs-source-async-decoupled-fields.c.h",  # timing_set and the lock
    "libobs/obs-source-async-update-fields.c.h",  # timing_set, timing_adjust and the lock
    "libobs/obs-source-audio-input-path-seam.c.h",  # own_clock_compensation, atomic, with no lock
    "libobs/obs-source-audio-render-steps-fields.c.h",  # the buffers, audio_ts and the lock
    "libobs/obs-source-audio-settings-seam.c.h",  # sync_offset and the lock
    "libobs/obs-source-audio-volume-apply-fields.c.h",  # audio_ts
    "libobs/obs-source-destroy-defer-fields.c.h",  # frees the buffers and destroys the mutex
    "libobs/obs-source-duplicate-entry-fields.c.h",  # sync_offset
    "libobs/obs-source-init-fields.c.h",  # sync_offset, and initializes the mutex
    "libobs/obs-source-output-video-internal-fields.c.h",  # last_output_frame_ts and the lock
    "libobs/obs-source-show-preloaded-video-fields.c.h",  # the lock
)

OTHER_STRUCTS = ("libobs/obs-source-audio-timing.c.h",)

CMOCKA_FIELD_USERS = (
    "test/cmocka/test_audio_buffering_subsample.c",
    "test/cmocka/test_audio_clock_drift.c",
    "test/cmocka/test_audio_seam.c",
    "test/cmocka/test_scene_audio_render.c",
    "test/cmocka/test_source_async_decoupled.c",
    "test/cmocka/test_source_async_flag_pair.c",
    "test/cmocka/test_source_async_update_video.c",
    "test/cmocka/test_source_audio_buffer_getters.c",
    "test/cmocka/test_source_audio_input.c",
    "test/cmocka/test_source_audio_output.c",
    "test/cmocka/test_source_audio_place_steps.c",
    "test/cmocka/test_source_audio_render_entry.c",
    "test/cmocka/test_source_audio_render_steps.c",
    "test/cmocka/test_source_audio_timing_steps.c",
    "test/cmocka/test_source_duplicate.c",
    "test/cmocka/test_source_frame_wrappers.c",
    "test/cmocka/test_source_output_video_internal.c",
    "test/cmocka/test_source_preload_video_internal.c",
    "test/cmocka/test_source_show_preloaded_video.c",
    "test/cmocka/test_source_transition_audio.c",
    "test/cmocka/test_source_volume_apply_steps.c",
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


class AudioBuffersFieldAccess(unittest.TestCase):
    maxDiff = None

    def test_only_the_owner_and_the_listed_c_name_the_fields(self) -> None:
        roots = ("libobs", "plugins", "frontend", "shared")
        sources = [p for d in roots for p in (ROOT / d).rglob("*.[ch]*") if p.is_file()]
        self.assertEqual(
            sorted((OWNER, *REFERENCE, *NOT_MOVED, *OTHER_STRUCTS)),
            users(sources, FIELD),
            "a source's audio input buffers are Rust-owned: go through "
            "rust/obs-core/src/ffi/source_audio_buffers.rs, and take a file off "
            "the lists when it no longer names the fields (issue #7708)",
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
            "a cmocka test reads or writes the audio buffer fields: list it here (issue #7708)",
        )


if __name__ == "__main__":
    unittest.main()
