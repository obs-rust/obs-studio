#!/usr/bin/env -S uv run --script
"""The scheduled seed must fill the archive the builds already restore.

The value is in the *parity*: a seed job that writes a different path or key
warms nothing, and the build jobs would keep re-downloading. These tests pin
that parity against build-project.yaml rather than against a copy of the key.
"""
from __future__ import annotations

import importlib.util
from pathlib import Path
import re
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent
HELPER = ROOT / 'ci' / 'seed_apt_cache.py'
BUILD = ROOT / '.github' / 'workflows' / 'build-project.yaml'
SEED = ROOT / '.github' / 'workflows' / 'apt-seed.yaml'


def load():
    spec = importlib.util.spec_from_file_location('seed_apt_cache', HELPER)
    assert spec is not None and spec.loader is not None, HELPER
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def key_of(block: str) -> str:
    match = re.search(r'(?m)^\s+key: (.+)$', block)
    assert match, 'no key in block'
    return match.group(1).strip()


def restore_of(workflow: str) -> str:
    return workflow.split('id: apt-cache', 1)[1].split('\n      - ', 1)[0]


def step(workflow: str, name: str) -> str:
    start = workflow.index(f'- name: {name}')
    return workflow[start:].split('\n      - ', 1)[0]


class PackageListTest(unittest.TestCase):
    def setUp(self):
        self.seed = load()

    def test_comments_and_blanks_are_not_packages(self):
        names = self.seed.selected_packages()
        self.assertTrue(names)
        self.assertNotIn('', names)
        self.assertFalse([name for name in names if name.startswith('#')])

    def test_count_ignores_partials_and_other_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            (base / 'a.deb').write_bytes(b'x')
            (base / 'b.deb').write_bytes(b'x')
            (base / 'c.deb.partial').write_bytes(b'x')
            (base / 'lock').write_bytes(b'')
            self.assertEqual(self.seed.archive_count(base), 2)

    def test_a_spent_budget_does_not_run_a_command(self):
        self.assertEqual(self.seed.bounded(['true'], 0), 124)


class ParityTest(unittest.TestCase):
    def setUp(self):
        self.build = BUILD.read_text()
        self.seed = SEED.read_text()

    def test_seed_restores_the_key_shape_the_builds_publish(self):
        producer = self.build.split('- name: Save apt Downloads', 1)[1].split('\n      - ', 1)[0]
        suffix = '-${{ steps.apt-count.outputs.count }}'
        published = key_of(producer)
        self.assertTrue(published.endswith(suffix), published)
        base = published.removesuffix(suffix)
        self.assertIn(base + '-', restore_of(self.seed), 'seed must restore the same prefix')
        self.assertEqual(key_of(step(self.seed, 'Save apt Downloads 💾')),
                         base + '-${{ steps.apt-count.outputs.count }}')

    def test_seed_writes_the_path_the_builds_read(self):
        self.assertIn('path: .tier2-apt-archives/*.deb', restore_of(self.seed))
        self.assertIn('path: .tier2-apt-archives/*.deb',
                      step(self.seed, 'Save apt Downloads 💾'))
        self.assertIn('path: .tier2-apt-archives/*.deb', self.build)

    def test_seed_uses_the_sanctioned_cache_action(self):
        self.assertNotIn('actions/cache@', self.seed)
        self.assertIn('uses: ./.github/actions/cache', self.seed)

    def test_seed_is_scheduled_and_cannot_run_on_a_fork(self):
        self.assertIn('schedule:', self.seed)
        self.assertIn("github.repository == 'obs-rust/obs-studio'", self.seed)
        self.assertIn('timeout-minutes:', self.seed)

    def test_pinned_actions(self):
        for action in re.findall(r'uses: ([^\s]+)', self.seed):
            if action.startswith('./'):
                continue
            self.assertRegex(action, r'@[0-9a-f]{40}$')


