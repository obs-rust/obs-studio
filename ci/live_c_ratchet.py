#!/usr/bin/env -S uv run --script
# pyright: strict
"""Ratchet for the C that hybrid libobs still compiles (#7684).

    uv run ci/live_c_ratchet.py                                 # check (./lint runs this)
    uv run ci/live_c_ratchet.py --report                        # table per area
    uv run ci/live_c_ratchet.py --update 7684 [--reason "..."]  # book this branch's change
    uv run ci/live_c_ratchet.py --fold                          # merge booked deltas into the baseline

Starts from the unity groups in libobs/build/ and follows the quoted includes
to the implementation files (foo.c.h, foo.m.h). A group is ported, so not in the
hybrid, when the build says so: it is in a *_PORTED_SOURCES set
(build/source-sets.d/ or build/ported-source-sets/) and nothing else compiles
it. Its name decides nothing. Every other group is live, for all hosts and
options together. Lines leave out blanks and comments. Accessor files (`fields`,
`seam` or `support` in the name) are counted apart.

Per area and kind, neither files nor lines may exceed
ci/live-c-ratchet/baseline.json plus the sum of ci/live-c-ratchet/deltas/*.json.
Each PR books its change in a delta file of its own, so parallel PRs merge
without a conflict and their deltas add up. How to lower or raise the counts:
docs/rust-port/live-c-ratchet.md.

Not counted: headers (inline functions included), the two configured templates
(libobs/*.c.in), test sources, and anything outside libobs/.
"""

from __future__ import annotations

import argparse
import io
import json
import re
import subprocess
import sys
import tarfile
import tempfile
from collections.abc import Iterable, Mapping
from dataclasses import dataclass
from enum import StrEnum
from pathlib import Path
from typing import cast

from platform_ifdef_ratchet import strip_comments

ROOT = Path(__file__).resolve().parent.parent
BASELINE = "ci/live-c-ratchet/baseline.json"
DELTAS = "ci/live-c-ratchet/deltas"
DOC = "docs/rust-port/live-c-ratchet.md"

GROUP = re.compile(r"\+\.(?:h|hpp)\.(?:c|m|cpp|mm)$")
IMPLEMENTATION = re.compile(r"\.(?:c|m)(?:\.h)?$|\.(?:cpp|mm)(?:\.hpp)?$")
INCLUDE = re.compile(r'^\s*#\s*(?:include|import)\s*"([^"]+)"', re.M)
ACCESSOR = re.compile(r"fields|seam|support")
DELTA_NAME = re.compile(r"[a-z0-9][a-z0-9-]*")
SET_NAME = re.compile(r"LIBOBS_(?:.+_)?SOURCES")
# Groups the per-host CMake files compile without a source set (options such as
# ENABLE_PULSEAUDIO); obs-build pushes the same ones in platform/libobs_*.rs.
TARGET_SOURCES = re.compile(r"\btarget_sources\(([^)]*)\)")
CMAKE_COMMENT = re.compile(r"#.*")


class RatchetError(Exception):
    """The tree, an entry or the request is wrong; the message says how."""


class Area(StrEnum):
    CORE = "core"
    GRAPHICS = "graphics"
    MEDIA = "media"
    LINUX = "linux"
    MACOS = "macos"
    POSIX = "posix"
    WINDOWS = "windows"


class Kind(StrEnum):
    ACCESSOR = "accessor"
    OTHER = "other"


@dataclass(frozen=True, order=True)
class Key:
    area: Area
    kind: Kind


@dataclass(frozen=True)
class Count:
    files: int = 0
    lines: int = 0

    def __add__(self, other: Count) -> Count:
        return Count(self.files + other.files, self.lines + other.lines)

    def __sub__(self, other: Count) -> Count:
        return Count(self.files - other.files, self.lines - other.lines)


type Tally = dict[Key, Count]


@dataclass(frozen=True)
class Entry:
    """The baseline, or one PR's delta to it."""

    tally: Tally
    reason: str = ""

    def raises(self) -> bool:
        return any(count.files > 0 or count.lines > 0 for count in self.tally.values())


