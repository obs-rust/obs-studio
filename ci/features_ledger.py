#!/usr/bin/env -S uv run --script
# pyright: strict
"""New features-ledger entries are files of their own (#7825).

    uv run ci/features_ledger.py           # check this branch (./lint runs this)
    uv run ci/features_ledger.py --print   # the whole ledger: the list and the files

Two PRs that each added a line to docs/features.md met at the same place, the
end of a section, and the second one dropped out of the merge queue. So a new
entry goes to docs/features.d/<issue>.md. The entries that were in the list
stay there and can still be edited. How to write one: docs/features.md.
"""

from __future__ import annotations

import argparse
import datetime
import difflib
import re
import sys
from collections import Counter
from collections.abc import Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import cast

from live_c_ratchet import RatchetError, git
from retired_c_tests import base_commit

ROOT = Path(__file__).resolve().parent.parent
LIST = "docs/features.md"
FILES = "docs/features.d"
# PRs that were open when the files came in still add to the list. Until this
# day (UTC) that is a warning.
REFUSED_FROM = datetime.date(2027, 1, 3)

SECTIONS = ("Features", "Fixed upstream bugs", "Development builds")
NAME = re.compile(r"([1-9][0-9]*)(?:-[a-z0-9]+)*\.md")
LINK = re.compile(r"\[#([0-9]+)\]\(https://github\.com/obs-rust/obs-studio/(?:issues|pull)/([0-9]+)\)")
PLATFORMS = re.compile(r"(?<!\*)\*(?:All|Linux|Windows|macOS)\b[^*]*\*(?!\*)")


@dataclass(frozen=True, order=True)
class Area:
    section: str
    name: str = ""

    def __str__(self) -> str:
        return f"{self.section} / {self.name}" if self.name else self.section


@dataclass(frozen=True)
class Entry:
    """One docs/features.d file."""

    file: str
    issue: int
    area: Area
    text: str


def squash(text: str) -> str:
    return " ".join(text.split())


def outside_fences(text: str) -> list[str]:
    """The lines of `text`; those of a code block are empty."""
    lines: list[str] = []
    fenced = False
    for line in text.splitlines():
        fence = line.lstrip().startswith("```")
        lines.append("" if fenced or fence else line)
        fenced ^= fence
    return lines


def bullets(text: str) -> list[str]:
    """The entries of the list, each as one line."""
    found: list[list[str]] = []
    is_open = in_section = False
    for line in outside_fences(text):
        if line.startswith("## "):
            in_section = line[3:].strip() in SECTIONS
        if in_section and re.match(r"[-*+] ", line):
            found.append([line[2:]])
            is_open = True
        elif is_open and line[:1].isspace():
            found[-1].append(line)
        elif line.strip():
            is_open = False
    return [squash(" ".join(lines)) for lines in found]


def new_bullets(before: str, now: str) -> list[str]:
    """Entries of `now` that are neither in `before` nor an edited entry of it."""
    old, new = Counter(bullets(before)), Counter(bullets(now))
    gone = list((old - new).elements())
    added: list[str] = []
    for entry in (new - old).elements():
        source = next((text for text in gone if edited(text, entry)), None)
        if source is None:
            added.append(entry)
        else:
            gone.remove(source)
    return added


def edited(old: str, new: str) -> bool:
    """Whether `new` keeps an issue or PR link of `old`, its short name, or most of its words in their order."""
    if set(LINK.findall(old)) & set(LINK.findall(new)):
        return True
    name = re.match(r"\*\*.+?\*\*", old)
    if name and new.startswith(name.group()):
        return True
    words = old.split()
    blocks = difflib.SequenceMatcher(None, words, new.split(), autojunk=False).get_matching_blocks()
    return sum(block.size for block in blocks) >= 0.6 * len(words)


def areas(text: str) -> list[Area]:
    """The headings of the list that an entry can go under."""
    found: list[Area] = []
    section = ""
    for line in outside_fences(text):
        if line.startswith("## "):
            section = line[3:].strip()
            if section in SECTIONS:
                found.append(Area(section))
        elif line.startswith("### ") and section in SECTIONS:
            found.append(Area(section, line[4:].strip()))
    return found


