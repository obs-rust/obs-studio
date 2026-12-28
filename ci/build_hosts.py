#!/usr/bin/env -S uv run --script
# pyright: basic, reportImplicitRelativeImport=false
"""Every build is made on Linux: find the jobs that macOS and Windows machines run.

    uv run --no-project ci/build_hosts.py            # the jobs found, and any problem
    uv run python -m unittest ci/test_build_hosts.py

The rule is AGENTS.md, "Build host directive". `ci/build-hosts.toml` lists every
job that can run on a macOS or Windows machine as run-only, signing, or a native
build that an issue removes. This module reads the workflows and composite
actions and reports where that list and the workflows disagree.

It fails closed. A runner it cannot resolve to Linux counts as macOS or Windows,
and an action or a repository script it does not know counts as a build step.
`docs/ci-tooling.md`, "Build hosts", says what it cannot see.
"""

from __future__ import annotations

import itertools
import json
import re
import sys
import tomllib
from collections.abc import Callable, Iterator
from dataclasses import dataclass, field, replace
from pathlib import Path
from typing import TypeAlias

import workflow_yaml
from workflow_yaml import Yaml

ROOT = Path(__file__).resolve().parents[1]
POLICY = "ci/build-hosts.toml"
KINDS = ("run-only", "signing", "native-build")

# The native builds that existed when the rule was made (2026-12-24), with the
# number of their build steps. Remove a line when its job builds on Linux. Never
# add a line or raise a number: that is a build on a macOS or Windows machine.
CEILING: dict[str, int] = {
    "analyze-project.yaml / windows": 4,
    "build-project.yaml / macos-build / target=x86_64": 5,
    "build-project.yaml / rust-tests-windows": 6,
    "build-project.yaml / rust-tier2-macos-asan": 2,
    "build-project.yaml / rust-tier2-windows": 2,
    "build-project.yaml / windows-build / architecture=arm64": 4,
    "build-project.yaml / windows-build / architecture=x64": 4,
    "dispatch.yaml / windows-patches": 3,
    "publish.yaml / windows-patches": 3,
    "push.yaml / sign-windows-build": 1,
    "release-rust.yaml / build / os=macos, runner=macos-26, target=x86_64": 6,
    "release-rust.yaml / build / os=windows, runner=windows-2025-vs2026, target=arm64": 5,
    "release-rust.yaml / build / os=windows, runner=windows-2025-vs2026, target=x64": 5,
    "sign-windows.yaml / create-windows-update / architecture=arm64": 3,
    "sign-windows.yaml / create-windows-update / architecture=x64": 3,
    "vcam-audio-hardware.yaml / macos": 1,
}

# --- GitHub expressions, evaluated to every value they can have ---------------


@dataclass(frozen=True)
class Unknown:
    """A value only GitHub knows, by the name of its source. `labels`: the list says it
    holds Linux runner labels. `parsed`: they came through `fromJSON`, so they are not empty."""

    name: str
    labels: bool = False
    parsed: bool = False


Value: TypeAlias = "str | bool | tuple[str, ...] | Unknown"
Values: TypeAlias = "frozenset[Value]"
Lookup = Callable[[str], "Values"]
TOKEN = re.compile(r"\s*(?:('(?:[^']|'')*')|(&&|\|\||==|!=|<=|>=|[!()<>,\[\]])|([\w.*-]+))")
EXPRESSION = re.compile(r"\$\{\{(.*?)\}\}", re.S)
BOTH = frozenset({True, False})