@dataclass(frozen=True)
class SourceFile:
    area: Area
    lines: int


def add(*tallies: Tally) -> Tally:
    total: Tally = {}
    for tally_ in tallies:
        for key, count in tally_.items():
            total[key] = total.get(key, Count()) + count
    return {key: count for key, count in sorted(total.items()) if count != Count()}


def negate(tally_: Tally) -> Tally:
    return {key: Count() - count for key, count in tally_.items()}


# --- Which groups the hybrid compiles ---------------------------------------


def load_object(path: Path) -> dict[str, object]:
    value = load_json(path)
    if not isinstance(value, dict):
        raise RatchetError(f"{path}: expected a JSON object")
    return cast(dict[str, object], value)


def load_json(path: Path) -> object:
    try:
        return cast(object, json.loads(path.read_text(encoding="utf-8")))
    except ValueError as error:
        raise RatchetError(f"{path}: {error}") from error


def string_list(value: object, where: str) -> list[str]:
    if not isinstance(value, list):
        raise RatchetError(f"{where}: expected a list of strings")
    items = cast(list[object], value)
    members = [item for item in items if isinstance(item, str)]
    if len(members) != len(items):
        raise RatchetError(f"{where}: expected a list of strings")
    return members


@dataclass(frozen=True)
class SetMember:
    set_name: str
    source: str


def set_members(root: Path) -> list[SetMember]:
    """Every member of every source set, as sources.cmake and obs-build read them."""
    build = root / "libobs/build"
    found: list[SetMember] = []
    for path in sorted((build / "source-sets.d").glob("*.json")):
        found += [SetMember(path.stem, source) for source in string_list(load_json(path), str(path))]
    for path in sorted((build / "ported-source-sets").glob("*.json")):
        for name, value in load_object(path).items():
            if SET_NAME.fullmatch(name):  # else compile_options, headers
                found += [SetMember(name, source) for source in string_list(value, f"{path}: {name}")]
    return found


def set_hosts(name: str) -> frozenset[Area]:
    """The host a set is for; empty for a set every host builds."""
    return frozenset(area for area in (Area.LINUX, Area.MACOS, Area.WINDOWS) if f"_{area.upper()}_" in name)


def cmake_hosts(root: Path) -> dict[str, frozenset[Area]]:
    """Group -> hosts, for the groups a CMake file names in target_sources()."""
    files = {
        "libobs/CMakeLists.txt": frozenset[Area](),
        "libobs/cmake/os-freebsd.cmake": frozenset({Area.LINUX}),
        "libobs/cmake/os-linux.cmake": frozenset({Area.LINUX}),
        "libobs/cmake/os-macos.cmake": frozenset({Area.MACOS}),
        "libobs/cmake/os-windows.cmake": frozenset({Area.WINDOWS}),
    }
    found: dict[str, frozenset[Area]] = {}
    for name, hosts in files.items():
        path = root / name
        if not path.is_file():
            continue
        text = CMAKE_COMMENT.sub("", path.read_text(encoding="utf-8"))
        for call in TARGET_SOURCES.findall(text):
            for word in cast(str, call).split():
                if GROUP.search(word):
                    found[word] = found.get(word, frozenset()) | hosts
    return found


def group_area(group: str, hosts: frozenset[Area]) -> Area:
    if hosts == frozenset({Area.LINUX, Area.MACOS}):
        return Area.POSIX
    if len(hosts) == 1:
        return next(iter(hosts))
    unit = group.removeprefix("build/libobs.")
    if unit.startswith(("graphics", "image")):
        return Area.GRAPHICS
    return Area.MEDIA if unit.startswith("media") else Area.CORE