def read_entry(name: str, text: str, known: Sequence[Area]) -> Entry:
    where = f"{FILES}/{name}"
    named = NAME.fullmatch(name)
    if named is None:
        raise RatchetError(f"{where}: name the file after the issue: 7825.md, or 7825-<word>.md for a second entry")
    lines = text.strip("\n").split("\n")
    area = next((area for area in known if lines[0] == f"# {area}"), None)
    if area is None:
        choices = "".join(f"\n    # {area}" for area in known)
        raise RatchetError(f"{where}: the first line must be one of these areas of {LIST}:{choices}")
    body = [line.rstrip() for line in lines[1:]]
    while body and not body[0]:
        body.pop(0)
    if not body or not body[0].startswith("- ") or any(not line.startswith("  ") for line in body[1:]):
        raise RatchetError(f"{where}: after the area, write one entry: a line with '- ', the next lines indented by two spaces")
    entry = Entry(where, int(named.group(1)), area, "\n".join(body))
    if errors := entry_errors(entry):
        raise RatchetError("\n  ".join(f"{where}: {error}" for error in errors))
    return entry


def entry_errors(entry: Entry) -> list[str]:
    text = squash(entry.text)
    errors: list[str] = []
    if entry.area.section == "Features" and not re.match(r"- \*\*.+?\*\*", text):
        errors.append("start a feature with its **short name.**")
    if PLATFORMS.search(text) is None:
        errors.append("name the platforms: *All*, or a list of *Linux*, *Windows* and *macOS*")
    links = LINK.findall(text)
    errors += [f"[#{shown}] links to #{target}" for shown, target in links if shown != target]
    if str(entry.issue) not in {target for _, target in links}:
        errors.append(f"link the issue or PR in the file's name: [#{entry.issue}](https://github.com/obs-rust/obs-studio/issues/{entry.issue})")
    if "pending merge" in text:
        errors.append("leave out 'pending merge': git has the date")
    return errors


def load(root: Path) -> tuple[list[Entry], list[str]]:
    known = areas((root / LIST).read_text(encoding="utf-8"))
    entries: list[Entry] = []
    errors: list[str] = []
    for path in sorted((root / FILES).glob("*")):
        if path.name == "README.md":
            continue
        try:
            entries.append(read_entry(path.name, path.read_text(encoding="utf-8"), known))
        except RatchetError as error:
            errors.append(str(error))
    return sorted(entries, key=lambda entry: (entry.issue, entry.file)), errors


def whole(text: str, entries: Sequence[Entry]) -> str:
    """The list with each file's entry at the end of its area."""
    out: list[str] = []
    area: Area | None = None

    def close() -> None:
        while out and not out[-1].strip():
            out.pop()
        out.append("")
        if mine := [entry.text for entry in entries if entry.area == area]:
            out.extend([*mine, ""])

    plain = outside_fences(text)
    for line, visible in zip(text.splitlines(), plain, strict=True):
        if re.match(r"#{2,3} ", visible):
            close()
            title = visible.lstrip("#").strip()
            if visible.startswith("## "):
                area = Area(title)
            elif area:
                area = Area(area.section, title)
        out.append(line)
    close()
    return "\n".join(out)


def check(root: Path, ref: str | None, today: datetime.date) -> int:
    entries, errors = load(root)
    commit = base_commit(root, ref)
    before = git(root, "show", f"{commit}:{LIST}").decode(errors="replace")
    added = new_bullets(before, (root / LIST).read_text(encoding="utf-8"))
    if added:
        late = today >= REFUSED_FROM
        shown = "".join(f"\n    - {text[:100]}" for text in added)
        message = f"{LIST}: a new entry goes to a file of its own, {FILES}/<issue>.md (how: {LIST}). A rewritten old entry must keep its issue link or its short name:{shown}"
        if late:
            errors.append(message)
        else:
            print(f"features_ledger: warning, an error from {REFUSED_FROM} on: {message}")
    if errors:
        print("features_ledger:", file=sys.stderr)
        for error in errors:
            print(f"  {error}", file=sys.stderr)
        return 1
    print(f"+ features ledger: {len(entries)} entries in {FILES}/, against {commit[:9]}")
    return 0


def main(argv: Sequence[str]) -> int:
    parser = argparse.ArgumentParser(description=(__doc__ or "").split("\n\n")[0])
    parser.add_argument("--print", action="store_true", dest="whole", help="print the whole ledger")
    parser.add_argument("--base", help="the ref this branch merges into (default: origin/master, or the CI event's)")
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args(argv)
    root = cast(Path, args.root).resolve()
    try:
        if args.whole:
            entries, errors = load(root)
            if errors:
                raise RatchetError("\n  ".join(errors))
            print(whole((root / LIST).read_text(encoding="utf-8"), entries), end="")
            return 0
        return check(root, cast(str | None, args.base), datetime.datetime.now(datetime.UTC).date())
    except RatchetError as error:
        print(f"features_ledger: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
