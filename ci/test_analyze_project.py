"""Pins the GEN-005 port of the macOS analysis steps (obs-rust/obs-studio#3040).

The workflow itself only runs from `scheduled.yaml` (`workflow_call`), so no PR
lane executes it: these tests are the offline evidence. They assert the shape
the port removed (no multi-line `run:` step, no `shell: pwsh`, no ci.toml
exception) and drive each subcommand on fixtures, including a differential run
of the old `jq -s` program when `jq` is on PATH.

Run: uv run --no-project python -m unittest ci/test_analyze_project.py
"""

import contextlib
import importlib.util
import io
import json
import os
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent
MODULE = ROOT / 'ci' / 'analyze_project.py'
WORKFLOW = ROOT / '.github' / 'workflows' / 'analyze-project.yaml'
CI_TOML = ROOT / 'ci.toml'

spec = importlib.util.spec_from_file_location('analyze_project', MODULE)
assert spec is not None and spec.loader is not None
analyze_project = importlib.util.module_from_spec(spec)
spec.loader.exec_module(analyze_project)

# The `jq -s` program the ported step ran, with every object value that is a
# compound expression parenthesized (#3051). jq 1.7 accepts only a bare term as
# an object value, so `"driver": (… ) + {…}` and `"artifacts": reduce(…) | unique`
# are compile errors there; jq 1.8 accepts both. The parentheses do not change
# the meaning, so the differential case below is the same test on every version.
JQ_PROGRAM = '''
{
  "$schema": first(.[]."$schema"),
  "version": first(.[].version),
  "runs": [{
    "tool": {
      "driver": ((first(.[].runs[].tool.driver) | del(.rules)) + {
        "rules": (reduce(.[].runs[].tool.driver.rules) as $obj ([]; . + $obj) | unique)
      })
    },
    "artifacts": (reduce(.[].runs[].artifacts) as $obj ([]; . + $obj) | unique),
    "results": ((reduce(.[].runs[].results) as $obj ([]; . + $obj))
      | del(
        .[].codeFlows[].threadFlows[].locations[].location.physicalLocation.region.endLine,
        .[].codeFlows[].threadFlows[].locations[].location.physicalLocation.region.endColumn
        | select(. == 0)
      ))
  }]
}
'''


def driver(name):
    return {'name': name, 'version': '20.1.0'}


def sarif_document(name, artifact, result):
    return {
        '$schema': 'https://json.schemastore.org/sarif-2.1.0.json',
        'version': '2.1.0',
        'runs': [
            {
                'tool': {'driver': dict(driver('clang'), rules=[{'id': 'core.NullDereference'}])},
                'artifacts': [{'location': {'uri': artifact}}],
                'results': [result],
            }
        ],
    }


def zero_region_result(entity):
    return {
        'ruleId': 'core.NullDereference',
        'message': {'text': f'warning in {entity}'},
        'locations': [{'physicalLocation': {'artifactLocation': {'uri': entity}, 'region': {'startLine': 3}}}],
        'codeFlows': [
            {
                'threadFlows': [
                    {
                        'locations': [
                            {
                                'location': {
                                    'physicalLocation': {
                                        'artifactLocation': {'uri': entity},
                                        'region': {'startLine': 1, 'endLine': 0, 'endColumn': 0},
                                    }
                                }
                            }
                        ]
                    }
                ]
            }
        ],
    }


def write_fixtures(root):
    """Two analyzer reports: a duplicated rule, a duplicated artifact, one zero region."""

    root.mkdir(parents=True, exist_ok=True)
    first = sarif_document('first', 'libobs/obs.c', zero_region_result('libobs/obs.c'))
    second = sarif_document('second', 'libobs/obs.c', zero_region_result('libobs/obs-video.c'))
    second['runs'][0]['tool']['driver']['rules'].append({'id': 'core.UndefinedBinaryOperatorResult'})
    (root / 'a.sarif').write_text(json.dumps(first), encoding='utf-8')
    (root / 'b.sarif').write_text(json.dumps(second), encoding='utf-8')
    return first, second


