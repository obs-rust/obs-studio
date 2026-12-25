#!/usr/bin/env -S uv run --script
# pyright: strict
"""No cmocka case or target disappears without a ledger row (#7813).

    uv run ci/retired_c_tests.py                 # check this branch (./lint runs this)
    uv run ci/retired_c_tests.py --list [FILE]   # the cases and targets it reads

Compares the tree with the one the branch started from. A case is one
registration, `test/cmocka/test_x.c` plus the function's name (or the row's name
in a table of cases), and it exists while a target that a test runs compiles its
file. A case or target that is gone needs a row in
ci/retired-c-tests/<issue>.json. The format, and what this check leaves to the
reviewer: docs/rust-port/retired-c-tests.md.

A registration it cannot read is an error, never a case it skips.
"""

from __future__ import annotations

import argparse
import difflib
import functools
import json
import os
import posixpath
import re
import subprocess
import sys
from collections import Counter
from collections.abc import Iterable, Iterator, Mapping, Sequence
from dataclasses import dataclass, field
from enum import StrEnum
from pathlib import Path
from typing import cast

from live_c_ratchet import RatchetError, fields, git, load_json, string_list

ROOT = Path(__file__).resolve().parent.parent
LEDGER = "ci/retired-c-tests"
GRAPH = "test/cmocka/build/test-graph.d/"
DOC = "docs/rust-port/retired-c-tests.md"

LEDGER_NAME = re.compile(r"[1-9][0-9]*(?:-[a-z0-9]+)*")
C_FILE = re.compile(r"\.(?:c|cc|cpp|cxx|m|mm|h|hh|hpp)$")
IMPLEMENTATION = re.compile(r"\.(?:c|cc|cpp|cxx|m|mm)(?:\.h|\.hpp)?$")
CMAKE_FILE = re.compile(r"(?:^|/)CMakeLists\.txt$|\.cmake$")
TEST_DIRECTORIES = ("test/", "frontend/tests/")
# Declares or includes cmocka's own macros; registers nothing.
COMPAT_HEADER = "test/cmocka/cmocka-compat.h"

UNIT_TEST = re.compile(r"\b_?cmocka_unit_test\w*")
UNIT_TYPE = re.compile(r"\bCMUnitTest\b")
RUN_GROUP = re.compile(r"\b_?cmocka_run_group_tests\w*\s*\(")
INCLUDE = re.compile(r'^[ \t]*#[ \t]*(?:include|import)[ \t]*(["<])([^">\n]+)[">]', re.M)
DIRECTIVE = re.compile(r"^[ \t]*#(?:[^\n\\]|\\.)*(?:\\\n(?:[^\n\\]|\\.)*)*", re.M)
DEFINE = re.compile(r"[ \t]*#[ \t]*define[ \t]+(\w+)(?:\(([^)]*)\))?(.*)", re.S)
JOINED = re.compile(r'(?<!\\)"\s*"')  # between two string literals in a row
STRING = re.compile(r'"((?:\\.|[^"\\])*)"')
LITERAL = r'"(?:\\.|[^"\\\n])*"|\'(?:\\.|[^\'\\\n])*\''
OPEN = ("(", "[", "{")
CLOSE = (")", "]", "}")
BRACKET = re.compile(rf"{LITERAL}|[()\[\]{{}}]")
COMMA = re.compile(rf"{LITERAL}|[()\[\]{{}},]")
C_NOISE = re.compile(
    r"""//(?:[^\n\\]|\\\n|\\)*|/\*.*?(?:\*/|\Z)"""
    r"""|(?<!\w)(?:u8|[uUL])?R"(?P<raw>[^()\s\\]{0,16})\(.*?(?:\)(?P=raw)"|\Z)"""
    r"""|(?<=\d)'(?=\w)|"(?:\\[^\n]|\\|[^"\\\n])*"?|'(?:\\[^\n]|\\|[^'\\\n])*'?""",
    re.S,
)
MACRO_PART = re.compile(r'"(?:\\.|[^"\\\n])*"|(?P<paste>\s*##\s*)|(?P<quote>#\s*)?(?<!\w)(?P<name>[A-Za-z_]\w*)')
OWN_STRUCT = re.compile(r"\bstruct\s+(?:obs|gs|audio|video)_\w+\s*\{")


class LedgerError(RatchetError):
    """The tree or a ledger file is wrong; the message says how."""


# --- C text -----------------------------------------------------------------


def strip_comments(text: str) -> str:
    """`text` without comments or raw-string bodies; newlines stay, so line numbers hold.

    What platform_ifdef_ratchet.strip_comments returns, 20 times as fast: this
    script reads 13 MB of C.
    """

    def replace(match: re.Match[str]) -> str:
        found = match.group()
        if found[0] == "/":
            return ("" if found[1] == "/" else " ") + "\n" * found.count("\n")
        return '""' + "\n" * found.count("\n") if match.group("raw") is not None else found

    return C_NOISE.sub(replace, text.replace("\r\n", "\n"))


def closing(text: str, start: int) -> int:
    """Index of the bracket that closes the one at `start`, or -1."""
    depth = 0
    for match in BRACKET.finditer(text, start):
        char = match.group()
        if char in OPEN:
            depth += 1
        elif char in CLOSE:
            depth -= 1
            if depth == 0:
                return match.start()
    return -1


def split_arguments(text: str) -> list[str]:
    """`text` cut at its top-level commas; empty parts are dropped."""
    parts: list[str] = []
    start = depth = 0
    for match in COMMA.finditer(text):
        char = match.group()
        if char in OPEN:
            depth += 1
        elif char in CLOSE:
            depth -= 1
        elif char == "," and depth == 0:
            parts.append(text[start : match.start()].strip())
            start = match.end()
    return [part for part in (*parts, text[start:].strip()) if part]


