"""The faster Rust runner must retain scope, doctests and failure propagation (#1694)."""
import importlib.util
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest import mock

spec = importlib.util.spec_from_file_location('execution_gate', Path(__file__).with_name('local_gate.py'))
gate = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gate)


THREADS_VARIABLE = 'OBS_GATE_TEST_THREADS'
MANAGED = {'SOLDR_FORCE_MANAGED_CARGO_SUBCOMMANDS': '1', 'SOLDR_RESOLVER_ORDER': 'embed,live'}
CI_ENV_VARS = ('CI', 'GITHUB_ACTIONS', 'OBS_NEXTEST_VERBOSE', 'GITHUB_STEP_SUMMARY')


class RustExecutionTest(unittest.TestCase):
    def calls(self, packages, tool=MANAGED, failure=None, threads=None, level='reduced', extra_env=None,
              cpus=4, avail_bytes=16 * 1024 ** 3, is_linux=True):
        # The caller's own setting (including CI env vars) must not decide what these checks see (#2769, #8220).
        with mock.patch.dict(gate.os.environ, {'OBS_PARITY_CASES': level}, clear=False), \
             mock.patch.object(gate, 'managed_nextest_env', return_value=tool, create=True), \
             mock.patch.object(gate, 'soldr_cargo', side_effect=failure) as cargo, \
             mock.patch.object(gate, 'cpu_limit', return_value=cpus), \
             mock.patch.object(gate.host_platform, 'is_linux', return_value=is_linux), \
             mock.patch.object(gate, 'linux_available_memory_bytes', return_value=avail_bytes, create=True):
            gate.os.environ.pop(THREADS_VARIABLE, None)
            for key in CI_ENV_VARS:
                gate.os.environ.pop(key, None)
            if threads is not None:
                gate.os.environ[THREADS_VARIABLE] = threads
            if extra_env:
                gate.os.environ.update(extra_env)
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

    def test_ci_selects_compact_profiles_and_allows_verbose_opt_out(self):
        # #8220: CI uses compact `ci` / `ci-full` profiles; OBS_NEXTEST_VERBOSE=1 opts back out.
        for ci_var in ('GITHUB_ACTIONS', 'CI'):
            with self.subTest(ci_var=ci_var, level='25'):
                calls = self.calls(['--workspace'], level='25', extra_env={ci_var: 'true'})
                args = calls[0].args[0]
                self.assertEqual(args[args.index('--profile') + 1], 'ci')
                self.assertEqual(calls[1].args[0], ['test', '--workspace', '--locked', '--doc', '--', '--quiet'])
            for level in ('', 'full', '100'):
                with self.subTest(ci_var=ci_var, level=level):
                    args = self.calls(['--workspace'], level=level, extra_env={ci_var: 'true'})[0].args[0]
                    self.assertEqual(args[args.index('--profile') + 1], 'ci-full')
            with self.subTest(ci_var=ci_var, verbose=True):
                calls = self.calls(
                    ['--workspace'],
                    level='25',
                    extra_env={ci_var: 'true', 'OBS_NEXTEST_VERBOSE': '1'},
                )
                self.assertEqual(calls[0].args[0][calls[0].args[0].index('--profile') + 1], 'default')
                self.assertEqual(calls[1].args[0], ['test', '--workspace', '--locked', '--doc'])
                calls_full = self.calls(
                    ['--workspace'],
                    level='full',
                    extra_env={ci_var: 'true', 'OBS_NEXTEST_VERBOSE': '1'},
                )
                self.assertEqual(calls_full[0].args[0][calls_full[0].args[0].index('--profile') + 1], 'full')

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

    def test_unsupported_host_passes_quiet_under_ci(self):
        calls = self.calls(['--workspace'], tool=None, extra_env={'GITHUB_ACTIONS': 'true'})
        self.assertEqual(len(calls), 1)
        self.assertEqual(calls[0].args[0], ['test', '--workspace', '--locked', '--', '--quiet'])

    def test_native_rust_checks_passes_quiet_only_under_ci(self):
        for env, expected in (
            ({}, ['test', '--workspace', '--locked']),
            ({'GITHUB_ACTIONS': 'true'}, ['test', '--workspace', '--locked', '--', '--quiet']),
            ({'CI': 'true'}, ['test', '--workspace', '--locked', '--', '--quiet']),
        ):
            with self.subTest(env=env), \
                 mock.patch.dict(gate.os.environ, {}, clear=False), \
                 mock.patch.object(gate, 'soldr_cargo') as cargo, \
                 mock.patch.object(gate, 'soldr_lint') as lint, \
                 mock.patch.object(gate, 'tracked_files', return_value=[]), \
                 mock.patch.object(gate, 'rust_workspace_fmt'), \
                 mock.patch.object(gate, 'native_registration_fmt'):
                for key in CI_ENV_VARS:
                    gate.os.environ.pop(key, None)
                gate.os.environ.update(env)
                gate.native_rust_checks()
                self.assertEqual(cargo.call_args_list[0].args[0], expected)
                lint.assert_called_once_with(['--host-only', '--only', 'clippy', '--workspace', '--locked'])

    def test_rust_tests_publishes_junit_summary_in_finally_on_pass_and_failure(self):
        xml = (
            '<testsuite name="obs-util" tests="1" time="1.50">'
            '<testcase name="sample_case" classname="obs-util" time="1.50"/>'
            '</testsuite>'
        )
        for should_fail in (False, True):
            with self.subTest(should_fail=should_fail), tempfile.TemporaryDirectory() as tmp:
                target_dir = Path(tmp) / 'target'
                summary = Path(tmp) / 'step-summary.md'
                junit = target_dir / 'nextest' / 'ci' / 'junit-ci.xml'

                def fake_cargo(args, env=None):
                    if args[0] == 'nextest':
                        junit.parent.mkdir(parents=True, exist_ok=True)
                        junit.write_text(xml, encoding='utf-8')
                        if should_fail:
                            raise subprocess.CalledProcessError(100, ['nextest'])

                env = {
                    'GITHUB_ACTIONS': 'true',
                    'OBS_PARITY_CASES': '25',
                    'CARGO_TARGET_DIR': str(target_dir),
                    'GITHUB_STEP_SUMMARY': str(summary),
                }
                with mock.patch.dict(gate.os.environ, {}, clear=False), \
                     mock.patch.object(gate, 'managed_nextest_env', return_value=MANAGED, create=True), \
                     mock.patch.object(gate, 'soldr_cargo', side_effect=fake_cargo):
                    for key in CI_ENV_VARS:
                        gate.os.environ.pop(key, None)
                    gate.os.environ.update(env)
                    if should_fail:
                        with self.assertRaises(subprocess.CalledProcessError):
                            gate.rust_tests(['--workspace'])
                    else:
                        gate.rust_tests(['--workspace'])

                self.assertTrue(summary.is_file(), 'expected $GITHUB_STEP_SUMMARY to be written')
                rendered = summary.read_text(encoding='utf-8')
                self.assertIn('sample_case', rendered)
                self.assertIn('--workspace', rendered)

    def test_rust_tests_summary_renderer_is_fail_open_on_corrupt_junit(self):
        with tempfile.TemporaryDirectory() as tmp:
            target_dir = Path(tmp) / 'target'
            summary = Path(tmp) / 'step-summary.md'
            junit = target_dir / 'nextest' / 'ci' / 'junit-ci.xml'

            def fake_cargo(args, env=None):
                if args[0] == 'nextest':
                    junit.parent.mkdir(parents=True, exist_ok=True)
                    junit.write_text('<broken', encoding='utf-8')

            env = {
                'GITHUB_ACTIONS': 'true',
                'OBS_PARITY_CASES': '25',
                'CARGO_TARGET_DIR': str(target_dir),
                'GITHUB_STEP_SUMMARY': str(summary),
            }
            with mock.patch.dict(gate.os.environ, {}, clear=False), \
                 mock.patch.object(gate, 'managed_nextest_env', return_value=MANAGED, create=True), \
                 mock.patch.object(gate, 'soldr_cargo', side_effect=fake_cargo):
                for key in CI_ENV_VARS:
                    gate.os.environ.pop(key, None)
                gate.os.environ.update(env)
                gate.rust_tests(['--workspace'])
            self.assertIn('Malformed', summary.read_text(encoding='utf-8'))

    def test_failed_unit_suite_still_runs_doctests_and_fails_the_gate(self):
        error = subprocess.CalledProcessError(100, ['nextest'])
        with mock.patch.dict(gate.os.environ, {}, clear=False), \
             mock.patch.object(gate, 'managed_nextest_env', return_value=MANAGED, create=True), \
             mock.patch.object(gate, 'soldr_cargo', side_effect=[error, None]) as cargo:
            for key in CI_ENV_VARS:
                gate.os.environ.pop(key, None)
            with self.assertRaises(subprocess.CalledProcessError):
                gate.rust_tests(['--workspace'])
        self.assertEqual(cargo.call_args_list[-1].args[0], ['test', '--workspace', '--locked', '--doc'])

    def test_windows_workflow_runs_cargo_test_with_quiet(self):
        workflow = (Path(__file__).resolve().parent.parent / '.github' / 'workflows' / 'build-project.yaml').read_text(
            encoding='utf-8'
        )
        step = workflow.split('- name: Run Rust Tests 🧪', 1)[1].split('- name:', 1)[0]
        self.assertIn('soldr cargo test --workspace --locked -- --quiet', step)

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