def split_groups(root: Path) -> tuple[dict[str, Area], list[str]]:
    """(live group -> area, ported groups), as paths relative to libobs/."""
    ported: set[str] = set()
    hosts = cmake_hosts(root)
    live = set(hosts)
    for member in set_members(root):
        if member.set_name.endswith("PORTED_SOURCES"):
            ported.add(member.source)
        else:
            live.add(member.source)
            hosts[member.source] = hosts.get(member.source, frozenset()) | set_hosts(member.set_name)
    groups = sorted(f"build/{path.name}" for path in (root / "libobs/build").iterdir() if GROUP.search(path.name))
    if not groups:
        raise RatchetError(f"no unity groups in {root / 'libobs/build'}")
    # A group no list names counts as live: it is C nothing has replaced.
    is_live = {group: group in live or group not in ported for group in groups}
    return (
        {group: group_area(group, hosts.get(group, frozenset())) for group in groups if is_live[group]},
        [group for group in groups if not is_live[group]],
    )


# --- What those groups include ----------------------------------------------


class Sources:
    """Reads each file once, without its comments."""

    def __init__(self, root: Path) -> None:
        self.root = root
        self._text: dict[Path, str] = {}

    def text(self, path: Path) -> str:
        if path not in self._text:
            self._text[path] = strip_comments(path.read_text(encoding="utf-8", errors="replace"))
        return self._text[path]

    def lines(self, path: Path) -> int:
        return sum(1 for line in self.text(path).split("\n") if line.strip())

    def resolve(self, includer: Path, name: str) -> Path:
        for base in (includer.parent, self.root / "libobs", self.root):
            path = (base / name).resolve()
            if path.is_file() and path.is_relative_to(self.root):
                return path
        raise RatchetError(f"{includer.relative_to(self.root)}: cannot find #include \"{name}\"")

    def included(self, group: Path) -> set[Path]:
        """The implementation files `group` compiles, nested ones included."""
        seen: set[Path] = set()
        pending = [group]
        while pending:
            path = pending.pop()
            for match in INCLUDE.finditer(self.text(path)):
                name = match.group(1)
                if IMPLEMENTATION.search(name) and (target := self.resolve(path, name)) not in seen:
                    seen.add(target)
                    pending.append(target)
        return seen


type Live = dict[str, SourceFile]


def measure(root: Path) -> Live:
    """Repository path -> live C file. In several areas, the first one owns it."""
    root = root.resolve()
    sources = Sources(root)
    order = list(Area)
    areas: dict[Path, Area] = {}
    for group, area in split_groups(root)[0].items():
        for path in sources.included(root / "libobs" / group):
            areas[path] = min(area, areas.get(path, area), key=order.index)
    return {
        path.relative_to(root).as_posix(): SourceFile(area, sources.lines(path)) for path, area in sorted(areas.items())
    }


def measure_ported(root: Path, live: Live) -> Count:
    """The C the hybrid no longer compiles, kept for the C reference."""
    root = root.resolve()
    sources = Sources(root)
    paths: set[Path] = set()
    for group in split_groups(root)[1]:
        paths |= sources.included(root / "libobs" / group)
    paths = {path for path in paths if path.relative_to(root).as_posix() not in live}
    return Count(len(paths), sum(map(sources.lines, paths)))


def tally(live: Live) -> Tally:
    return add(*(
        {Key(file.area, Kind.ACCESSOR if ACCESSOR.search(Path(path).name) else Kind.OTHER): Count(1, file.lines)}
        for path, file in live.items()
    ))


# --- The baseline and its deltas --------------------------------------------


def fields(value: object, where: str, allowed: Iterable[str]) -> dict[str, object]:
    if not isinstance(value, dict):
        raise RatchetError(f"{where}: expected an object")
    found = cast(dict[str, object], value)
    if unknown := sorted(set(found) - set(allowed)):
        raise RatchetError(f"{where}: unknown {', '.join(unknown)}")
    return found


def integer(value: object, where: str) -> int:
    if not isinstance(value, int) or isinstance(value, bool):
        raise RatchetError(f"{where}: expected a whole number")
    return value


def load_entry(path: Path) -> Entry:
    top = fields(load_json(path), str(path), ("reason", "areas"))
    reason = top.get("reason", "")
    if not isinstance(reason, str):
        raise RatchetError(f"{path}: reason must be text")
    found: Tally = {}
    for area, kinds in fields(top.get("areas"), f"{path}: areas", list(Area)).items():
        for kind, counts in fields(kinds, f"{path}: {area}", list(Kind)).items():
            where = f"{path}: {area} {kind}"
            count = fields(counts, where, ("files", "lines"))
            found[Key(Area(area), Kind(kind))] = Count(
                integer(count.get("files"), f"{where} files"), integer(count.get("lines"), f"{where} lines")
            )
    return Entry(add(found), reason.strip())


