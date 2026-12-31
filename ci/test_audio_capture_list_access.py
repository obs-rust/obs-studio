#!/usr/bin/env -S uv run --script
"""A source's list of audio capture callbacks has one Rust owner (#7708).

    uv run --no-project python -m unittest ci/test_audio_capture_list_access.py

The list (`audio_cb_list`) and `audio_cb_mutex` stay in `struct obs_source`,
because the unchanged C tests read them there. The code that changes and walks
the list is in `rust/obs-source/src/ffi/`: `source_audio_capture_callbacks.rs`
and `source_signal_audio_data.rs`. A walk has to follow every entry that leaves
the list under it, so nothing else may erase one. They reach the list through
`libobs/obs-source-audio-capture-callback-fields.c.h`. The files listed below
are the other ones that name it:

- REFERENCE: the original C, compiled for `libobs-c-reference` and the Tier 3
  oracle, never in the hybrid build.
- LIFECYCLE: C that creates the mutex with the source, and frees the list when
  the source is destroyed, when no walk can run.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

FIELD = re.compile(r"(?:->|\.)audio_cb_(?:list|mutex)\b")

OWNER = "libobs/obs-source-audio-capture-callback-fields.c.h"

REFERENCE = (
    "libobs/obs-source-audio-capture-callbacks.c.h",
    "libobs/obs-source-destroy-defer.c.h",
    "libobs/obs-source-destroy.c.h",
    "libobs/obs-source-init.c.h",
    "libobs/obs-source-signal-audio-data.c.h",
)

LIFECYCLE = (
    "libobs/obs-source-destroy-defer-fields.c.h",
    "libobs/obs-source-destroy-fields.c.h",
    "libobs/obs-source-init-fields.c.h",
)

# The Rust that may call the owner's C adapters.
ADAPTER = re.compile(r"\bobs_source_audio_capture_callback_(?:fields|lock|unlock)\b")
RUST_OWNERS = (
    "rust/obs-source/src/ffi/source_audio_capture_callbacks.rs",
    "rust/obs-source/src/ffi/source_signal_audio_data.rs",
)


def strip_comments(text: str) -> str:
    """Blank out C comments, keeping each newline so line numbers stay right."""
    text = re.sub(r"/\*.*?\*/", lambda m: "\n" * m.group(0).count("\n"), text, flags=re.S)
    return re.sub(r"//[^\n]*", "", text)


def users(paths: list[Path], pattern: re.Pattern[str]) -> list[str]:
    """The files among `paths` whose code matches `pattern`, sorted."""
    return sorted(
        path.relative_to(ROOT).as_posix()
        for path in paths
        if pattern.search(strip_comments(path.read_text(encoding="utf-8", errors="replace")))
    )


class AudioCaptureListAccess(unittest.TestCase):
    maxDiff = None

    def test_only_the_owner_and_the_listed_c_name_the_list(self) -> None:
        roots = ("libobs", "plugins", "frontend", "shared")
        sources = [p for d in roots for p in (ROOT / d).rglob("*.[ch]*") if p.is_file()]
        self.assertEqual(
            sorted((OWNER, *REFERENCE, *LIFECYCLE)),
            users(sources, FIELD),
            "a source's list of audio capture callbacks is Rust-owned: go through "
            "rust/obs-source/src/ffi/source_audio_capture_callbacks.rs (issue #7708)",
        )

    def test_only_the_owner_calls_the_adapters(self) -> None:
        sources = [p for p in (ROOT / "rust").glob("*/src/**/*.rs") if "obs-c-oracle" not in p.parts]
        self.assertEqual(sorted(RUST_OWNERS), users(sources, ADAPTER))

    def test_the_reference_files_are_not_in_the_hybrid_build(self) -> None:
        groups = ROOT / "libobs/build"
        for name in REFERENCE:
            include = f'#include "{name}"'
            compiled = [p.name for p in groups.glob("*.h.c") if include in p.read_text(encoding="utf-8")]
            self.assertTrue(compiled, name)
            self.assertTrue(all(".ported-" in group for group in compiled), f"{name}: {compiled}")


if __name__ == "__main__":
    unittest.main()
