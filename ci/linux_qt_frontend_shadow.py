"""Names in the frontend's C++ that MSVC rejects because they hide another (#7804).

The Windows app compiles at /W4 with warnings as errors, so a name that hides
a class member (C4458), a local (C4456), a parameter (C4457) or a global
(C4459) breaks its build. PR CI does not build the Windows app; it broke this
way in #5072, #6552, #7518 and #7775.

The Qt lane builds with -DOBS_SHADOW_WARNINGS=ON, which makes GCC print
-Wshadow warnings that stay warnings. `rejected()` reads them from the build
output and leaves out the shapes MSVC accepts (ci/fixtures/shadow_msvc.cpp has
the cases, with MSVC's own answers):

- a constructor's parameter that hides a member, as in `X(int a) : a(a)`;
- a local in a lambda's body that hides a member;
- a lambda's parameter that hides a member its own class declares. One that
  hides an inherited member, or a static one, is C4458: `data` in a QWidget;
- in a lambda, a name that hides a local or parameter. MSVC does report one
  that hides a name of the same lambda; this check does not tell them apart;
- a name a `catch` clause declares;
- a typedef that repeats its struct's tag.

A hidden global counts only when this repository declares it: Linux's system
headers have others than Windows' (X11's `Display`).

Clang's -Wshadow cannot replace GCC's: it misses inherited private members,
and QWidget::data is one.
"""

from __future__ import annotations

import re
from dataclasses import dataclass
from functools import cache
from pathlib import Path

from ci_scope import WINDOWS, path_platforms

# What the Windows app compiles too. Not frontend/tests, and not
# plugins/obs-websocket, which some Qt tests build and which stays as it is.
ROOTS = ("frontend/", "shared/", "libobs/", "plugins/frontend-tools/")
NOT_IN_THE_APP = ("frontend/tests/",)

CONTEXT = re.compile(r"^\S.*?: (?:In (?P<function>.+)|At (?:global scope|top level)):$")
EDGE = re.compile(r"^\[\d+/\d+\] ")
WARNING = re.compile(
    r"^(?P<path>[^\s:][^:]*):(?P<line>\d+):(?P<col>\d+): warning: "
    r"declaration of [‘'](?P<name>.+?)[’'] shadows "
    r"(?:a member of [‘'](?P<owner>.+)[’']|(?P<other>a previous local|a parameter|a global declaration))"
    r" \[-Wshadow[^\]]*\]$"
)
NOTE = re.compile(r"^(?P<path>[^\s:][^:]*):(?P<line>\d+):(?P<col>\d+): note: shadowed declaration is here$")
OTHER_CODES = {"a previous local": "C4456", "a parameter": "C4457", "a global declaration": "C4459"}

# Comments and literals, which may hold brackets.
OPAQUE = re.compile(
    r"//[^\n]*"
    r"|/\*.*?\*/"
    r'|R"(?P<tag>[^(\s]*)\(.*?\)(?P=tag)"'
    r'|"(?:\\.|[^"\\\n])*"'
    r"|(?<!\w)'(?:\\.|[^'\\\n])+'",
    re.S,
)
TAB = 8  # GCC's -ftabstop default
CLOSERS = {")": "(", "]": "[", "}": "{"}
# `for (int a...`, `if constexpr (int a...`: a local, not a parameter.
STATEMENT = re.compile(r"\b(?:for|if|while|switch|catch|constexpr)\s*$")
CATCH = re.compile(r"\bcatch\s*$")
TAG = re.compile(r"\b(?:class|struct|union|enum)\s+$")
CLASS_HEAD = re.compile(
    r"\b(?:class|struct|union)\s+(?:\w+(?:\([^)]*\))?\s+)*?(?:\w+::)*(?P<name>\w+)\s*(?:final\s*)?(?::(?!:).*)?$",
    re.S,
)
CONSTRUCTOR = re.compile(r"(?:\w+ )?constructor\b")


@dataclass(frozen=True, order=True)
class Position:
    path: Path
    line: int
    col: int


@dataclass(frozen=True, order=True)
class Hit:
    path: str
    line: int
    col: int
    code: str
    text: str

    def __str__(self) -> str:
        return f"{self.path}:{self.line}:{self.col}: {self.code}: {self.text}"


@cache
def source(path: Path) -> list[str]:
    """The file's lines with comments and literals blanked; lines and columns stay."""
    text = path.read_text(encoding="utf-8", errors="replace")
    return OPAQUE.sub(lambda match: re.sub(r"[^\n\t]", " ", match.group()), text).split("\n")


