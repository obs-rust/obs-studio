#!/usr/bin/env -S uv run --no-project --script
"""The Qt UI XML validator is one Python call per step (#2724, GEN-005).

`.github/actions/qt-xml-validator/action.yaml` carried three multi-line `run:`
blocks -- the Windows runner guard, the `libxml2-utils` install and the
`xmllint` schema check over the changed `frontend/forms/**/*.ui` files -- so
the action produced a GEN-005 finding for each. Each step is now one call:

    uv run --no-project --script ci/qt_xml_validate.py guard --notice "..."
    uv run --no-project --script ci/qt_xml_validate.py validate \
        --changed-files-json "$CHANGED_FILES" \
        --schema frontend/forms/XML-Schema-Qt5.15.xsd \
        --fail-condition error

`guard` keeps the step's behaviour: the action's own
`if: runner.os == 'Windows'` selects it, it prints the notice, and it exits 2
so an unsupported runner fails the job instead of running the check.

`validate` parses the `check-changes` output, ensures `xmllint` is on `PATH`
(installing `libxml2-utils` through `sudo apt-get` on Linux, which is what the
deleted install step did), and runs the schema check. `--fail-condition never`
-- the action input's default -- reproduces the old block's `set +e`: the
validator's report is printed and the step passes.
"""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

ADVISORY = 'never'
XMMLINT_PACKAGE = 'libxml2-utils'
DEFAULT_SCHEMA = 'frontend/forms/XML-Schema-Qt5.15.xsd'
_STRIPPED = str.maketrans('', '', "[]'\"")
_EXTRA_XMLLINT_CANDIDATES = (
    '/opt/homebrew/opt/libxml2/bin/xmllint',
    '/usr/local/opt/libxml2/bin/xmllint',
)


def _find_xmllint() -> str | None:
    """Locate `xmllint` on `PATH` or in standard Nix/Homebrew install directories."""

    found = shutil.which('xmllint')
    if found:
        return found
    home = os.environ.get('HOME')
    candidates: list[Path] = []
    if home:
        candidates.append(Path(home) / '.nix-profile' / 'bin' / 'xmllint')
    candidates.extend(Path(p) for p in _EXTRA_XMLLINT_CANDIDATES)
    for candidate in candidates:
        if candidate.is_file() and os.access(candidate, os.X_OK):
            return str(candidate)
    return None


def _install_with_nix(nix: str) -> bool:
    print('::group::Installing libxml2.bin via nix', flush=True)
    try:
        res = subprocess.run([nix, 'profile', 'add', 'nixpkgs#libxml2.bin'], check=False)
        if res.returncode != 0:
            res = subprocess.run([nix, 'profile', 'install', 'nixpkgs#libxml2.bin'], check=False)
    finally:
        print('::endgroup::', flush=True)
    return res.returncode == 0


def _install_with_apt(apt_get: str) -> bool:
    print(f'::group::Installing {XMMLINT_PACKAGE}', flush=True)
    try:
        subprocess.run(['sudo', apt_get, '-qq', 'update'], check=False)
        res = subprocess.run(
            ['sudo', apt_get, 'install', '--no-install-recommends', '-y', XMMLINT_PACKAGE],
            check=False,
        )
    finally:
        print('::endgroup::', flush=True)
    return res.returncode == 0


def _install_with_brew(brew: str) -> bool:
    print('::group::Installing libxml2 via Homebrew', flush=True)
    try:
        res = subprocess.run([brew, 'install', 'libxml2'], check=False)
    finally:
        print('::endgroup::', flush=True)
    return res.returncode == 0


def _install_with_dnf(dnf: str) -> bool:
    print('::group::Installing libxml2 via dnf', flush=True)
    try:
        res = subprocess.run(['sudo', '-n', dnf, 'install', '-y', 'libxml2'], check=False)
    finally:
        print('::endgroup::', flush=True)
    return res.returncode == 0


def _install_with_pacman(pacman: str) -> bool:
    print('::group::Installing libxml2 via pacman', flush=True)
    try:
        # Refreshing the sync database without a full upgrade is unsupported on Arch.
        res = subprocess.run(['sudo', '-n', pacman, '-S', '--needed', '--noconfirm', 'libxml2'], check=False)
    finally:
        print('::endgroup::', flush=True)
    return res.returncode == 0


def guard(notice: str) -> int:
    """Fail a runner this action does not support, with the reason in the log."""

    print(f'::notice::{notice}', flush=True)
    return 2


def parse_changed_files(raw: str) -> list[str]:
    """Read the `check-changes` output: a JSON list, or the shell's `,` form."""

    text = raw.strip()
    if not text:
        return []
    try:
        parsed = json.loads(text)
    except ValueError:
        parsed = None
    if isinstance(parsed, list):
        return [str(item).strip() for item in parsed if str(item).strip()]
    return [item.strip() for item in text.translate(_STRIPPED).split(',') if item.strip()]


def ensure_xmllint() -> str | None:
    """Return an `xmllint` path, installing the package automatically when absent."""

    found = _find_xmllint()
    if found:
        return found
    installers = (
        ('nix', _install_with_nix),
        ('apt-get', _install_with_apt),
        ('brew', _install_with_brew),
        ('dnf', _install_with_dnf),
        ('pacman', _install_with_pacman),
    )
    for binary, install_fn in installers:
        tool = shutil.which(binary)
        if tool is None:
            continue
        try:
            if install_fn(tool):
                found = _find_xmllint()
                if found:
                    return found
                reason = 'xmllint not found after installation'
            else:
                reason = 'installer failed'
        except OSError as exc:
            reason = str(exc)
        print(f'::warning::could not install xmllint via {binary}: {reason}', flush=True)
    print('::error::xmllint is required; install the libxml2 tools and put xmllint on PATH', flush=True)
    return None


def validate(changed_files: str, schema: str, fail_condition: str) -> int:
    """Validate every changed `.ui` file against the Qt schema."""

    files = parse_changed_files(changed_files)
    if not files:
        return 0
    xmllint = ensure_xmllint()
    if xmllint is None:
        return 1
    completed = subprocess.run(
        [xmllint, '--schema', schema, '--noout', *files],
        check=False,
    )
    if fail_condition == ADVISORY:
        return 0
    return completed.returncode


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    subcommands = parser.add_subparsers(dest='command', required=True)

    guard_parser = subcommands.add_parser(
        'guard', help='fail a runner the Qt XML validator does not support'
    )
    guard_parser.add_argument(
        '--notice', required=True, help='the reason printed before the failure'
    )

    validate_parser = subcommands.add_parser(
        'validate', help='validate the changed Qt UI XML files'
    )
    validate_parser.add_argument(
        '--changed-files-json',
        default='',
        help='the check-changes output: a JSON list of paths',
    )
    validate_parser.add_argument(
        '--schema',
        default=DEFAULT_SCHEMA,
        help=f'the schema to validate against (default: {DEFAULT_SCHEMA})',
    )
    validate_parser.add_argument(
        '--fail-condition',
        default=ADVISORY,
        help="'never' reports without failing; anything else returns the check's status",
    )

    arguments = parser.parse_args(argv)
    if arguments.command == 'guard':
        return guard(arguments.notice)
    return validate(
        arguments.changed_files_json, arguments.schema, arguments.fail_condition
    )


if __name__ == '__main__':
    sys.exit(main())
