#!/usr/bin/env -S uv run --script
"""Wine's .debs come from the scheduled apt seed, not the archive (#7253).

    uv run --no-project python -m unittest ci/test_wine_apt_seed.py

Both Wine jobs installed `wine wine64 libwine` from archive.ubuntu.com on
every run: `Fetched 248 MB` in jobs 155542374064 and 155542374018 of
merge_group run 50412416920, and a stalled mirror has ejected innocent PRs
(runs 46379515056, 46419009328, 46670449177). The Tier 2 apt closure already
has the designed cache for this (#5558): apt-seed.yaml fills a .deb archive on
master's schedule, keyed by the package list, and the builds restore it by
prefix before apt runs, so apt downloads only what the archive lacks.

These tests pin that the Wine jobs use the same pattern: one package list,
seeded by apt-seed.yaml under the key and path both Wine jobs restore, and
`ci/install_wine.py` installing from that archive.
"""
from __future__ import annotations

import os
from pathlib import Path
import re
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent
from test_merge_queue import BUILD, job_block

SEED = ROOT / '.github' / 'workflows' / 'apt-seed.yaml'
WINE_PACKAGES = ROOT / 'ci' / 'wine-packages.txt'
JOBS = ('rust-tests-windows-wine', 'rust-tier2-windows-wine')
PATH_LINE = 'path: .wine-apt-archives/*.deb'
COUNT_SUFFIX = '-${{ steps.apt-count.outputs.count }}'


def steps_of(block: str) -> list[str]:
    return block.split('\n      - ')[1:]


def step_named(block: str, name: str) -> str:
    for step in steps_of(block):
        if step.startswith(f'name: {name}'):
            return step
    raise AssertionError(f'no step {name!r}')


def key_of(step: str, field: str = 'key') -> str:
    match = re.search(rf'(?m)^\s+{field}: \|?\s*\n?\s*(\S.*)$', step)
    assert match, f'no {field} in step'
    return match.group(1).strip()


def seed_job() -> str:
    text = SEED.read_text()
    start = text.index('\n  seed-wine:')
    rest = text[start + 1:]
    end = re.search(r'\n  [a-z][a-z0-9-]*:\n', rest[1:])
    return rest if end is None else rest[:end.start() + 1]


def published_prefix() -> str:
    save = step_named(seed_job(), 'Save Wine apt Downloads 💾')
    key = key_of(save)
    assert key.endswith(COUNT_SUFFIX), key
    return key.removesuffix(COUNT_SUFFIX) + '-'


class SeedTest(unittest.TestCase):
    def test_the_package_list_is_one_file(self):
        import install_wine
        self.assertTrue(WINE_PACKAGES.is_file(), WINE_PACKAGES)
        self.assertEqual(set(install_wine.packages()), {'wine', 'wine64', 'libwine'})

    def test_the_seed_job_seeds_the_wine_list(self):
        job = seed_job()
        self.assertIn('ci/seed_apt_cache.py', job)
        self.assertIn('APT_SEED_LIST: ci/wine-packages.txt', job)
        self.assertIn("hashFiles('ci/wine-packages.txt')", published_prefix())

    def test_the_seed_restores_and_saves_its_own_path(self):
        job = seed_job()
        restore = job.split('id: apt-cache', 1)[1].split('\n      - ', 1)[0]
        self.assertIn(PATH_LINE, restore)
        self.assertIn(published_prefix(), restore)
        save = step_named(job, 'Save Wine apt Downloads 💾')
        self.assertIn(PATH_LINE, save)
        self.assertIn("github.ref == 'refs/heads/master'", save)

    def test_the_seed_script_takes_another_list_and_directory(self):
        import seed_apt_cache
        with tempfile.TemporaryDirectory() as tmp:
            listing = Path(tmp) / 'list.txt'
            listing.write_text('# comment\nwine\n\nlibwine  # trailing\n')
            with mock.patch.dict(os.environ, {'APT_SEED_LIST': str(listing)}):
                self.assertEqual(seed_apt_cache.selected_packages(seed_apt_cache.package_list()),
                                 ['wine', 'libwine'])


