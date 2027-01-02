#!/usr/bin/env -S uv run --script
"""libobs reads and writes a filter's parent and target atomically (#7703).

    uv run --no-project python -m unittest ci/test_filter_link_access.py

A filter is removed or moved on one thread (the filters dialog, a script,
obs-websocket) while the graphics thread or a plugin follows `filter_parent` and
`filter_target`. So libobs reads the two with `obs_filter_link_load()` and writes
them with `obs_filter_link_store()`; it may pass their address on.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PLAIN = re.compile(r"(?<![&\w>.])(\w+)(?:->|\.)filter_(?:parent|target)\b")


def strip_comments(text: str) -> str:
    """Blank out C comments, keeping each newline so line numbers stay right."""
    text = re.sub(r"/\*.*?\*/", lambda m: "\n" * m.group(0).count("\n"), text, flags=re.S)
    return re.sub(r"//[^\n]*", "", text)


def uses(code: str) -> list[int]:
    return [
        number for number, line in enumerate(strip_comments(code).splitlines(), 1) if PLAIN.search(line)
    ]


class FilterLinkAccess(unittest.TestCase):
    def test_libobs_uses_the_atomic_links(self) -> None:
        files = sorted((ROOT / "libobs").glob("*.h"))
        self.assertGreater(len(files), 100, "the libobs sources were not found")
        offending = [
            f"{path.relative_to(ROOT).as_posix()}:{number}"
            for path in files
            for number in uses(path.read_text(encoding="utf-8", errors="replace"))
        ]
        self.assertEqual(
            [],
            offending,
            "another thread may change the link: use obs_filter_link_load() or obs_filter_link_store() (issue #7703)",
        )

    def test_the_check_sees_a_plain_access(self) -> None:
        self.assertEqual([1], uses("return source->filter_target;"))
        self.assertEqual([2], uses("/* a\n*/ if (source->filter_parent)"))
        self.assertEqual([1], uses("filter->filter_parent = NULL;"))
        self.assertEqual([1], uses("x = !filter->filter_parent;"))
        self.assertEqual([], uses("return obs_filter_link_load(&source->filter_target);"))
        self.assertEqual([], uses("obs_filter_link_store(&filter->filter_parent, source);"))
        self.assertEqual([], uses("/* source->filter_target != NULL */"))


if __name__ == "__main__":
    unittest.main()