@dataclass(frozen=True)
class Macro:
    parameters: tuple[str, ...] | None
    body: str


def expand(text: str, macros: Mapping[str, Macro], depth: int = 0) -> str:
    """`text` with this file's own macros expanded, `#` and `##` included."""
    if not macros or depth > 8:
        return text
    out: list[str] = []
    index = 0
    token = re.compile(rf"{LITERAL}|\b(?:{'|'.join(macros)})\b")
    while match := token.search(text, index):
        out.append(text[index : match.start()])
        index = match.end()
        macro = macros.get(match.group())
        if macro is None:
            out.append(match.group())
            continue
        body = macro.body
        if macro.parameters is not None:
            opening = re.compile(r"\s*\(").match(text, index)
            end = closing(text, opening.end() - 1) if opening else -1
            if opening is None or end < 0:
                out.append(match.group())
                continue
            values = dict(zip(macro.parameters, split_arguments(text[opening.end() : end]), strict=False))
            index = end + 1

            def substitute(part: re.Match[str], values: Mapping[str, str] = values) -> str:
                if part.group("paste"):
                    return ""
                if part.group("name") not in values:
                    return part.group()
                value = values[part.group("name")]
                return json.dumps(value) if part.group("quote") else value

            body = MACRO_PART.sub(substitute, body)
        inner = {name: other for name, other in macros.items() if name != match.group()}
        out.append(expand(body, inner, depth + 1))
    out.append(text[index:])
    return "".join(out)


def squash(text: str) -> str:
    return " ".join(text.split())


@dataclass(frozen=True)
class CFile:
    """What one C file registers and includes."""

    # name -> its function, or a table row's text
    cases: Mapping[str, str] = field(default_factory=dict[str, str])
    includes: tuple[str, ...] = ()
    own_layouts: bool = False


class Reader:
    """Reads the registrations of one C file, or says which it cannot read."""

    def __init__(self, path: str, text: str) -> None:
        self.path = path
        self.stripped = strip_comments(text)
        self.macros: dict[str, Macro] = {}
        for directive in DIRECTIVE.finditer(self.stripped):
            if define := DEFINE.match(directive.group().replace("\\\n", " ")):
                parameters = define.group(2)
                self.macros[define.group(1)] = Macro(
                    None if parameters is None else tuple(split_arguments(parameters)), define.group(3).strip()
                )
        self.code = DIRECTIVE.sub(lambda match: "\n" * match.group().count("\n"), self.disabled_removed())
        self.cases: Counter[str] = Counter()
        self.functions: dict[str, str] = {}

    def disabled_removed(self) -> str:
        """The text without `#if 0` blocks. Every other condition counts as true."""
        if not re.search(r"^\s*#\s*if\s+0\b", self.stripped, re.M):
            return self.stripped
        out: list[str] = []
        stack: list[bool] = []  # per open #if: is this branch disabled
        for line in self.stripped.split("\n"):
            if re.match(r"\s*#\s*if", line):
                stack.append(re.match(r"\s*#\s*if\s+0\s*$", line) is not None)
            elif re.match(r"\s*#\s*(?:else|elif)", line) and stack:
                stack[-1] = False
            elif re.match(r"\s*#\s*endif", line) and stack:
                stack.pop()
            out.append("" if any(stack) else line)
        return "\n".join(out)

    def refuse(self, index: int, why: str) -> LedgerError:
        line = self.code.count("\n", 0, index) + 1
        text = self.code.split("\n")[line - 1].strip()
        return LedgerError(f"{self.path}:{line}: {why}: {text}\n  Teach ci/retired_c_tests.py this form.")

    def body(self, function: str) -> str:
        pattern = re.compile(rf"\b{re.escape(function)}\s*\(")
        # As written, else as the file's macros define it.
        for code in (self.code, self.expanded):
            for match in pattern.finditer(code):
                end = closing(code, match.end() - 1)
                brace = re.compile(r"\s*\{").match(code, end + 1) if end > 0 else None
                if brace and (close := closing(code, brace.end() - 1)) > 0:
                    return squash(code[brace.end() : close])
        return function if re.search(r"\W", function) else ""  # a table row, or not found

    @functools.cached_property
    def expanded(self) -> str:
        return expand(self.code, self.macros)

    def add(self, name: str, function: str) -> None:
        self.cases[name] += 1
        # The same function with another setup or state is a case of its own.
        key = name if self.cases[name] == 1 else f"{name}#{self.cases[name]}"
        self.functions[key] = function

    def entry(self, text: str, index: int) -> None:
        """One element of a CMUnitTest array."""
        if text.startswith("{"):  # {.name = "a", .test_func = f} or {"a", f}
            members = split_arguments(text[1:-1])
            name = re.fullmatch(r'(?:\.\s*name\s*=\s*)?"((?:\\.|[^"\\])*)"', JOINED.sub("", members[0])) if members else None
            function = re.fullmatch(r"(?:\.\s*test_func\s*=\s*)?(\w+)", members[1]) if len(members) > 1 else None
            if name is None or function is None:
                raise self.refuse(index, "cannot read this cmocka registration")
            self.add(name.group(1), function.group(1))
            return
        arguments = self.call(text, index)
        name_ = arguments[0]
        if re.match(r"&\s*\w+\s*\[", arguments[-1]):
            # One element of a table by its index: tell them apart by it.
            name_ += ":" + squash(arguments[-1]).lstrip("& ")
        self.add(name_, arguments[0])

    def call(self, text: str, index: int) -> list[str]:
        """The arguments of the one cmocka_unit_test*() that `text` is."""
        call = re.compile(r"\s*_?cmocka_unit_test\w*\s*\(").match(text)
        end = closing(text, call.end() - 1) if call else -1
        arguments = split_arguments(text[call.end() : end]) if call and end > 0 else []
        if not arguments or text[end + 1 :].strip() or not re.fullmatch(r"\w+", arguments[0]):
            raise self.refuse(index, "cannot read this cmocka registration")
        return arguments

    def table(self, arguments: list[str], index: int) -> None:
        """`cmocka_unit_test_prestate(run_case, &cases[i])`: a case per table row."""
        pointer = re.fullmatch(r"&\s*(\w+)\s*\[\s*\w+\s*\]", arguments[-1])
        name = pointer.group(1) if pointer else ""
        start = re.search(rf"\b{name}\s*\[[^\]]*\]\s*=\s*\{{", self.code) if name else None
        if start is None:
            raise self.refuse(index, "cannot find the table of cases")
        end = closing(self.code, start.end() - 1)
        for row in split_arguments(expand(self.code[start.end() : end], self.macros)):
            strings = STRING.search(JOINED.sub("", row))
            if strings is None:
                raise self.refuse(start.start(), f"a row of `{name}` has no string that names its case")
            self.add(strings.group(1), squash(row))

    def read(self) -> CFile:
        includes = tuple(f"{match.group(1)}{match.group(2)}" for match in INCLUDE.finditer(self.stripped))
        used: list[range] = []
        for declared in UNIT_TYPE.finditer(self.code):
            if not any(declared.start() in span for span in used):
                used.append(self.declaration(declared))
        for name in self.registering_names().finditer(self.code):
            if not any(name.start() in span for span in used):
                raise self.refuse(name.start(), "cannot read this cmocka registration")
        if (group := RUN_GROUP.search(self.code)) and not self.cases:
            raise self.refuse(group.start(), "runs a group of cases, but none was found")
        return CFile(self.functions, includes, OWN_STRUCT.search(self.code) is not None)

    def registering_names(self) -> re.Pattern[str]:
        """cmocka_unit_test*, and this file's macros that expand to it."""
        pattern = UNIT_TEST
        names: set[str] = set()
        while more := {name for name, macro in self.macros.items() if pattern.search(macro.body)} - names:
            names |= more
            pattern = re.compile("|".join([UNIT_TEST.pattern, *(rf"\b{name}\b" for name in sorted(names))]))
        return pattern

    def declaration(self, declared: re.Match[str]) -> range:
        """Reads the CMUnitTest variable declared here; returns the text it covers."""
        rest = self.code[declared.end() :]
        array = re.match(r"\s*\w+\s*\[(?:[^\[\]]|\[[^\[\]]*\])*\]\s*(?:=\s*(\{)|(;))", rest)
        single = re.match(r"\s*\w+\s*=\s*([^;]*);", rest)
        if array and array.group(1):
            start = declared.end() + array.end() - 1
            end = closing(self.code, start)
            for entry in split_arguments(expand(self.code[start + 1 : end], self.macros)):
                self.entry(entry, start)
            return range(declared.start(), end)
        if array:  # filled in a loop, from the `single` form below
            return range(declared.start(), declared.end() + array.end())
        if single:
            self.table(self.call(expand(single.group(1), self.macros), declared.start()), declared.start())
            return range(declared.start(), declared.end() + single.end())
        raise self.refuse(declared.start(), "cannot read this CMUnitTest")


