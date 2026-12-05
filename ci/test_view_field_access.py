#!/usr/bin/env -S uv run --script
"""The hybrid libobs never reads struct obs_view's legacy fields (#6149).

    uv run --no-project python -m unittest ci/test_view_field_access.py

`obs_view`'s channels and type moved to the Rust-owned ViewState behind the
appended `state` slot. Only the reference C may read the legacy fields, and
only the shared mutex file may touch `channels_mutex`:

- `libobs/obs-view-state.c.h` is the reference-only field accessors.
- `libobs/obs-audio.c.h` is the reference-only audio tick (the hybrid runs
  `obs-audio-seam.c.h` on the Rust port).
- `libobs/obs-view.c.h` is shared but keeps only the mutex (`channels_mutex`)
  and the state slot; it must not read `channels` or `type` again.

Any other `libobs/*.c.h` that reads `view->channels`, `view->channels_mutex` or
`view->type` has to move behind the accessors instead.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

FIELD = re.compile(r"\bview->(?:channels|channels_mutex|type)\b")
MUTEX = re.compile(r"\bview->channels_mutex\b")

# file: the only accesses it may make.
ALLOWED = {
    "libobs/obs-audio.c.h": FIELD,
    "libobs/obs-view-state.c.h": FIELD,
    "libobs/obs-view.c.h": MUTEX,
}


def strip_comments(text: str) -> str:
    """Blank out C comments, keeping each newline so line numbers stay right."""
    text = re.sub(r"/\*.*?\*/", lambda m: "\n" * m.group(0).count("\n"), text, flags=re.S)
    return re.sub(r"//[^\n]*", "", text)


class ViewFieldAccess(unittest.TestCase):
    def test_only_the_reference_state_and_shared_mutex_touch_the_fields(self) -> None:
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
            "obs_view_channel() and their setters (see libobs/obs-view-state.c.h "
            "for the reference-only C and issue #6149)\n" + "\n".join(offending),
        )


if __name__ == "__main__":
    unittest.main()