class Expression:
    """Recursive descent over one expression. `a && b || c` keeps every branch
    whose condition is not known, so the result holds each value GitHub can get."""

    def __init__(self, text: str, lookup: Lookup) -> None:
        self.tokens: list[str] = []
        self.lookup = lookup
        self.at = 0
        end = 0
        while text[end:].strip():
            match = TOKEN.match(text, end)
            if not match:
                raise ValueError(f"cannot read the expression {text!r}")
            self.tokens.append(match.group().strip())
            end = match.end()

    def take(self, *wanted: str) -> str:
        if self.at < len(self.tokens) and self.tokens[self.at] in wanted:
            self.at += 1
            return self.tokens[self.at - 1]
        return ""

    def either(self) -> Values:
        left = self.both()
        while self.take("||"):
            right = self.both()
            left = frozenset(v for v in left if truthy(v) is not False) | (
                right if any(truthy(v) is not True for v in left) else frozenset())
        return left

    def both(self) -> Values:
        left = self.compare()
        while self.take("&&"):
            right = self.compare()
            falsy = {"" if isinstance(v, Unknown) else v for v in left if truthy(v) is not True}
            left = frozenset(falsy) | (right if any(truthy(v) is not False for v in left) else frozenset())
        return left

    def compare(self) -> Values:
        left = self.unary()
        while operator := self.take("==", "!=", "<", ">", "<=", ">="):
            right = self.unary()
            if operator in ("==", "!="):
                left = frozenset(
                    answer for a, b in itertools.product(left, right) for answer in equal(a, b, operator == "!="))
            else:
                left = BOTH
        return left

    def unary(self) -> Values:
        if self.take("!"):
            found = {truthy(v) for v in self.unary()}
            return frozenset(not v for v in found if v is not None) | (BOTH if None in found else frozenset())
        if self.take("("):
            value = self.either()
            self.close(")")
            return value
        token = self.tokens[self.at] if self.at < len(self.tokens) else ""
        if not token or not re.match(r"['\w-]", token):
            raise ValueError(f"unexpected {token or 'end'} in {' '.join(self.tokens)}")
        self.at += 1
        if token[0] == "'":
            return frozenset({token[1:-1].replace("''", "'")})
        if self.take("("):
            arguments: list[Values] = []
            while not self.take(")"):
                arguments.append(self.either())
                if not self.take(","):
                    self.close(")")
                    break
            return call(token, arguments)
        name = token
        while self.take("["):
            self.either()
            self.close("]")
            name += "[]"
        if name in ("true", "false"):
            return frozenset({name == "true"})
        return frozenset({name}) if re.fullmatch(r"-?[\d.]+", name) else self.lookup(name)

    def close(self, bracket: str) -> None:
        if not self.take(bracket):
            raise ValueError(f"no {bracket} in {' '.join(self.tokens)}")


def truthy(value: Value) -> bool | None:
    if isinstance(value, Unknown):
        return True if value.parsed else None
    return bool(value) and value != "0"


def equal(a: Value, b: Value, negate: bool) -> frozenset[bool]:
    if isinstance(a, Unknown) or isinstance(b, Unknown):
        return BOTH
    return frozenset({(str(a).lower() == str(b).lower()) != negate})


def call(name: str, arguments: list[Values]) -> Values:
    if name.lower() != "fromjson" or len(arguments) != 1:
        return frozenset({Unknown(f"{name}()")})
    return frozenset(replace(v, parsed=v.labels) if isinstance(v, Unknown) else parse_json(v) for v in arguments[0])


def parse_json(value: Value) -> Value:
    if value == "":
        return ""  # GitHub fails here, so this branch was not taken
    try:
        data = json.loads(str(value).lower() if isinstance(value, bool) else str(value))
    except ValueError:
        return Unknown(f"fromJSON({value})")
    if isinstance(data, list):
        return tuple(map(str, data))
    return data if isinstance(data, bool) else Unknown("fromJSON()") if isinstance(data, dict) else str(data)


def evaluate(text: str, lookup: Lookup) -> Values:
    whole = EXPRESSION.fullmatch(text.strip())
    if whole:
        parser = Expression(whole.group(1), lookup)
        value = parser.either()
        if parser.at != len(parser.tokens):
            raise ValueError(f"cannot read the expression {text!r}")
        return value
    parts = [[text[start:end]] if not expression else
             [f"<{v.name}>" if isinstance(v, Unknown) else str(v) for v in evaluate(text[start:end], lookup)]
             for start, end, expression in pieces(text)]
    return frozenset("".join(choice) for choice in itertools.product(*parts))


