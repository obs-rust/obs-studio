#!/usr/bin/env -S uv run --script
"""The core's list of audio sources has one Rust owner (#7708).

    uv run --no-project python -m unittest ci/test_audio_source_list_access.py

The head (`obs->data.first_audio_source`), the links in each source
(`next_audio_source`, `prev_next_audio_source`) and `audio_sources_mutex` stay
in the C structs, because the unchanged C tests read them there. The code that
changes the list is `rust/obs-core/src/ffi/source_audio_list.rs`, which
reaches it through `libobs/obs-source-audio-list-fields.c.h`. The files listed
below are the other ones that name it:

- REFERENCE: the original C, compiled for `libobs-c-reference` and the Tier 3
  oracle, never in the hybrid build.
- NOT_MOVED: live C that still reaches the list itself, because its unit has not
  moved to the owner yet. This list may only get shorter.
- LIFECYCLE: C that creates or destroys the mutex with the core.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

FIELD = re.compile(
    r"(?:->|\.)(?:first_audio_source|next_audio_source|prev_next_audio_source|audio_sources_mutex)\b"
    r"|\bstruct obs_source, (?:prev_)?next_audio_source\b"
)

OWNER = "libobs/obs-source-audio-list-fields.c.h"

REFERENCE = (
    "libobs/obs-audio.c.h",
    "libobs/obs-core-data-init.c.h",
    "libobs/obs-source-destroy.c.h",
    "libobs/obs-source-init-finalize.c.h",
)

NOT_MOVED = ("libobs/obs-audio-seam.c.h",)  # the walks of the audio tick

LIFECYCLE = (
    "libobs/obs-core-data-init-fields.c.h",
    "libobs/obs.c.h",
)


def strip_comments(text: str) -> str:
    """Blank out C comments, keeping each newline so line numbers stay right."""
    text = re.sub(r"/\*.*?\*/", lambda m: "\n" * m.group(0).count("\n"), text, flags=re.S)
    return re.sub(r"//[^\n]*", "", text)


class AudioSourceListAccess(unittest.TestCase):
    maxDiff = None

    def test_only_the_owner_and_the_listed_c_name_the_list(self) -> None:
        roots = ("libobs", "plugins", "frontend", "shared")
        users = sorted(
            path.relative_to(ROOT).as_posix()
            for root in roots
            for path in (ROOT / root).rglob("*.[ch]*")
            if path.is_file()
            and FIELD.search(strip_comments(path.read_text(encoding="utf-8", errors="replace")))
        )
        self.assertEqual(
            sorted((OWNER, *REFERENCE, *NOT_MOVED, *LIFECYCLE)),
            users,
            "the audio source list is Rust-owned: go through "
            "rust/obs-core/src/ffi/source_audio_list.rs (issue #7708)",
        )

    def test_the_reference_files_are_not_in_the_hybrid_build(self) -> None:
        groups = ROOT / "libobs/build"
        for name in REFERENCE:
            include = f'#include "{name}"'
            compiled = [p.name for p in groups.glob("*.h.c") if include in p.read_text(encoding="utf-8")]
            self.assertTrue(compiled, name)
            self.assertTrue(all(".ported-" in group for group in compiled), f"{name}: {compiled}")


if __name__ == "__main__":
    unittest.main()
