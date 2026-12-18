#!/usr/bin/env -S uv run --no-project --script
"""The swift-format action is one Python call per step, and the checker is Python (#962).

    uv run --no-project --script ci/run_swift_format.py guard --notice "..."
    uv run --no-project --script ci/run_swift_format.py resolve
    uv run --no-project --script ci/run_swift_format.py format --fail-condition never

`guard` fails an unsupported (Windows) runner with the notice.

`resolve` runs on Linux (#7129): it asks soldr for its Darwin closure
(`soldr toolchain darwin --json`) and exports the `swift-format` that ships
beside `swiftc` as `SWIFT_FORMAT` through `$GITHUB_ENV`. No Homebrew, no Xcode.

`format` takes the binary from `--swift-format`, else `$SWIFT_FORMAT`, else the
PATH; refuses any version other than `EXPECTED_VERSION`; splits `CHANGED_FILES`
(drop `[`, `]`, `'` and `"`, then split on `,`); and compares the formatted
output byte for byte against each file, with one `::error::` line per file that
needs changes and the `--fail-never|error|fast` status.
"""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
STRIPPED_CHARACTERS = str.maketrans('', '', "[]'\"")
SWIFT_FORMAT = 'swift-format'
# The `swift-format` that ships beside `swiftc` in soldr's Darwin closure
# (`soldr toolchain darwin --json`, field `swiftc`), Swift 6.3.2 (#7129). The
# check runs on Linux from that binary and fails on any other version, so the
# formatted output never drifts with a runner image.
EXPECTED_VERSION = (6, 3, 2)
SWIFT_FORMAT_ENV = 'SWIFT_FORMAT'
SWIFT_GLOBS = ('libobs*/**/*.swift', 'frontend/**/*.swift', 'plugins/**/*.swift')
FAIL_ON_ERROR = {'never': 0, 'error': 1, 'fast': 2}


def guard(notice: str) -> int:
    """Fail a runner this action does not support, with the reason in the log."""

    print(f'::notice::{notice}', flush=True)
    return 2


def closure_swift_format(toolchain_json: str) -> str:
    """The `swift-format` beside `swiftc` in `soldr toolchain darwin --json`."""

    swiftc = json.loads(toolchain_json).get('swiftc')
    if not swiftc:
        raise ValueError('soldr toolchain darwin reported no swiftc')
    return str(Path(swiftc).parent / SWIFT_FORMAT)


def resolve() -> int:
    """Export the closure's `swift-format` path as `SWIFT_FORMAT` for later steps."""

    completed = subprocess.run(
        ['soldr', 'toolchain', 'darwin', '--json'], capture_output=True, text=True, check=False
    )
    if completed.returncode:
        print(f'::error::soldr toolchain darwin failed: {completed.stderr.strip()}', flush=True)
        return completed.returncode
    try:
        path = closure_swift_format(completed.stdout)
    except (ValueError, json.JSONDecodeError) as error:
        print(f'::error::{error}', flush=True)
        return 2
    github_env = os.environ.get('GITHUB_ENV')
    if github_env:
        with Path(github_env).open('a', encoding='utf-8') as handle:
            handle.write(f'{SWIFT_FORMAT_ENV}={path}\n')
    print(path, flush=True)
    return 0


def split_changed_files(value: str) -> list[str]:
    """The zsh step's CHANGED_FILES split: drop brackets and quotes, then commas."""

    stripped = value.translate(STRIPPED_CHARACTERS)
    return [entry for entry in stripped.split(',') if entry]


def version_text(version: tuple[int, int, int]) -> str:
    return '.'.join(str(part) for part in version)


def parse_version(text: str) -> tuple[int, int, int]:
    """The first `MAJOR.MINOR.PATCH` in `swift-format --version`'s output."""

    match = re.search(r'(\d+)\.(\d+)\.(\d+)', text)
    if match is None:
        return (0, 0, 0)
    return (int(match.group(1)), int(match.group(2)), int(match.group(3)))


def formatter_binary() -> str:
    """The `SWIFT_FORMAT` path when set, else `swift-format` from the PATH."""

    return os.environ.get(SWIFT_FORMAT_ENV) or shutil.which(SWIFT_FORMAT) or SWIFT_FORMAT