def pieces(text: str) -> Iterator[tuple[int, int, bool]]:
    at = 0
    for match in EXPRESSION.finditer(text):
        yield at, match.start(), False
        yield match.start(), match.end(), True
        at = match.end()
    yield at, len(text), False


def condition(text: str, lookup: Lookup) -> bool:
    """False only when the `if:` can never be true."""
    if not text:
        return True
    bare = EXPRESSION.fullmatch(text.strip())
    if not bare and EXPRESSION.search(text):
        return True  # text around an expression is a string, and always true
    return any(truthy(v) is not False for v in evaluate(text if bare else f"${{{{ {text} }}}}", lookup))


# --- Workflows and composite actions ------------------------------------------


def table(value: Yaml) -> dict[str, Yaml]:
    return value if isinstance(value, dict) else {}


def strings(value: Yaml) -> dict[str, str]:
    return {key: item if isinstance(item, str) else "" for key, item in table(value).items()}


@dataclass(frozen=True)
class Step:
    name: str
    condition: str
    uses: str
    run: str
    with_: dict[str, str]
    env: dict[str, str]


@dataclass(frozen=True)
class Job:
    workflow: str
    name: str
    runs_on: Yaml
    uses: str
    with_: dict[str, str]
    env: dict[str, str]
    outputs: dict[str, str]
    matrix: Yaml
    steps: tuple[Step, ...]


@dataclass(frozen=True)
class Workflow:
    name: str
    jobs: dict[str, Job]
    called_only: bool
    input_defaults: dict[str, str]


@dataclass(frozen=True)
class Action:
    input_defaults: dict[str, str]
    steps: tuple[Step, ...]


def parse_steps(value: Yaml, env: dict[str, str]) -> tuple[Step, ...]:
    found = []
    for number, item in enumerate(value if isinstance(value, list) else [], 1):
        raw = strings(item)
        uses = raw.get("uses", "")
        name = raw.get("name") or (f"uses {uses.partition('@')[0]}" if uses else f"step {number}")
        inner = table(item)
        found.append(Step(name, raw.get("if", ""), uses, raw.get("run", ""), strings(inner.get("with", "")),
                          env | strings(inner.get("env", ""))))
    return tuple(found)


def parse_defaults(value: Yaml) -> dict[str, str]:
    return {name: strings(spec).get("default", "") for name, spec in table(value).items()}


def parse_workflow(name: str, text: str) -> Workflow:
    raw = workflow_yaml.load(text)
    env = strings(raw.get("env", ""))
    jobs = {}
    for key, value in table(raw["jobs"]).items():
        job = table(value)
        flat = strings(value)
        own = env | strings(job.get("env", ""))
        jobs[key] = Job(name, key, job.get("runs-on", ""), flat.get("uses", ""), strings(job.get("with", "")), own,
                        strings(job.get("outputs", "")), table(job.get("strategy", "")).get("matrix", ""),
                        parse_steps(job.get("steps", ""), own))
    events = raw.get("on", "")
    called = table(events).get("workflow_call", "")
    only = events == "workflow_call" or set(table(events)) == {"workflow_call"}
    return Workflow(name, jobs, only, parse_defaults(table(called).get("inputs", "")))


def parse_action(text: str) -> Action:
    raw = workflow_yaml.load(text)
    return Action(parse_defaults(raw.get("inputs", "")), parse_steps(table(raw.get("runs", "")).get("steps", ""), {}))


# --- The list -------------------------------------------------------------------


@dataclass(frozen=True)
class Entry:
    workflow: str
    job: str
    legs: tuple[str, ...]
    kind: str
    why: str
    issue: int
    steps: tuple[str, ...]

    @property
    def names(self) -> tuple[str, ...]:
        return tuple(place(self.workflow, self.job, leg) for leg in self.legs)


