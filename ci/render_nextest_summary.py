#!/usr/bin/env -S uv run --script
"""Render Nextest JUnit XML as compact Markdown for `$GITHUB_STEP_SUMMARY` (#8220).

    uv run --no-project ci/render_nextest_summary.py --junit target/nextest/ci/junit-ci.xml --github-summary

Modeled on forge-ci/soldr's Nextest JUnit summary renderer (soldr#5688 / #5706).
Pure stdlib Python; fails open on missing, empty, or malformed XML by emitting
a diagnostic note instead of raising.
"""

from __future__ import annotations

import argparse
import os
import re
import sys
import xml.etree.ElementTree as ET
from collections.abc import Sequence
from dataclasses import dataclass
from enum import Enum
from pathlib import Path

DEFAULT_TOP_N: int = 20
DEFAULT_TRACE_LINES: int = 6
DEFAULT_TRACE_MAX_CHARS: int = 400
DEFAULT_TITLE: str = "Nextest Execution Summary"

_ANSI_RE = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")


class JUnitRootKind(Enum):
    """Supported JUnit XML root element names."""

    TESTSUITES = "testsuites"
    TESTSUITE = "testsuite"


class TestOutcome(Enum):
    """Typed classification of one JUnit `<testcase>` element."""

    PASSED = "passed"
    FAILED = "failed"
    ERRORED = "errored"
    SKIPPED = "skipped"


@dataclass(frozen=True)
class FailureDetails:
    """Failure or skip message and trace excerpt extracted from XML."""

    message: str | None
    trace: str | None


@dataclass(frozen=True)
class TestCaseRecord:
    """One parsed JUnit `<testcase>` record."""

    name: str
    classname: str
    suite: str
    duration_seconds: float
    outcome: TestOutcome
    failure_message: str | None = None
    failure_trace: str | None = None

    @property
    def qualified_name(self) -> str:
        """Return `classname::name` when classname is non-empty."""
        if self.classname:
            return f"{self.classname}::{self.name}"
        return self.name


@dataclass(frozen=True)
class SuiteSummary:
    """Aggregate pass/fail/skip counts for one JUnit `<testsuite>`."""

    name: str
    passed: int
    failed: int
    errored: int
    skipped: int
    duration_seconds: float
    source_path: str

    @property
    def total(self) -> int:
        """Total test cases counted in this suite."""
        return self.passed + self.failed + self.errored + self.skipped


@dataclass(frozen=True)
class ParsedSuite:
    """One parsed `<testsuite>` summary and its test cases."""

    summary: SuiteSummary
    cases: tuple[TestCaseRecord, ...]


@dataclass(frozen=True)
class JUnitParseResult:
    """Outcome of parsing one JUnit XML file."""

    suites: tuple[SuiteSummary, ...]
    cases: tuple[TestCaseRecord, ...]
    note: str | None


@dataclass(frozen=True)
class ParsedTestReport:
    """All JUnit suites, test cases, and diagnostic notes."""

    suites: tuple[SuiteSummary, ...]
    cases: tuple[TestCaseRecord, ...]
    notes: tuple[str, ...]

    @property
    def total_passed(self) -> int:
        return sum(suite.passed for suite in self.suites)

    @property
    def total_failed(self) -> int:
        return sum(suite.failed for suite in self.suites)

    @property
    def total_errored(self) -> int:
        return sum(suite.errored for suite in self.suites)

    @property
    def total_skipped(self) -> int:
        return sum(suite.skipped for suite in self.suites)

    @property
    def total_tests(self) -> int:
        return sum(suite.total for suite in self.suites)

    @property
    def total_duration_seconds(self) -> float:
        return sum(suite.duration_seconds for suite in self.suites)


@dataclass(frozen=True)
class SummaryCliArgs:
    """Parsed CLI options for `render_nextest_summary.py`."""

    junit_paths: tuple[Path, ...]
    summary_file: Path | None
    use_github_summary: bool
    append: bool
    top_n: int
    trace_lines: int
    title: str


def _parse_junit_root_kind(tag: str) -> JUnitRootKind | None:
    for kind in JUnitRootKind:
        if kind.value == tag:
            return kind
    return None


def _parse_float(raw: str | None, default: float = 0.0) -> float:
    if raw is None:
        return default
    try:
        value = float(raw.strip())
    except ValueError:
        return default
    if value < 0.0:
        return default
    return value


def _strip_ansi(text: str) -> str:
    return _ANSI_RE.sub("", text)


def _strip_namespace(tag: str) -> str:
    if "}" in tag:
        return tag.rsplit("}", 1)[1]
    return tag


