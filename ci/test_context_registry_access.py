#!/usr/bin/env -S uv run --script
"""obs-core owns the registries of outputs, encoders and services (#7702).

    uv run --no-project python -m unittest ci/test_context_registry_access.py

`obs_core::ffi::context_registry` keeps them. `context.next` and `prev_next` are
a mirror that unchanged C tests read, and the list heads in `struct
obs_core_data` stay NULL in the hybrid. Live C that read one of them would
silently see no objects, so it must call `obs_context_registry_first()` and
`obs_context_registry_next()`. It may still pass the address of a head to
`obs_context_data_insert()`: it is what the newest `prev_next` points to.

"Live C" is what the `libobs/build/libobs.core*+.h.c` groups compile.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

INCLUDE = re.compile(r'^#include "(libobs/[^"]+\.c\.h)"', re.M)
HEAD = re.compile(r"(?<!&obs->data\.)\bfirst_(?:output|encoder|service)\b")
LINK = re.compile(r"\bcontext(?:\.|->)(?:next|prev_next)\b")
STATE = re.compile(r"\b(?:outputs|encoders|services)_registry\b")

ADAPTER = "libobs/obs-context-registry-fields.c.h"
# Walks a source or canvas table that has no hash; those types are still in C.
SOURCE_LOOKUP = "libobs/obs-context-lookup-fields.c.h"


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


def uses(code: str) -> list[int]:
    return [
        number
        for number, line in enumerate(strip_comments(code).splitlines(), 1)
        if HEAD.search(line) or LINK.search(line) or STATE.search(line)
    ]


class ContextRegistryAccess(unittest.TestCase):
    def test_live_c_uses_the_exports(self) -> None:
        files = live_files()
        self.assertGreater(len(files), 100, "the unity groups were not found")
        self.assertIn(ADAPTER, files)
        offending = [
            f"{name}:{number}"
            for name in files
            if name not in (ADAPTER, SOURCE_LOOKUP)
            for number in uses((ROOT / name).read_text(encoding="utf-8", errors="replace"))
        ]
        self.assertEqual(
            [],
            offending,
            "obs-core owns the lists of outputs, encoders and services; use "
            "obs_context_registry_first() and _next() (issue #7702)",
        )

    def test_the_check_sees_a_read(self) -> None:
        self.assertEqual([1], uses("output = data->first_output;"))
        self.assertEqual([1], uses("x = output->context.next;"))
        self.assertEqual([2], uses("/* first_output\n*/ y = obs->data.first_service;"))
        self.assertEqual([], uses("obs_context_data_insert(c, m, &obs->data.first_encoder);"))


if __name__ == "__main__":
    unittest.main()
