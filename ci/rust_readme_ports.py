#!/usr/bin/env -S uv run --no-project --script
"""One file per port in rust/README.d/, built back into the full table on demand (#7825).

    uv run python ci/rust_readme_ports.py --split      # move the port rows out of rust/README.md
    uv run python ci/rust_readme_ports.py --table      # print the full table, sorted by C source
    uv run python ci/rust_readme_ports.py --check      # fail on a port row in README.md or a bad record
    uv run python ci/rust_readme_ports.py --compare OLD_README.md

rust/README.d/ holds one small Markdown page per port: a heading, the port
table's header, and that port's row, byte for byte as it was in
rust/README.md. `--split` reads every port row of a legacy rust/README.md (the
table after `| C source | Rust | Notes |` and any stray rows elsewhere, such
as the two above the title), writes one record per row and rewrites
rust/README.md to link to the folder. It is a no-op on an already split
README, so it can be re-run on the newest master.

File names
----------
A record is named after the row's Rust cell:

* `<crate>-<unit>` from the first `crate::unit` in the Rust cell, with `::`
  turned into `-` (`obs-core::enum_modules` -> `obs-core-enum_modules.md`,
  `obs-core::{display_state, display_size}` -> `obs-core-display_state.md`,
  a bare crate name `obs-data` -> `obs-data.md`).
* A Rust cell with no unit (`C extraction; Rust swap tracked in #5393`) is
  named from the first C source path's stem
  (`obs-output-output-caption-text1.md`).
* When two or more rows share the base name (one Rust unit ported from
  several C files: `obs-core::view`, `obs-graphics::effect_parser`, the bare
  crate `obs-callback`, ...), every one of them also carries its C source
  stem: `<base>--<c-stem>.md`, e.g. `obs-core-view--obs-view-api.md`.
* If that still collides (`libobs/media-io/audio-io.h`'s inlines and
  `audio-io.c` share the stem `audio-io`), the C file's extension is added:
  `<base>--<c-stem>-<ext>.md`, e.g. `obs-media-io-audio_io--audio-io-h.md`
  and `obs-media-io-audio_io--audio-io-c.md`.

Names depend only on the set of rows, never on their order, and are unique
case-insensitively (Windows and macOS checkouts). Adding a second port for a
unit that so far has a bare `<crate>-<unit>.md` record renames that record to
`<crate>-<unit>--<c-stem>.md`; `--check` reports the name each record needs.

A row whose line had the document title `# Rust ports of OBS Studio internals`
glued to its end by an earlier bad merge (`libobs/obs-source-set-name.c.h`,
line 689 on master 36fc89c6ca) is stored without that duplicate title; every
other row is stored byte for byte.
"""

from __future__ import annotations

import argparse
from collections import Counter, defaultdict
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

TITLE = "# Rust ports of OBS Studio internals"
SECTION = "## Ported so far"
TABLE_HEADER = "| C source | Rust | Notes |"
TABLE_RULE = "|---|---|---|"

# A C source path: `libobs/obs-enum-modules.c.h`, `libobs/media-io/audio-io.h`,
# `shared/media-playback/decode.c.h`. A Layout row's `obs-util/` has no file extension.
C_SOURCE = re.compile(r"^[A-Za-z0-9_.+-]+(?:/[A-Za-z0-9_.*+-]+)+\.(?:c\.h|cc|cpp|cxx|hpp|hh|h|c|m|mm)$")
C_EXTENSIONS = (".c.h", ".cc", ".cpp", ".cxx", ".hpp", ".hh", ".h", ".c", ".m", ".mm")
CRATE_UNIT = re.compile(r"^[a-z0-9][a-z0-9-]*(?:::[A-Za-z_][A-Za-z0-9_]*)+$")
CRATE_GROUP = re.compile(r"^([a-z0-9][a-z0-9-]*)::\{([^}]+)\}$")
CRATE = re.compile(r"^[a-z0-9][a-z0-9-]*$")

SECTION_TEXT = """\
Each port has its own record in [`rust/README.d/`](README.d/): one small
Markdown file per port, holding that port's row of the port table. A port
adds one new file instead of a row in a shared table, so two ports that each
add a record merge without a conflict.

To add a port, create `rust/README.d/<crate>-<unit>.md`, named after the
Rust cell of its row (`obs-core::enum_modules` →
`rust/README.d/obs-core-enum_modules.md`), with the row in it:

```markdown
# `obs-core::enum_modules`

| C source | Rust | Notes |
|---|---|---|
| `libobs/obs-enum-modules.c.h` | `obs-core::enum_modules` | What moved, and how it was verified. |
```

When two ports share one Rust unit (`obs-core::view`,
`obs-graphics::effect_parser`, ...), both file names also carry the C source
stem (`obs-core-view--obs-view-api.md`). `uv run python
ci/rust_readme_ports.py --check` reports the exact name a record needs.

To read every port at once, build the full table without committing it:

```sh
uv run python ci/rust_readme_ports.py --table
```

It prints the rows sorted by C source. `rust/README.md` holds no port rows:
`uv run python -m unittest ci/test_rust_readme.py` fails if one is added
here."""