def dump_entry(entry: Entry) -> str:
    areas: dict[str, dict[str, dict[str, int]]] = {}
    for key, count in sorted(entry.tally.items()):
        areas.setdefault(key.area, {})[key.kind] = {"files": count.files, "lines": count.lines}
    body: dict[str, object] = {"reason": entry.reason} if entry.reason else {}
    return json.dumps(body | {"areas": areas}, indent=2) + "\n"


def load_deltas(root: Path) -> dict[str, Entry]:
    return {path.stem: load_entry(path) for path in sorted((root / DELTAS).glob("*.json"))}


def allowance(root: Path) -> Tally:
    deltas = load_deltas(root)
    for name, entry in deltas.items():
        if entry.raises() and not entry.reason:
            raise RatchetError(f"{DELTAS}/{name}.json: raises a count without a reason")
    return add(load_entry(root / BASELINE).tally, *(entry.tally for entry in deltas.values()))


@dataclass(frozen=True)
class Verdict:
    over: list[str]
    under: list[str]


def compare(measured: Tally, allowed: Tally) -> Verdict:
    verdict = Verdict([], [])
    for key in sorted(set(measured) | set(allowed)):
        have, may = measured.get(key, Count()), allowed.get(key, Count())
        for unit, count, limit in (("files", have.files, may.files), ("lines", have.lines, may.lines)):
            line = f"{key.area} {key.kind} {unit}: {count}, allowed {limit}"
            if count > limit:
                verdict.over.append(line)
            elif count < limit:
                verdict.under.append(line)
    return verdict


# --- The tree this branch started from --------------------------------------


def git(root: Path, *args: str) -> bytes:
    result = subprocess.run(["git", *args], cwd=root, capture_output=True, check=False)
    if result.returncode:
        raise RatchetError(f"git {' '.join(args)}: {result.stderr.decode(errors='replace').strip()}")
    return result.stdout


@dataclass(frozen=True)
class Base:
    """The merge base with master: its live C and the deltas it already has."""

    live: Live
    deltas: frozenset[str]


def load_base(root: Path, ref: str) -> Base:
    commit = git(root, "merge-base", "HEAD", ref).decode().strip()
    names = git(root, "ls-tree", "--name-only", commit, f"{DELTAS}/").decode().splitlines()
    with tempfile.TemporaryDirectory() as directory:
        with tarfile.open(fileobj=io.BytesIO(git(root, "archive", commit, "libobs"))) as archive:
            archive.extractall(directory, filter="data")
        live = measure(Path(directory))
    return Base(live, frozenset(Path(name).stem for name in names if name.endswith(".json")))


def grown(before: Live, after: Live) -> list[str]:
    found: list[str] = []
    for path, file in after.items():
        old = before.get(path)
        if old is None:
            found.append(f"{path}: new, {file.lines} lines")
        elif file.lines > old.lines:
            found.append(f"{path}: {old.lines} -> {file.lines} lines")
    return found


# --- Commands ---------------------------------------------------------------


def check(root: Path, base_ref: str) -> int:
    live = measure(root)
    verdict = compare(tally(live), allowance(root))
    if verdict.under:
        print("live_c_ratchet: less C than the baseline. Book it, with the issue number as the name:")
        print("    uv run ci/live_c_ratchet.py --update <issue>")
        for line in verdict.under:
            print(f"  {line}")
    if not verdict.over:
        return 0
    print("live_c_ratchet: hybrid libobs compiles more C than the baseline allows:", file=sys.stderr)
    for line in verdict.over:
        print(f"  {line}", file=sys.stderr)
    try:
        for line in grown(load_base(root, base_ref).live, live):
            print(f"    {line}", file=sys.stderr)
    except RatchetError as error:  # a shallow CI checkout has no merge base
        print(f"    (files that grew: unknown, {error})", file=sys.stderr)
    print(f"Move the C to Rust, or raise the count with a reason: {DOC}", file=sys.stderr)
    return 1