class WorkflowShape(unittest.TestCase):
    def test_no_multiline_run_step(self):
        text = WORKFLOW.read_text(encoding='utf-8')
        self.assertNotIn('run: |', text)
        self.assertNotIn('shell: pwsh', text)

    def test_each_step_is_one_module_call(self):
        text = WORKFLOW.read_text(encoding='utf-8')
        for command in ('setup', 'build', 'merge-sarif'):
            self.assertIn(f'uv run --no-project --script ci/analyze_project.py {command}', text)

    def test_job_runs_on_linux_without_signing(self):
        # #7125: the analysis needs no Mac and no signing secret.
        job = re.search(r'^  macos:\n(.*?)(?=^  [a-z0-9-]+:|\Z)', WORKFLOW.read_text(encoding='utf-8'), re.M | re.S)[1]
        runs_on = re.search(r'runs-on: (\S+)', job)[1]
        self.assertFalse(runs_on.startswith('macos-'), runs_on)
        self.assertNotIn('MACOS_SIGNING', job)
        self.assertNotIn('setup-macos-codesigning', job)
        self.assertIn('name: macOS 🍏 (clang-analyze)', job)

    def test_ci_toml_has_no_gen_005_block_for_the_workflow(self):
        for block in CI_TOML.read_text(encoding='utf-8').split('[[exceptions]]'):
            if 'rule = "GEN-005"' in block:
                self.assertNotIn('.github/workflows/analyze-project.yaml', block)


class Recording:
    """A `run` stand-in that records argv instead of executing anything."""

    def __init__(self, status=0):
        self.calls = []
        self.status = status

    def __call__(self, argv, cwd):
        self.calls.append((list(argv), cwd))
        return self.status


class Setup(unittest.TestCase):
    def test_provisions_the_darwin_toolchain_without_xcode_or_brew(self):
        recorder = Recording()
        with contextlib.redirect_stdout(io.StringIO()):
            status = analyze_project.setup(run=recorder)
        self.assertEqual(status, 0)
        self.assertEqual(len(recorder.calls), 1)
        argv = recorder.calls[0][0]
        self.assertEqual(argv[:3], ['soldr', 'toolchain', 'darwin'])
        self.assertIn('--json', argv)
        self.assertNotIn('xcode-select', ' '.join(argv))
        self.assertNotIn('brew', argv)

    def test_propagates_a_provisioning_failure(self):
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(analyze_project.setup(run=Recording(status=3)), 3)


TOOLCHAIN = {'clang': '/tc/clang', 'clangxx': '/tc/clang++', 'sdk': '/tc/sdk', 'cmake_toolchain_file': '/tc/darwin.cmake'}


class Checkers(unittest.TestCase):
    def test_list_is_explicit_and_non_empty(self):
        self.assertTrue(analyze_project.CHECKERS)
        self.assertEqual(len(set(analyze_project.CHECKERS)), len(analyze_project.CHECKERS))
        self.assertIn('core', analyze_project.CHECKERS)

    def test_every_checker_is_passed_on_every_invocation(self):
        for name, suffix in (('a.c', '.c'), ('b.mm', '.mm')):
            entry = {'file': f'/src/{name}', 'directory': '/b', 'command': '/tc/clang -c /src/' + name + ' -o x.o'}
            argv = analyze_project.analyze_argv(entry, TOOLCHAIN, Path('/out/0.sarif'))
            for checker in analyze_project.CHECKERS:
                self.assertIn(f'-analyzer-checker={checker}', argv)


