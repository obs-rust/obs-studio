#!/usr/bin/env -S uv run --script
"""struct obs_view's fields are Rust-owned, with one C compatibility mirror (#6149).

    uv run --no-project python -m unittest ci/test_view_field_access.py

`obs_view`'s channels and type moved to the Rust-owned ViewState behind the
appended `state` slot. The hybrid's accessors (`rust/obs-core/src/ffi/view.rs`)
write both stores and read the legacy fields only when the state is NULL, for
a view no `obs_view_init` built (a stack or foreign view from a test, or a
view after `obs_view_free`). That mirror is why the fields stay in the struct:

- `libobs/obs-view-state.c.h` is the reference-only field accessors.
- `libobs/obs-view-mirror.c.h` is the shared mirror's one-field helpers; it is
  the only shared file that may touch the fields, and the hybrid reaches it
  only through the accessors above.
- `libobs/obs-audio.c.h` is the reference-only audio tick (the hybrid runs
  `obs-audio-seam.c.h` on the Rust port).
- `libobs/obs-audio-seam.c.h` is the seam the Rust audio callback and the
  unchanged `test_audio_seam` both compile. The test compiles it into its own
  object and links the shared libobs, so the seam cannot call the hidden view
  accessors: it reads the legacy fields the hybrid mirrors, which is exactly
  the compatibility contract the mirror exists for.
- `libobs/obs-view.c.h` is shared but keeps only the mutex
  (`channels_mutex`) and the state slot; it must not read `channels` or
  `type` again.

Any other `libobs/*.c.h` that reads `view->channels`, `view->channels_mutex` or
`view->type` has to move behind the accessors instead. The second check keeps
the mirror's callers honest: the unchanged `test/cmocka/` tests that touch the
fields are listed there, so a test that starts using them shows up in the
failure instead of silently depending on the mirror near the ownership
boundary.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

FIELD = re.compile(r"\bview->(?:channels|channels_mutex|type)\b")
MUTEX = re.compile(r"\bview->channels_mutex\b")
TEST_FIELD = re.compile(r"\bview(?:->|\.)(?:channels|channels_mutex|type)\b")

# file: the only accesses it may make.
ALLOWED = {
    "libobs/obs-audio.c.h": FIELD,
    "libobs/obs-audio-seam.c.h": FIELD,
    "libobs/obs-view-mirror.c.h": FIELD,
    "libobs/obs-view-state.c.h": FIELD,
    "libobs/obs-view.c.h": MUTEX,
}

# The unchanged Tier 2 tests that read or write the fields directly: a stack
# canvas's `view.type` / `view.channels[i]`, a bzalloc'd `view->channels[i]`, or
# the main canvas's mirrored table. The ones that build a view without a state
# are the mirror's compatibility proof; the policy forbids editing them, so they
# are expected here. A new file in the list means a new direct dependency on the
# fields: keep it only if the test really must look at them, and say why in its
# comment.
CMOCKA_FIELD_USERS = (
    "test/cmocka/test_audio_seam.c",
    "test/cmocka/test_canvas_channel_getter.c",
    "test/cmocka/test_canvas_clear_mix.c",
    "test/cmocka/test_canvas_render.c",
    "test/cmocka/test_get_output_source.c",
    "test/cmocka/test_set_output_source.c",
)


def strip_comments(text: str) -> str:
    """Blank out C comments, keeping each newline so line numbers stay right."""
    text = re.sub(r"/\*.*?\*/", lambda m: "\n" * m.group(0).count("\n"), text, flags=re.S)
    return re.sub(r"//[^\n]*", "", text)


class ViewFieldAccess(unittest.TestCase):
    def test_only_the_reference_state_the_mirror_and_the_shared_mutex_touch_the_fields(self) -> None:
        offending: list[str] = []
        for path in sorted((ROOT / "libobs").glob("*.c.h")):
            name = path.relative_to(ROOT).as_posix()
            allowed = ALLOWED.get(name)
            code = strip_comments(path.read_text(encoding="utf-8", errors="replace"))
            for line_number, line in enumerate(code.splitlines(), 1):
                if not FIELD.search(line):
                    continue
                if allowed is not None and allowed.search(line):
                    continue
                offending.append(f"{name}:{line_number}: {line.strip()}")

        self.assertEqual(
            [],
            offending,
            "view fields are Rust-owned; use obs_view_get_type(), "
            "obs_view_channel() and their setters (see libobs/obs-view-mirror.c.h "
            "for the compatibility mirror and issue #6149)\n" + "\n".join(offending),
        )

    def test_the_unchanged_c_tests_that_touch_the_fields_are_listed(self) -> None:
        users = [
            path.relative_to(ROOT).as_posix()
            for path in sorted((ROOT / "test/cmocka").glob("*.c"))
            if TEST_FIELD.search(strip_comments(path.read_text(encoding="utf-8", errors="replace")))
        ]

        self.assertEqual(
            list(CMOCKA_FIELD_USERS),
            users,
            "a cmocka test reads struct obs_view's fields directly. The listed "
            "tests build a view without a state and are the mirror's compatibility "
            "proof; a new one must be added here with its reason (issue #6149)",
        )


if __name__ == "__main__":
    unittest.main()