def readme_path(root: Path = ROOT) -> Path:
    return root / "rust" / "README.md"


def records_dir(root: Path = ROOT) -> Path:
    return root / "rust" / "README.d"


def port_row(line: str) -> str | None:
    """The port row on a line, or None for any other line (heading, Layout row, prose).

    A port row is a table row whose first cell starts with a backticked C source
    path. An earlier bad merge glued the document title to the end of one row;
    that duplicate title is dropped here so the row is stored clean.
    """
    if line.endswith(" |" + TITLE):
        line = line[: -len(TITLE)]
    if not (line.startswith("| `") and line.endswith(" |")):
        return None
    first = line[2:-2].split(" | ", 1)[0]
    match = re.match(r"`([^`]+)`", first)
    return line if match and C_SOURCE.match(match.group(1)) else None


def scan_port_rows(text: str) -> list[tuple[int, str]]:
    """(line number, row) for every port row outside a fenced code block, in file order."""
    found = []
    fenced = False
    for number, line in enumerate(text.split("\n"), 1):
        if line.startswith("```"):
            fenced = not fenced
        elif not fenced:
            row = port_row(line)
            if row is not None:
                found.append((number, row))
    return found


def split_cells(row: str) -> tuple[str, str, str]:
    """(C source, Rust, Notes) of a port row. Notes may itself contain ` | `."""
    parts = row[2:-2].split(" | ", 2)
    if len(parts) != 3 or not all(part.strip() for part in parts):
        raise ValueError(f"a port row needs C source, Rust and Notes cells: {row[:80]!r}")
    return parts[0], parts[1], parts[2]


def first_backtick(text: str) -> str | None:
    match = re.search(r"`([^`]+)`", text)
    return match.group(1) if match else None


def c_source_path(row: str) -> str:
    """The row's first C source path: `libobs/obs-enum-modules.c.h`."""
    path = first_backtick(split_cells(row)[0])
    if not path:
        raise ValueError(f"no backticked C source in: {row[:80]!r}")
    return path


def c_stem(row: str) -> str:
    """The first C source's file name without its extension: `obs-enum-modules`."""
    name = c_source_path(row).rsplit("/", 1)[-1]
    for extension in C_EXTENSIONS:
        if name.endswith(extension):
            return name[: -len(extension)]
    return name


def c_file_slug(row: str) -> str:
    """The first C source's file name with dots as dashes: `audio-io-h`."""
    return c_source_path(row).rsplit("/", 1)[-1].replace(".", "-")


def base_name(row: str) -> str:
    """The record name before collision suffixes, from the Rust cell."""
    _, rust, _ = split_cells(row)
    token = first_backtick(rust)
    if token:
        if CRATE_UNIT.match(token):
            return token.replace("::", "-")
        group = CRATE_GROUP.match(token)
        if group:
            first = group.group(2).split(",")[0].strip()
            return f"{group.group(1)}-{first}"
        if CRATE.match(token):
            return token
    return c_stem(row)


def record_names(rows: list[str]) -> list[str]:
    """The record file stem for each row, in the order given.

    `<crate>-<unit>` when that base name is unique among the rows, else
    `<crate>-<unit>--<c-stem>`; a collision that survives the C stem
    (`audio-io.h` inlines and `audio-io.c`) adds the C file's extension:
    `...--audio-io-h` / `...--audio-io-c`. Deterministic in the set of rows.
    """
    bases = [base_name(row) for row in rows]
    counts = Counter(bases)
    names = [base if counts[base] == 1 else f"{base}--{c_stem(row)}" for base, row in zip(bases, rows)]
    shared = Counter(names)
    names = [f"{base}--{c_file_slug(row)}" if shared[name] > 1 else name for base, name, row in zip(bases, names, rows)]
    clashes = sorted(name for name, count in Counter(n.casefold() for n in names).items() if count > 1)
    if clashes:
        raise ValueError(f"record names still collide: {', '.join(clashes)}")
    return names


def record_text(row: str) -> str:
    """The Markdown page of one record: a heading, the table header and the row unchanged."""
    c_source, rust, _ = split_cells(row)
    heading = rust if first_backtick(rust) else c_source
    return f"# {heading}\n\n{TABLE_HEADER}\n{TABLE_RULE}\n{row}\n"