@functools.lru_cache(maxsize=None)
def read_c(path: str, text: str) -> CFile:
    if path != COMPAT_HEADER and (UNIT_TYPE.search(text) or UNIT_TEST.search(text)):
        return Reader(path, text).read()
    stripped = strip_comments(text)
    includes = tuple(f"{match.group(1)}{match.group(2)}" for match in INCLUDE.finditer(stripped))
    return CFile({}, includes, OWN_STRUCT.search(stripped) is not None)


# --- One tree ---------------------------------------------------------------


@dataclass(frozen=True, order=True)
class Case:
    file: str
    name: str

    def __str__(self) -> str:
        return f"{self.file}: {self.name}"


@dataclass(frozen=True)
class Target:
    name: str
    origin: str
    sources: frozenset[str]
    libraries: frozenset[str]

    @property
    def production(self) -> frozenset[str]:
        """The C it compiles that is not test code."""
        return frozenset(source for source in self.sources if not source.startswith(TEST_DIRECTORIES))

    @property
    def rust_static(self) -> bool:
        return "libobs_rust-static" in self.libraries

    @property
    def c_reference(self) -> bool:
        return any("c-reference" in library for library in self.libraries)


class Tree:
    """The test files of one commit, or of the working tree."""

    def __init__(self, paths: frozenset[str], texts: Mapping[str, str]) -> None:
        self.paths = paths
        self.texts = texts
        self.test_names = frozenset(posixpath.basename(path) for path in texts)
        self.targets = self.read_targets()
        self.runners: dict[Case, list[str]] = {}
        self.target_cases: dict[str, frozenset[Case]] = {}
        for target in self.targets.values():
            cases = frozenset(case for source in target.sources for file in self.closure(source) for case in self.cases(file))
            self.target_cases[target.name] = cases
            for case in cases:
                self.runners.setdefault(case, []).append(target.name)

    def cases(self, file: str) -> Iterator[Case]:
        if file in self.texts:
            for name in read_c(file, self.texts[file]).cases:
                yield Case(file, name)

    def body(self, case: Case) -> str:
        text = self.texts[case.file]
        return Reader(case.file, text).body(read_c(case.file, text).cases[case.name])

    def not_run(self) -> list[Case]:
        """Registered cases in files that no test runs."""
        return sorted(
            case for file in self.texts if C_FILE.search(file) for case in self.cases(file) if case not in self.runners
        )

    def resolve(self, includer: str, name: str) -> str | None:
        for base in (posixpath.dirname(includer), "", "test/cmocka", "libobs", "frontend", "libobs/util"):
            path = posixpath.normpath(posixpath.join(base, name))
            if path in self.paths:
                return path
        return None

    def closure(self, source: str) -> set[str]:
        """`source` and the test files it includes."""
        seen: set[str] = set()
        pending = [source]
        while pending:
            file = pending.pop()
            if file in seen or file not in self.texts:
                continue
            seen.add(file)
            for include in read_c(file, self.texts[file]).includes:
                if posixpath.basename(include[1:]) not in self.test_names:
                    continue
                target = self.resolve(file, include[1:])
                if target and target.startswith(TEST_DIRECTORIES):
                    pending.append(target)
        return seen

    # Targets: graph fragments and add_executable() calls.

    def read_targets(self) -> dict[str, Target]:
        found: dict[str, Target] = {}
        for path, text in self.texts.items():
            if path.startswith(GRAPH) and path.endswith(".json"):
                targets = read_graph(path, text)
            elif CMAKE_FILE.search(path):
                targets = self.read_cmake(path, text)
            else:
                continue
            for target in targets:
                # The same name in two files: branches for two hosts.
                key = target.name if "$" not in target.name else f"{path}:{target.name}"
                old = found.get(key)
                found[key] = Target(
                    key,
                    target.origin,
                    target.sources | (old.sources if old else frozenset[str]()),
                    target.libraries | (old.libraries if old else frozenset[str]()),
                )
        return found

    def cmake_path(self, cmake: str, token: str) -> str | None:
        directory = posixpath.dirname(cmake)
        rooted = re.match(r"\$\{(?:CMAKE_SOURCE_DIR|PROJECT_SOURCE_DIR)\}/(.*)", token)
        if rooted:
            candidates = [rooted.group(1)]
        else:
            name = re.sub(r"^\$\{CMAKE_CURRENT_(?:LIST|SOURCE)_DIR\}/", "", token)
            if "$" in name:
                return None
            # tests.d fragments are included into their parent's scope.
            candidates = [posixpath.join(directory, name), posixpath.join(posixpath.dirname(directory), name)]
        return next((path for path in map(posixpath.normpath, candidates) if path in self.paths), None)

    def read_cmake(self, path: str, text: str) -> list[Target]:
        code = re.sub(r"#[^\n]*", "", text)
        sources: dict[str, set[str]] = {}
        libraries: dict[str, set[str]] = {}
        tested: set[str] = set()
        for call in re.finditer(r"\b(add_executable|target_sources|target_link_libraries|\w*add_\w*test\w*)\s*\(", code):
            end = closing(code, call.end() - 1)
            words = [word.strip('"') for word in re.findall(r'"[^"]*"|[^\s"]+', code[call.end() : end])]
            if not words:
                continue
            if call.group(1) == "add_executable":
                sources.setdefault(words[0], set())
            if call.group(1) in ("add_executable", "target_sources"):
                resolved = {found for word in words[1:] if (found := self.cmake_path(path, word))}
                sources.setdefault(words[0], set()).update(resolved)
            elif call.group(1) == "target_link_libraries":
                libraries.setdefault(words[0], set()).update(words[1:])
            else:
                # The target's name, ${CMAKE_CURRENT_BINARY_DIR}/name or $<TARGET_FILE:name>.
                tested.update(name for word in words for name in re.findall(r"\$\{\w+\}|[\w-]+", word))
        return [
            Target(name, path, frozenset(files), frozenset(libraries.get(name, ())))
            for name, files in sources.items()
            if name in tested and any(file.startswith(TEST_DIRECTORIES) for file in files)
        ]


