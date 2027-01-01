#!/usr/bin/env -S uv run --no-project --script
"""The scheduled workflow's three multi-line steps are one Python call each (#962).

`.github/workflows/scheduled.yaml` carried three `run:` blocks, so `ci-lint
precheck` reported a GEN-005 finding for the path. Each step is now a single
call:

    uv run --no-project --script ci/scheduled_steps.py check-nightly-runs

    uv run --no-project --script ci/scheduled_steps.py report-nightly-failure

`check-nightly-runs` is the `Check Nightly Runs` step both the
`upload-language-files` (bash) and `steam-upload` (zsh) jobs carry: it asks
`gh run list --workflow scheduled.yaml --limit 2 --json headSha` for the run
list, takes the second entry -- the run before this one, since the first is the
active run -- and compares its `headSha` with `GITHUB_SHA`. Equal means this
nightly already ran on the same commit, so `passed=false`; otherwise
`passed=true` and, as the bash copy did, `lastNightly=<sha>`. Both land in
`$GITHUB_OUTPUT`. The zsh copy omitted `lastNightly`, which only the bash job's
`check-changes` step reads; one subcommand serves both.

`report-nightly-failure` keeps the step that opens or updates the nightly
failure issue: the same title, the same body built from `SHA` and `RUN_URL`, the
same `gh issue list --state open --search 'in:title "<title>"'` lookup, then
`gh issue comment` on the open issue or `gh issue create` when there is none.
`GH_TOKEN` and `GH_REPO` stay in the step's `env:`, as they were.

Every `gh` argv is the step's argv, and its exit status is the step's status.

    uv run --no-project --script ci/scheduled_steps.py ci-health --open-issue

`ci-health` is the merge-queue trend and runner-wait check (#7248, #7249), the
thin local stand-in for forge-ci/ci.yml#668's `ci-lint queue-health` until that
command ships (same flags). Every six hours it compares the last `--window`
(24 h) of merge_group runs of `ci.yml` with the `--baseline` (14 d) before it:
median and p90 run wall time (`updated_at - created_at` of successful runs)
more than `--regress-pct` (25 %) over the baseline, a p90 runner wait over
`--wait-p90-max` (60 s), or more than 5 % of jobs waiting over 60 s. Runner
wait is `ci/queue_report.py`'s: `started_at` minus the moment the job could
run, over every job of the run (a skipped job counts as 0 s, the population
#7249's thresholds were measured on), split by pool (hosted, forge-quick,
forge/Dell) for the jobs that ran. A breach alarms only when
the previous window (shifted back six hours) breached it too, or when it is
twice the threshold, so one noisy run or a short GitHub incident does not open
an issue. The report also counts the window's `pull_request` runs (their
doubling on Dec 13-14 caused the wait) and the master `Push` completion rate
(cancelled or superseded runs save no cache, #7242). With `--open-issue` an
alarm opens the `ci-health` issue or comments on the open one; the step exits
0 either way, and `--now` replays a past window.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import statistics
import subprocess
import sys
from collections.abc import Sequence
from dataclasses import dataclass, field
from datetime import datetime, timedelta, timezone
from pathlib import Path

from queue_report import percentile, pool_rows, runner_waits

TITLE = 'ci: Nightly full run failed on master'
BODY = (
    'The scheduled full run failed on {sha}: {url}\n'
    '\n'
    'PRs skip these checks (#992), so a recent merge may have broken them.'
)
RUN_LIST = (
    'gh',
    'run',
    'list',
    '--workflow',
    'scheduled.yaml',
    '--limit',
    '2',
    '--json',
    'headSha',
    '--jq',
    '.[1].headSha',
)
ISSUE_LIST = (
    'gh',
    'issue',
    'list',
    '--state',
    'open',
    '--search',
    f'in:title "{TITLE}"',
    '--json',
    'number',
    '--jq',
    '.[0].number',
)


def announce(argv: Sequence[str], completed: subprocess.CompletedProcess[str] | None = None) -> None:
    """The bash copy's `set -x` and the zsh copy's `XTRACE`: log the call."""

    if not os.environ.get('RUNNER_DEBUG'):
        return
    print(f'::debug::{completed.args if completed else " ".join(argv)}', flush=True)


def write_outputs(outputs: dict[str, str]) -> None:
    """Append `name=value` lines to the step's `$GITHUB_OUTPUT` file."""

    output = os.environ.get('GITHUB_OUTPUT')
    if not output:
        raise SystemExit('scheduled-steps: GITHUB_OUTPUT is not set')
    with Path(output).open('a', encoding='utf-8') as handle:
        for name, value in outputs.items():
            handle.write(f'{name}={value}\n')


