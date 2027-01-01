"""Hosted Tier 2 deduplicates identical fixture compiles without persisting new state."""
from contextlib import redirect_stdout
from pathlib import Path
import importlib.util
import io
import json
import os
import subprocess
import tarfile
import tempfile
import unittest
import urllib.error
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / 'ci/tier2_front_cache.py'


def load():
    spec = importlib.util.spec_from_file_location('tier2_front_cache', SCRIPT)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class FrontCacheTest(unittest.TestCase):
    def test_only_the_zccache_launcher_gets_a_front_cache(self):
        mod = load()
        for launcher in ('', 'custom-launcher'):
            with self.subTest(launcher=launcher), patch.dict(os.environ, OBS_TIER2_LAUNCHER=launcher):
                with patch.object(mod, 'install') as install, patch.object(mod.subprocess, 'call', return_value=7) as call:
                    self.assertEqual(mod.main(['bash', 'validate.sh']), 7)
                    install.assert_not_called()
                    call.assert_called_once_with(['bash', 'validate.sh'])

    def test_hosted_build_gets_an_ephemeral_front_cache_and_keeps_its_exit_status(self):
        mod = load()
        with patch.dict(os.environ, OBS_TIER2_LAUNCHER='zccache', ZCCACHE_CACHE_DIR='/backing'):
            with patch.object(mod, 'install', return_value=Path('/tools/ccache')), \
                    patch.object(mod.subprocess, 'run', return_value=subprocess.CompletedProcess([], 1, '', 'no daemon')):
                with patch.object(mod.subprocess, 'call', return_value=9) as call, redirect_stdout(io.StringIO()):
                    self.assertEqual(mod.main(['bash', 'validate.sh']), 9)
                    args, kwargs = call.call_args_list[0]
                    self.assertEqual(args[0], ['bash', 'validate.sh'])
                    env = kwargs['env']
                    self.assertEqual(env['CCACHE_PREFIX'], 'zccache')
                    self.assertEqual(env['OBS_TIER2_LAUNCHER'], '/tools/ccache')
                    self.assertEqual(env['ZCCACHE_CACHE_DIR'], '/backing')
                    self.assertEqual(env['CCACHE_MAXSIZE'], '512M')
                    self.assertNotIn('CCACHE_SLOPPINESS', env)
                    self.assertNotIn('CCACHE_IGNOREHEADERS', env)
                    self.assertIn(Path(env['CCACHE_DIR']).name, ('objects',))
                    # No session: the build still runs, without a session id.
                    self.assertNotIn('ZCCACHE_SESSION_ID', env)
                    self.assertEqual(call.call_args_list[-2].args[0], ['/tools/ccache', '--show-stats'])
                    self.assertEqual(call.call_args_list[-1].args[0], ['zccache', 'stop'])

    def test_ccache_config_enables_pch_caching(self):
        mod = load()
        self.assertIn('pch_defines', mod.CCACHE_CONF)
        self.assertIn('pch_external_checksum = true', mod.CCACHE_CONF)

    def test_bad_download_is_rejected_before_extraction(self):
        mod = load()
        with tempfile.TemporaryDirectory() as directory:
            work = Path(directory)
            def download(_url, path):
                Path(path).write_bytes(b'bad archive')
            with patch.object(mod.urllib.request, 'urlretrieve', side_effect=download):
                with patch.object(mod.tarfile, 'open') as extract:
                    with self.assertRaisesRegex(RuntimeError, 'SHA-256'):
                        mod.install(work)
                    extract.assert_not_called()

    def test_expired_signed_redirect_is_retried_against_the_original_url(self):
        mod = load()
        import hashlib
        with tempfile.TemporaryDirectory() as directory:
            work = Path(directory)
            binary = work / 'ccache'
            binary.write_bytes(b'version-pinned fixture')
            archive = work / 'fixture.tar.xz'
            with tarfile.open(archive, 'w:xz') as tar:
                tar.add(binary, arcname=mod.NAME + '/ccache')
            data = archive.read_bytes()
            requested = []
            def download(url, path):
                requested.append(url)
                if len(requested) == 1:
                    raise urllib.error.HTTPError(url, 618, 'jwt:expired', None, None)
                Path(path).write_bytes(data)
            with patch.object(mod, 'SHA256', hashlib.sha256(data).hexdigest()):
                with patch.object(mod.urllib.request, 'urlretrieve', side_effect=download):
                    with patch('time.sleep') as sleep:
                        target = mod.install(work / 'install')
            # A stale signed redirect must be replaced by a fresh one, so every
            # attempt asks for the original release URL, not the expired hop.
            self.assertEqual(requested, [mod.URL, mod.URL])
            sleep.assert_called_once_with(0.5)
            self.assertEqual(target.read_bytes(), binary.read_bytes())

    def test_a_persistent_expired_redirect_reports_the_original_http_error(self):
        mod = load()
        with tempfile.TemporaryDirectory() as directory:
            work = Path(directory)
            failure = urllib.error.HTTPError(mod.URL, 618, 'jwt:expired', None, None)
            # HTTPError owns a temporary file wrapper; its last re-raise stays
            # unclosed by the helper, so close the shared object after the test.
            self.addCleanup(failure.close)
            with patch.object(mod.urllib.request, 'urlretrieve', side_effect=failure) as download:
                with patch('time.sleep') as sleep:
                    with self.assertRaisesRegex(urllib.error.HTTPError, '618'):
                        mod.install(work)
                    self.assertEqual(download.call_count, mod.ATTEMPTS)
                    self.assertEqual([call.args for call in sleep.call_args_list],
                                     [(0.5,), (1.0,), (2.0,)])

    def test_a_non_transient_download_failure_is_not_retried(self):
        mod = load()
        with tempfile.TemporaryDirectory() as directory:
            work = Path(directory)
            failure = urllib.error.HTTPError(mod.URL, 404, 'Not Found', None, None)
            # The helper re-raises this one immediately; the test owns it.
            self.addCleanup(failure.close)
            with patch.object(mod.urllib.request, 'urlretrieve', side_effect=failure) as download:
                with patch('time.sleep') as sleep:
                    with self.assertRaises(urllib.error.HTTPError):
                        mod.install(work)
                    self.assertEqual(download.call_count, 1)
                    sleep.assert_not_called()

    def test_installs_only_the_verified_binary(self):
        mod = load()
        import hashlib
        with tempfile.TemporaryDirectory() as directory:
            work = Path(directory)
            binary = work / 'ccache'
            binary.write_bytes(b'version-pinned fixture')
            archive = work / 'fixture.tar.xz'
            with tarfile.open(archive, 'w:xz') as tar:
                tar.add(binary, arcname=mod.NAME + '/ccache')
            data = archive.read_bytes()
            def download(_url, path):
                Path(path).write_bytes(data)
            with patch.object(mod, 'SHA256', hashlib.sha256(data).hexdigest()):
                with patch.object(mod.urllib.request, 'urlretrieve', side_effect=download):
                    target = mod.install(work / 'install')
            self.assertEqual(target.read_bytes(), binary.read_bytes())
            self.assertTrue(os.access(target, os.X_OK))

    def test_workflow_wraps_only_the_build(self):
        job = (ROOT / '.github/workflows/build-project.yaml').read_text().split('  rust-linux-tier2-build:', 1)[1].split('\n  rust-linux-tier2:', 1)[0]
        self.assertIn('ci/tier2_front_cache.py -- bash rust/tools/linux-validate/validate.sh', job)
        self.assertEqual(job.count('ci/tier2_front_cache.py'), 1)
        self.assertIn('compression-level: 0', job)


    def test_backing_zccache_reports_its_session_per_target(self):
        # The front layer's counters say nothing about the backing cache
        # (#7261): its compiles run in a zccache stats session with a journal.
        mod = load()
        rows = [
            {'outcome': 'miss', 'miss_reason': 'no_artifact_for_key',
             'args': ['-c', 'a.c', '-o', 'libobs/CMakeFiles/libobs-mod-ported.dir/build/a.o']},
            {'outcome': 'miss', 'miss_reason': 'input_fingerprint_mismatch',
             'args': ['-o', 'libobs/CMakeFiles/libobs-mod-ported.dir/build/b.o', '-c', 'b.c']},
            {'outcome': 'hit', 'args': ['-o', 'test/cmocka/CMakeFiles/test_a.dir/x.o', '-c', 'x.c']},
        ]
        with tempfile.TemporaryDirectory() as directory, \
                patch.dict(os.environ, OBS_TIER2_LAUNCHER='zccache', OBS_TIER2_DIAG_DIR=f'{directory}/diag',
                           OBS_TIER2_ZCCACHE_JOURNAL_DIR=f'{directory}/journal'):
            # Raw compiler arguments stay out of the uploaded diagnostics.
            journal = Path(directory) / 'journal' / 'history' / 'tier2' / 'compile_journal.jsonl'

            def run(args, **_kwargs):
                if args[:2] == ['zccache', 'session-start']:
                    journal.write_text(''.join(json.dumps(row) + '\n' for row in rows))
                    Path(args[args.index('--log') + 1]).write_text(
                        '[MISS] /src/b.c -> b.o (reason: headers changed: [/build/config/obsconfig.h])\n')
                    return subprocess.CompletedProcess(args, 0, '{"session_id": "abc-123"}\n', '')
                if args[:2] == ['zccache', 'session-end']:
                    stats = {'status': 'ok', 'compilations': 3, 'hits': 1, 'misses': 2, 'non_cacheable': 0, 'errors': 0}
                    return subprocess.CompletedProcess(args, 0, json.dumps(stats), '')
                raise AssertionError(args)

            out = io.StringIO()
            with patch.object(mod, 'install', return_value=Path('/tools/ccache')), \
                    patch.object(mod.subprocess, 'run', side_effect=run) as runs, \
                    patch.object(mod.subprocess, 'call', return_value=0) as call, redirect_stdout(out):
                self.assertEqual(mod.main(['bash', 'validate.sh']), 0)
            start = runs.call_args_list[0].args[0]
            self.assertIn('--stats', start)
            self.assertEqual(start[start.index('--journal') + 1], str(journal))
            self.assertEqual(call.call_args_list[0].kwargs['env']['ZCCACHE_SESSION_ID'], 'abc-123')
            # Ended before the daemon stops, which would drop the session.
            self.assertEqual(runs.call_args_list[1].args[0], ['zccache', 'session-end', '--json', 'abc-123'])
            self.assertEqual(call.call_args_list[-1].args[0], ['zccache', 'stop'])
            text = out.getvalue()
            self.assertIn('== zccache backing session: compilations=3 hits=1 misses=2 non_cacheable=0 errors=0', text)
            self.assertIn('libobs-mod-ported: 0 hits, 2 misses', text)
            self.assertIn('input_fingerprint_mismatch=1', text)
            self.assertIn('changed input: /build/config/obsconfig.h (1 misses)', text)
            self.assertNotIn('obsconfig', (Path(directory) / 'diag' / 'zccache-targets.txt').read_text())
            saved = json.loads((Path(directory) / 'diag' / 'zccache-session.json').read_text())
            self.assertEqual(saved['hits'], 1)
            self.assertIn('libobs-mod-ported: 0 hits, 2 misses', (Path(directory) / 'diag' / 'zccache-targets.txt').read_text())
            self.assertEqual(sorted(p.name for p in (Path(directory) / 'diag').iterdir()),
                             ['zccache-session.json', 'zccache-targets.txt'])

    def test_every_kind_of_miss_is_sampled_and_the_sample_is_bounded(self):
        mod = load()
        with tempfile.TemporaryDirectory() as directory:
            log = Path(directory) / 'session.log'
            log.write_text(''.join(f'[MISS] a{i}.c -> a{i}.o (reason: headers changed: [x.h, y{i}.h])\n' for i in range(50))
                           + '[MISS] z.c -> z.o (reason: cold_skip)\n[HIT] h.c -> h.o\n'
                           + '[DIAG] artifact_not_found: key=ab\n')
            out = mod.miss_inputs(log)
            self.assertEqual(out[0], '   changed input: x.h (50 misses)')
            samples = [line for line in out if '[MISS]' in line or '[DIAG]' in line]
            self.assertEqual(len(samples), mod.MISS_SAMPLES)
            self.assertTrue(any('cold_skip' in line for line in samples))
            self.assertTrue(any('artifact_not_found' in line for line in samples))
            self.assertFalse(any('[HIT]' in line for line in out))
            self.assertEqual(mod.miss_inputs(Path(directory) / 'absent'), [])

    def test_workflow_uploads_the_build_diagnostics(self):
        # The ninja log lived only inside the 1-day tree tarball (#7261).
        job = (ROOT / '.github/workflows/build-project.yaml').read_text().split('  rust-linux-tier2-build:', 1)[1].split('\n  rust-linux-tier2:', 1)[0]
        self.assertTrue('OBS_TIER2_DIAG_DIR: ${{ runner.temp }}/tier2-diag\n' in job, 'OBS_TIER2_DIAG_DIR: ${{ runner.temp }}/tier2-diag\n')
        step = job.split('      - name: Upload Tier 2 Build Diagnostics', 1)[1].split('\n      - ', 1)[0]
        self.assertIn('if: always()', step)
        self.assertIn('name: tier2-build-diag\n', step)
        self.assertIn('path: ${{ runner.temp }}/tier2-diag/', step)
        self.assertIn('retention-days: 7', step)
        collect = job.split('      - name: Collect Tier 2 Build Diagnostics', 1)[1].split('\n      - ', 1)[0]
        for log in ('tree/.ninja_log', 'tree.configure.log'):
            self.assertIn(log, collect)
        # The cache ledger reads the backing session's journal (hosted).
        ledger = job.split('      - name: Cache ledger', 1)[1]
        self.assertIn("format('{0}/tier2-zccache-journal', runner.temp)", ledger)
        self.assertTrue('OBS_TIER2_ZCCACHE_JOURNAL_DIR: ${{ runner.temp }}/tier2-zccache-journal\n' in job, 'OBS_TIER2_ZCCACHE_JOURNAL_DIR: ${{ runner.temp }}/tier2-zccache-journal\n')


if __name__ == '__main__':
    unittest.main()