@functools.lru_cache(maxsize=None)
def read_graph(path: str, text: str) -> list[Target]:
    """The targets of one graph fragment that one of its tests runs."""

    def words(value: object, key: str) -> frozenset[str]:
        items = cast(list[object], value) if isinstance(value, list) else []
        named = [cast(dict[str, object], item).get(key) if isinstance(item, dict) else item for item in items]
        if not isinstance(value, list) or not all(isinstance(name, str) for name in named):
            raise LedgerError(f"{path}: cannot read {value!r}")
        return frozenset(cast(list[str], named))

    try:
        top = fields(json.loads(text), path, ("schema", "targets", "tests"))
    except ValueError as error:
        raise LedgerError(f"{path}: {error}") from error
    run: set[object] = set()
    for test in objects(top.get("tests", {}), f"{path}: tests").values():
        run.add(objects(test, path).get("target"))
    found: list[Target] = []
    for name, value in objects(top.get("targets", {}), f"{path}: targets").items():
        target = objects(value, f"{path}: {name}")
        if name in run:
            found.append(
                Target(name, path, words(target.get("sources"), "path"), words(target.get("libraries", []), "name"))
            )
    return found


def objects(value: object, where: str) -> dict[str, object]:
    if not isinstance(value, dict):
        raise LedgerError(f"{where}: expected an object")
    return cast(dict[str, object], value)


# --- The two trees ----------------------------------------------------------


def relevant(path: str) -> bool:
    if path.startswith(TEST_DIRECTORIES):
        return bool(C_FILE.search(path) or CMAKE_FILE.search(path) or path.startswith(GRAPH))
    return False


def lines(root: Path, *args: str) -> list[str]:
    return [line for line in git(root, *args, "-z").decode().split("\0") if line]


def working_tree(root: Path) -> Tree:
    listed = lines(root, "ls-files", "--cached", "--others", "--exclude-standard")
    paths = frozenset(path for path in listed if os.path.isfile(f"{root}/{path}"))
    elsewhere = subprocess.run(
        ["git", "grep", "--untracked", "-lzE", r"cmocka_unit_test|CMUnitTest", "--", "*.c", "*.h", "*.cpp", "*.hpp",
         "*.m", "*.mm", "*.cc", "*.cxx", "*.hh", *(f":!{directory}" for directory in TEST_DIRECTORIES)],
        cwd=root, capture_output=True, check=False,
    )  # fmt: skip
    if elsewhere.returncode > 1:
        raise LedgerError(f"git grep: {elsewhere.stderr.decode(errors='replace').strip()}")
    wanted = {path for path in paths if relevant(path)} | set(filter(None, elsewhere.stdout.decode().split("\0")))
    return Tree(paths, {path: (root / path).read_text(encoding="utf-8", errors="replace") for path in sorted(wanted)})