# Captured from `apt-get install --print-uris` (no -s) on ubuntu:24.04 for
# `hello jq`: one quoted URI line per .deb of the resolved closure.
PRINT_URIS_OUTPUT = """\
'http://archive.ubuntu.com/ubuntu/pool/main/h/hello/hello_2.10-3build1_amd64.deb' hello_2.10-3build1_amd64.deb 26006 MD5Sum:a8c3bcd3c6cc4039a774bae2c1d3cb99
'http://archive.ubuntu.com/ubuntu/pool/main/libo/libonig/libonig5_6.9.9-1build1_amd64.deb' libonig5_6.9.9-1build1_amd64.deb 172336 MD5Sum:1bf29744d49a40aa21a7cb685d78ff44
'http://archive.ubuntu.com/ubuntu/pool/main/j/jq/libjq1_1.7.1-3ubuntu0.24.04.3_amd64.deb' libjq1_1.7.1-3ubuntu0.24.04.3_amd64.deb 142802 MD5Sum:ed8a7f6e14fc3d590be60ac8442ec746
'http://archive.ubuntu.com/ubuntu/pool/main/j/jq/jq_1.7.1-3ubuntu0.24.04.3_amd64.deb' jq_1.7.1-3ubuntu0.24.04.3_amd64.deb 65786 MD5Sum:bb3174a0034144ed70b3e8ea6602baf8
"""

# The same request with -s, which is what expected_count ran (#7300): apt
# simulates the install and prints no URI at all, so the count was always 0.
SIMULATE_OUTPUT = """\
Reading package lists...
Building dependency tree...
Reading state information...
The following additional packages will be installed:
  libjq1 libonig5
The following NEW packages will be installed:
  hello jq libjq1 libonig5
0 upgraded, 4 newly installed, 0 to remove and 4 not upgraded.
Inst hello (2.10-3build1 Ubuntu:24.04/noble [amd64])
Conf hello (2.10-3build1 Ubuntu:24.04/noble [amd64])
"""

CLOSURE = {
    'hello_2.10-3build1_amd64.deb',
    'libonig5_6.9.9-1build1_amd64.deb',
    'libjq1_1.7.1-3ubuntu0.24.04.3_amd64.deb',
    'jq_1.7.1-3ubuntu0.24.04.3_amd64.deb',
}


class ClosureTest(unittest.TestCase):
    """The completion test needs the closure apt would download (#5556, #7300)."""

    def setUp(self):
        self.seed = load()

    def test_print_uris_output_names_every_deb_of_the_closure(self):
        self.assertEqual(self.seed.parse_closure(PRINT_URIS_OUTPUT), CLOSURE)

    def test_runner_mirror_list_uris_name_the_closure(self):
        # GitHub's ubuntu-26.04 image points apt at a mirror list, so every
        # URI is mirror+file:, not http(s). Dispatch run 50507267545 printed
        # these lines and still logged 0/0 (#7300). The file name is apt's
        # archive name (~ stays ~), which is what the archive holds.
        output = (
            "'mirror+file:/etc/apt/apt-mirrors.txt/pool/universe/c/cmocka/libcmocka0_2.0.2-1_amd64v3.deb'"
            " libcmocka0_2.0.2-1_amd64v3.deb 29332 MD5Sum:001cc5a1e5c33c78e300713ea69439fc\n"
            "'mirror+file:/etc/apt/apt-mirrors.txt/pool/main/m/mesa/libgl1-mesa-dev_26.2.4-1ubuntu1%7e26.04.1_amd64v3.deb'"
            " libgl1-mesa-dev_26.2.4-1ubuntu1~26.04.1_amd64v3.deb 16492 MD5Sum:5f362953376bc6e61a41a14d3caf5f5a\n"
            "'mirror+file:/etc/apt/apt-mirrors.txt/pool/universe/w/websocketpp/libwebsocketpp-dev_0.8.2%2bgit20250909-2_amd64v3.deb'"
            " libwebsocketpp-dev_0.8.2+git20250909-2_amd64v3.deb 125788 MD5Sum:b8977ea6484dd7da2e3a6e630d6d15dc\n"
        )
        self.assertEqual(self.seed.parse_closure(output), {
            'libcmocka0_2.0.2-1_amd64v3.deb',
            'libgl1-mesa-dev_26.2.4-1ubuntu1~26.04.1_amd64v3.deb',
            'libwebsocketpp-dev_0.8.2+git20250909-2_amd64v3.deb',
        })

    def test_simulation_output_has_no_closure(self):
        # Why the scheduled runs logged 404/0 and 0/0.
        self.assertEqual(self.seed.parse_closure(SIMULATE_OUTPUT), set())

    def test_closure_command_prints_uris_without_simulating(self):
        command = self.seed.closure_command(['hello', 'jq'], Path('/empty'))
        self.assertIn('--print-uris', command)
        self.assertNotIn('-s', command)
        self.assertNotIn('--simulate', command)
        self.assertNotIn('--download-only', command)
        self.assertEqual(command[-2:], ['hello', 'jq'])

    def test_closure_command_resolves_against_an_empty_archive(self):
        # --print-uris leaves out every .deb already in Dir::Cache::archives,
        # so resolving against a populated archive would undercount.
        command = self.seed.closure_command(['hello'], Path('/empty'))
        self.assertIn('Dir::Cache::archives=/empty', command)

    def test_stale_versions_do_not_complete_the_archive(self):
        # Run 50401323516 restored 404 .debs for a 362-package closure: older
        # versions stay in the archive, so the plain count overstates it.
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            for index in range(10):
                (base / f'old{index}_1.0_amd64.deb').write_bytes(b'x')
            (base / 'hello_2.10-3build1_amd64.deb').write_bytes(b'x')
            self.assertEqual(self.seed.held(base, CLOSURE), 1)