def parse_record(text: str) -> str:
    """The single port row of a record page; raise ValueError if it is malformed."""
    if "\r" in text:
        raise ValueError("CRLF line endings; use LF")
    if not text.endswith("\n"):
        raise ValueError("missing final newline")
    rows = []
    for number, line in enumerate(text.split("\n"), 1):
        if not line.startswith("|") or line in (TABLE_HEADER, TABLE_RULE):
            continue
        row = port_row(line)
        if row is None:
            raise ValueError(f"line {number}: not a port row: {line[:60]!r}")
        split_cells(row)
        rows.append(row)
    if len(rows) != 1:
        raise ValueError(f"{len(rows)} port rows; one file holds one port")
    return rows[0]


def relative(path: Path, root: Path) -> str:
    try:
        return path.relative_to(root).as_posix()
    except ValueError:
        return path.as_posix()


def load_records(root: Path = ROOT) -> tuple[list[tuple[Path, str]], list[str]]:
    """(path, row) for every record page under rust/README.d/, and the problems found reading them."""
    folder = records_dir(root)
    records: list[tuple[Path, str]] = []
    problems: list[str] = []
    if not folder.is_dir():
        return records, [f"rust/README.d/ does not exist; run `uv run python ci/rust_readme_ports.py --split`"]
    entries = sorted(folder.iterdir())
    if not entries:
        problems.append("rust/README.d/ has no port records")
    for path in entries:
        if not path.is_file() or path.suffix != ".md":
            problems.append(f"{relative(path, root)}: only per-port .md files belong here")
            continue
        try:
            records.append((path, parse_record(path.read_text(encoding="utf-8"))))
        except ValueError as error:
            problems.append(f"{relative(path, root)}: {error}")
    return records, problems


def load_record_rows(root: Path = ROOT) -> list[str]:
    """Every record's row; raise ValueError if rust/README.d/ has a problem."""
    records, problems = load_records(root)
    if problems:
        raise ValueError("; ".join(problems))
    return [row for _, row in records]


def duplicate_row_problems(records: list[tuple[Path, str]], root: Path) -> list[str]:
    """Records that repeat a row already held by another record."""
    by_row: dict[str, list[Path]] = defaultdict(list)
    for path, row in records:
        by_row[row].append(path)
    problems = []
    for paths in by_row.values():
        for path in paths[1:]:
            problems.append(f"{relative(path, root)}: the same row is also in {relative(paths[0], root)}")
    return problems


def name_problems(records: list[tuple[Path, str]], root: Path) -> list[str]:
    """Records whose file name is not the one record_names gives, and names differing only by case."""
    problems: list[str] = []
    unique = list(dict.fromkeys(row for _, row in records))
    try:
        expected = dict(zip(unique, record_names(unique)))
    except ValueError as error:
        problems.append(str(error))
        expected = {}
    for path, row in records:
        name = expected.get(row)
        if name is not None and path.stem != name:
            problems.append(
                f"{relative(path, root)}: this row's record is rust/README.d/{name}.md "
                "(named from its Rust cell; see the module docstring)"
            )
    folded: dict[str, list[Path]] = defaultdict(list)
    for path, _ in records:
        folded[path.name.casefold()].append(path)
    for paths in folded.values():
        if len(paths) > 1:
            problems.append("record names differ only by case: " + ", ".join(relative(p, root) for p in paths))
    return problems


def check(root: Path = ROOT) -> list[str]:
    """Problems with the split: port rows in rust/README.md, malformed, duplicated or misnamed records."""
    problems = [
        f"rust/README.md:{number}: port row in rust/README.md; it belongs in rust/README.d/: {row[:70]}..."
        for number, row in scan_port_rows(readme_path(root).read_text(encoding="utf-8"))
    ]
    records, load_problems = load_records(root)
    problems += load_problems
    problems += duplicate_row_problems(records, root)
    problems += name_problems(records, root)
    return problems


def split_readme(text: str) -> tuple[list[str], str]:
    """The legacy port rows of a rust/README.md, and the rewritten README that links to rust/README.d/."""
    lines = text.split("\n")
    rows = [row for _, row in scan_port_rows(text)]
    if not rows:
        raise ValueError("rust/README.md has no port rows")
    if TABLE_HEADER in lines:
        start = lines.index(TABLE_HEADER)
        end = start + 1
        if end < len(lines) and lines[end] == TABLE_RULE:
            end += 1
        while end < len(lines) and (port_row(lines[end]) is not None or not lines[end].strip()):
            end += 1
        lines = lines[:start] + lines[end:]
    # Stray port rows outside the table (the two above the title) move too.
    lines = [line for line in lines if port_row(line) is None]
    if SECTION not in lines:
        raise ValueError(f"rust/README.md has no `{SECTION}` section")
    heading = lines.index(SECTION)
    stop = next((i for i in range(heading + 1, len(lines)) if lines[i].startswith("## ")), len(lines))
    # Prose in the section (anything that is not a table row) is kept above the new text.
    kept = [line for line in lines[heading + 1 : stop] if line.strip() and not line.startswith("|")]
    body = [""]
    if kept:
        body += kept + [""]
    body += SECTION_TEXT.split("\n")
    lines = lines[: heading + 1] + body + [""] + lines[stop:]
    return rows, "\n".join(lines).rstrip("\n") + "\n"