def commit_tree(root: Path, commit: str, now: Tree) -> Tree:
    """The tree of `commit`; files that did not change since come from `now`."""
    paths = frozenset(lines(root, "ls-tree", "-r", "--name-only", commit))
    changed = {*lines(root, "diff", "--no-renames", "--name-only", commit), *(now.paths - paths)}
    texts = {path: text for path, text in now.texts.items() if path not in changed and path in paths}
    read = sorted(path for path in changed & paths if relevant(path) or C_FILE.search(path))
    if read:
        request = "".join(f"{commit}:{path}\n" for path in read).encode()
        result = subprocess.run(["git", "cat-file", "--batch"], cwd=root, input=request, capture_output=True, check=False)
        if result.returncode:
            raise LedgerError(f"git cat-file: {result.stderr.decode(errors='replace').strip()}")
        offset = 0
        for path in read:
            header = result.stdout.index(b"\n", offset)
            words = result.stdout[offset:header].split()
            if words[1:2] != [b"blob"]:
                raise LedgerError(f"git cat-file: cannot read {path} at {commit}")
            size = int(words[2])
            text = result.stdout[header + 1 : header + 1 + size].decode(errors="replace").replace("\r\n", "\n")
            offset = header + size + 2
            if relevant(path) or UNIT_TEST.search(text) or UNIT_TYPE.search(text):
                texts[path] = text
    return Tree(paths, texts)


def event_base(root: Path) -> str | None:
    """The commit a CI run compares with.

    The checkout is one commit deep, so there is no merge base to compute. A
    merge-queue run starts from its group's base, which can hold PRs that are
    not on master yet; a push from the commit it replaced. A pull request's
    merge commit starts from its first parent (the event's `before` is the
    PR's old head). A shallow commit still names its parents.
    """
    path = os.environ.get("GITHUB_EVENT_PATH", "")
    if os.environ.get("GITHUB_ACTIONS") != "true" or not path:
        return None
    event = objects(load_json(Path(path)), path)
    if "merge_group" in event:
        commit = objects(event["merge_group"], path).get("base_sha")
    else:
        commit = None if "pull_request" in event else event.get("before")
    if not isinstance(commit, str) or not re.fullmatch(r"[0-9a-f]{40}", commit) or not commit.strip("0"):
        raw = git(root, "cat-file", "commit", "HEAD").decode(errors="replace").split("\n\n")[0]
        parents = re.findall(r"^parent ([0-9a-f]{40})$", raw, re.M)
        if not parents:
            raise LedgerError("HEAD has no parent to compare with")
        commit = cast(str, parents[0])
    present = subprocess.run(["git", "cat-file", "-e", f"{commit}^{{commit}}"], cwd=root, capture_output=True, check=False)
    if present.returncode:
        git(root, "fetch", "-q", "--no-tags", "--depth=1", "origin", commit)
    return commit


def base_commit(root: Path, ref: str | None) -> str:
    if ref is None and (commit := event_base(root)):
        return commit
    return git(root, "merge-base", "HEAD", ref or "origin/master").decode().strip()


# --- The ledger -------------------------------------------------------------


class Kind(StrEnum):
    PRIVATE_FIELD = "private-field"
    PRIVATE_FUNCTION = "private-function"
    C_ONLY_TWIN = "c-only-twin"
    FEATURE_REMOVED = "feature-removed"  # the maintainer removed what it tested; never for a port


@dataclass(frozen=True)
class Check:
    """One thing the C case checked, and what checks it now."""

    what: str
    rust_tests: tuple[str, ...]
    layout_only: str


@dataclass(frozen=True)
class Row:
    ledger: str
    gone: Case | str  # a case, or the name of a target
    kind: Kind
    checks: tuple[Check, ...]
    guards: str
    twin: str = ""  # c-only-twin: the target that keeps the cases
    decided: str = ""  # feature-removed: the issue or PR with the decision
    removed: str = ""  # feature-removed: what was removed

    def __str__(self) -> str:
        return f"{self.ledger}: {self.gone}"


def text_of(value: object, where: str) -> str:
    if not isinstance(value, str) or not value.strip():
        raise LedgerError(f"{where}: expected text")
    return value.strip()


def read_check(value: object, where: str) -> Check:
    found = fields(value, where, ("check", "rust_tests", "layout_only"))
    if ("rust_tests" in found) == ("layout_only" in found):
        raise LedgerError(f"{where}: give rust_tests, or layout_only with the reason, and not both")
    tests = tuple(string_list(found["rust_tests"], f"{where}: rust_tests")) if "rust_tests" in found else ()
    if "rust_tests" in found and not tests:
        raise LedgerError(f"{where}: rust_tests is empty")
    reason = text_of(found["layout_only"], f"{where}: layout_only") if "layout_only" in found else ""
    return Check(text_of(found.get("check"), f"{where}: check"), tests, reason)


def issue_of(value: object, where: str) -> str:
    found = text_of(value, where)
    if not re.fullmatch(r"(?:[\w.-]+/[\w.-]+)?#[1-9][0-9]*", found):
        raise LedgerError(f"{where} must be an issue or PR, such as #1234")
    return found