class SeedLoopTest(unittest.TestCase):
    """A seed stops as soon as the archive holds the closure (#7300)."""

    def setUp(self):
        self.seed = load()
        self.updates = 0
        self.downloads = 0
        self.resolved_after = []
        self.tmp = tempfile.TemporaryDirectory()
        self.directory = Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def fake_bounded(self, command, limit):
        if 'update' in command:
            self.updates += 1
        if '--download-only' in command:
            self.downloads += 1
            for name in CLOSURE:
                (self.directory / name).write_bytes(b'x')
        return 0

    def run_seed(self, closure):
        def resolve(packages):
            self.resolved_after.append(self.updates)
            return set(closure)

        with mock.patch.object(self.seed, 'resolved_closure', side_effect=resolve), \
                mock.patch.object(self.seed, 'bounded', side_effect=self.fake_bounded), \
                mock.patch.object(self.seed.apt_fast, 'prefetch_apt_uris', return_value=None), \
                mock.patch.object(self.seed.time, 'sleep'):
            return self.seed.seed(self.directory, ['hello', 'jq'], 2700, 12)

    def test_first_complete_attempt_ends_the_seed(self):
        self.assertEqual(self.run_seed(CLOSURE), len(CLOSURE))
        self.assertEqual(self.updates, 1)
        self.assertEqual(self.downloads, 1)

    def test_the_closure_is_resolved_after_apt_update(self):
        # Resolved before the first update, against the runner image's stale
        # lists, apt named nothing: dispatch run 50500895355 logged 0/0 (#7300).
        self.run_seed(CLOSURE)
        self.assertTrue(self.resolved_after)
        self.assertGreaterEqual(self.resolved_after[0], 1)

    def test_a_held_closure_needs_no_download(self):
        for name in CLOSURE:
            (self.directory / name).write_bytes(b'x')
        self.run_seed(CLOSURE)
        self.assertEqual(self.updates, 1)
        self.assertEqual(self.downloads, 0)

    def test_without_a_closure_one_idle_round_ends_the_seed(self):
        # Apt gave no closure: the loop stops once a round adds nothing.
        self.run_seed(set())
        self.assertEqual(self.updates, 2)

if __name__ == '__main__':
    unittest.main()