@dataclass(frozen=True)
class Policy:
    entries: tuple[Entry, ...]
    linux_labels: frozenset[str]
    linux_workflows: frozenset[str]
    actions: frozenset[str]
    signing_actions: frozenset[str]
    scripts: frozenset[str]
    signing_scripts: frozenset[str]


def place(workflow: str, job: str, leg: str) -> str:
    return " / ".join(filter(None, (workflow, job, leg)))


def parse_policy(text: str) -> Policy:
    raw = tomllib.loads(text)
    entries = tuple(
        Entry(item["workflow"], item["job"], tuple(item.get("legs", [""])), item["kind"], item.get("why", ""),
              item.get("issue", 0), tuple(item.get("steps", [])))
        for item in raw.get("job", []))
    known = raw.get("known", {})
    return Policy(entries, *(frozenset(known.get(key, [])) for key in (
        "linux-labels", "linux-workflows", "actions", "signing-actions", "scripts", "signing-scripts")))


# --- What counts as a build -----------------------------------------------------

# Where a command can start: a line, a pipe, a subshell, or behind a wrapper.
START = r"(?:^|[;&|({!]|\$\(|\b(?:sudo|exec|env|time|then|do|else|xcrun|nohup)\s|/retry\"?\s|--\s)\s*(?:\w+=\S*\s+)*[&\"']?"
# Tools whose name means nothing else, wherever they stand.
ANYWHERE = r"(?<![\w.-])"
BUILDS = tuple((name, re.compile(pattern, re.M | re.I)) for name, pattern in (
    ("soldr", START + r"(?:[\w./$}{-]*/)?soldr(?:\.exe)?\s+(?!cache\b|verdict\b|--version)"),
    ("cargo", START + r"(?:[\w./$}{~-]*/)?(?:cargo|rustc|rustup|rustdoc|maturin)(?:\.exe)?\b(?![-./\w])"),
    ("cmake", ANYWHERE + r"cmake(?:\.exe)?[\"']?\s+(?!-E\b|-P\b|--version|--help)"),
    ("Xcode", ANYWHERE + r"(?:xcodebuild|xcode-select|swiftc|actool|ibtool)\b(?![-/=\w])"),
    ("Swift", START + r"swift\s+(?:build|package|run|test)\b"),
    ("C compiler", ANYWHERE + r"(?:clang(?:\+\+|-cl)?|g\+\+|gcc|c\+\+)(?:-\d+)?(?:\.exe)?[\"']?\s+(?!--version)"),
    ("C compiler", START + r"(?:cc|cl|cl\.exe)[\"']?\s+[-/\"'$\w]"),
    ("linker", ANYWHERE + r"(?:ld64\.lld|lld-link|ld\.lld|link\.exe|lib\.exe|lipo|install_name_tool)\b"),
    ("linker", START + r"(?:ld|lld|libtool)\s+-"),
    ("build tool", ANYWHERE + r"(?:msbuild|nmake|devenv)(?:\.exe|\.com)?\b(?![-/=\w])"),
    ("build tool", START + r"(?:ninja|make|gmake|meson|cpack|go|dotnet|npm)(?:\.exe)?\s+(?!--version)\S"),
    ("build tool", START + r"(?:ninja|make|gmake|cpack)(?:\.exe)?\s*$"),
    ("Qt generator", START + r"(?:[\w./$}{-]*/)?(?:moc|uic|rcc)(?:\.exe)?\s"),
    ("analyzer", ANYWHERE + r"(?:PVS-Studio_Cmd|clang-tidy|scan-build)\b"),
    ("build packages", ANYWHERE + r"(?:brew|vcpkg|choco|winget)(?:\.exe)?[\"']?\s+(?:install|upgrade)\b"),
    ("packager", ANYWHERE + r"hdiutil\s+(?:create|convert|makehybrid)\b"),
    ("packager", ANYWHERE + r"(?:makensis|pkgbuild|productbuild|create-dmg|candle\.exe|light\.exe|bouf|Compress-Archive)\b"
     r"(?![-/.=\w])"),
    ("packager", START + r"(?:wix\s+build|ditto\s+-c|zip\s+-\w*r)\b"),
))
SIGNS = re.compile(
    ANYWHERE + r"(?:codesign\s[^\n]*(?:--sign\b|\s-s\s)|signtool\b|notarytool\b|stapler\s+staple\b)", re.M)