def read_gone(found: Mapping[str, object], where: str) -> Case | str:
    if "target" in found and not {"file", "case"} & set(found):
        return text_of(found["target"], f"{where}: target")
    if "target" not in found and {"file", "case"} <= set(found):
        return Case(text_of(found["file"], f"{where}: file"), text_of(found["case"], f"{where}: case"))
    raise LedgerError(f"{where}: name a file and case, or a target")


def read_row(value: object, ledger: str, where: str) -> Row:
    names = ("file", "case", "target", "kind", "checks", "guards", "twin", "decided", "removed")
    found = fields(value, where, names)
    gone = read_gone(found, where)
    try:
        kind = Kind(text_of(found.get("kind"), f"{where}: kind"))
    except ValueError as error:
        raise LedgerError(f"{where}: kind must be one of {', '.join(Kind)}") from error
    guards = issue_of(found["guards"], f"{where}: guards") if "guards" in found else ""
    if kind is Kind.FEATURE_REMOVED:
        if {"checks", "twin"} & set(found):
            raise LedgerError(f"{where}: feature-removed takes no checks or twin")
        decided = issue_of(found.get("decided"), f"{where}: decided")
        return Row(ledger, gone, kind, (), guards, decided=decided, removed=text_of(found.get("removed"), f"{where}: removed"))
    if {"decided", "removed"} & set(found):
        raise LedgerError(f"{where}: only feature-removed has decided and removed")
    if kind is Kind.C_ONLY_TWIN:
        if isinstance(gone, Case) or "checks" in found:
            raise LedgerError(f"{where}: c-only-twin is for a target whose twin keeps the cases: give target and twin")
        return Row(ledger, gone, kind, (), guards, twin=text_of(found.get("twin"), f"{where}: twin"))
    if "twin" in found:
        raise LedgerError(f"{where}: only c-only-twin has a twin")
    return Row(ledger, gone, kind, read_checks(found.get("checks"), where), guards)


def read_checks(value: object, where: str) -> tuple[Check, ...]:
    if not isinstance(value, list) or not value:
        raise LedgerError(f"{where}: checks must list what the case checked")
    return tuple(read_check(item, f"{where}: check {n}") for n, item in enumerate(cast(list[object], value), 1))


def read_ledger(name: str, value: object) -> list[Row]:
    stem = Path(name).stem
    if not LEDGER_NAME.fullmatch(stem):
        raise LedgerError(f"{name}: name the file after the issue: 7713.json, or 7713-<word>.json for a second PR")
    rows = fields(value, name, ("rows",)).get("rows")
    if not isinstance(rows, list) or not rows:
        raise LedgerError(f"{name}: rows must be a list with at least one row")
    return [read_row(row, name, f"{name}: row {n}") for n, row in enumerate(cast(list[object], rows), 1)]


def load_rows(root: Path) -> dict[Case | str, Row]:
    found: dict[Case | str, Row] = {}
    for path in sorted((root / LEDGER).glob("*")):
        if path.suffix != ".json":
            raise LedgerError(f"{path}: only <issue>.json files belong here")
        for row in read_ledger(path.relative_to(root).as_posix(), load_json(path)):
            if row.gone in found:
                raise LedgerError(f"{row}: is also in {found[row.gone].ledger}")
            found[row.gone] = row
    return found


def base_rows(root: Path, commit: str) -> frozenset[Case | str]:
    found: set[Case | str] = set()
    for name in lines(root, "ls-tree", "--name-only", commit, f"{LEDGER}/"):
        found.update(row.gone for row in read_ledger(name, json.loads(git(root, "show", f"{commit}:{name}"))))
    return frozenset(found)


# --- Rust tests -------------------------------------------------------------

RUST_NOISE = re.compile(
    r"""(?P<line>//[^\n]*)|(?P<block>/\*)|\bb?r(?P<hash>\#*)".*?"(?P=hash)|b?"(?:\\.|[^"\\])*"|b?'(?:\\[^\n]{1,10}?|[^\\'\n])'""",
    re.S,
)
RUST_TOKEN = re.compile(
    r"\bmacro_rules!\s*\w+\s*(?P<macro>[{(\[])|\bmod\s+(?P<mod>\w+)\s*\{|\bfn\s+(?:r\#)?(?P<fn>\w+)|(?P<attribute>\#\s*\[)|(?P<punct>[{};])"
)


def strip_rust(text: str) -> str:
    """Without comments (block comments nest) and without what strings hold."""
    out: list[str] = []
    index = 0
    while match := RUST_NOISE.search(text, index):
        out.append(text[index : match.start()])
        index = match.end()
        if match.group("block"):
            depth = 1
            while depth and (mark := re.compile(r"/\*|\*/").search(text, index)):
                depth += 1 if mark.group() == "/*" else -1
                index = mark.end()
            if depth:
                index = len(text)
        elif not match.group("line"):
            out.append('""')
    out.append(text[index:])
    return "".join(out)


@functools.lru_cache(maxsize=None)
def rust_tests(text: str) -> Mapping[str, bool]:
    """Test functions, as inline module path and name -> is it ignored.

    Finds them inside `mod` blocks and macro calls such as proptest!. A test
    whose name a macro_rules! definition makes is not found.
    """
    code = strip_rust(text)
    found: dict[str, bool] = {}
    modules: list[str | None] = []
    attributes: list[str] = []
    index = 0
    while token := RUST_TOKEN.search(code, index):
        index = token.end()
        if token.group("macro"):
            index = max(closing(code, index - 1), index)
        elif token.group("attribute"):
            end = closing(code, index - 1)
            attributes.append(code[index:end].strip())
            index = max(end, index)
        elif token.group("fn"):
            if any(re.match(r"(?:\w+::)*test\b", attribute) for attribute in attributes):
                name = "::".join([*filter(None, modules), cast(str, token.group("fn"))])
                found[name] = any(re.match(r"ignore\b", attribute) for attribute in attributes)
            attributes = []
        else:
            attributes = []
            if token.group("mod"):
                modules.append(cast(str, token.group("mod")))
            elif token.group("punct") == "{":
                modules.append(None)
            elif token.group("punct") == "}" and modules:
                modules.pop()
    return found