def table_text(rows: list[str]) -> str:
    """The full port table: header, rule, and the rows sorted by C source path."""
    ordered = sorted(rows, key=lambda row: (c_source_path(row), row))
    return "\n".join([TABLE_HEADER, TABLE_RULE, *ordered]) + "\n"


def write_records(rows: list[str], folder: Path) -> list[Path]:
    """Write one record page per row under folder; return the paths."""
    for row in rows:
        split_cells(row)
    duplicates = [row for row, count in Counter(rows).items() if count > 1]
    if duplicates:
        raise ValueError(f"duplicate port rows: {duplicates[0][:80]!r}")
    names = record_names(rows)
    for name in names:
        if (folder / f"{name}.md").exists():
            raise ValueError(f"{folder / (name + '.md')} already exists")
    folder.mkdir(parents=True, exist_ok=True)
    paths = []
    for name, row in zip(names, rows):
        path = folder / f"{name}.md"
        path.write_text(record_text(row), encoding="utf-8", newline="\n")
        paths.append(path)
    return paths


def split(root: Path = ROOT) -> int:
    """Move every port row of rust/README.md into rust/README.d/; 0 on success or when already split."""
    readme = readme_path(root)
    folder = records_dir(root)
    text = readme.read_text(encoding="utf-8")
    rows = [row for _, row in scan_port_rows(text)]
    existing = sorted(folder.glob("*.md")) if folder.is_dir() else []
    if not rows:
        if existing:
            print(f"rust/README.md is already split: {len(existing)} records in rust/README.d/")
            return 0
        print("rust/README.md has no port rows and rust/README.d/ has no records; nothing to split", file=sys.stderr)
        return 1
    if existing:
        print(
            f"refusing to split: rust/README.d/ already has {len(existing)} records "
            f"while rust/README.md still has {len(rows)} port rows",
            file=sys.stderr,
        )
        return 1
    try:
        moved, new_text = split_readme(text)
        assert moved == rows
        paths = write_records(rows, folder)
    except ValueError as error:
        print(f"cannot split: {error}", file=sys.stderr)
        return 1
    readme.write_text(new_text, encoding="utf-8", newline="\n")
    print(f"wrote {len(paths)} records to rust/README.d/ and rewrote rust/README.md")
    return 0


def compare(root: Path, legacy: Path) -> int:
    """Compare the port rows of a legacy rust/README.md with the records in rust/README.d/."""
    old = Counter(row for _, row in scan_port_rows(legacy.read_text(encoding="utf-8")))
    new = Counter(load_record_rows(root))
    if old == new:
        print(f"same {sum(new.values())} port rows: {sum(old.values())} in {legacy.name} and {sum(new.values())} in rust/README.d/")
        return 0
    for row, count in sorted((old - new).items()):
        print(f"only in {legacy} ({count}): {row[:100]}", file=sys.stderr)
    for row, count in sorted((new - old).items()):
        print(f"only in rust/README.d/ ({count}): {row[:100]}", file=sys.stderr)
    return 1


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--split", action="store_true", help="move the port rows of rust/README.md into rust/README.d/ (no-op once split)")
    mode.add_argument("--table", action="store_true", help="print the full port table built from rust/README.d/, sorted by C source; never commit it")
    mode.add_argument("--check", action="store_true", help="fail if rust/README.md has a port row, or a record is malformed, duplicated or misnamed (default)")
    mode.add_argument("--compare", metavar="OLD_README", help="fail unless the port rows of OLD_README.md equal the records in rust/README.d/")
    args = parser.parse_args(argv)
    if args.split:
        return split()
    if args.table:
        try:
            table = table_text(load_record_rows())
        except ValueError as error:
            print(f"cannot build the table: {error}", file=sys.stderr)
            return 1
        sys.stdout.buffer.write(table.encode("utf-8"))
        return 0
    if args.compare:
        return compare(ROOT, Path(args.compare))
    problems = check()
    for problem in problems:
        print(problem, file=sys.stderr)
    if problems:
        print(f"{len(problems)} problem(s) in rust/README.md / rust/README.d/", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