SCRIPT = re.compile(r"(?<![\w-])((?:\.?[\w@-][\w.@+-]*/)*[\w@-][\w.@+-]*\.(?:py|sh|ps1|zsh|bash|bat|cmd|pl|js|cmake)"
                    r"|\.github/scripts/[\w.-]+|(?<=\./)[\w-]+)(?![\w/.-]*\.\w)[\"']?(?:[ \t]+([a-z][\w-]*))?", re.M)
OUTSIDE = re.compile(r"^(?:repo|github\.workspace|GITHUB_WORKSPACE)/")


def shell_text(run: str) -> str:
    """`run` with whole-line comments removed and continued lines joined."""
    text = re.sub(r"^\s*#.*$", "", run, flags=re.M)
    text = re.sub(r"[\\`]\n\s*", " ", text)
    text = re.sub(r"\\(?=[\w.])", "/", text)
    # A workspace prefix is the repository root, whatever its spelling.
    return re.sub(r"(?:\$\{\{\s*github\.workspace\s*\}\}|\$\{?(?:env:)?GITHUB_WORKSPACE\}?)\"?/", "", text)


# --- The check ------------------------------------------------------------------


@dataclass(frozen=True)
class Finding:
    step: str
    what: str


@dataclass(frozen=True)
class Leg:
    job: Job
    leg: str
    hosts: tuple[str, ...]
    findings: tuple[Finding, ...]  # build steps, or steps nobody has classified
    signing: tuple[Finding, ...]

    @property
    def name(self) -> str:
        return place(self.job.workflow, self.job.name, self.leg)