def check_nightly_runs() -> int:
    """`passed` (and `lastNightly`) from the previous nightly run's commit."""

    announce(RUN_LIST)
    listed = subprocess.run(RUN_LIST, capture_output=True, text=True, check=False)
    announce(RUN_LIST, listed)
    if listed.returncode != 0:
        sys.stderr.write(listed.stderr)
        return listed.returncode

    last_nightly = listed.stdout.strip()
    if os.environ.get('GITHUB_SHA') == last_nightly:
        write_outputs({'passed': 'false'})
        print(f'This commit already ran the nightly: {last_nightly}', flush=True)
        return 0

    write_outputs({'passed': 'true', 'lastNightly': last_nightly})
    print(f'Last nightly ran on: {last_nightly}', flush=True)
    return 0


def gh_api(path: str, jq: str) -> str:
    argv = ('gh', 'api', path, '--jq', jq)
    announce(argv)
    done = subprocess.run(argv, capture_output=True, text=True, check=False)
    announce(argv, done)
    if done.returncode != 0:
        sys.stderr.write(done.stderr)
        return ''
    return done.stdout.strip()


def last_green_nightly(repo: str) -> str:
    """The commit of the newest green scheduled run that ran the build.

    The six-hourly ci-health runs share the workflow and succeed with every
    nightly job skipped, so a run counts only when a build job succeeded.
    """
    runs = gh_api(
        f'repos/{repo}/actions/workflows/scheduled.yaml/runs?event=schedule&status=success&per_page=40',
        '.workflow_runs[] | "\\(.id) \\(.head_sha)"',
    )
    for line in runs.splitlines():
        run_id, sha = line.split()
        built = gh_api(
            f'repos/{repo}/actions/runs/{run_id}/jobs?per_page=100',
            'any(.jobs[]; (.name | startswith("Build 🧱 / ")) and .conclusion == "success")',
        )
        if built == 'true':
            return sha
    return ''


def commit_range() -> str:
    """The suspects: every commit since the last green nightly, if it is known."""
    repo, sha = os.environ.get('GH_REPO', ''), os.environ.get('SHA', '')
    last = last_green_nightly(repo) if repo and sha else ''
    if not last:
        return ''
    return f'\n\nCommits since the last green nightly: https://github.com/{repo}/compare/{last}...{sha}'


def report_nightly_failure() -> int:
    """Comment on the open nightly failure issue, or open it."""

    body = BODY.format(
        sha=os.environ.get('SHA', ''),
        url=os.environ.get('RUN_URL', ''),
    ) + commit_range()
    announce(ISSUE_LIST)
    listed = subprocess.run(ISSUE_LIST, capture_output=True, text=True, check=False)
    announce(ISSUE_LIST, listed)
    if listed.returncode != 0:
        sys.stderr.write(listed.stderr)
        return listed.returncode

    existing = listed.stdout.strip()
    if existing:
        argv = ('gh', 'issue', 'comment', existing, '--body', body)
    else:
        argv = ('gh', 'issue', 'create', '--title', TITLE, '--body', body)
    announce(argv)
    return subprocess.run(argv, check=False).returncode


