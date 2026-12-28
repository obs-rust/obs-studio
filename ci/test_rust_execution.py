"""The faster Rust runner must retain scope, doctests and failure propagation (#1694)."""
import importlib.util
from pathlib import Path
import subprocess
import unittest
from unittest import mock

spec = importlib.util.spec_from_file_location('execution_gate', Path(__file__).with_name('local_gate.py'))
gate = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gate)


THREADS_VARIABLE = 'OBS_GATE_TEST_THREADS'
MANAGED = {'SOLDR_FORCE_MANAGED_CARGO_SUBCOMMANDS': '1', 'SOLDR_RESOLVER_ORDER': 'embed,live'}


class RustExecutionTest(unittest.TestCase):
    def calls(self, packages, tool=MANAGED, failure=None, threads=None, level='reduced',
              cpus=4, avail_bytes=16 * 1024 ** 3, is_linux=True):
        # The caller's own setting must not decide what these checks see (#2769).
        with mock.patch.dict(gate.os.environ, {'OBS_PARITY_CASES': level}, clear=False), \
             mock.patch.object(gate, 'managed_nextest_env', return_value=tool, create=True), \
             mock.patch.object(gate, 'soldr_cargo', side_effect=failure) as cargo, \
             mock.patch.object(gate, 'cpu_limit', return_value=cpus), \
             mock.patch.object(gate.host_platform, 'is_linux', return_value=is_linux), \
             mock.patch.object(gate, 'linux_available_memory_bytes', return_value=avail_bytes, create=True):
            gate.os.environ.pop(THREADS_VARIABLE, None)
            if threads is not None:
                gate.os.environ[THREADS_VARIABLE] = threads
            gate.rust_tests(packages)
            return cargo.call_args_list

    def test_workspace_uses_bounded_runner_then_all_doctests(self):
        calls = self.calls(['--workspace'])
        self.assertEqual(calls[0].args[0], ['nextest', 'run', '--workspace', '--locked', '--no-fail-fast', '--test-threads', '6',
            '--profile', 'default', '--config-file', str(Path(gate.__file__).with_name('nextest.toml')),
            '--user-config-file', 'none', '--ignore-default-filter', '--retries', '0', '--no-tests', 'fail'])
        # soldr fetches its pinned nextest from the catalogue; no binary of ours on PATH (#7251).
        self.assertEqual(calls[0].args[1]['SOLDR_FORCE_MANAGED_CARGO_SUBCOMMANDS'], '1')
        self.assertEqual(calls[0].args[1]['SOLDR_RESOLVER_ORDER'], 'embed,live')
        self.assertNotIn('PATH', calls[0].args[1])
        self.assertEqual(calls[1].args[0], ['test', '--workspace', '--locked', '--doc'])

    def test_full_parity_level_uses_the_unbudgeted_profile(self):
        # #2888: the time budget is for the reduced level; full sweeps and
        # full-size proptests (local, nightly, release) are not timed out.
        for level in ('', 'full', '100'):
            args = self.calls(['--workspace'], level=level)[0].args[0]
            self.assertEqual(args[args.index('--profile') + 1], 'full', level)
        args = self.calls(['--workspace'], level='25')[0].args[0]
        self.assertEqual(args[args.index('--profile') + 1], 'default')

    def test_changed_crate_scope_applies_to_runner_and_doctests(self):
        packages = ['-p', 'obs-data', '-p', 'obs-util']
        calls = self.calls(packages)
        for call in calls:
            for package in ('obs-data', 'obs-util'):
                self.assertIn(package, call.args[0])
            self.assertNotIn('--workspace', call.args[0])

    def test_only_scoped_packages_retain_cargo_zero_test_behavior(self):
        for scope, expected in [(['--workspace'], 'fail'), (['-p', 'libobs-rust'], 'pass')]:
            args = self.calls(scope)[0].args[0]
            self.assertEqual(args[args.index('--no-tests') + 1], expected)

    def test_nextest_threads_follow_the_host_override(self):
        # A larger host can raise the bound for its own gate run; CI never sets
        # the variable, so 4-vCPU runners keep the default of 6 (#2769, #3071).
        args = self.calls(['--workspace'], threads='16')[0].args[0]
        self.assertEqual(args[args.index('--test-threads') + 1], '16')

    def test_high_core_host_scales_nextest_threads_to_auto_max(self):
        args = self.calls(['--workspace'], cpus=32, avail_bytes=64 * 1024 ** 3)[0].args[0]
        self.assertEqual(args[args.index('--test-threads') + 1], '16')

    def test_tight_memory_throttles_nextest_threads(self):
        args = self.calls(['--workspace'], cpus=16, avail_bytes=4 * 1024 ** 3)[0].args[0]
        self.assertEqual(args[args.index('--test-threads') + 1], '4')

    def test_unsupported_host_retains_the_complete_cargo_test_command(self):
        calls = self.calls(['--workspace'], tool=None)
        self.assertEqual(len(calls), 1)
        self.assertEqual(calls[0].args[0], ['test', '--workspace', '--locked'])

    def test_failed_unit_suite_still_runs_doctests_and_fails_the_gate(self):
        error = subprocess.CalledProcessError(100, ['nextest'])
        with mock.patch.object(gate, 'managed_nextest_env', return_value=MANAGED, create=True), \
             mock.patch.object(gate, 'soldr_cargo', side_effect=[error, None]) as cargo, \
             self.assertRaises(subprocess.CalledProcessError):
            gate.rust_tests(['--workspace'])
        self.assertEqual(cargo.call_args_list[-1].args[0], ['test', '--workspace', '--locked', '--doc'])

    def test_executor_sources_are_attested_inputs_and_trust_surfaces(self):
        import tomllib
        data = tomllib.loads((Path(__file__).resolve().parent.parent / 'local-gate.toml').read_text())
        for path in ('ci/local_gate.py', 'ci/nextest_tool.py', 'ci/nextest.toml'):
            self.assertIn(path, data['gate']['lanes']['rust-test']['keep'])
        self.assertIn('ci/nextest_tool.py', data['gate']['trust']['surfaces'])

    def test_failed_doctest_fails_the_gate(self):
        error = subprocess.CalledProcessError(101, ['test', '--doc'])
        with self.assertRaises(subprocess.CalledProcessError):
            self.calls(['--workspace'], failure=[None, error])


if __name__ == '__main__':
    unittest.main()