class AnalyzeArgv(unittest.TestCase):
    def test_turns_a_compile_command_into_an_analysis(self):
        entry = {
            'file': '/src/a.cpp',
            'directory': '/b',
            'command': 'zccache /tc/clang++ -DX=1 -I/inc -MD -MT a.o -MF a.d -o a.o -c /src/a.cpp',
        }
        argv = analyze_project.analyze_argv(entry, TOOLCHAIN, Path('/out/7.sarif'))
        self.assertEqual(argv[0], '/tc/clang++')
        self.assertIn('-DX=1', argv)
        self.assertIn('-I/inc', argv)
        self.assertIn('--analyze', argv)
        self.assertEqual(argv[argv.index('--analyzer-output') + 1], 'sarif')
        self.assertEqual(argv[-3:], ['-o', '/out/7.sarif', '/src/a.cpp'])
        for dropped in ('zccache', '-MD', '-MT', 'a.d', 'a.o', '-c'):
            self.assertNotIn(dropped, argv)
        self.assertIn('--target=aarch64-apple-darwin', argv)
        self.assertIn('/tc/sdk', argv)

    def test_c_and_objc_use_the_c_driver(self):
        for suffix in ('.c', '.m'):
            entry = {'file': f'/src/a{suffix}', 'directory': '/b', 'arguments': ['/tc/clang', '-c', f'/src/a{suffix}']}
            self.assertEqual(analyze_project.analyze_argv(entry, TOOLCHAIN, Path('o.sarif'))[0], '/tc/clang')

    def test_only_compiled_languages_are_analyzed(self):
        self.assertTrue(analyze_project.analyzable({'file': '/s/a.mm'}))
        self.assertFalse(analyze_project.analyzable({'file': '/s/a.swift'}))
        self.assertFalse(analyze_project.analyzable({'file': '/s/a.rs'}))

    def test_pch_entries_are_not_analyzed(self):
        # BUILD.md groups always keep their PCH; its own compile is not a source (#7415).
        for name in (
            'cmake_pch.h.c', 'cmake_pch.hxx.cxx', 'cmake_pch.objc.h.m', 'cmake_pch.objcxx.hxx.mm',
            'cmake_pch_arm64.h.c', 'cmake_pch_x86_64.objcxx.hxx.mm',
        ):
            self.assertFalse(analyze_project.analyzable({'file': f'/b/libobs/CMakeFiles/libobs.dir/{name}'}))

    def test_pch_use_becomes_a_plain_include(self):
        # Only generated targets are built, so the .pch never exists; the header the
        # PCH was made from is already included right after it (#7415).
        pch = '/b/libobs/CMakeFiles/libobs.dir/cmake_pch.h'
        entry = {
            'file': '/src/libobs/build/libobs.core+.h.c',
            'directory': '/b',
            'arguments': [
                '/tc/clang', '-Winvalid-pch', '-Xclang', '-include-pch', '-Xclang', f'{pch}.pch',
                '-Xclang', '-include', '-Xclang', pch, '-c', '/src/libobs/build/libobs.core+.h.c',
            ],
        }
        argv = analyze_project.analyze_argv(entry, TOOLCHAIN, Path('o.sarif'))
        self.assertNotIn('-include-pch', argv)
        self.assertNotIn(f'{pch}.pch', argv)
        self.assertNotIn('-Winvalid-pch', argv)
        index = argv.index('-include')
        self.assertEqual(argv[index - 1 : index + 3], ['-Xclang', '-include', '-Xclang', pch])

    def test_universal_targets_analyze_one_arch(self):
        # `--analyzer-output sarif` refuses several -arch values; CMake includes each
        # architecture's PCH header behind -Xarch_<arch> (#7415).
        entry = {
            'file': '/src/dal.mm',
            'directory': '/b',
            'arguments': [
                '/tc/clang++', '--target=arm64-apple-darwin', '-arch', 'x86_64', '-arch', 'arm64',
                '-Xarch_x86_64', '-include/b/cmake_pch_x86_64.objcxx.hxx',
                '-Xarch_arm64', '-include/b/cmake_pch_arm64.objcxx.hxx', '-c', '/src/dal.mm',
            ],
        }
        argv = analyze_project.analyze_argv(entry, TOOLCHAIN, Path('o.sarif'))
        self.assertEqual(argv.count('-arch'), 1)
        self.assertEqual(argv[argv.index('-arch') + 1], 'arm64')
        self.assertIn('-include/b/cmake_pch_arm64.objcxx.hxx', argv)
        self.assertNotIn('-include/b/cmake_pch_x86_64.objcxx.hxx', argv)
        self.assertFalse(any(token.startswith('-Xarch_') for token in argv))

    def test_a_universal_target_without_the_default_arch_keeps_its_first(self):
        entry = {
            'file': '/src/a.c',
            'directory': '/b',
            'arguments': ['/tc/clang', '-arch', 'x86_64', '-arch', 'x86_64h', '-Xarch_x86_64h', '-DH', '-c', '/src/a.c'],
        }
        argv = analyze_project.analyze_argv(entry, TOOLCHAIN, Path('o.sarif'))
        self.assertEqual(argv[argv.index('-arch') + 1 :][:1], ['x86_64'])
        self.assertEqual(argv.count('-arch'), 1)
        self.assertNotIn('-DH', argv)

    def test_a_single_arch_entry_keeps_its_xarch_flags(self):
        entry = {'file': '/src/a.c', 'directory': '/b', 'arguments': ['/tc/clang', '-arch', 'arm64', '-c', '/src/a.c']}
        self.assertEqual(analyze_project.analyze_argv(entry, TOOLCHAIN, Path('o.sarif'))[1:3], ['-arch', 'arm64'])