def rust_test_error(root: Path, name: str) -> str:
    """Why `rust/obs-core/tests/obs_core/view.rs::a_test` names no test, or ""."""
    file, _, test = name.partition("::")
    path = root / file
    if not test or not file.startswith("rust/") or not file.endswith(".rs") or ".." in file:
        return "write it as rust/<crate>/<path>.rs::<test>, with its inline modules: file.rs::tests::name"
    if not path.is_file():
        return f"there is no {file}"
    tests = rust_tests(path.read_text(encoding="utf-8"))
    matches = [found for found in tests if found == test or found.endswith(f"::{test}")]
    if not matches:
        return "no #[test] function has this name there (a name that a macro_rules! macro builds is not supported)"
    if len(matches) > 1 and test not in matches:
        return f"is ambiguous: {', '.join(matches)}"
    return "is #[ignore]d" if tests[test if test in matches else matches[0]] else ""


# --- The check --------------------------------------------------------------


def find_moves(before: Tree, now: Tree, gone: Iterable[Case]) -> dict[Case, Case]:
    """Gone case -> the new case that is the same test, renamed or moved."""
    added = sorted(set(now.runners) - set(before.runners))
    moves: dict[Case, Case] = {}

    def body(tree: Tree, case: Case) -> str:
        return re.sub(rf"\b{re.escape(case.name)}\b", "@", tree.body(case))

    def same(old: Case, new: Case) -> bool:
        a, b = body(before, old), body(now, new)
        if not a or not b:
            return False
        if old.name == new.name:
            return a == b or difflib.SequenceMatcher(None, a.split(), b.split(), autojunk=False).ratio() >= 0.6
        # A short body, such as one call of a helper, says little across files.
        return a == b and (old.file == new.file or len(a) >= 80)

    for exact in (True, False):
        for old in gone:
            if old in moves:
                continue
            for new in added:
                if new not in moves.values() and (old.name == new.name or not exact) and same(old, new):
                    moves[old] = new
                    break
    return moves


def renamed_target(before: Tree, now: Tree, old: Target, moves: Mapping[Case, Case]) -> str | None:
    """The new target that does what `old` did, under another name."""
    cases = frozenset(moves.get(case, case) for case in before.target_cases[old.name])
    for name, new in now.targets.items():
        if name in before.targets or new.libraries != old.libraries:
            continue
        if cases == now.target_cases[name] if cases else old.sources == new.sources:
            return name
    return None


# Part of the repository, or a CMake variable that may hold one that is.
INTERNAL_LIBRARY = re.compile(
    r"OBS::(?!(?:libobs|caption|w32-pthreads|native-test-[\w-]+)$).*|libobs_rust-static|(?!\$\{CMOCKA_LIBRARIES\}$).*\$.*"
)


OUTSIDE = (*TEST_DIRECTORIES, "deps/")


@dataclass(frozen=True)
class Headers:
    public: frozenset[str]  # paths of what libobs installs
    private: frozenset[str]  # names of the repository's other headers


def read_headers(tree: Tree, root: Path, commit: str) -> Headers:
    """From the CMake files of libobs and the tree's paths."""
    found: set[str] = set()
    for path in ("libobs/CMakeLists.txt", "libobs/cmake/os-macos.cmake", "libobs/cmake/os-windows.cmake"):
        if path in tree.paths:
            text = git(root, "show", f"{commit}:{path}").decode(errors="replace")
            found.update(f"libobs/{name}" for name in re.findall(r"^\s*(?:[^#\n]*\s)?([\w/-]+\.(?:h|hpp))\)?\s*$", text, re.M))
    private = {posixpath.basename(path) for path in tree.paths if C_FILE.search(path) and not path.startswith(OUTSIDE)}
    # <signal.h> is the system's, not libobs/callback/signal.h.
    return Headers(frozenset(found), frozenset(private - {posixpath.basename(path) for path in found}))


def private_evidence(tree: Tree, case: Case, headers: Headers) -> str:
    """Why `case` may test private code, or "" if it clearly cannot."""
    for name in tree.runners[case]:
        target = tree.targets[name]
        if "OBS::libobs" not in target.libraries:
            return f"{name} does not link libobs"
        if target.production:
            return f"{name} compiles {min(target.production)}"
        if internal := [library for library in sorted(target.libraries) if INTERNAL_LIBRARY.fullmatch(library)]:
            return f"{name} links {internal[0]}"
        for file in sorted(set[str]().union(*(tree.closure(source) for source in target.sources))):
            if why := private_file(tree, file, headers):
                return why
    return ""


def private_file(tree: Tree, file: str, headers: Headers) -> str:
    parsed = read_c(file, tree.texts[file])
    if parsed.own_layouts:
        return f"{file} declares a libobs struct of its own"
    for include in parsed.includes:
        path = tree.resolve(file, include[1:])
        if path:
            private = path not in headers.public and not path.startswith(OUTSIDE)
        else:  # found through an include directory: generated, or a header of the repository
            private = include[0] == '"' or posixpath.basename(include[1:]) in headers.private
        if private:
            return f"{file} includes {path or include[1:]}"
    return ""


def websocket(tree: Tree, names: Iterable[str]) -> bool:
    for name in names:
        target = tree.targets[name]
        files = set[str]().union(*(tree.closure(source) for source in target.sources))
        used = [*target.sources, *target.libraries, *(i for file in files for i in read_c(file, tree.texts[file]).includes)]
        if any("obs-websocket" in text for text in used) or posixpath.basename(name).startswith("test_ws_"):
            return True
    return False


