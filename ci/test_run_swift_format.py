#!/usr/bin/env -S uv run --script
"""The swift-format action is Python calls, not shell blocks (#962, GEN-005).

    uv run python -m unittest ci/test_run_swift_format.py

`.github/actions/run-swift-format/action.yaml` carried three multi-line `run:`
steps -- the Windows runner guard, the Linux Homebrew dependency step and the
`Run swift-format` step -- so `ci-lint precheck` reported a GEN-005 approved
exception for each. All three are one call into `ci/run_swift_format.py` now:

    guard         the action's own `if: runner.os == 'Windows'` selects it; it
                  prints the notice and exits 2, as the shell step did;
    install-deps  the Linux step's `brew update` / `brew install --quiet zsh`,
                  through `.github/scripts/retry` and with the linuxbrew bin
                  directories appended to `$GITHUB_PATH`;
    format        `brew install --quiet swift-format`, then the same
                  `build-aux/run-swift-format --fail-<c> --check <files>` argv,
                  over the same `CHANGED_FILES` split the zsh line did.

`Set Up uv` moved above the guard: the guard now runs through `uv`, and the
`swift-format` job on `macos-26` installs no toolchain of its own.

RED first: committed while the steps were still shell blocks and the module did
not exist, so every `test_module_*` case failed and the `ci.toml` assertion did
too.
"""

from __future__ import annotations

import importlib.util
import json
import os
import re
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib
import unittest

ROOT = Path(__file__).resolve().parent.parent
MODULE = ROOT / 'ci' / 'run_swift_format.py'
ACTION = ROOT / '.github' / 'actions' / 'run-swift-format' / 'action.yaml'
CI_TOML = ROOT / 'ci.toml'
WORKFLOW = ROOT / '.github' / 'workflows' / 'check-format.yaml'
ACTION_PATH = '.github/actions/run-swift-format/action.yaml'
CALL = 'uv run --no-project --script ${{ github.workspace }}/ci/run_swift_format.py'
SETUP_UV = 'astral-sh/setup-uv'
NOTICE = 'run-swift-format action requires a macOS-based or Linux-based runner.'


def load_module():
    """Import the module by path, the way the sibling `ci/test_*.py` loaders do."""

    if not MODULE.exists():
        raise FileNotFoundError(MODULE)
    spec = importlib.util.spec_from_file_location('run_swift_format', MODULE)
    if spec is None or spec.loader is None:
        raise ImportError(MODULE)
    module = importlib.util.module_from_spec(spec)
    sys.modules['run_swift_format'] = module
    spec.loader.exec_module(module)
    return module


def write_stub(path: Path, body: str) -> Path:
    """A `/bin/sh` stub that appends its argv to `path.argv` and exits 0."""

    path.write_text(f'#!/bin/sh\n{body}\n', encoding='utf-8')
    path.chmod(0o755)
    return path


class SplitChangedFilesTest(unittest.TestCase):
    def test_comma_separated_list(self) -> None:
        module = load_module()
        self.assertEqual(
            module.split_changed_files("['Sources/A.swift','Sources/B.swift']"),
            ['Sources/A.swift', 'Sources/B.swift'],
        )

    def test_quotes_and_brackets_are_stripped(self) -> None:
        module = load_module()
        self.assertEqual(
            module.split_changed_files('["a.swift","b.swift"]'),
            ['a.swift', 'b.swift'],
        )

    def test_empty_value_is_no_file(self) -> None:
        module = load_module()
        self.assertEqual(module.split_changed_files(''), [])
        self.assertEqual(module.split_changed_files('[]'), [])


class GuardTest(unittest.TestCase):
    def test_guard_prints_the_notice_and_fails(self) -> None:
        module = load_module()
        with tempfile.TemporaryDirectory() as scratch:
            completed = subprocess.run(
                [sys.executable, str(MODULE), 'guard', '--notice', NOTICE],
                capture_output=True,
                text=True,
                cwd=scratch,
                check=False,
            )
        self.assertEqual(completed.returncode, 2, completed.stderr)
        self.assertIn(NOTICE, completed.stdout)