class GeneratedTargets(unittest.TestCase):
    def test_includes_ninja_source_generation_dependencies(self):
        target = "cmake_object_order_depends_target_obspython"
        self.assertEqual(analyze_project.generated_targets([target]), [target])

    def test_picks_autogen_and_corrosion_targets_only(self):
        targets = ['obs_autogen', 'cargo-build_obs_rs', 'obs', 'CMakeFiles/x.o', 'all', 'libobs_autogen_timestamp_deps']
        self.assertEqual(
            analyze_project.generated_targets(targets),
            ['cargo-build_obs_rs', 'libobs_autogen_timestamp_deps', 'obs_autogen'],
        )


class Build(unittest.TestCase):
    FINDING = "Access to field 'next' results in a dereference of a null pointer [core.NullDereference]"

    def setUp(self):
        self.temp = Path(tempfile.mkdtemp())
        self.environ = {'RUNNER_TEMP': str(self.temp)}
        self.commands = self.temp / 'compile_commands.json'
        self.commands.write_text(json.dumps([
            {'file': '/s/a.c', 'directory': str(self.temp), 'command': '/tc/clang -c /s/a.c -o a.o'},
            {'file': '/s/b.mm', 'directory': str(self.temp), 'command': '/tc/clang++ -c /s/b.mm -o b.o'},
            {'file': '/s/x.swift', 'directory': str(self.temp), 'command': 'swiftc x.swift'},
        ]), encoding='utf-8')
        self.logged = []
        self.analyzed = []

    def tearDown(self):
        shutil.rmtree(self.temp, ignore_errors=True)

    def run_logged(self, lines=(), status=0):
        def run_logged(argv, cwd, log):
            self.logged.append((list(argv), cwd, log))
            Path(log).parent.mkdir(parents=True, exist_ok=True)
            Path(log).write_text(''.join(line + '\n' for line in lines), encoding='utf-8')
            return status

        return run_logged

    def run_one(self, status=0):
        def run_one(argv, cwd):
            self.analyzed.append(list(argv))
            return status, ''

        return run_one

    def build(self, recorder=None, environ=None, logged=None, status=0, targets=('obs_autogen',)):
        out = io.StringIO()
        with contextlib.redirect_stdout(out), mock.patch(
            "macos_app_build.prepare_tools", return_value={"CMAKE_OTOOL": "/tools/otool"}
        ):
            result = analyze_project.build(
                run=recorder or Recording(),
                environ=self.environ if environ is None else environ,
                run_logged=logged or self.run_logged(),
                load=lambda: TOOLCHAIN,
                list_targets=lambda: list(targets),
                run_one=self.run_one(status),
                compile_commands=self.commands,
                analytics=self.temp / 'analytics',
            )
        return result, out.getvalue()

    def test_no_xcodebuild_and_no_codesign(self):
        status, _ = self.build()
        self.assertEqual(status, 0)
        everything = [' '.join(argv) for argv, _, _ in self.logged] + [' '.join(a) for a in self.analyzed]
        for text in everything:
            self.assertNotIn('xcodebuild', text)
            self.assertNotIn('--codesign', text)
            self.assertNotIn('build-macos', text)
        self.assertFalse(hasattr(analyze_project, 'BUILD_SCRIPT'))

    def test_analyzer_uses_app_cross_dependencies(self):
        self.build()
        self.assertIn("-DCMAKE_OTOOL=/tools/otool", self.logged[0][0])
        self.assertIn("-DENABLE_PCH=OFF", self.logged[0][0])

    def test_refreshes_origin_then_configures_the_cross_preset(self):
        recorder = Recording()
        self.build(recorder)
        self.assertEqual(recorder.calls, [(['git', 'fetch', 'origin', '--no-tags', '--no-recurse-submodules', '-q'], ROOT)])
        configure = self.logged[0][0]
        self.assertEqual(configure[:3], ['cmake', '--preset', 'macos-cross-ci'])
        self.assertIn('-DCMAKE_EXPORT_COMPILE_COMMANDS=ON', configure)
        self.assertIn('-DCMAKE_BUILD_TYPE=Debug', configure)
        self.assertIn('-DCMAKE_OSX_ARCHITECTURES=arm64', configure)
        self.assertIn('-DCMAKE_TOOLCHAIN_FILE=/tc/darwin.cmake', configure)

    def test_builds_only_the_generated_sources(self):
        self.build()
        self.assertEqual(self.logged[1][0][-1], 'obs_autogen')
        self.assertIn('--target', self.logged[1][0])

    def test_analyzes_every_compiled_entry_with_every_checker(self):
        status, out = self.build()
        self.assertEqual(status, 0)
        self.assertEqual(len(self.analyzed), 2)
        for argv in self.analyzed:
            self.assertIn('--analyze', argv)
            for checker in analyze_project.CHECKERS:
                self.assertIn(f'-analyzer-checker={checker}', argv)
        self.assertIn('analyzed 2 translation unit(s), 0 failure(s)', out)

    def test_an_analyzer_failure_fails_the_build(self):
        status, out = self.build(status=1)
        self.assertEqual(status, 1)
        self.assertIn('::error::analyzer failed on /s/a.c', out)

    def test_skips_the_build_when_the_fetch_fails(self):
        status, _ = self.build(Recording(status=1))
        self.assertEqual(status, 1)
        self.assertEqual(self.logged, [])
        self.assertEqual(self.analyzed, [])

    def test_a_failed_configure_stops_before_analysis(self):
        status, out = self.build(logged=self.run_logged(['CMake Error: nope'], status=1))
        self.assertEqual(status, 1)
        self.assertEqual(self.analyzed, [])
        self.assertIn('exit status 1', out)

    def test_the_log_goes_to_runner_temp_or_beside_the_checkout(self):
        self.build()
        self.assertEqual(Path(self.logged[0][2]).parent, self.temp)
        self.logged.clear()
        with mock.patch.object(analyze_project, 'BUILD_DIR', self.temp / 'bm'):
            self.build(environ={})
        self.assertEqual(Path(self.logged[0][2]).parent, self.temp / 'bm')

    def test_findings_stay_out_of_the_job_log(self):
        lines = [f'/src/a.c:12:5: warning: {self.FINDING}', f'::warning file=/src/a.c::{self.FINDING}']
        status, out = self.build(logged=self.run_logged(lines))
        self.assertEqual(status, 0)
        self.assertNotIn('dereference', out)
        self.assertIn('2 warning line(s)', out)

    def test_errors_and_the_status_reach_the_job_log(self):
        lines = ['/src/b.c:7:1: error: use of undeclared identifier', '** FAILED **']
        status, out = self.build(logged=self.run_logged(lines, status=65))
        self.assertEqual(status, 65)
        self.assertIn('/src/b.c:7:1: error: use of undeclared identifier', out)
        self.assertIn('exit status 65', out)

    def test_a_failure_without_error_lines_shows_the_tail_without_warnings(self):
        lines = [f'step {i}' for i in range(100)] + [f'/src/a.c:1:1: warning: {self.FINDING}', 'ninja: killed']
        status, out = self.build(logged=self.run_logged(lines, status=137))
        self.assertEqual(status, 137)
        self.assertIn('ninja: killed', out)
        self.assertIn('step 99', out)
        self.assertNotIn('step 0\n', out)
        self.assertNotIn('dereference', out)