def twin_error(before: Tree, now: Tree, old: Target, twin_name: str) -> str:
    """Why `twin_name` does not take over from `old`, or ""."""
    twin = now.targets.get(twin_name)
    if twin is None:
        return f"there is no target {twin_name}"
    if lost := {case for case in before.target_cases[old.name]} - now.target_cases[twin_name]:
        return f"{twin_name} does not run {min(lost)}"
    includes = {i for s in old.sources for f in before.closure(s) for i in read_c(f, before.texts[f]).includes}
    if not (old.production or old.c_reference or any(i.endswith((".c.h", ".m.h", ".c")) for i in includes)):
        return f"{old.name} compiles no C, so it already runs hybrid libobs: keep it"
    if twin.c_reference or (old.rust_static and not twin.rust_static):
        return f"{twin_name} is the one that runs the old C"
    drops = old.production - twin.production or old.c_reference or (twin.rust_static and not old.rust_static)
    return "" if drops else f"{twin_name} compiles the same C: {', '.join(sorted(old.production))}"


@dataclass
class Report:
    errors: list[str] = field(default_factory=list[str])
    notes: list[str] = field(default_factory=list[str])


def compare(root: Path, commit: str, before: Tree, now: Tree) -> Report:  # noqa: C901
    report = Report()
    rows = load_rows(root)
    old_rows = base_rows(root, commit)
    gone = sorted(set(before.runners) - set(now.runners))
    moves = find_moves(before, now, [case for case in gone if case not in rows])
    report.notes += [f"moved, not retired: {old} -> {new}" for old, new in moves.items()]
    lost: set[Case | str] = {case for case in gone if case not in moves}
    # A target with no case left to run is covered by the rows and moves of its cases.
    for name, target in before.targets.items():
        if name in now.targets:
            continue
        if new := renamed_target(before, now, target, moves):
            report.notes.append(f"renamed, not retired: {name} -> {new}")
            continue
        cases = before.target_cases[name]
        if not cases or any(case in now.runners for case in cases):
            lost.add(name)

    headers: Headers | None = None
    for thing in sorted(lost, key=str):
        row = rows.get(thing)
        if row is None:
            report.errors.append(f"{thing}: gone, and no row in {LEDGER}/ says why")
        elif websocket(before, before.runners[thing] if isinstance(thing, Case) else [thing]):
            report.errors.append(f"{row}: an obs-websocket test cannot be retired")
        elif isinstance(thing, str) and before.target_cases[thing] and row.kind is not Kind.C_ONLY_TWIN:
            report.errors.append(f"{row}: another target still runs its cases, so its kind is {Kind.C_ONLY_TWIN}")
        elif row.kind is Kind.FEATURE_REMOVED:
            report.notes.append(
                f"{thing}: removed with its feature in {row.decided} ({row.removed}). Reviewer: was that decided there, "
                "and is the code gone from both the C and the Rust side? A port never uses this kind."
            )
        elif isinstance(thing, str):
            if row.kind is Kind.C_ONLY_TWIN and (why := twin_error(before, now, before.targets[thing], row.twin)):
                report.errors.append(f"{row}: {why}")
        else:
            headers = headers or read_headers(before, root, commit)
            why = private_evidence(before, thing, headers)
            if not why:
                report.errors.append(
                    f"{row}: a test of the public API cannot be retired: it includes only installed headers and "
                    "links only libobs. If it compiles old C, point it at hybrid libobs."
                )
            else:
                report.notes.append(f"{thing}: {why}. Reviewer: does this case itself need private code?")

    for thing, row in rows.items():
        if thing in now.runners or thing in now.targets:
            report.errors.append(f"{row}: still there, so it is not retired")
        elif thing not in lost and thing not in old_rows:
            report.errors.append(f"{row}: this branch removes no such case or target")
        for check in row.checks:
            for name in check.rust_tests:
                if why := rust_test_error(root, name):
                    report.errors.append(f"{row}: {name}: {why}")
    for case in now.not_run():
        if case not in lost and case not in rows:
            report.errors.append(f"{case}: no test that this script can find runs it (graph fragment or add_executable)")
        elif case in rows:
            report.errors.append(f"{case}: retired, but still in the file: remove it there too")
    return report


def show(tree: Tree, only: str | None) -> int:
    for case, runners in sorted(tree.runners.items()):
        if only in (None, "", case.file):
            print(f"{case}  [{', '.join(runners)}]")
    if not only:
        for name, cases in sorted(tree.target_cases.items()):
            if not cases:
                print(f"{name}  [target without cmocka cases]")
        print(f"{len(tree.runners)} cases, {len(tree.targets)} targets")
    return 0


def main(argv: Sequence[str]) -> int:
    parser = argparse.ArgumentParser(description=(__doc__ or "").split("\n\n")[0])
    parser.add_argument("--list", nargs="?", const="", metavar="FILE", help="print the cases and targets it reads")
    parser.add_argument("--base", help="the ref this branch merges into (default: origin/master, or the CI event's)")
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args(argv)
    root = cast(Path, args.root).resolve()
    try:
        now = working_tree(root)
        if args.list is not None:
            return show(now, cast(str, args.list))
        commit = base_commit(root, cast(str | None, args.base))
        report = compare(root, commit, commit_tree(root, commit, now), now)
    except RatchetError as error:
        print(f"retired_c_tests: {error}", file=sys.stderr)
        return 1
    for note in report.notes:
        print(f"retired_c_tests: {note}")
    if not report.errors:
        print(f"+ retired C tests: {len(now.runners)} cases in {len(now.targets)} targets, against {commit[:9]}")
        return 0
    print(f"retired_c_tests: compared with {commit[:9]}:", file=sys.stderr)
    for error in report.errors:
        print(f"  {error}", file=sys.stderr)
    print(f"How to retire a C test, with an example row: {DOC}", file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