@dataclass
class Repository:
    workflows: dict[str, Workflow]
    actions: dict[str, Action]
    policy: Policy
    files: Callable[[str], bool]
    resolving: set[str] = field(default_factory=set)

    @classmethod
    def read(cls, root: Path) -> Repository:
        folder = root / ".github"
        workflows = {path.name: parse_workflow(path.name, path.read_text(encoding="utf-8"))
                     for path in sorted((folder / "workflows").glob("*.y*ml"))}
        actions = {path.parent.name: parse_action(path.read_text(encoding="utf-8"))
                   for path in sorted((folder / "actions").glob("*/action.y*ml"))}
        policy = parse_policy((root / POLICY).read_text(encoding="utf-8"))
        return cls(workflows, actions, policy, lambda name: (root / name).is_file())

    # Values

    def lookup(self, job: Job, matrix: dict[str, str]) -> Lookup:
        def find(name: str) -> Values:
            root, _, rest = name.partition(".")
            if root == "matrix":
                top, _, deeper = rest.partition(".")
                if top not in matrix:
                    return frozenset({Unknown(f"{job.workflow}:{job.name}:{name}")})
                if deeper:
                    return frozenset({Unknown(f"{job.workflow}:{job.name}:{name}")})
                return self.guarded(f"{job.workflow}:{job.name}:{name}",
                                    lambda: evaluate(matrix[top], self.lookup(job, {})))
            if root == "inputs":
                return self.guarded(f"{job.workflow}:{name}", lambda: self.input(job.workflow, rest))
            if match := re.fullmatch(r"needs\.([\w-]+)\.outputs\.([\w-]+)", name):
                other = self.workflows[job.workflow].jobs.get(match.group(1))
                text = other.outputs.get(match.group(2)) if other else None
                if other and text is not None:
                    return self.guarded(f"{job.workflow}:{other.name}:{name}",
                                        lambda: evaluate(text, self.lookup(other, {})))
            source = name if root == "vars" else f"{job.workflow}:{job.name}:{name}"
            return frozenset({Unknown(source, labels=source in self.policy.linux_labels)})
        return find

    def guarded(self, name: str, resolve: Callable[[], Values]) -> Values:
        """Resolve once: a value that depends on itself is not known."""
        if name in self.resolving:
            return frozenset({Unknown(name)})
        self.resolving.add(name)
        try:
            return resolve()
        finally:
            self.resolving.discard(name)

    def input(self, workflow: str, name: str) -> Values:
        """What the callers of a reusable workflow pass, or its default."""
        called = self.workflows[workflow]
        if name not in called.input_defaults:
            return frozenset({Unknown(f"{workflow}:inputs.{name}")})
        found: set[Value] = set()
        for flow in self.workflows.values():
            for job in flow.jobs.values():
                if job.uses.partition("@")[0].endswith(f".github/workflows/{workflow}"):
                    text = job.with_.get(name, called.input_defaults[name])
                    for _, matrix in self.legs(job):
                        found |= evaluate(text, self.lookup(job, matrix))
        if not called.called_only:
            found.add(called.input_defaults[name])
        return frozenset(found or {Unknown(f"{workflow}:inputs.{name}")})

    def legs(self, job: Job) -> list[tuple[str, dict[str, str]]]:
        """Each matrix leg as (label, values). What is not written out stays unknown."""
        if not isinstance(job.matrix, dict):
            return [("", {})]
        axes = {key: self.axis(job, value) for key, value in job.matrix.items() if key not in ("include", "exclude")}
        legs = [dict(zip(axes, values)) for values in itertools.product(*axes.values())] if axes else []
        exclude = job.matrix.get("exclude", "")
        for item in exclude if isinstance(exclude, list) else []:
            wanted = strings(item).items()
            legs = [leg for leg in legs if not all(leg.get(k) == v for k, v in wanted)]
        include = job.matrix.get("include", "")
        combinations = len(legs)
        for item in include if isinstance(include, list) else []:
            extra = strings(item)
            fits = [leg for leg in legs[:combinations] if all(leg[k] == v for k, v in extra.items() if k in axes)]
            for leg in fits:
                leg.update(extra)
            if not fits:
                legs.append(extra)
        if include and not isinstance(include, list):
            legs.append({})  # legs that only GitHub knows
        return [(", ".join(f"{k}={v}" for k, v in leg.items()), leg) for leg in legs or [{}]]

    def axis(self, job: Job, value: Yaml) -> list[str]:
        if isinstance(value, list):
            return [item if isinstance(item, str) else json.dumps(item) for item in value]
        found = evaluate(str(value), self.lookup(job, {}))
        return sorted({item for v in found for item in ([str(value)] if isinstance(v, Unknown) else
                                                      v if isinstance(v, tuple) else [str(v)])})

    # Machines

    def hosts(self, job: Job, matrix: dict[str, str]) -> tuple[str, ...]:
        """Every macOS, Windows or unresolved runner the leg can get; empty on Linux."""
        raw = job.runs_on
        if isinstance(raw, dict):
            raw = raw.get("labels") or "group " + strings(raw).get("group", "")
        lookup = self.lookup(job, matrix)
        if isinstance(raw, list):
            choices = [evaluate(item, lookup) if isinstance(item, str) else frozenset() for item in raw]
            sets = [tuple(combination) for combination in itertools.product(*choices)]
        else:
            sets = [v if isinstance(v, tuple) else (v,) for v in evaluate(str(raw), lookup) if truthy(v) is not False]
        return tuple(sorted({host for labels in sets if (host := self.host(labels))}))

    def host(self, labels: tuple[Value, ...]) -> str:
        names = [f"<{label.name}>" if isinstance(label, Unknown) else str(label) for label in labels]
        text = ", ".join(names)
        if re.search(r"mac-?os|darwin|osx|windows", text, re.I):
            return text
        linux = any(re.match(r"ubuntu-|linux$", name, re.I) for name in names)
        known = any(isinstance(label, Unknown) and label.labels for label in labels)
        return "" if linux or known else text

    # Steps

    def scan(self, job: Job, matrix: dict[str, str], hosts: tuple[str, ...]) -> tuple[list[Finding], list[Finding]]:
        systems = {system for host in hosts for system in (
            ["Windows"] if re.search("windows", host, re.I) else
            ["macOS"] if re.search(r"mac-?os|darwin|osx", host, re.I) else ["Windows", "macOS"])}
        base = self.lookup(job, matrix)
        builds: list[Finding] = []
        signs: list[Finding] = []

        def host_lookup(name: str) -> Values:
            return frozenset(systems) if name == "runner.os" else base(name)

        self.walk(job.steps, host_lookup, "", builds, signs, ())
        return builds, signs

    def walk(self, steps: tuple[Step, ...], lookup: Lookup, prefix: str, builds: list[Finding],
             signs: list[Finding], inside: tuple[str, ...]) -> None:
        for step in steps:
            if not condition(step.condition, lookup):
                continue
            name = prefix + step.name
            local = re.search(r"^\./(?:.*/)?\.github/actions/([\w-]+)/?$", step.uses)
            if local and local.group(1) in self.actions and local.group(1) not in inside:
                action = self.actions[local.group(1)]
                self.walk(action.steps, self.action_lookup(action, step, lookup), f"{name} > ", builds, signs,
                          (*inside, local.group(1)))
            elif step.uses:
                action_name = step.uses.partition("@")[0]
                if action_name in self.policy.signing_actions:
                    signs.append(Finding(name, action_name))
                elif action_name not in self.policy.actions:
                    builds.append(Finding(name, f"the action {action_name} builds, or nobody has classified it"))
            else:
                self.scan_run(step, name, builds, signs)

    def action_lookup(self, action: Action, step: Step, outer: Lookup) -> Lookup:
        def find(name: str) -> Values:
            root, _, rest = name.partition(".")
            if root == "inputs":
                if rest in step.with_:
                    return evaluate(step.with_[rest], outer)
                return frozenset({action.input_defaults.get(rest, "")})
            return outer(name) if name == "runner.os" else frozenset({Unknown(name)})
        return find

    def scan_run(self, step: Step, name: str, builds: list[Finding], signs: list[Finding]) -> None:
        text = shell_text(step.run)
        builds += [Finding(name, f"{tool}: {match.group().strip()}") for tool, pattern in BUILDS
                   if (match := pattern.search(text))]
        if match := SIGNS.search(text):
            signs.append(Finding(name, match.group().strip()))
        environment = {f"{key}={value}" for key, value in step.env.items()}
        for match in SCRIPT.finditer(text):
            path, command = OUTSIDE.sub("", match.group(1)), match.group(2) or ""
            if not self.files(path):
                continue
            if self.approved(self.policy.signing_scripts, path, command, environment):
                signs.append(Finding(name, f"{path} {command}".strip()))
            elif not self.approved(self.policy.scripts, path, command, environment):
                builds.append(Finding(name, f"the script `{f'{path} {command}'.strip()}` builds, or nobody has "
                                            "classified it"))

    @staticmethod
    def approved(scripts: frozenset[str], path: str, command: str, environment: set[str]) -> bool:
        """An entry is `path`, `path subcommand`, or either behind the `NAME=value` it needs."""
        for entry in scripts:
            words = entry.split()
            needs = {word for word in words if "=" in word}
            plain = [word for word in words if "=" not in word]
            if needs <= environment and plain in ([path], [path, command]):
                return True
        return False

    # Results

    def found(self) -> list[Leg]:
        """Every leg of every job that a macOS or Windows machine can run."""
        result = []
        for flow in self.workflows.values():
            for job in flow.jobs.values():
                if job.uses:
                    name = job.uses.partition("@")[0]
                    if not job.uses.startswith("./") and name not in self.policy.linux_workflows:
                        result.append(Leg(job, "", (f"unknown: {name}",),
                                          (Finding(f"uses {name}", "this check cannot read another repository"),), ()))
                    continue
                for label, matrix in self.legs(job):
                    if hosts := self.hosts(job, matrix):
                        builds, signs = self.scan(job, matrix, hosts)
                        result.append(Leg(job, label, hosts, tuple(builds), tuple(signs)))
        return result