def index_of(line: str, col: int) -> int:
    """The index of GCC's column, which counts a tab up to the next multiple of 8."""
    width = 0
    for index, char in enumerate(line):
        if width >= col - 1:
            return index
        width += TAB - width % TAB if char == "\t" else 1
    return len(line)


def before(position: Position) -> str:
    """The blanked source up to the position."""
    lines = source(position.path)
    last = lines[position.line - 1]
    return "\n".join([*lines[: position.line - 1], last[: index_of(last, position.col)]])


def enclosing(text: str) -> tuple[str, str]:
    """(the innermost bracket still open at the end of text, the text before it)."""
    closed = 0
    for index in range(len(text) - 1, -1, -1):
        if text[index] in CLOSERS:
            closed += 1
        elif text[index] in CLOSERS.values():
            if not closed:
                return text[index], text[:index]
            closed -= 1
    return "", ""


def is_parameter(position: Position) -> bool:
    bracket, head = enclosing(before(position))
    return bracket == "(" and not STATEMENT.search(head)


def is_own_member(position: Position, owner: str) -> bool:
    """The class GCC names declares the member itself, as a non-static one."""
    text = before(position)
    if re.search(r"\bstatic\b", re.split(r"[;{}]", text)[-1]):
        return False
    bracket, head = enclosing(text)
    declares = CLASS_HEAD.search(re.split(r"[;{}]", head)[-1])
    own_name = re.sub(r"<.*>$", "", owner).rpartition("::")[2]
    return bracket == "{" and declares is not None and declares["name"] == own_name


def in_the_app(path: str) -> bool:
    """The Windows app compiles this file."""
    platforms = path_platforms(path)
    return (path.startswith(ROOTS) and not path.startswith(NOT_IN_THE_APP)
            and (platforms is None or WINDOWS in platforms))


def accepted(function: str, warning: re.Match[str], declared: Position, hidden: Position | None, root: Path) -> bool:
    """MSVC compiles this one without a warning."""
    if CATCH.search(enclosing(before(declared))[1]):
        return True
    in_lambda = function.startswith("lambda function")
    if not warning["owner"]:
        if hidden is None:
            return in_lambda
        ours = hidden.path.is_relative_to(root)
        if warning["other"] == "a global declaration" and not ours:
            return True
        return in_lambda or (ours and TAG.search(before(hidden)) is not None)
    if in_lambda:
        return not is_parameter(declared) or (hidden is not None and is_own_member(hidden, warning["owner"]))
    return CONSTRUCTOR.match(function) is not None and is_parameter(declared)


def position(match: re.Match[str], build: Path) -> Position:
    return Position((build / match["path"]).resolve(), int(match["line"]), int(match["col"]))


def note_after(lines: list[str], index: int, build: Path) -> Position | None:
    """Where the hidden name is declared: the note before the next diagnostic."""
    for line in lines[index + 1 :]:
        if note := NOTE.match(line):
            return position(note, build)
        if ": warning: " in line or ": error: " in line or EDGE.match(line):
            break
    return None


def rejected(output: str, build: Path, root: Path) -> tuple[list[Hit], int]:
    """(what MSVC rejects, the number of -Wshadow warnings) in a build's output."""
    hits: set[Hit] = set()
    seen = 0
    function = ""
    lines = output.splitlines()
    for index, line in enumerate(lines):
        if EDGE.match(line):
            function = ""
        elif context := CONTEXT.match(line):
            function = context["function"] or ""
        elif warning := WARNING.match(line):
            seen += 1
            declared = position(warning, build)
            if not declared.path.is_relative_to(root):
                continue
            path = declared.path.relative_to(root).as_posix()
            if not in_the_app(path) or accepted(function, warning, declared, note_after(lines, index, build), root):
                continue
            owner = warning["owner"]
            code = "C4458" if owner else OTHER_CODES[warning["other"]]
            what = f"a member of {owner}" if owner else warning["other"]
            hits.add(Hit(path, declared.line, declared.col, code, f"'{warning['name']}' hides {what}"))
    return sorted(hits), seen


def problems(output: str, build: Path, root: Path) -> list[str]:
    """The lines to fail the lane with; empty when MSVC accepts the names."""
    hits, seen = rejected(output, build.resolve(), root.resolve())
    if not seen:
        # Constructor parameters alone give dozens, so none means the option is lost.
        return ["the build printed no -Wshadow warning: OBS_SHADOW_WARNINGS has no effect, so nothing was checked"]
    if not hits:
        return []
    return [
        "The Windows app build fails on these names: MSVC makes a name that hides another an error",
        "(C4456-C4459, #7804). PR CI does not build that app. Rename the new name:",
        *(f"  {hit}" for hit in hits),
    ]