def _find_child(elem: ET.Element, local_name: str) -> ET.Element | None:
    for child in elem:
        if _strip_namespace(child.tag) == local_name:
            return child
    return None


def _iter_children(elem: ET.Element, local_name: str) -> tuple[ET.Element, ...]:
    return tuple(child for child in elem if _strip_namespace(child.tag) == local_name)


def _clean_element_text(elem: ET.Element | None) -> str:
    if elem is None or not elem.text:
        return ""
    return _strip_ansi(elem.text).strip()


def _extract_failure_details(
    elem: ET.Element,
    testcase: ET.Element | None = None,
) -> FailureDetails:
    raw_msg = elem.attrib.get("message")
    message = _strip_ansi(raw_msg).strip() if raw_msg is not None and raw_msg.strip() else None

    parts: list[str] = []
    primary = _clean_element_text(elem)
    if primary:
        parts.append(primary)

    if testcase is not None:
        for child_name in ("system-err", "system-out"):
            text = _clean_element_text(_find_child(testcase, child_name))
            if text and all(text not in existing for existing in parts):
                parts.append(text)

    trace = "\n".join(parts) if parts else None
    return FailureDetails(message=message, trace=trace)


def _parse_testsuite_element(
    suite_elem: ET.Element,
    source_path: str,
) -> ParsedSuite:
    suite_name = suite_elem.attrib.get("name", "").strip() or Path(source_path).stem
    cases: list[TestCaseRecord] = []
    passed = 0
    failed = 0
    errored = 0
    skipped = 0
    case_duration_sum = 0.0

    for tc in _iter_children(suite_elem, "testcase"):
        name = tc.attrib.get("name", "").strip() or "<unnamed>"
        classname = tc.attrib.get("classname", "").strip()
        duration = _parse_float(tc.attrib.get("time"), 0.0)
        case_duration_sum += duration

        failure_elem = _find_child(tc, "failure")
        error_elem = _find_child(tc, "error")
        skipped_elem = _find_child(tc, "skipped")

        if failure_elem is not None:
            outcome = TestOutcome.FAILED
            details = _extract_failure_details(failure_elem, tc)
            failed += 1
        elif error_elem is not None:
            outcome = TestOutcome.ERRORED
            details = _extract_failure_details(error_elem, tc)
            errored += 1
        elif skipped_elem is not None:
            outcome = TestOutcome.SKIPPED
            details = _extract_failure_details(skipped_elem)
            skipped += 1
        else:
            outcome = TestOutcome.PASSED
            details = FailureDetails(message=None, trace=None)
            passed += 1

        cases.append(
            TestCaseRecord(
                name=name,
                classname=classname,
                suite=suite_name,
                duration_seconds=duration,
                outcome=outcome,
                failure_message=details.message,
                failure_trace=details.trace,
            )
        )

    suite_time = _parse_float(suite_elem.attrib.get("time"), case_duration_sum)
    summary = SuiteSummary(
        name=suite_name,
        passed=passed,
        failed=failed,
        errored=errored,
        skipped=skipped,
        duration_seconds=suite_time,
        source_path=source_path,
    )
    return ParsedSuite(summary=summary, cases=tuple(cases))


def parse_junit_file(path: Path) -> JUnitParseResult:
    """Parse one JUnit XML file into suites and test cases, never raising."""
    if not path.is_file():
        return JUnitParseResult((), (), f"JUnit XML file not found: `{path}`")
    try:
        raw_text = path.read_text(encoding="utf-8", errors="replace")
    except OSError as exc:
        return JUnitParseResult((), (), f"Could not read JUnit XML `{path}`: {exc}")
    if not raw_text.strip():
        return JUnitParseResult((), (), f"JUnit XML file is empty: `{path}`")
    # Strip raw ANSI escape sequences (which contain XML-1.0-illegal 0x1B) before parsing;
    # entity-encoded escapes (e.g. &#x1b;) are stripped again after XML decoding.
    sanitized = _strip_ansi(raw_text)
    try:
        root = ET.fromstring(sanitized)
    except ET.ParseError as exc:
        return JUnitParseResult((), (), f"Malformed JUnit XML `{path}`: {exc}")

    root_tag = _strip_namespace(root.tag)
    root_kind = _parse_junit_root_kind(root_tag)
    if root_kind is JUnitRootKind.TESTSUITES:
        suite_elements = _iter_children(root, "testsuite")
    elif root_kind is JUnitRootKind.TESTSUITE:
        suite_elements = (root,)
    else:
        return JUnitParseResult(
            (),
            (),
            f"Unexpected JUnit root element `<{root_tag}>` in `{path}`",
        )

    suites: list[SuiteSummary] = []
    cases: list[TestCaseRecord] = []
    source = str(path)
    for suite_elem in suite_elements:
        parsed = _parse_testsuite_element(suite_elem, source)
        suites.append(parsed.summary)
        cases.extend(parsed.cases)
    return JUnitParseResult(tuple(suites), tuple(cases), None)