class ResolveTest(unittest.TestCase):
    def test_the_binary_sits_beside_swiftc(self) -> None:
        module = load_module()
        closure = json.dumps({'swiftc': '/sdk/swift/package/bin/swiftc'})
        self.assertEqual(
            module.closure_swift_format(closure), '/sdk/swift/package/bin/swift-format'
        )

    def test_a_closure_without_swiftc_is_an_error(self) -> None:
        module = load_module()
        with self.assertRaises(ValueError):
            module.closure_swift_format('{}')


class FormatTest(unittest.TestCase):
    """The formatter is the module itself: no `build-aux/run-swift-format` (#962)."""

    def run_format(
        self,
        module,
        condition: str,
        files: list[str],
        stub_body: str,
        write: bool = False,
    ) -> tuple[int, str, str]:
        with tempfile.TemporaryDirectory() as scratch:
            directory = Path(scratch)
            argv_log = directory / 'argv.txt'
            stub = write_stub(
                directory / 'swift-format',
                'echo "$0 $@ " >> "'
                + str(argv_log)
                + '"\n'
                + 'if [ "$1" = --version ]; then printf "6.3.2\\n"; exit 0; fi\n'
                + stub_body,
            )
            previous = os.environ.get('CHANGED_FILES')
            previous_binary = os.environ.get('SWIFT_FORMAT')
            os.environ['CHANGED_FILES'] = ','.join(files)
            try:
                status = module.format_swift(condition, write=write, swift_format=str(stub))
            finally:
                for key, value in (('CHANGED_FILES', previous), ('SWIFT_FORMAT', previous_binary)):
                    if value is None:
                        os.environ.pop(key, None)
                    else:
                        os.environ[key] = value
            return status, argv_log.read_text(encoding='utf-8'), stub.read_text(encoding='utf-8')

    def test_a_mismatch_fails_the_check(self) -> None:
        module = load_module()
        with tempfile.TemporaryDirectory() as scratch:
            target = Path(scratch) / 'A.swift'
            target.write_text('let a = 1\n', encoding='utf-8')
            status, argv, _ = self.run_format(
                module,
                'error',
                [str(target)],
                f'printf "let a=1\\n"; exit 0',
            )
        self.assertEqual(status, 2)
        self.assertIn(f'/swift-format {target}', argv)
        self.assertNotIn('brew', argv)
        self.assertNotIn('xcrun', argv)

    def test_fail_never_does_not_fail_the_step(self) -> None:
        module = load_module()
        with tempfile.TemporaryDirectory() as scratch:
            target = Path(scratch) / 'A.swift'
            target.write_text('let a = 1\n', encoding='utf-8')
            status, _, _ = self.run_format(
                module, 'never', [str(target)], 'printf "let a=1\\n"; exit 0'
            )
        self.assertEqual(status, 0)

    def test_write_mode_formats_in_place(self) -> None:
        module = load_module()
        with tempfile.TemporaryDirectory() as scratch:
            target = Path(scratch) / 'A.swift'
            target.write_text('let a=1\n', encoding='utf-8')
            status, argv, _ = self.run_format(
                module,
                'never',
                [str(target)],
                'case "$1" in -i) printf "let a = 1\\n" > "$2";; esac; exit 0',
                write=True,
            )
            rewritten = target.read_text(encoding='utf-8')
        self.assertEqual(status, 0)
        self.assertEqual(rewritten, 'let a = 1\n')
        self.assertIn(f'/swift-format -i {target}', argv)


class VersionTest(unittest.TestCase):
    def test_the_version_string_is_parsed(self) -> None:
        module = load_module()
        self.assertEqual(module.parse_version('6.3.2'), (6, 3, 2))
        self.assertEqual(module.parse_version('main (swift-format 508.0.0)'), (508, 0, 0))

    def test_the_pin_is_the_closure_version(self) -> None:
        module = load_module()
        self.assertEqual(module.EXPECTED_VERSION, (6, 3, 2))

    def test_a_version_mismatch_fails_the_check(self) -> None:
        module = load_module()
        with tempfile.TemporaryDirectory() as scratch:
            directory = Path(scratch)
            target = directory / 'A.swift'
            target.write_text('let a = 1\n', encoding='utf-8')
            for reported in ('508.0.0', '6.3.3', '7.0.0'):
                with self.subTest(reported=reported):
                    stub = write_stub(
                        directory / 'swift-format',
                        f'if [ "$1" = --version ]; then echo {reported}; exit 0; fi\n'
                        'cat "$1"',
                    )
                    previous = os.environ.get('CHANGED_FILES')
                    os.environ['CHANGED_FILES'] = str(target)
                    try:
                        status = module.format_swift('error', swift_format=str(stub))
                    finally:
                        os.environ.pop('SWIFT_FORMAT', None)
                        if previous is None:
                            os.environ.pop('CHANGED_FILES', None)
                        else:
                            os.environ['CHANGED_FILES'] = previous
                    self.assertEqual(status, 2)