def problems(repository: Repository, ceiling: dict[str, int]) -> list[str]:
    """Where the list and the workflows disagree. `ceiling` is the largest set of
    native builds allowed, each with its number of build steps."""
    found = {leg.name: leg for leg in repository.found()}
    listed = repository.policy.entries
    entries = {name: entry for entry in listed for name in entry.names}
    out = [problem for entry in listed for problem in entry_problems(entry)]
    names = [name for entry in listed for name in entry.names]
    out += [f"{name}: listed twice in {POLICY}" for name in entries if names.count(name) > 1]
    out += [problem for name, leg in found.items() for problem in leg_problems(leg, entries.get(name))]
    out += [f"{name}: listed, but no such job runs on macOS or Windows any more. Remove the entry"
            for name in entries if name not in found]
    leftovers = [entry for entry in listed if entry.kind == "native-build"]
    for entry in leftovers:
        out += leftover_problems(entry, [found[name] for name in entry.names if name in found], ceiling)
    left = {name for entry in leftovers for name in entry.names}
    out += [f"{name}: no longer a listed native build. Remove it from CEILING too, so that it cannot come back"
            for name in ceiling if name not in left]
    return out


def entry_problems(entry: Entry) -> list[str]:
    out = []
    if entry.kind not in KINDS:
        out.append(f"{entry.names[0]}: unknown kind {entry.kind!r}, use one of {', '.join(KINDS)}")
    if not entry.why:
        out.append(f"{entry.names[0]}: say in `why` what the job does")
    return out


