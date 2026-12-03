#!/usr/bin/env -S uv run --script
"""Exercise mirror preference on isolated files, never the host apt configuration.

The helper is ci/host_apt_mirrors.py (GEN-005, #962); it runs as root in CI,
so every case here runs it by path on a fixture file instead.
"""

import contextlib
import io
from pathlib import Path
import os
import re
import subprocess
import sys
import tempfile
import unittest
from unittest import mock
import urllib.error
import urllib.request

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / 'ci/host_apt_mirrors.py'
# The workflows' invocation: `sudo -E "$(command -v uv)" run --no-project ...`
INVOCATION = 'sudo -E "$(command -v uv)" run --no-project ci/host_apt_mirrors.py'
ORIGINAL = ('# runner mirrors\nhttp://azure.archive.ubuntu.com/ubuntu/\tpriority:1\n'
            'https://archive.ubuntu.com/ubuntu/\tpriority:2\n'
            'https://security.ubuntu.com/ubuntu/\tpriority:3\n')
EXPECTED = ORIGINAL.replace('/ubuntu/\tpriority:1', '/ubuntu/\tpriority:2', 1).replace(
    'https://archive.ubuntu.com/ubuntu/\tpriority:2', 'https://archive.ubuntu.com/ubuntu/\tpriority:1')


def load_mirrors():
    import importlib.util
    spec = importlib.util.spec_from_file_location('host_apt_mirrors', SCRIPT)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


AZURE_LIST = ('http://azure.archive.ubuntu.com/ubuntu/\tpriority:1\n'
              'https://archive.ubuntu.com/ubuntu/\tpriority:2\n'
              'https://security.ubuntu.com/ubuntu/\tpriority:3\n')
# Seen on 2026-11-23: a hosted runner in AWS fetched from the EC2 mirror.
AWS_LIST = ('http://us-east-2.ec2.archive.ubuntu.com/ubuntu/\tpriority:1\n'
            'https://archive.ubuntu.com/ubuntu/\tpriority:2\n')
# Container mirror cases (#5510): (runner list or None, expected order).
CONTAINER_CASES = (
    (AZURE_LIST, ['http://azure.archive.ubuntu.com/ubuntu/', 'http://archive.ubuntu.com/ubuntu/',
                  'http://mirrors.edge.kernel.org/ubuntu/']),
    (AWS_LIST, ['http://us-east-2.ec2.archive.ubuntu.com/ubuntu/', 'http://archive.ubuntu.com/ubuntu/',
                'http://mirrors.edge.kernel.org/ubuntu/']),
    # After host_apt_mirrors.py swapped the priorities: the first plain-HTTP
    # entry is still the runner's mirror; HTTPS needs CA certificates first.
    (EXPECTED, ['http://azure.archive.ubuntu.com/ubuntu/', 'http://archive.ubuntu.com/ubuntu/',
                'http://mirrors.edge.kernel.org/ubuntu/']),
    # Lowest priority wins, the file order breaks ties, a missing priority is last.
    ('http://b.example/ubuntu/\n http://c.example/ubuntu/\tpriority:3\n'
     'http://d.example/ubuntu/\tpriority:2\nhttp://e.example/ubuntu/\tpriority:2\n',
     ['http://d.example/ubuntu/', 'http://archive.ubuntu.com/ubuntu/', 'http://mirrors.edge.kernel.org/ubuntu/']),
    # The runner's mirror is the archive itself: no duplicate attempt.
    ('http://archive.ubuntu.com/ubuntu/\tpriority:1\n',
     ['http://archive.ubuntu.com/ubuntu/', 'http://mirrors.edge.kernel.org/ubuntu/']),
    # Only HTTPS or security entries, an empty file, or no file: the fallbacks.
    ('https://archive.ubuntu.com/ubuntu/\tpriority:1\nhttp://security.ubuntu.com/ubuntu/\tpriority:2\n',
     ['http://archive.ubuntu.com/ubuntu/', 'http://mirrors.edge.kernel.org/ubuntu/']),
    ('', ['http://archive.ubuntu.com/ubuntu/', 'http://mirrors.edge.kernel.org/ubuntu/']),
    (None, ['http://archive.ubuntu.com/ubuntu/', 'http://mirrors.edge.kernel.org/ubuntu/']),
)