def formatter_version() -> tuple[int, int, int] | None:
    """`swift-format`'s version, or None when the binary is not runnable."""

    try:
        completed = subprocess.run(
            [formatter_binary(), '--version'], capture_output=True, text=True, check=False
        )
    except OSError:
        return None
    return parse_version(f'{completed.stdout}\n{completed.stderr}')


def swift_sources() -> list[str]:
    """The dispatcher's default source list, for a run with no CHANGED_FILES."""

    found: list[str] = []
    for pattern in SWIFT_GLOBS:
        for path in sorted(ROOT.glob(pattern)):
            relative = path.relative_to(ROOT).as_posix()
            if relative not in found:
                found.append(relative)
    return found


def check_files(files: list[str], fail_on_error: int) -> int:
    """Compare `swift-format`'s output against each file, as the zsh check did."""

    binary = formatter_binary()
    failures = 0
    for name in files:
        formatted = subprocess.run([binary, name], capture_output=True, check=False)
        if formatted.returncode:
            print(f'::error::{name}: swift-format exited {formatted.returncode}.', flush=True)
        elif Path(name).read_bytes() != formatted.stdout:
            print(f'::error::{name} requires formatting changes.', flush=True)
        else:
            continue
        if fail_on_error == 2:
            return 2
        failures += 1
    return 2 if failures and fail_on_error == 1 else 0


def format_files(files: list[str]) -> int:
    """The dispatcher's default mode: rewrite the files with `swift-format -i`."""

    if not files:
        return 0
    return subprocess.run([formatter_binary(), '-i', *files], check=False).returncode


def format_swift(condition: str, write: bool = False, swift_format: str | None = None) -> int:
    """Check (or rewrite) the changed files with the pinned `swift-format`."""

    if swift_format:
        os.environ[SWIFT_FORMAT_ENV] = swift_format

    fail_on_error = FAIL_ON_ERROR.get(condition)
    if fail_on_error is None:
        print(
            f"::error::Invalid fail condition '{condition}': "
            f"expected one of {', '.join(FAIL_ON_ERROR)}.",
            flush=True,
        )
        return 2

    version = formatter_version()
    if version is None:
        print(
            f'::error::No viable swift-format found (required {version_text(EXPECTED_VERSION)}).',
            flush=True,
        )
        return 2
    if version != EXPECTED_VERSION:
        print(
            f'::error::swift-format is not version {version_text(EXPECTED_VERSION)} '
            f'(found {version_text(version)}).',
            flush=True,
        )
        return 2

    files = split_changed_files(os.environ.get('CHANGED_FILES', '')) or swift_sources()
    print('::group::Run swift-format', flush=True)
    try:
        if write:
            return format_files(files)
        return check_files(files, fail_on_error)
    finally:
        print('::endgroup::', flush=True)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    subcommands = parser.add_subparsers(dest='command', required=True)

    guard_parser = subcommands.add_parser(
        'guard', help='fail a runner the swift-format action does not support'
    )
    guard_parser.add_argument(
        '--notice', required=True, help='the reason printed before the failure'
    )

    subcommands.add_parser(
        'resolve', help="export the soldr Darwin closure's swift-format as SWIFT_FORMAT"
    )

    format_parser = subcommands.add_parser(
        'format', help='check (or with --write, rewrite) the changed Swift files'
    )
    format_parser.add_argument(
        '--fail-condition',
        required=True,
        help="the action input: 'never' or 'error' ('fast' also accepted)",
    )
    format_parser.add_argument(
        '--swift-format',
        default=None,
        help=f'path to swift-format (default: ${SWIFT_FORMAT_ENV}, then the PATH)',
    )
    format_parser.add_argument(
        '--write',
        action='store_true',
        help='rewrite the files in place instead of checking them',
    )

    arguments = parser.parse_args(argv)
    if arguments.command == 'guard':
        return guard(arguments.notice)
    if arguments.command == 'resolve':
        return resolve()
    return format_swift(
        arguments.fail_condition, write=arguments.write, swift_format=arguments.swift_format
    )


if __name__ == '__main__':
    sys.exit(main())
