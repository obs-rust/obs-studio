#!/usr/bin/env -S uv run --script
"""Deduplicate hosted Tier 2 fixture compiles within one build (Refs #4988).

    uv run --no-project ci/tier2_front_cache.py -- bash rust/tools/linux-validate/validate.sh

The backing zccache keys user depfiles on output/target argv. Hundreds of
private fixtures therefore compile identical C support files again. ccache
rewrites dependency targets on replay; a fresh front cache shares those
compiles without changing the existing remote cache or its publication policy.

The front layer's counters only show deduplication within the build. Its misses
reach the backing zccache inside a zccache stats session with a journal, so the
log reports the backing cache's hits, misses and miss reasons per CMake target
(#7261). The session statistics and that summary go to OBS_TIER2_DIAG_DIR
(`zccache-session.json`, `zccache-targets.txt`), which CI uploads. The journal
holds raw compiler arguments, so it stays out of that artifact: it goes to
OBS_TIER2_ZCCACHE_JOURNAL_DIR as `history/tier2/compile_journal.jsonl`, the
layout ci/cache_ledger.py reads. Both default to the job's temporary directory.
"""
from __future__ import annotations

from collections import Counter, defaultdict
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import tarfile
import tempfile
import time
import urllib.error
import urllib.request

VERSION = '4.14.3'
NAME = f'ccache-{VERSION}-linux-x86_64-musl-static'
SHA256 = 'd553fac006ed93a37342cee9228cf4e13dd66690fa1a8075c54c7bace9b72ae6'
URL = f'https://github.com/ccache/ccache/releases/download/v{VERSION}/{NAME}.tar.xz'
ATTEMPTS = 4
BACKOFF_SECONDS = 0.5
# Allow ccache to cache precompiled-header consumers instead of treating ~1,500
# PCH compiles per Tier 2 build as uncacheable (#6579).
CCACHE_CONF = "sloppiness = pch_defines,time_macros,include_file_mtime\npch_external_checksum = true\n"


TARGET_DIR = re.compile(r'CMakeFiles/([^/]+)\.dir/')
SESSION_KEYS = ('compilations', 'hits', 'misses', 'non_cacheable', 'errors')
JOURNAL = Path('history') / 'tier2' / 'compile_journal.jsonl'
# zccache's session log names the input behind each miss. It holds paths, so
# it stays next to the journal, outside the uploaded artifact.
SESSION_LOG = 'session.log'
MISS_SAMPLES = 20
CHANGED = re.compile(r'headers changed: \[(.*)\]')


def session_start(env: dict, journal: Path) -> str | None:
    """Open a zccache stats session with a journal for the backing cache.

    ccache runs `zccache <compiler>` for each front-layer miss with this
    environment, so ZCCACHE_SESSION_ID attributes every backing compile to it.
    Returns None (and the build runs without it) when zccache cannot start one.
    """
    try:
        journal.parent.mkdir(parents=True, exist_ok=True)
        started = subprocess.run(['zccache', 'session-start', '--cwd', os.getcwd(), '--stats', '--journal', str(journal),
                                  '--log', str(journal.parent / SESSION_LOG)],
                                 env=env, capture_output=True, text=True, timeout=60, check=False)
        session = json.loads(started.stdout)['session_id'] if started.returncode == 0 else None
    except (OSError, ValueError, KeyError, TypeError, subprocess.TimeoutExpired):
        session = None
    if not isinstance(session, str) or not session:
        print('::warning::zccache session unavailable; the backing cache reports no statistics', flush=True)
        return None
    env['ZCCACHE_SESSION_ID'] = session
    return session


def journal_by_target(journal: Path) -> tuple[dict[str, Counter], Counter]:
    """Outcomes per CMake target (from each compile's -o) and miss reasons."""
    targets: dict[str, Counter] = defaultdict(Counter)
    reasons: Counter = Counter()
    try:
        lines = journal.read_text(encoding='utf-8', errors='replace').splitlines()
    except OSError:
        return targets, reasons
    for line in lines:
        try:
            row = json.loads(line)
        except ValueError:
            continue
        if not isinstance(row, dict):
            continue
        args = row.get('args') if isinstance(row.get('args'), list) else []
        output = next((str(args[i + 1]) for i, arg in enumerate(args[:-1]) if arg == '-o'), '')
        match = TARGET_DIR.search(output)
        outcome = str(row.get('outcome', 'unknown')).replace('-', '_')
        targets[match.group(1) if match else '(other)'][outcome] += 1
        if outcome == 'miss':
            reasons[str(row.get('miss_reason', 'unknown'))] += 1
    return targets, reasons


def miss_inputs(log: Path) -> list[str]:
    """Why the backing cache missed: the headers that changed most often and
    the first miss lines of each kind of reason, for the job log only."""
    try:
        lines = log.read_text(encoding='utf-8', errors='replace').splitlines()
    except OSError:
        return []
    changed: Counter = Counter()
    kinds: dict[str, list[str]] = defaultdict(list)
    for line in lines:
        if not line.startswith(('[MISS] ', '[DIAG] ')):
            continue
        headers = CHANGED.search(line)
        if headers:
            changed.update(headers.group(1).split(', '))
        reason = line.partition('(reason: ')[2] or line[len('[DIAG] '):]
        kinds[reason.split(':')[0].split(' (')[0]].append(line[:400])
    # Take one line of each kind in turn, so a common reason cannot hide a rare one.
    samples: list[str] = []
    for turn in range(MISS_SAMPLES):
        samples += [found[turn] for found in kinds.values() if turn < len(found)]
    out = [f'   changed input: {path} ({count} misses)' for path, count in changed.most_common(10)]
    return out + [f'   {line}' for line in samples[:MISS_SAMPLES]]