def update(root: Path, name: str, reason: str, base_ref: str) -> int:
    """Write this branch's own delta: its tree minus the merge base's.

    Not the tree minus the allowance: C another PR removed without booking it
    would then be booked by every open PR at once, and the sum would fail
    master.
    """
    if not DELTA_NAME.fullmatch(name):
        raise RatchetError(f"bad delta name {name!r}: use the issue number, or <issue>-<word>")
    base = load_base(root, base_ref)
    if name in base.deltas:
        raise RatchetError(f"{DELTAS}/{name}.json is already on {base_ref}: use another name, such as {name}-b")
    path = root / DELTAS / f"{name}.json"
    deltas = load_deltas(root)
    own = deltas.pop(name, None)
    parents = [entry.tally for other, entry in deltas.items() if other not in base.deltas]
    entry = Entry(
        add(tally(measure(root)), negate(tally(base.live)), *map(negate, parents)),
        reason.strip() or (own.reason if own else ""),
    )
    if not entry.tally:
        path.unlink(missing_ok=True)
        print("live_c_ratchet: this branch does not change the counts; no delta needed")
        return 0
    if entry.raises() and not entry.reason:
        for line in grown(base.live, measure(root)):
            print(f"  {line}", file=sys.stderr)
        raise RatchetError(f"this branch raises a count: add --reason \"...\" ({DOC})")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(dump_entry(entry), encoding="utf-8")
    print(f"live_c_ratchet: wrote {path.relative_to(root)}")
    return 0


def fold(root: Path, base_ref: str) -> int:
    """Measure the merge base again and drop the deltas it already has. Open
    PRs keep theirs, and those still add up on the new baseline."""
    base = load_base(root, base_ref)
    path = root / BASELINE
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(dump_entry(Entry(tally(base.live))), encoding="utf-8")
    for name in base.deltas:
        (root / DELTAS / f"{name}.json").unlink(missing_ok=True)
    print(f"live_c_ratchet: wrote {BASELINE}, folded {len(base.deltas)} deltas")
    return 0


def report_row(name: str, counts: Mapping[Kind, Count]) -> str:
    accessor = counts.get(Kind.ACCESSOR, Count())
    both = accessor + counts.get(Kind.OTHER, Count())
    return f"| {name} | {both.files} | {both.lines} | {accessor.files} | {accessor.lines} |"


def report(root: Path) -> int:
    live = measure(root)
    measured = tally(live)
    print("| Area | Files | Lines | Accessor files | Accessor lines |")
    print("|---|---|---|---|---|")
    total = dict.fromkeys(Kind, Count())
    for area in Area:
        counts = {kind: measured.get(Key(area, kind), Count()) for kind in Kind}
        total = {kind: total[kind] + counts[kind] for kind in Kind}
        if any(count != Count() for count in counts.values()):
            print(report_row(area, counts))
    print(report_row("**total**", total))
    ported = measure_ported(root, live)
    print(f"\nPorted C kept as the reference: {ported.files} files, {ported.lines} lines")
    return 0


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=(__doc__ or "").split("\n\n")[0])
    action = parser.add_mutually_exclusive_group()
    action.add_argument("--report", action="store_true", help="print the table per area")
    action.add_argument("--update", metavar="NAME", help="book this branch's change as deltas/NAME.json")
    action.add_argument("--fold", action="store_true", help="fold the merged deltas into the baseline")
    parser.add_argument("--reason", default="", help="why a count goes up (with --update)")
    parser.add_argument("--base", default="origin/master", help="the branch this one merges into")
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args(argv)
    root = cast(Path, args.root).resolve()
    base = cast(str, args.base)
    name = cast(str | None, args.update)
    try:
        if name is not None:
            return update(root, name, cast(str, args.reason), base)
        if args.fold:
            return fold(root, base)
        return report(root) if args.report else check(root, base)
    except RatchetError as error:
        print(f"live_c_ratchet: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
