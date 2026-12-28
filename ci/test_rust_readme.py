#!/usr/bin/env -S uv run --script
"""Keep port records in rust/README.d/, one file per port, not in rust/README.md.

    uv run python -m unittest ci/test_rust_readme.py

A port used to append a row to one table in rust/README.md, so every pair of
open ports conflicted there. Each port now has its own small file in
rust/README.d/ (#7825); rust/README.md links to the folder and holds no port
rows. The full table is built on demand with `ci/rust_readme_ports.py --table`
and is never committed.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
README = ROOT / "rust" / "README.md"
RECORDS = ROOT / "rust" / "README.d"
TABLE_HEADER = "| C source | Rust | Notes |"
TABLE_RULE = "|---|---|---|"
PUBLISHED_BINARIES = (
    "Published binaries go on the app's `obs-studio-rust-v*` releases; the\n"
    "`obs-stream-rust-v0.1.0` tag is retired."
)
# The document title that an earlier bad merge glued to the end of one row.
GLUED_TITLE = "# Rust ports of OBS Studio internals"
C_SOURCE = re.compile(
    r"^[A-Za-z0-9_.+-]+(?:/[A-Za-z0-9_.*+-]+)+\.(?:c\.h|cc|cpp|cxx|hpp|hh|h|c|m|mm)$"
)


def port_row(line: str) -> str | None:
    """The port row on a line: a table row whose first cell is a backticked C source path."""
    if line.endswith(" |" + GLUED_TITLE):
        line = line[: -len(GLUED_TITLE)]
    if not (line.startswith("| `") and line.endswith(" |")):
        return None
    first = line[2:-2].split(" | ", 1)[0]
    match = re.match(r"`([^`]+)`", first)
    return line if match and C_SOURCE.match(match.group(1)) else None


def scan_port_rows(text: str) -> list[tuple[int, str]]:
    """(line number, row) for every port row outside a fenced code block."""
    rows = []
    fenced = False
    for number, line in enumerate(text.split("\n"), 1):
        if line.startswith("```"):
            fenced = not fenced
            continue
        row = None if fenced else port_row(line)
        if row is not None:
            rows.append((number, row))
    return rows


def cells(row: str) -> list[str]:
    """C source, Rust and Notes cells; Notes may itself contain ` | `."""
    return row[2:-2].split(" | ", 2)


def record_problems(path: Path) -> tuple[list[str], str | None]:
    """Problems with one rust/README.d/ page, and the port row it holds when it holds exactly one."""
    name = f"rust/README.d/{path.name}"
    if not path.is_file() or path.suffix != ".md":
        return [f"{name}: only per-port .md files belong here"], None
    text = path.read_text(encoding="utf-8")
    problems = []
    if "\r" in text:
        problems.append(f"{name}: CRLF line endings; use LF")
    if not text.endswith("\n"):
        problems.append(f"{name}: missing final newline")
    rows = []
    for n, line in enumerate(text.split("\n"), 1):
        if not line.startswith("|") or line in (TABLE_HEADER, TABLE_RULE):
            continue
        row = port_row(line)
        if row is None:
            problems.append(f"{name}:{n}: not a port row: {line[:60]!r}")
        elif len(cells(row)) != 3 or not all(c.strip() for c in cells(row)):
            problems.append(f"{name}:{n}: a port row needs C source, Rust and Notes cells")
        else:
            rows.append(row)
    if len(rows) != 1:
        problems.append(f"{name}: {len(rows)} port rows; one file holds one port")
        return problems, None
    return problems, rows[0]


class RustReadmeTest(unittest.TestCase):
    maxDiff = None

    def test_readme_has_no_port_rows(self):
        readme = README.read_text(encoding="utf-8")
        rows = scan_port_rows(readme)
        self.assertTrue(
            not rows,
            f"{len(rows)} port rows in rust/README.md; each port is one file in rust/README.d/ "
            "(create rust/README.d/<crate>-<unit>.md, or move the legacy table with "
            "`uv run python ci/rust_readme_ports.py --split`), never a row in rust/README.md: "
            + "; ".join(f"line {n}: {row[:60]}..." for n, row in rows[:3]),
        )

    def test_readme_points_at_the_port_records(self):
        readme = README.read_text(encoding="utf-8")
        self.assertIn("## Ported so far", readme)
        self.assertIn("[`rust/README.d/`](README.d/)", readme)
        self.assertIn("ci/rust_readme_ports.py --table", readme)

    def test_port_records_are_one_well_formed_row_per_file(self):
        self.assertTrue(
            RECORDS.is_dir(),
            "rust/README.d/ is missing: run `uv run python ci/rust_readme_ports.py --split`",
        )
        entries = sorted(RECORDS.iterdir())
        self.assertTrue(entries, "rust/README.d/ has no port records")
        problems = []
        seen: dict[str, str] = {}
        for path in entries:
            found, row = record_problems(path)
            problems += found
            if row is None:
                continue
            if row in seen:
                problems.append(f"rust/README.d/{path.name}: the same row is also in rust/README.d/{seen[row]}")
            seen.setdefault(row, path.name)
        self.assertEqual(
            problems,
            [],
            "rust/README.d/ holds one small Markdown page per port, with that port's row",
        )

    def test_no_port_records_after_published_binaries(self):
        readme = README.read_text(encoding="utf-8")
        self.assertEqual(readme.count(PUBLISHED_BINARIES), 1, "keep the published-binaries paragraph as the README's final paragraph")
        trailing = readme.split(PUBLISHED_BINARIES, 1)[1]
        self.assertFalse(
            trailing.strip(),
            "Add or extend the port record in rust/README.d/, never at the end of rust/README.md",
        )


if __name__ == "__main__":
    unittest.main()