class ConsumerTest(unittest.TestCase):
    def test_the_list_starts_the_wine_lanes(self):
        # A list edit changes the restore key, so the lanes prove it themselves.
        from ci_scope import scope
        self.assertTrue(scope(['ci/wine-packages.txt'], event='pull_request', ref='1/merge').windows)

    def test_both_jobs_restore_the_seed_before_installing(self):
        prefix = published_prefix()
        for job in JOBS:
            block = job_block(BUILD, job)
            with self.subTest(job=job):
                names = [step.split('\n', 1)[0] for step in steps_of(block)]
                restore = next((s for s in steps_of(block) if PATH_LINE in s), None)
                self.assertIsNotNone(restore, f'{job} restores no Wine archive')
                self.assertIn('mode: restore', restore)
                self.assertIn(prefix, restore)
                self.assertNotIn('mode: save', block.split('Install Wine', 1)[1].split('\n      - name: Run', 1)[0])
                restore_at = steps_of(block).index(restore)
                install_at = next(i for i, n in enumerate(names) if n.startswith('name: Install Wine'))
                self.assertLess(restore_at, install_at)

    def test_both_jobs_hand_the_archive_to_the_script(self):
        # An argument, not the environment: ubuntu-26.04's sudo (sudo-rs)
        # ignores -E ("preserving the entire environment is not supported"),
        # so an env var never reached the script and PR run 50482677584
        # fetched all 248 MB from the mirrors with the archive in place.
        for job in JOBS:
            install = step_named(job_block(BUILD, job), 'Install Wine 🍷')
            with self.subTest(job=job):
                self.assertIn('ci/install_wine.py --archives "$GITHUB_WORKSPACE/.wine-apt-archives"', install)
                self.assertNotIn('WINE_APT_ARCHIVES', install)

    def test_only_the_seed_saves_the_archive(self):
        # One writer on master's schedule, as for Tier 2: per-run saves from
        # PRs and the queue would be invisible to each other and fill the cache.
        self.assertNotIn('mode: save\n          path: .wine-apt-archives', BUILD)


class InstallTest(unittest.TestCase):
    def run_install(self, archives: str | None):
        import install_wine
        calls = []

        def bounded(seconds, *command):
            calls.append(command)
            return 0

        argv = [] if archives is None else ['--archives', archives]
        with mock.patch.object(install_wine.shutil, 'which', return_value=None), \
                mock.patch.object(install_wine.host_apt_mirrors, 'main', return_value=0), \
                mock.patch.object(install_wine.apt_fast, 'prefetch_apt_uris') as prefetch, \
                mock.patch.object(install_wine, 'MIRRORS', Path('/nonexistent/apt-mirrors')), \
                mock.patch.object(install_wine, 'bounded', side_effect=bounded):
            self.assertEqual(install_wine.main(argv), 0)
        return calls, prefetch

    def test_download_and_unpack_use_the_restored_archive(self):
        with tempfile.TemporaryDirectory() as tmp:
            calls, prefetch = self.run_install(tmp)
        option = f'Dir::Cache::archives={tmp}'
        installs = [c for c in calls if 'install' in c]
        self.assertEqual(len(installs), 2, calls)
        for command in installs:
            self.assertIn(option, command)
        self.assertIn(option, prefetch.call_args.args[0])

    def test_without_a_seed_apt_keeps_its_own_cache(self):
        calls, _ = self.run_install(None)
        self.assertFalse([c for c in calls if any('Dir::Cache::archives' in a for a in c)])

    def test_a_seed_miss_is_reported(self):
        import install_wine
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            (base / 'wine_1.deb').write_bytes(b'x')
            before = install_wine.archive_debs(base)
            (base / 'libwine_1.deb').write_bytes(b'x')
            (base / 'partial').mkdir()
            message = install_wine.seed_report(before, install_wine.archive_debs(base))
        self.assertIn('1 from the seed', message)
        self.assertIn('1 from the mirrors', message)
        self.assertIn('libwine_1.deb', message)


if __name__ == '__main__':
    unittest.main()