def leg_problems(leg: Leg, entry: Entry | None) -> list[str]:
    if entry is None:
        return [f"{leg.name}: runs on {' or '.join(leg.hosts)} and is not in {POLICY}. Build on Linux with soldr "
                "(AGENTS.md, Build host directive); list the job only if it runs or signs what Linux built"]
    out = []
    if entry.kind in ("run-only", "signing"):
        out += [f"{leg.name}: listed as {entry.kind}, but step {f.step!r} builds or packages ({f.what})"
                for f in leg.findings]
    if entry.kind == "run-only":
        out += [f"{leg.name}: listed as run-only, but step {f.step!r} signs ({f.what})" for f in leg.signing]
    return out


def leftover_problems(entry: Entry, legs: list[Leg], ceiling: dict[str, int]) -> list[str]:
    out = []
    if entry.issue <= 0:
        out.append(f"{entry.names[0]}: a native build needs the `issue` that removes it")
    for name in entry.names:
        if name not in ceiling:
            out.append(f"{name}: a new native build. The set can only shrink: build on Linux with soldr "
                       "(AGENTS.md, Build host directive)")
        elif len(entry.steps) != ceiling[name]:
            out.append(f"{name}: {len(entry.steps)} build steps listed, CEILING has {ceiling[name]}. "
                       "The number can only go down")
    if legs:
        building = {finding.step for leg in legs for finding in leg.findings}
        out += [f"{entry.names[0]}: the new step {step!r} builds on a macOS or Windows machine"
                for step in sorted(building - set(entry.steps))]
        out += [f"{entry.names[0]}: step {step!r} is gone or builds nothing any more. Remove it from the entry"
                for step in entry.steps if step not in building]
        if not building:
            out.append(f"{entry.names[0]}: builds nothing any more. List it as run-only or signing")
    return out


def main() -> int:
    repository = Repository.read(ROOT)
    kinds = {name: entry.kind for entry in repository.policy.entries for name in entry.names}
    for leg in repository.found():
        print(f"{kinds.get(leg.name, 'NOT LISTED'):13} {leg.name}  [{' | '.join(leg.hosts)}]")
        for finding in leg.findings:
            print(f"{'':15}- {finding.step}: {finding.what}")
    found = problems(repository, CEILING)
    for line in found:
        print(f"error: {line}", file=sys.stderr)
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
