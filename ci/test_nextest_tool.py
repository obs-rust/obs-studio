"""cargo-nextest comes from soldr's catalogue fetch, never from an upstream download (#7251)."""
from pathlib import Path
import unittest
from unittest import mock

import importlib.util

spec = importlib.util.spec_from_file_location('nextest_tool_test_target', Path(__file__).with_name('nextest_tool.py'))
nextest_tool = importlib.util.module_from_spec(spec)
spec.loader.exec_module(nextest_tool)


class ManagedNextestTest(unittest.TestCase):
    def test_linux_forces_soldrs_pinned_binary_over_one_on_path(self):
        with mock.patch.object(nextest_tool.host, 'is_linux', return_value=True):
            env = nextest_tool.managed_nextest_env()
        self.assertEqual(env['SOLDR_FORCE_MANAGED_CARGO_SUBCOMMANDS'], '1')

    def test_linux_resolves_only_through_the_sha_pinned_catalogue(self):
        # `api` (the unpinned GitHub Releases hop), `binstall` and `quickinstall`
        # stay off, so a catalogue miss fails instead of reaching nextest-rs.
        with mock.patch.object(nextest_tool.host, 'is_linux', return_value=True):
            env = nextest_tool.managed_nextest_env()
        self.assertEqual(env['SOLDR_RESOLVER_ORDER'].split(','), ['embed', 'live'])

    def test_callers_cannot_mutate_the_shared_policy(self):
        with mock.patch.object(nextest_tool.host, 'is_linux', return_value=True):
            nextest_tool.managed_nextest_env()['SOLDR_RESOLVER_ORDER'] = 'api'
            self.assertEqual(nextest_tool.managed_nextest_env()['SOLDR_RESOLVER_ORDER'], 'embed,live')

    def test_unsupported_hosts_keep_the_cargo_runner(self):
        with mock.patch.object(nextest_tool.host, 'is_linux', return_value=False):
            self.assertIsNone(nextest_tool.managed_nextest_env())

    def test_nothing_here_downloads(self):
        source = Path(nextest_tool.__file__).read_text()
        for needle in ('urllib', 'urlopen', 'https://', 'github.com'):
            self.assertNotIn(needle, source)


if __name__ == '__main__':
    unittest.main()