HEALTH_TITLE = 'ci-health: merge queue slower than its baseline or waiting for runners'
HEALTH_WORKFLOW = 'ci.yml'
PUSH_WORKFLOW = 'push.yaml'
MIN_RUNS = 5


def _t(stamp: str) -> datetime:
    return datetime.fromisoformat(stamp.replace('Z', '+00:00'))


def _iso(when: datetime) -> str:
    return when.astimezone(timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ')


@dataclass
class WindowStats:
    runs: int = 0
    walls: list[float] = field(default_factory=list)
    waits: list[tuple[float, dict]] = field(default_factory=list)

    @property
    def wall_median(self) -> float | None:
        return statistics.median(self.walls) if self.walls else None

    @property
    def wall_p90(self) -> float | None:
        return percentile(self.walls, 0.9) if self.walls else None

    @property
    def wait_p90(self) -> float | None:
        return percentile([w for w, _ in self.waits], 0.9) if self.waits else None

    def wait_share(self, over: float) -> float | None:
        return sum(w > over for w, _ in self.waits) / len(self.waits) if self.waits else None


def window_stats(runs: list[dict], jobs_by_run: dict[int, list[dict]] | None,
                 start: datetime, end: datetime) -> WindowStats:
    stats = WindowStats()
    for run in runs:
        if not start <= _t(run['created_at']) < end:
            continue
        stats.runs += 1
        if run.get('conclusion') == 'success' and run.get('updated_at'):
            stats.walls.append((_t(run['updated_at']) - _t(run['created_at'])).total_seconds() / 60)
        if jobs_by_run is not None:
            stats.waits += runner_waits(jobs_by_run.get(run['id'], []))
    return stats


@dataclass(frozen=True)
class Thresholds:
    regress_pct: float = 25.0
    wait_p90_max: float = 60.0
    wait_share_max: float = 0.05


def breaches(stats: WindowStats, base: WindowStats, limits: Thresholds) -> dict[str, tuple[str, bool]]:
    """{key: (description, at least twice the threshold)} for one window."""
    found: dict[str, tuple[str, bool]] = {}
    if len(stats.walls) >= MIN_RUNS and len(base.walls) >= MIN_RUNS:
        for key, now, then in (('median wall', stats.wall_median, base.wall_median),
                               ('p90 wall', stats.wall_p90, base.wall_p90)):
            regress = (now / then - 1) * 100 if then else 0.0
            if regress > limits.regress_pct:
                found[key] = (f'{key} {now:.1f} min vs {then:.1f} min baseline (+{regress:.0f} %, '
                              f'limit +{limits.regress_pct:g} %)', regress >= 2 * limits.regress_pct)
    p90 = stats.wait_p90
    if p90 is not None and p90 > limits.wait_p90_max:
        found['runner wait p90'] = (f'runner wait p90 {p90:.0f} s (limit {limits.wait_p90_max:g} s)',
                                    p90 >= 2 * limits.wait_p90_max)
    share = stats.wait_share(limits.wait_p90_max)
    if share is not None and share > limits.wait_share_max:
        found['wait share'] = (f'{share:.1%} of jobs waited over {limits.wait_p90_max:g} s '
                               f'(limit {limits.wait_share_max:.0%})', share >= 2 * limits.wait_share_max)
    return found


@dataclass
class Health:
    alarm: bool
    reasons: list[str]
    breaches: list[str]
    markdown: str


def _cell(value: float | None, unit: str = '') -> str:
    return '-' if value is None else f'{value:.1f}{unit}'


def ci_health(runs: list[dict], jobs_by_run: dict[int, list[dict]], now: datetime, *,
              pr_runs: int, push_runs: list[dict], window: timedelta = timedelta(hours=24),
              step: timedelta = timedelta(hours=6), baseline: timedelta = timedelta(days=14),
              limits: Thresholds = Thresholds()) -> Health:
    """The alarm and the report for the window ending at `now`."""
    current = window_stats(runs, jobs_by_run, now - window, now)
    previous = window_stats(runs, jobs_by_run, now - step - window, now - step)
    base = window_stats(runs, None, now - window - baseline, now - window)
    found = breaches(current, base, limits)
    before = breaches(previous, base, limits)
    reasons = [text + (' (twice the limit)' if double else ' (also in the previous window)')
               for key, (text, double) in found.items() if double or key in before]
    lines = [
        f'### Merge-queue health, {_iso(now - window)} to {_iso(now)}',
        '',
        f'- Alarm: {"yes" if reasons else "no"}' + ''.join(f'\n  - {reason}' for reason in reasons),
        f'- Breaches this window: {", ".join(text for text, _ in found.values()) or "none"}',
        f'- {pr_runs} pull_request runs of {HEALTH_WORKFLOW} in the window',
    ]
    completed = [r for r in push_runs if r.get('conclusion') not in (None, 'cancelled', 'skipped')]
    lines.append(f'- master push runs: {len(completed)} of {len(push_runs)} completed '
                 f'({len(push_runs) - len(completed)} cancelled or superseded save no cache)')
    lines += ['', '| Window | runs | median wall min | p90 wall min | wait p90 s | jobs over 60 s |',
              '|---|---:|---:|---:|---:|---:|']
    for name, stats in (('current 24 h', current), ('previous (6 h earlier)', previous),
                        (f'baseline {baseline.days} d', base)):
        share = stats.wait_share(limits.wait_p90_max)
        lines.append(f'| {name} | {stats.runs} | {_cell(stats.wall_median)} | {_cell(stats.wall_p90)} | '
                     f'{_cell(stats.wait_p90)} | {"-" if share is None else f"{share:.1%}"} |')
    if current.waits:
        lines += ['', 'Runner wait by pool, jobs that ran in the current window:', '',
                  '| Pool | jobs | wait p90 s | wait max s | over 60 s |', '|---|---:|---:|---:|---:|']
        lines += pool_rows(current.waits, limits.wait_p90_max)
    return Health(bool(reasons), reasons, [text for text, _ in found.values()], '\n'.join(lines) + '\n')


def _duration(text: str) -> timedelta:
    match = re.fullmatch(r'(\d+(?:\.\d+)?)([smhd])', text)
    if not match:
        raise argparse.ArgumentTypeError(f'not a duration (e.g. 60s, 24h, 14d): {text}')
    unit = {'s': 'seconds', 'm': 'minutes', 'h': 'hours', 'd': 'days'}[match.group(2)]
    return timedelta(**{unit: float(match.group(1))})


def _gh_lines(*args: str) -> list[str]:
    listed = subprocess.run(('gh', *args), capture_output=True, text=True, check=True)
    return [line for line in listed.stdout.splitlines() if line.strip()]


def _runs(repo: str, workflow: str, query: str) -> list[dict]:
    lines = _gh_lines('api', '--paginate', f'repos/{repo}/actions/workflows/{workflow}/runs?{query}&per_page=100',
                      '--jq', '.workflow_runs[] | {id, created_at, updated_at, conclusion} | @json')
    return [json.loads(line) for line in lines]


def run_ci_health(arguments: argparse.Namespace) -> int:
    repo = os.environ.get('GH_REPO') or os.environ.get('GITHUB_REPOSITORY') or 'obs-rust/obs-studio'
    now = _t(arguments.now) if arguments.now else datetime.now(timezone.utc)
    step = timedelta(hours=6)
    span = f'{_iso(now - arguments.window - arguments.baseline)}..{_iso(now)}'
    recent = f'{_iso(now - arguments.window)}..{_iso(now)}'
    try:
        runs = _runs(repo, HEALTH_WORKFLOW, f'event={arguments.event}&created={span}')
        jobs_by_run = {}
        for run in runs:
            if _t(run['created_at']) >= now - step - arguments.window:
                listed = _gh_lines('api', f'repos/{repo}/actions/runs/{run["id"]}/jobs?per_page=100&filter=latest',
                                   '--jq', '.jobs[] | @json')
                jobs_by_run[run['id']] = [json.loads(line) for line in listed]
        pr_runs = int(_gh_lines('api', f'repos/{repo}/actions/workflows/{HEALTH_WORKFLOW}/runs?'
                                f'event=pull_request&created={recent}&per_page=1', '--jq', '.total_count')[0])
        push_runs = _runs(repo, PUSH_WORKFLOW, f'event=push&branch=master&created={recent}')
    except (subprocess.CalledProcessError, ValueError, IndexError) as exc:
        detail = getattr(exc, 'stderr', '') or str(exc)
        print(f'::warning title=ci-health::data unavailable: {detail.strip().splitlines()[0] if detail.strip() else exc}')
        return 0
    health = ci_health(runs, jobs_by_run, now, pr_runs=pr_runs, push_runs=push_runs, window=arguments.window,
                       step=step, baseline=arguments.baseline,
                       limits=Thresholds(regress_pct=arguments.regress_pct,
                                         wait_p90_max=arguments.wait_p90_max.total_seconds()))
    print(health.markdown, flush=True)
    if summary := os.environ.get('GITHUB_STEP_SUMMARY'):
        with Path(summary).open('a', encoding='utf-8') as handle:
            handle.write(health.markdown)
    if not health.alarm:
        return 0
    for reason in health.reasons:
        print(f'::warning title=ci-health::{reason}', flush=True)
    if arguments.open_issue:
        run_url = os.environ.get('RUN_URL', '')
        open_or_update_issue(HEALTH_TITLE, health.markdown + (f'\nScheduled run: {run_url}\n' if run_url else ''))
    return 0


def open_or_update_issue(title: str, body: str) -> int:
    """Comment on the open issue with this title, or open it."""
    lookup = ('gh', 'issue', 'list', '--state', 'open', '--search', f'in:title "{title}"',
              '--json', 'number', '--jq', '.[0].number')
    announce(lookup)
    listed = subprocess.run(lookup, capture_output=True, text=True, check=False)
    if listed.returncode != 0:
        sys.stderr.write(listed.stderr)
        return listed.returncode
    existing = listed.stdout.strip()
    if existing:
        argv = ('gh', 'issue', 'comment', existing, '--body', body)
    else:
        argv = ('gh', 'issue', 'create', '--title', title, '--body', body)
    announce(argv)
    return subprocess.run(argv, check=False).returncode


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    subcommands = parser.add_subparsers(dest='command', required=True)
    subcommands.add_parser(
        'check-nightly-runs', help='publish passed/lastNightly for this commit'
    )
    subcommands.add_parser(
        'report-nightly-failure', help='open or update the nightly failure issue'
    )
    health = subcommands.add_parser(
        'ci-health', help='merge-queue trend and runner-wait check (forge-ci/ci.yml#668 flags)'
    )
    health.add_argument('--event', default='merge_group')
    health.add_argument('--window', type=_duration, default=timedelta(hours=24))
    health.add_argument('--baseline', type=_duration, default=timedelta(days=14))
    health.add_argument('--regress-pct', type=float, default=25.0)
    health.add_argument('--wait-p90-max', type=_duration, default=timedelta(seconds=60))
    health.add_argument('--open-issue', action='store_true')
    health.add_argument('--now', help='replay the window ending at this ISO time')

    arguments = parser.parse_args(argv)
    if arguments.command == 'check-nightly-runs':
        return check_nightly_runs()
    if arguments.command == 'ci-health':
        return run_ci_health(arguments)
    return report_nightly_failure()


if __name__ == '__main__':
    sys.exit(main())
