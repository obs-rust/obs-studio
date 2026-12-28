"""Read the YAML subset of our workflow and action files, with the standard library only.

The `ci/` self-tests run on a plain Python (ci/test_ci_tests_stdlib_only.py), so
PyYAML is not available to them. Every scalar comes back as a string. A
construct outside the subset (an anchor, an alias, a tag, a tab) raises
`YamlError`: a reader that guessed could hide a job from the check that uses it.
"""

from __future__ import annotations

import json
import re
from dataclasses import dataclass
from typing import TypeAlias

Yaml: TypeAlias = "str | list[Yaml] | dict[str, Yaml]"
KEY = re.compile(r"""((?:"[^"]*"|'[^']*'|[^\s#'"\[\]{},&*!|>%@`-][^#]*?|-[^\s#][^#]*?))\s*:(?=\s|$)""")
BLOCK = re.compile(r"([|>])([+-]?)(\d?)([+-]?)\s*(?:#.*)?$")


class YamlError(ValueError):
    pass


@dataclass(frozen=True)
class Line:
    number: int
    indent: int
    text: str


def strip_comment(text: str) -> str:
    """`text` without a trailing comment; a `#` inside quotes stays."""
    quote = ""
    for i, char in enumerate(text):
        if quote:
            if char == quote:
                quote = ""
        elif char in "'\"" and (i == 0 or text[i - 1] in " [{,:"):
            quote = char
        elif char == "#" and (i == 0 or text[i - 1].isspace()):
            return text[:i].rstrip()
    return text.rstrip()


class Reader:
    def __init__(self, text: str) -> None:
        self.raw = text.splitlines()
        self.at = 0

    def fail(self, why: str) -> YamlError:
        return YamlError(f"line {self.at + 1}: {why}")

    def peek(self) -> Line | None:
        """The next line with content, without comments; does not consume it."""
        while self.at < len(self.raw):
            text = strip_comment(self.raw[self.at])
            body = text.lstrip(" ")
            if body and body != "---":
                if body[0] == "\t":
                    raise self.fail("a tab in the indentation")
                return Line(self.at, len(text) - len(body), body)
            self.at += 1
        return None

    def node(self, parent: int) -> Yaml:
        """The block node indented deeper than `parent`; empty when there is none."""
        line = self.peek()
        if line is None or line.indent <= parent:
            return ""
        if line.text == "-" or line.text.startswith("- "):
            return self.sequence(line.indent)
        if KEY.match(line.text):
            return self.mapping(line.indent)
        self.at += 1
        return self.scalar(line.text, parent)

    def sequence(self, indent: int) -> list[Yaml]:
        items: list[Yaml] = []
        while (line := self.peek()) and line.indent == indent and (line.text == "-" or line.text.startswith("- ")):
            rest = line.text[1:].lstrip()
            if not rest:
                self.at += 1
                items.append(self.node(indent))
            elif KEY.match(rest) or rest.startswith("- "):
                # The item's own lines start where its first key starts.
                column = len(line.text) - len(rest) + indent
                self.raw[self.at] = " " * column + self.raw[self.at][column:]
                items.append(self.node(indent))
            else:
                self.at += 1
                items.append(self.scalar(rest, indent))
        if (line := self.peek()) and line.indent > indent:
            raise self.fail("unexpected indentation")
        return items

    def mapping(self, indent: int) -> dict[str, Yaml]:
        found: dict[str, Yaml] = {}
        while (line := self.peek()) and line.indent == indent:
            match = KEY.match(line.text)
            if not match:
                if line.text.startswith("- "):
                    break
                raise self.fail(f"expected a key: {line.text[:60]}")
            key = match.group(1).strip("'\"")
            if key in found:
                raise self.fail(f"duplicate key {key}")
            rest = line.text[match.end():].strip()
            self.at += 1
            if rest:
                found[key] = self.scalar(rest, indent)
            elif (after := self.peek()) and after.indent == indent and (after.text + " ").startswith("- "):
                found[key] = self.sequence(indent)
            else:
                found[key] = self.node(indent)
        if (line := self.peek()) and line.indent > indent:
            raise self.fail("unexpected indentation")
        return found

    def scalar(self, text: str, parent: int) -> Yaml:
        if block := BLOCK.fullmatch(text):
            return self.block(block.group(1) == ">", int(block.group(3) or 0), parent)
        if text[0] in "&*!%@`|>":
            raise self.fail(f"not in the YAML subset: {text[:40]}")
        flow = text[0] in "[{"
        # A plain, quoted or flow value goes on over deeper lines.
        while (line := self.peek()) and line.indent > parent and not (flow and balanced(text)):
            if not flow and text[0] not in "'\"" and re.search(r":(\s|$)", line.text):
                raise self.fail("a key inside a plain value")
            text += " " + line.text
            self.at += 1
        if flow:
            value, end = flow_node(text, 0)
            if text[end:].strip():
                raise self.fail(f"text after a flow value: {text[end:][:40]}")
            return value
        return unquote(text)

    def block(self, folded: bool, explicit: int, parent: int) -> str:
        lines: list[str] = []
        indent = parent + explicit if explicit else 0
        while self.at < len(self.raw):
            raw = self.raw[self.at]
            if raw.strip():
                depth = len(raw) - len(raw.lstrip(" "))
                indent = indent or depth
                if depth <= parent or depth < indent:
                    break
            lines.append(raw[indent:])
            self.at += 1
        text = "\n".join(lines).rstrip("\n")
        return re.sub(r"(?<!\n)\n(?=[^\s])", " ", text) if folded else text


def unquote(text: str) -> str:
    if len(text) > 1 and text[0] == text[-1] == "'":
        return text[1:-1].replace("''", "'")
    if len(text) > 1 and text[0] == text[-1] == '"':
        return str(json.loads(text))
    return text


def balanced(text: str) -> bool:
    bare = re.sub(r"'[^']*'|\"[^\"]*\"", "", text)
    return sum(map(bare.count, "[{")) == sum(map(bare.count, "]}"))


def flow_node(text: str, at: int) -> tuple[Yaml, int]:
    at = skip(text, at)
    if text[at] == "[":
        items: list[Yaml] = []
        at = skip(text, at + 1)
        while text[at] != "]":
            value, at = flow_node(text, at)
            items.append(value)
            at = skip(text, at, ",")
        return items, at + 1
    if text[at] == "{":
        found: dict[str, Yaml] = {}
        at = skip(text, at + 1)
        while text[at] != "}":
            key, at = flow_node(text, at)
            at = skip(text, at, ":")
            found[str(key)], at = flow_node(text, at)
            at = skip(text, at, ",")
        return found, at + 1
    match = re.compile(r"""'(?:[^']|'')*'|"(?:[^"\\]|\\.)*"|[^,\]}{\[:]+(?::(?!\s)[^,\]}{\[:]*)*""").match(text, at)
    if not match:
        raise YamlError(f"cannot read the flow value {text[at:][:40]}")
    return unquote(match.group().strip()), match.end()


def skip(text: str, at: int, one: str = "") -> int:
    """The next position with content, after at most one separator `one`."""
    while at < len(text) and (text[at].isspace() or text[at] == one):
        if text[at] == one:
            one = ""
        at += 1
    if at >= len(text):
        raise YamlError("a flow value without an end")
    return at


def load(text: str) -> dict[str, Yaml]:
    reader = Reader(text)
    value = reader.node(-1)
    if reader.peek():
        raise reader.fail("content after the document")
    if not isinstance(value, dict):
        raise YamlError("not a mapping")
    return value