def collect_report(junit_paths: Sequence[Path]) -> ParsedTestReport:
    """Load all requested JUnit XML inputs into one report."""
    suites: list[SuiteSummary] = []
    cases: list[TestCaseRecord] = []
    notes: list[str] = []

    for junit_path in junit_paths:
        parsed = parse_junit_file(junit_path)
        suites.extend(parsed.suites)
        cases.extend(parsed.cases)
        if parsed.note is not None:
            notes.append(parsed.note)

    return ParsedTestReport(
        suites=tuple(suites),
        cases=tuple(cases),
        notes=tuple(notes),
    )


def slowest_tests(
    cases: Sequence[TestCaseRecord],
    top_n: int = DEFAULT_TOP_N,
) -> tuple[TestCaseRecord, ...]:
    """Return the top N slowest tests ordered descending by duration."""
    if top_n <= 0:
        return ()
    ordered = sorted(
        cases,
        key=lambda tc: (-tc.duration_seconds, tc.classname, tc.name),
    )
    return tuple(ordered[:top_n])


def failed_tests(cases: Sequence[TestCaseRecord]) -> tuple[TestCaseRecord, ...]:
    """Return all failed or errored test cases in deterministic order."""
    return tuple(
        tc for tc in cases if tc.outcome in (TestOutcome.FAILED, TestOutcome.ERRORED)
    )


def _escape_md_cell(text: str) -> str:
    return text.replace("|", "\\|").replace("\r\n", "\n").replace("\r", "\n")


def _format_trace_preview(
    trace: str | None,
    max_lines: int = DEFAULT_TRACE_LINES,
    max_chars: int = DEFAULT_TRACE_MAX_CHARS,
) -> str:
    if not trace:
        return "—"
    lines = [line.rstrip() for line in trace.splitlines() if line.strip()]
    if not lines:
        return "—"
    clipped = lines[:max_lines]
    joined = "<br>".join(_escape_md_cell(line) for line in clipped)
    if len(joined) > max_chars:
        joined = joined[: max_chars - 3] + "..."
    elif len(lines) > max_lines:
        joined += f"<br>… (+{len(lines) - max_lines} more lines)"
    return joined


def _format_duration(seconds: float) -> str:
    return f"{seconds:.2f}s"


def _render_suite_summary_section(report: ParsedTestReport) -> list[str]:
    if not report.suites:
        return ["_No JUnit test suites were found._", ""]
    lines = [
        "### Suite Summary",
        "",
        "| Suite | Passed | Failed | Errored | Skipped | Total | Duration |",
        "| --- | ---: | ---: | ---: | ---: | ---: | ---: |",
    ]
    for suite in report.suites:
        lines.append(
            f"| `{_escape_md_cell(suite.name)}` | {suite.passed} | {suite.failed} | "
            f"{suite.errored} | {suite.skipped} | {suite.total} | "
            f"{_format_duration(suite.duration_seconds)} |"
        )
    lines.append(
        f"| **Total** | **{report.total_passed}** | **{report.total_failed}** | "
        f"**{report.total_errored}** | **{report.total_skipped}** | "
        f"**{report.total_tests}** | **{_format_duration(report.total_duration_seconds)}** |"
    )
    lines.append("")
    return lines


def _render_failures_section(
    cases: Sequence[TestCaseRecord],
    trace_lines: int,
) -> list[str]:
    failures = failed_tests(cases)
    if not failures:
        return []
    lines = [
        f"### Failures ({len(failures)})",
        "",
        "| Test | Message | Failure Trace (excerpt) |",
        "| --- | --- | --- |",
    ]
    for tc in failures:
        msg = _escape_md_cell(tc.failure_message) if tc.failure_message else "—"
        msg = msg.replace("\n", "<br>")
        trace_excerpt = _format_trace_preview(tc.failure_trace, max_lines=trace_lines)
        lines.append(
            f"| `{_escape_md_cell(tc.qualified_name)}` | {msg} | {trace_excerpt} |"
        )
    lines.append("")
    return lines


def _render_slowest_section(
    cases: Sequence[TestCaseRecord],
    top_n: int,
) -> list[str]:
    top_slow = slowest_tests(cases, top_n=top_n)
    if not top_slow:
        return []
    lines = [
        f"### Top {len(top_slow)} Slowest Tests",
        "",
        "| Rank | Test | Binary / Class | Duration |",
        "| ---: | --- | --- | ---: |",
    ]
    for rank, tc in enumerate(top_slow, start=1):
        binary_col = tc.classname or tc.suite
        lines.append(
            f"| {rank} | `{_escape_md_cell(tc.name)}` | "
            f"`{_escape_md_cell(binary_col)}` | {_format_duration(tc.duration_seconds)} |"
        )
    lines.append("")
    return lines


