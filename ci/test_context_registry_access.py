#!/usr/bin/env -S uv run --script
"""obs-core owns the registries of outputs, encoders, services, sources and canvases (#7702).

    uv run --no-project python -m unittest ci/test_context_registry_access.py

`obs_core::ffi::context_registry` keeps them. `context.next` and `prev_next` are
a mirror that unchanged C tests read, and the list heads in `struct
obs_core_data` stay NULL in the hybrid. Live C that read one of them would
silently see no objects, so it must call `obs_context_registry_first()` and
`obs_context_registry_next()`. It may still pass the address of a head to
`obs_context_data_insert()`: it is what the newest `prev_next` points to.

The hash tables `obs->data.sources` and `public_sources` stay NULL too, and
`source->context.hh_uuid` is not used. Live C walks the sources with
`obs_source_registry_walk()`. It may pass the address of a table, which names
the registry. The same goes for `canvases` and `named_canvases`, which live C
walks with `obs_canvas_list_walk()`.

A canvas's `sources` stays NULL as well: its list is `canvas->sources_registry`,
which live C only passes on by address to `obs_canvas_registry_*()` or the Rust.

"Live C" is what the `libobs/build/libobs.core*+.h.c` groups compile.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

INCLUDE = re.compile(r'^#include "(libobs/[^"]+\.c\.h)"', re.M)
HEAD = re.compile(r"(?<!&obs->data\.)\bfirst_(?:output|encoder|service)\b")
SOURCES = re.compile(r"(?<!&obs->)\bdata(?:\.|->)(?:(?:public_)?sources|(?:named_)?canvases)\b(?!\s*=\s*NULL;)")
CANVAS = re.compile(r"\bcanvas->sources\b|(?<!&canvas->)(?<!&obs->data\.main_canvas->)\bsources_registry\b")
LINK = re.compile(r"\bcontext(?:\.|->)(?:next|prev_next)\b|\b(?:source|canvas)->context\.hh_uuid\b|\bcanvas->context\.hh\b")
CANVAS_STATE = re.compile(r"&(?:canvas|obs->data\.main_canvas)->sources_registry\b")
STATE = re.compile(r"\b(?:outputs|encoders|services|(?:public_)?sources|(?:named_)?canvases)_registry\b")

ADAPTER = "libobs/obs-context-registry-fields.c.h"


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
        if any(check.search(line) for check in (HEAD, SOURCES, CANVAS, LINK))
        or STATE.search(CANVAS_STATE.sub("", line))
    ]


class ContextRegistryAccess(unittest.TestCase):
    def test_live_c_uses_the_exports(self) -> None:
        files = live_files()
        self.assertGreater(len(files), 100, "the unity groups were not found")
        self.assertIn(ADAPTER, files)
        offending = [
            f"{name}:{number}"
            for name in files
            if name != ADAPTER
            for number in uses((ROOT / name).read_text(encoding="utf-8", errors="replace"))
        ]
        self.assertEqual(
            [],
            offending,
            "obs-core owns the lists of outputs, encoders, services, sources and canvases; "
            "use obs_context_registry_first() and _next(), obs_source_registry_walk() or "
            "obs_canvas_list_walk() (issue #7702)",
        )

    def test_the_check_sees_a_read(self) -> None:
        self.assertEqual([1], uses("output = data->first_output;"))
        self.assertEqual([1], uses("x = output->context.next;"))
        self.assertEqual([2], uses("/* first_output\n*/ y = obs->data.first_service;"))
        self.assertEqual([1], uses("source = obs->data.sources;"))
        self.assertEqual([1], uses("HASH_ITER (hh, data->public_sources, a, b) {"))
        self.assertEqual([1], uses("source = source->context.hh_uuid.next;"))
        self.assertEqual([1], uses("data->public_sources_registry = NULL;"))
        self.assertEqual([1], uses("for (s = canvas->sources; s; s = next(s))"))
        self.assertEqual([1], uses("first = canvas->sources_registry;"))
        self.assertEqual([], uses("return &canvas->sources_registry;"))
        self.assertEqual([], uses("pthread_mutex_lock(&canvas->sources_mutex);"))
        self.assertEqual([1], uses("HASH_ITER (hh_uuid, obs->data.canvases, a, b) {"))
        self.assertEqual([1], uses("first = data->named_canvases;"))
        self.assertEqual([1], uses("next = canvas->context.hh.next;"))
        self.assertEqual([1], uses("data->named_canvases_registry = NULL;"))
        self.assertEqual([], uses("data->sources = NULL;"))
        self.assertEqual([], uses("data->named_canvases = NULL;"))
        self.assertEqual([], uses("insert(c, &obs->data.canvases_mutex, &obs->data.canvases);"))
        self.assertEqual([], uses("remove_uuid(c, &obs->data.sources_mutex, &obs->data.sources);"))
        self.assertEqual([], uses("obs_context_data_insert(c, m, &obs->data.first_encoder);"))


if __name__ == "__main__":
    unittest.main()