class ActionYamlTest(unittest.TestCase):
    def setUp(self) -> None:
        self.text = ACTION.read_text(encoding='utf-8')

    def test_every_step_is_one_uv_call(self) -> None:
        calls = [
            line.strip().removeprefix('run: ')
            for line in self.text.splitlines()
            if line.strip().startswith('run: uv run')
        ]
        self.assertEqual(len(calls), 2, calls)
        for call in calls:
            self.assertTrue(call.startswith(CALL), call)
            self.assertNotIn('&&', call)
            self.assertNotIn('$()', call)

    def test_no_shell_override_is_left(self) -> None:
        self.assertNotIn('shell: zsh', self.text)
        self.assertNotIn('brew', self.text)
        self.assertNotIn('xcrun', self.text)
        self.assertNotIn('install-deps', self.text)

    def test_the_binary_path_is_an_input(self) -> None:
        self.assertIn('swiftFormat:', self.text)
        self.assertIn('inputs.swiftFormat', self.text)
        self.assertIn('--swift-format', self.text)

    def test_uv_is_installed_above_the_guard(self) -> None:
        lines = self.text.splitlines()
        setup = next(
            index for index, line in enumerate(lines) if SETUP_UV in line
        )
        guard = next(
            index for index, line in enumerate(lines) if ' guard ' in line
        )
        self.assertLess(setup, guard)
        self.assertIn('save-cache:', self.text)
        self.assertIn('cache-suffix:', self.text)
        self.assertIn('pr-{0}', self.text)


class WorkflowTest(unittest.TestCase):
    def job(self) -> str:
        text = WORKFLOW.read_text(encoding='utf-8')
        start = text.index('\n  swift-format:')
        end = text.find('\n  ', start + 3)
        following = re.search(r'\n  [a-z][\w-]*:\n', text[start + 3 :])
        end = start + 3 + following.start() if following else len(text)
        return text[start:end]

    def test_the_job_runs_on_linux(self) -> None:
        job = self.job()
        runs_on = re.search(r'runs-on: (.+)', job)
        self.assertIsNotNone(runs_on)
        self.assertFalse(runs_on.group(1).startswith('macos'), runs_on.group(1))
        self.assertEqual(
            runs_on.group(1),
            "${{ inputs.mq-heavy-labels != '' && fromJSON(inputs.mq-heavy-labels) || 'ubuntu-26.04' }}",
        )

    def test_the_job_gets_the_binary_from_soldr(self) -> None:
        job = self.job()
        self.assertIn('zackees/setup-soldr@', job)
        self.assertIn('run_swift_format.py resolve', job)
        self.assertLess(job.index('setup-soldr'), job.index('run-swift-format'))


class ExceptionTest(unittest.TestCase):
    def test_the_path_has_no_gen005_exception(self) -> None:
        document = tomllib.loads(CI_TOML.read_text(encoding='utf-8'))
        remaining = [
            exception
            for exception in document.get('exceptions', [])
            if exception.get('rule') == 'GEN-005'
            and exception.get('path') == ACTION_PATH
        ]
        self.assertEqual(remaining, [])

    def test_the_ported_formatter_script_is_gone(self) -> None:
        document = tomllib.loads(CI_TOML.read_text(encoding='utf-8'))
        paths = [
            exception.get('path')
            for exception in document.get('exceptions', [])
            if exception.get('rule') == 'GEN-005'
        ]
        self.assertNotIn('build-aux/run-swift-format', paths)
        for name in ('run-swift-format', '.run-format.zsh'):
            with self.subTest(name=name):
                self.assertFalse((ROOT / 'build-aux' / name).exists())


if __name__ == '__main__':
    unittest.main()