def session_end(env: dict, session: str | None, journal: Path, diag: Path) -> None:
    """Print the backing session's counters and its misses per target."""
    if session is None:
        return
    try:
        ended = subprocess.run(['zccache', 'session-end', '--json', session],
                               env=env, capture_output=True, text=True, timeout=60, check=False)
        stats = json.loads(ended.stdout) if ended.returncode == 0 else None
    except (OSError, ValueError, subprocess.TimeoutExpired):
        stats = None
    if not isinstance(stats, dict):
        print('::warning::zccache session statistics unavailable (the daemon may have restarted)', flush=True)
        return
    counts = ' '.join(f'{key}={stats.get(key, "?")}' for key in SESSION_KEYS)
    lines = [f'== zccache backing session: {counts}']
    targets, reasons = journal_by_target(journal)
    if reasons:
        lines.append('   miss reasons: ' + ' '.join(f'{reason}={count}' for reason, count in reasons.most_common()))
    ranked = sorted(targets.items(), key=lambda item: (-item[1]['miss'], item[0]))
    lines += [f'   {target}: {outcome["hit"]} hits, {outcome["miss"]} misses' for target, outcome in ranked]
    # The log shows the 15 targets with the most misses; the artifact has all.
    print('\n'.join(lines[:17] if reasons else lines[:16]), flush=True)
    why = miss_inputs(journal.parent / SESSION_LOG)
    if why:
        print('\n'.join(['== zccache miss inputs'] + why), flush=True)
    try:
        diag.mkdir(parents=True, exist_ok=True)
        (diag / 'zccache-session.json').write_text(json.dumps(stats, indent=2, sort_keys=True) + '\n', encoding='utf-8')
        (diag / 'zccache-targets.txt').write_text('\n'.join(lines) + '\n', encoding='utf-8')
    except OSError as error:
        print(f'::warning::cannot write Tier 2 diagnostics: {error}', flush=True)


def download_with_retry(url: str, destination: Path) -> None:
    """Fetch the asset, re-requesting the URL so each attempt gets a fresh redirect.

    GitHub serves release assets by redirecting to a short-lived signed URL.
    That hop intermittently expires before the transfer starts (`HTTP Error
    618: jwt:expired`, #6062), so a retry must ask the original download URL
    again rather than reuse the expired redirect. Other failures are fatal.
    """
    for attempt in range(1, ATTEMPTS + 1):
        try:
            urllib.request.urlretrieve(url, destination)
            return
        except urllib.error.HTTPError as error:
            if error.code != 618 or attempt == ATTEMPTS:
                raise
            error.close()
            delay = BACKOFF_SECONDS * 2 ** (attempt - 1)
            print(f'+ ccache download attempt {attempt}/{ATTEMPTS} hit HTTP 618 (expired signed URL); '
                  f'retry in {delay:.1f} s', flush=True)
            time.sleep(delay)


def install(work: Path) -> Path:
    """Install only the checksum-pinned binary, before executing it."""
    work.mkdir(parents=True, exist_ok=True)
    archive = work / 'ccache.tar.xz'
    download_with_retry(URL, archive)
    if hashlib.sha256(archive.read_bytes()).hexdigest() != SHA256:
        raise RuntimeError('Tier 2 front cache SHA-256 mismatch')
    binary = work / 'ccache'
    with tarfile.open(archive, 'r:xz') as tar:
        member = tar.getmember(NAME + '/ccache')
        if not member.isfile():
            raise RuntimeError('Tier 2 front cache binary is not a regular file')
        with tar.extractfile(member) as source:
            binary.write_bytes(source.read())
    binary.chmod(0o755)
    return binary


def main(command: list[str]) -> int:
    if command[:1] == ['--']:
        command = command[1:]
    if not command:
        raise SystemExit('usage: tier2_front_cache.py -- <build command>')
    # The existing hosted job is x64. Dell's empty launcher and other explicit
    # overrides keep their original execution, including kept-tree paths.
    if os.environ.get('OBS_TIER2_LAUNCHER', 'zccache') != 'zccache' or platform.machine() not in ('x86_64', 'amd64'):
        return subprocess.call(command)
    with tempfile.TemporaryDirectory(prefix='tier2-front-cache-') as directory:
        work = Path(directory)
        binary = install(work)
        env = dict(os.environ, OBS_TIER2_LAUNCHER=str(binary), CCACHE_PREFIX='zccache',
                   CCACHE_DIR=str(work / 'objects'), CCACHE_MAXSIZE='512M')
        # Job-local defaults only: do not inherit a user's relaxed cache policy
        # or redirects through a global config file/remote storage.
        config = work / 'ccache.conf'
        config.write_text(CCACHE_CONF)
        for key in list(env):
            if key.startswith('CCACHE_') and key not in ('CCACHE_DIR', 'CCACHE_MAXSIZE', 'CCACHE_PREFIX'):
                del env[key]
        env['CCACHE_CONFIGPATH'] = str(config)
        env['PATH'] = str(work) + os.pathsep + env.get('PATH', '')
        print('== Tier 2: fresh ccache front layer, zccache backing cache (512M)', flush=True)
        diag = Path(os.environ.get('OBS_TIER2_DIAG_DIR') or work / 'diag')
        journal = Path(os.environ.get('OBS_TIER2_ZCCACHE_JOURNAL_DIR') or work / 'journal') / JOURNAL
        session = session_start(env, journal)
        try:
            return subprocess.call(command, env=env)
        finally:
            # Diagnostics and shutdown cannot hide the validation exit status.
            subprocess.call([str(binary), '--show-stats'], env=env)
            # Before the stop, which would drop the session.
            session_end(env, session, journal, diag)
            subprocess.call(['zccache', 'stop'], env=env)


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