def _render_notes_section(notes: Sequence[str]) -> list[str]:
    if not notes:
        return []
    lines = ["### Notes", ""]
    lines.extend(f"- {note}" for note in notes)
    lines.append("")
    return lines


def render_markdown(
    report: ParsedTestReport,
    *,
    title: str = DEFAULT_TITLE,
    top_n: int = DEFAULT_TOP_N,
    trace_lines: int = DEFAULT_TRACE_LINES,
) -> str:
    """Render a crisp GitHub Actions `$GITHUB_STEP_SUMMARY` Markdown report."""
    lines: list[str] = [f"## {title}", ""]
    lines.extend(_render_suite_summary_section(report))
    lines.extend(_render_failures_section(report.cases, trace_lines=trace_lines))
    lines.extend(_render_slowest_section(report.cases, top_n=top_n))
    lines.extend(_render_notes_section(report.notes))
    return "\n".join(lines)


def parse_cli_args(argv: Sequence[str] | None = None) -> SummaryCliArgs:
    """Parse CLI arguments into a frozen `SummaryCliArgs` record."""
    parser = argparse.ArgumentParser(
        description="Render Nextest JUnit XML to Markdown for $GITHUB_STEP_SUMMARY."
    )
    parser.add_argument(
        "positional_junits",
        nargs="*",
        type=Path,
        help="Optional positional JUnit XML file paths.",
    )
    parser.add_argument(
        "--junit",
        dest="junits",
        action="append",
        type=Path,
        default=[],
        help="Path to a JUnit XML file (repeatable).",
    )
    parser.add_argument(
        "--summary-file",
        type=Path,
        default=None,
        help="Destination Markdown file (e.g. $GITHUB_STEP_SUMMARY).",
    )
    parser.add_argument(
        "--github-summary",
        action="store_true",
        help="Append rendered Markdown to $GITHUB_STEP_SUMMARY when set.",
    )
    parser.add_argument(
        "--append",
        action="store_true",
        help="Append to --summary-file instead of overwriting.",
    )
    parser.add_argument(
        "--top-n",
        type=int,
        default=DEFAULT_TOP_N,
        help=f"Number of slowest tests to list (default: {DEFAULT_TOP_N}).",
    )
    parser.add_argument(
        "--trace-lines",
        type=int,
        default=DEFAULT_TRACE_LINES,
        help=f"Max trace lines per failure row (default: {DEFAULT_TRACE_LINES}).",
    )
    parser.add_argument(
        "--title",
        type=str,
        default=DEFAULT_TITLE,
        help="Top-level Markdown heading.",
    )

    ns = parser.parse_args(argv)
    all_junits = tuple(ns.junits) + tuple(ns.positional_junits)
    return SummaryCliArgs(
        junit_paths=all_junits,
        summary_file=ns.summary_file,
        use_github_summary=bool(ns.github_summary),
        append=bool(ns.append),
        top_n=max(0, int(ns.top_n)),
        trace_lines=max(1, int(ns.trace_lines)),
        title=str(ns.title),
    )


def _resolve_summary_target(args: SummaryCliArgs) -> Path | None:
    if args.summary_file is not None:
        return args.summary_file
    if args.use_github_summary:
        raw = os.environ.get("GITHUB_STEP_SUMMARY", "").strip()
        if raw:
            return Path(raw)
    return None


def main(argv: Sequence[str] | None = None) -> int:
    """CLI entry point: parse inputs, render Markdown, and write/print output."""
    args = parse_cli_args(argv)
    report = collect_report(junit_paths=args.junit_paths)
    markdown = render_markdown(
        report,
        title=args.title,
        top_n=args.top_n,
        trace_lines=args.trace_lines,
    )
    if not markdown.endswith("\n"):
        markdown += "\n"
    target = _resolve_summary_target(args)
    if target is not None:
        target.parent.mkdir(parents=True, exist_ok=True)
        append = args.append or args.use_github_summary
        prefix = ""
        if append and target.is_file() and target.stat().st_size > 0:
            try:
                existing = target.read_text(encoding="utf-8", errors="replace")
                if existing and not existing.endswith("\n"):
                    prefix = "\n"
            except OSError:
                prefix = "\n"
        mode = "a" if append else "w"
        with target.open(mode, encoding="utf-8") as handle:
            handle.write(prefix + markdown)
    else:
        sys.stdout.write(markdown)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
