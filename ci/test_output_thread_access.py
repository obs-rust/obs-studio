#!/usr/bin/env -S uv run --script
"""An output's stop guard and reconnect threads have one owner, in Rust (#7705).

    uv run --no-project python -m unittest ci/test_output_thread_access.py

`rust/obs-output/src/output_threads.rs` owns `struct obs_output`'s reconnect
threads and stop guard, behind the appended `state` slot. Four fields stay in
the struct:

- `stop_state` is the guard of an output without a state (one that a test
  built). An output that libobs created never uses it.
- `reconnect_thread`, `reconnect_thread_active` and
  `reconnect_threads_running` are copies for unchanged C tests. The Rust owner
  writes them and never reads them: a decision made on such a copy is how
  #6503, #7015 and #7653 happened. They go when Rust tests replace the C cases
  below (testing policy, "Retiring C tests of private code").

So only `libobs/obs-output-threads-fields.c.h`, which hands their addresses to
that owner, may name them in the hybrid build. The other files listed here are
the C reference's originals. The tests that name them are listed too: a new
one is a new reason to keep a copy, so say why in its comment.

`reconnecting`, `reconnect_stop_event` and `stopping_event` are not here: C
tests write them on live outputs, so the C field is their only store.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

FIELD = re.compile(
    r"\b(?:output|out|o)(?:->|\.)"
    r"(?:reconnect_thread|reconnect_thread_active|reconnect_threads_running|stop_state)\b"
)

ALLOWED = (
    "libobs/obs-output-actual-stop.c.h",
    "libobs/obs-output-destroy.c.h",
    "libobs/obs-output-reconnect-attempt.c.h",
    "libobs/obs-output-reconnect-thread-reference.c.h",
    "libobs/obs-output-reconnect-thread.c.h",
    "libobs/obs-output-threads-fields.c.h",
)
# Of those, the one the hybrid compiles.
HYBRID = "libobs/obs-output-threads-fields.c.h"

# With the real struct: test_output_stop_steps.c has a model of its own.
CMOCKA_FIELD_USERS = (
    "test/cmocka/test_output_reconnect_route.c",
    "test/cmocka/test_output_reconnect_thread_end.c",
    "test/cmocka/test_output_signal_stop.c",
)


def strip_comments(text: str) -> str:
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    return re.sub(r"//[^\n]*", "", text)


def users(folder: str, pattern: str, includes: str = "") -> list[str]:
    """The files of `folder` that name a field, and `includes` in any place."""
    texts = {path: path.read_text(encoding="utf-8", errors="replace") for path in (ROOT / folder).glob(pattern)}
    return sorted(
        path.relative_to(ROOT).as_posix()
        for path, text in texts.items()
        if includes in text and FIELD.search(strip_comments(text))
    )


class OutputThreadAccess(unittest.TestCase):
    def test_only_the_owner_s_accessor_and_the_c_reference_name_the_fields(self) -> None:
        self.assertEqual(
            list(ALLOWED),
            users("libobs", "*.h"),
            "the stop guard and the reconnect threads are owned by "
            "rust/obs-output/src/output_threads.rs; ask it instead (issue #7705)",
        )

    def test_the_originals_are_compiled_only_into_the_c_reference(self) -> None:
        for group in sorted((ROOT / "libobs/build").glob("*.c")):
            if ".ported-" in group.name:
                continue
            text = group.read_text(encoding="utf-8")
            for name in ALLOWED:
                if name != HYBRID:
                    self.assertNotIn(f'"{name}"', text, group.name)

    def test_the_c_tests_that_name_the_fields_are_listed(self) -> None:
        self.assertEqual(
            list(CMOCKA_FIELD_USERS),
            users("test/cmocka", "*.c", includes="obs-internal.h"),
            "a cmocka test reads the copies of the output's thread fields; add it "
            "here with its reason (issue #7705)",
        )


if __name__ == "__main__":
    unittest.main()