class ContainerMirrorsTest(unittest.TestCase):
    """#5510: the Tier 2 containers try another mirror on each attempt, the
    runner's own first. test_tier2_apt_cache runs the workflow's shell
    against the same cases, so the step and this module cannot differ."""

    def test_the_runner_mirror_comes_first_then_the_fallbacks(self):
        module = load_mirrors()
        self.assertEqual(module.FALLBACK_MIRRORS,
                         ('http://archive.ubuntu.com/ubuntu/', 'http://mirrors.edge.kernel.org/ubuntu/'))
        for text, expected in CONTAINER_CASES:
            with self.subTest(text=text), tempfile.TemporaryDirectory() as directory:
                path = Path(directory) / 'apt-mirrors.txt'
                if text is not None:
                    path.write_text(text)
                self.assertEqual(module.container_mirrors(path), expected)

    def test_the_fallbacks_are_the_hosts_known_archive_over_http(self):
        # The archive the host recognizer knows, without TLS: the stock
        # container has no CA certificates before Install Git.
        module = load_mirrors()
        archive = module.ARCHIVE.replace('\\', '').replace('https://', 'http://')
        self.assertEqual(module.FALLBACK_MIRRORS[0], archive)


class HostAptMirrorsTest(unittest.TestCase):
    def execute(self, text, repeat=1, *, probe=None, github_actions=False):
        module = load_mirrors()
        probe_fn = probe if probe is not None else (lambda: (True, ''))
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'apt-mirrors.txt'
            path.write_text(text)
            path.chmod(0o640)
            stdout = io.StringIO()
            for _ in range(repeat):
                with contextlib.redirect_stdout(stdout):
                    code = module.configure(path, probe=probe_fn, github_actions=github_actions)
                self.assertEqual(code, 0)
            self.assertEqual(path.stat().st_mode & 0o777, 0o640)
            self.assertEqual([p.name for p in Path(directory).iterdir()], ['apt-mirrors.txt'])
            return path.read_text()

    def test_known_list_prefers_existing_https_archive_and_keeps_fallbacks(self):
        self.assertEqual(self.execute(ORIGINAL), EXPECTED)

    def test_idempotent(self):
        calls = 0

        def probe():
            nonlocal calls
            calls += 1
            return True, ''

        self.assertEqual(self.execute(ORIGINAL, repeat=2, probe=probe), EXPECTED)
        self.assertEqual(calls, 1)
        self.assertEqual(self.execute(EXPECTED, probe=lambda: self.fail('probe should not run')), EXPECTED)

    def test_unknown_partial_and_duplicate_layouts_are_unchanged(self):
        for text in ('https://ports.ubuntu.com/ubuntu-ports/\tpriority:1\n',
                     ORIGINAL.replace('priority:1', 'priority:1 arch:amd64'),
                     ORIGINAL.replace('priority:2', 'priority:7'),
                     ORIGINAL + 'http://azure.archive.ubuntu.com/ubuntu/\tpriority:4\n'):
            with self.subTest(text=text):
                self.assertEqual(self.execute(text, probe=lambda: self.fail('probe should not run')), text)

    def test_missing_and_linked_lists_are_unchanged(self):
        with tempfile.TemporaryDirectory() as directory:
            missing = Path(directory) / 'absent'
            subprocess.run([sys.executable, str(SCRIPT), str(missing)], check=True,
                           capture_output=True, timeout=5)
            self.assertFalse(missing.exists())
            target = Path(directory) / 'target'
            target.write_text(ORIGINAL)
            link = Path(directory) / 'linked'
            link.symlink_to(target)
            subprocess.run([sys.executable, str(SCRIPT), str(link)], check=True,
                           capture_output=True, timeout=5)
            self.assertTrue(link.is_symlink())
            self.assertEqual(target.read_text(), ORIGINAL)

    def test_unreachable_archive_keeps_existing_priority_and_warns_in_gha(self):
        module = load_mirrors()
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'apt-mirrors.txt'
            path.write_text(ORIGINAL)
            stdout = io.StringIO()
            with mock.patch.dict(os.environ, {'GITHUB_ACTIONS': 'false'}), contextlib.redirect_stdout(stdout):
                code = module.configure(path, probe=lambda: (False, 'timed out'))
            self.assertEqual(code, 0)
            self.assertEqual(path.read_text(), ORIGINAL)
            expected_msg = 'host apt: https://archive.ubuntu.com/ubuntu/ unreachable (timed out); keeping existing mirror priority'
            self.assertIn(expected_msg, stdout.getvalue())
            self.assertNotIn('::warning::', stdout.getvalue())

            gha_stdout = io.StringIO()
            with mock.patch.dict(os.environ, {'GITHUB_ACTIONS': 'true'}), contextlib.redirect_stdout(gha_stdout):
                code = module.configure(path, probe=lambda: (False, 'timed out'))
            self.assertEqual(code, 0)
            self.assertEqual(path.read_text(), ORIGINAL)
            self.assertIn(f'::warning::{expected_msg}', gha_stdout.getvalue())

    def test_probe_archive_reachable_handles_success_and_errors(self):
        module = load_mirrors()
        seen = {}

        class FakeResponse:
            status = 200

            def __enter__(self):
                return self

            def __exit__(self, *args):
                return False

        class FakeOpener:
            def __init__(self, outcome):
                self.outcome = outcome

            def open(self, request, timeout=None):
                seen['url'] = request.full_url
                seen['method'] = request.get_method()
                seen['timeout'] = timeout
                if isinstance(self.outcome, Exception):
                    raise self.outcome
                return self.outcome

        ok, reason = module.probe_archive_reachable(opener=FakeOpener(FakeResponse()))
        self.assertTrue(ok)
        self.assertEqual(reason, '')
        self.assertEqual(seen, {'url': module.ARCHIVE_URL, 'method': 'HEAD', 'timeout': module.PROBE_TIMEOUT_SECONDS})

        http_err = urllib.error.HTTPError(module.ARCHIVE_URL, 503, 'Service Unavailable', hdrs=None, fp=None)
        self.assertEqual(module.probe_archive_reachable(opener=FakeOpener(http_err)), (False, 'HTTP 503'))
        self.assertEqual(
            module.probe_archive_reachable(opener=FakeOpener(urllib.error.URLError('connection refused'))),
            (False, 'connection refused'),
        )
        self.assertEqual(
            module.probe_archive_reachable(opener=FakeOpener(TimeoutError('timed out'))),
            (False, 'timed out'),
        )

    def test_probe_archive_reachable_respects_https_proxy(self):
        module = load_mirrors()
        real_build_opener = urllib.request.build_opener
        captured_proxies = {}

        class FakeResponse:
            status = 200

            def __enter__(self):
                return self

            def __exit__(self, *args):
                return False

        def fake_build_opener(*args, **kwargs):
            opener = real_build_opener(*args, **kwargs)
            for handler in opener.handlers:
                if isinstance(handler, urllib.request.ProxyHandler):
                    captured_proxies.update(handler.proxies)
            opener.open = lambda request, timeout=None: FakeResponse()
            return opener

        with mock.patch.dict(os.environ, {'HTTPS_PROXY': 'http://proxy.example:8080'}, clear=False), \
                mock.patch.object(module.urllib.request, 'build_opener', side_effect=fake_build_opener):
            ok, reason = module.probe_archive_reachable()
        self.assertTrue(ok)
        self.assertEqual(reason, '')
        self.assertEqual(captured_proxies.get('https'), 'http://proxy.example:8080')

    def test_main_uses_probe_and_validates_arguments(self):
        module = load_mirrors()
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'apt-mirrors.txt'
            path.write_text(ORIGINAL)
            stdout = io.StringIO()
            with mock.patch.object(module, 'probe_archive_reachable', return_value=(False, 'blocked')), \
                    contextlib.redirect_stdout(stdout):
                code = module.main(['host_apt_mirrors.py', str(path)])
            self.assertEqual(code, 0)
            self.assertEqual(path.read_text(), ORIGINAL)
        stderr = io.StringIO()
        with contextlib.redirect_stderr(stderr):
            self.assertEqual(module.main(['host_apt_mirrors.py', 'a', 'b']), 2)

    def test_rewrite_failure_is_not_reported_as_success(self):
        module = load_mirrors()
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'apt-mirrors.txt'
            path.write_text(ORIGINAL)
            tools = Path(directory) / 'tools'
            tools.mkdir()
            sed = tools / 'sed'
            sed.write_text('#!/usr/bin/env bash\nexit 42\n')
            sed.chmod(0o755)
            with mock.patch.dict(os.environ, {'PATH': str(tools) + os.pathsep + os.environ['PATH']}):
                code = module.configure(path, probe=lambda: (True, ''))
            self.assertEqual(code, 42)
            self.assertEqual(path.read_text(), ORIGINAL)

    def test_existing_host_jobs_prepare_mirrors_before_package_work(self):
        workflow = (ROOT / '.github/workflows/build-project.yaml').read_text()
        for name, boundary in (('rust-tests-linux', 'Install libuuid and GIO'),
                               ('linux-qt-frontend', 'Install Build Dependencies'),
                               ('ubuntu-build', 'Build OBS Studio')):
            body = re.search(rf'^  {name}:\n(.*?)(?=^  [a-z0-9-]+:|\Z)', workflow, re.M | re.S).group(1)
            with self.subTest(job=name):
                self.assertIn(INVOCATION, body)
                if name == 'ubuntu-build':
                    self.assertLess(body.index(INVOCATION), body.index(boundary))
                else:
                    script = body.split(boundary, 1)[1]
                    self.assertLess(script.index(INVOCATION), script.index('sudo apt-get'))
                # The helper is Python: the step has to have uv before it, either
                # in this job or in a setup-uv step of its own.
                self.assertIn('setup-uv', body.split(INVOCATION, 1)[0])


if __name__ == '__main__':
    unittest.main()