class MergeSarif(unittest.TestCase):
    def setUp(self):
        self.root = Path(tempfile.mkdtemp())

    def tearDown(self):
        shutil.rmtree(self.root, ignore_errors=True)

    def test_flattens_plists_and_merges_them(self):
        source = self.root / 'StaticAnalyzer' / 'obs-studio' / 'arm64' / 'obs.c.plist'
        source.parent.mkdir(parents=True)
        source.write_text(json.dumps(sarif_document('obs', 'libobs/obs.c', zero_region_result('libobs/obs.c'))), encoding='utf-8')
        self.assertEqual(analyze_project.merge_sarif(self.root), 0)
        self.assertEqual(sorted(path.name for path in self.root.glob('*.sarif')), ['merged.sarif', 'obs.c.sarif'])
        merged = json.loads((self.root / 'merged.sarif').read_text(encoding='utf-8'))
        self.assertEqual(merged['runs'][0]['tool']['driver']['rules'], [{'id': 'core.NullDereference'}])
        self.assertNotIn('endLine', merged['runs'][0]['results'][0]['codeFlows'][0]['threadFlows'][0]['locations'][0]['location']['physicalLocation']['region'])

    def test_drops_zero_regions_in_result_locations_too(self):
        # #7493: clang also writes `endLine: 0` in a result's own locations,
        # and the uploader rejected results[17].locations[0] on that.
        result = zero_region_result('libobs/obs.c')
        zero = {'startLine': 3, 'endLine': 0, 'endColumn': 0}
        result['locations'][0]['physicalLocation']['region'] = dict(zero)
        result['relatedLocations'] = [{'physicalLocation': {'artifactLocation': {'uri': 'libobs/obs.c'}, 'region': dict(zero)}}]
        (self.root / 'obs.c.sarif').write_text(json.dumps(sarif_document('obs', 'libobs/obs.c', result)), encoding='utf-8')
        self.assertEqual(analyze_project.merge_sarif(self.root), 0)
        merged = json.loads((self.root / 'merged.sarif').read_text(encoding='utf-8'))['runs'][0]['results'][0]
        for location in (merged['locations'][0], merged['relatedLocations'][0]):
            self.assertEqual(location['physicalLocation']['region'], {'startLine': 3})

    def test_keeps_nonzero_region_ends(self):
        result = zero_region_result('libobs/obs.c')
        result['locations'][0]['physicalLocation']['region'] = {'startLine': 3, 'endLine': 4, 'endColumn': 7}
        (self.root / 'obs.c.sarif').write_text(json.dumps(sarif_document('obs', 'libobs/obs.c', result)), encoding='utf-8')
        self.assertEqual(analyze_project.merge_sarif(self.root), 0)
        merged = json.loads((self.root / 'merged.sarif').read_text(encoding='utf-8'))['runs'][0]['results'][0]
        self.assertEqual(merged['locations'][0]['physicalLocation']['region'], {'startLine': 3, 'endLine': 4, 'endColumn': 7})

    def test_without_reports_is_an_error(self):
        self.assertEqual(analyze_project.merge_sarif(self.root), 1)
        self.assertFalse((self.root / 'merged.sarif').exists())

    def test_matches_the_old_jq_program(self):
        jq = shutil.which('jq')
        if jq is None:
            self.skipTest('jq is not on PATH')
        module_side = self.root / 'module'
        shell_root = self.root / 'shell'
        write_fixtures(module_side)
        write_fixtures(shell_root)
        self.assertEqual(analyze_project.merge_sarif(module_side), 0)
        with (shell_root / 'merged.sarif').open('w', encoding='utf-8') as handle:
            completed = subprocess.run(
                [jq, '-s', JQ_PROGRAM, *sorted(path.name for path in shell_root.glob('*.sarif'))],
                cwd=shell_root,
                stdout=handle,
                stderr=subprocess.PIPE,
                text=True,
                check=False,
            )
        self.assertEqual(completed.returncode, 0, completed.stderr)
        merged = json.loads((module_side / 'merged.sarif').read_text(encoding='utf-8'))
        expected = json.loads((shell_root / 'merged.sarif').read_text(encoding='utf-8'))
        self.assertEqual(merged, expected)
        self.assertEqual(len(merged['runs'][0]['results']), 2)
        self.assertEqual(len(merged['runs'][0]['tool']['driver']['rules']), 2)
        self.assertEqual(len(merged['runs'][0]['artifacts']), 1)


if __name__ == '__main__':
    unittest.main()
