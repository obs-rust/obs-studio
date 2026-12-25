#!/usr/bin/env -S uv run --script
"""Each merge-queue run reports its wall time and rebuilds (#930 E1).

    uv run python -m unittest ci/test_queue_report.py

Queue wall times came from `gh run list` by hand, so a regression or a
bypass that rebuilt every queued PR went unseen. CI Gate now writes a job
summary on merge_group runs: wall time, runner minutes, the slowest jobs,
and which attempt this is for the PR (attempt 2+ means the PR was rebuilt,
because master moved under it: a merge ahead of it failed, or a bypass).
"""

from __future__ import annotations

import importlib.util
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location("queue_report", ROOT / "ci" / "queue_report.py")
queue_report = importlib.util.module_from_spec(spec)
sys.modules["queue_report"] = queue_report
spec.loader.exec_module(queue_report)
WORKFLOW = ROOT / ".github" / "workflows" / "ci.yml"


def run(i: int, pr: int, created: str, sha: str = "a" * 40) -> dict:
    return {"id": i, "head_branch": f"gh-readonly-queue/master/pr-{pr}-{sha}", "created_at": created}


class AttemptTest(unittest.TestCase):
    def test_first_run_for_a_pr_is_attempt_one(self):
        cur = run(5, 7, "2026-10-16T10:00:00Z")
        self.assertEqual(queue_report.attempt([cur, run(4, 8, "2026-10-16T09:00:00Z")], cur), (1, []))

    def test_earlier_runs_for_the_same_pr_make_it_a_rebuild(self):
        cur = run(9, 7, "2026-10-16T10:00:00Z", "b" * 40)
        older = [run(3, 7, "2026-10-16T08:00:00Z"), run(6, 7, "2026-10-16T09:00:00Z", "c" * 40)]
        later = run(12, 7, "2026-10-16T11:00:00Z")
        self.assertEqual(queue_report.attempt(older + [later, cur], cur), (3, [3, 6]))


class SummaryTest(unittest.TestCase):
    def setUp(self):
        self.cur = run(9, 7, "2026-10-16T10:00:00Z")
        self.jobs = [
            {"name": "Build / Rust Tier 2 macos-26", "started_at": "2026-10-16T10:01:00Z", "completed_at": "2026-10-16T10:11:00Z", "conclusion": "success"},
            {"name": "Build / Fast Gate", "started_at": "2026-10-16T10:01:00Z", "completed_at": "2026-10-16T10:03:00Z", "conclusion": "success"},
            {"name": "CI Gate", "started_at": "2026-10-16T10:12:00Z", "completed_at": None, "conclusion": None},
        ]

    def test_reports_wall_time_runner_minutes_and_slowest_jobs(self):
        md = queue_report.summary(self.cur, self.jobs, (1, []), now="2026-10-16T10:12:30Z")
        self.assertIn("PR #7", md)
        self.assertRegex(md, r"[Ww]all time[^\n]*12\.5 min")
        self.assertRegex(md, r"[Rr]unner time[^\n]*12\.0 min")
        self.assertLess(md.index("Rust Tier 2 macos-26"), md.index("Fast Gate"))
        self.assertIn("attempt 1", md)

    def test_names_a_rebuild(self):
        md = queue_report.summary(self.cur, self.jobs, (3, [3, 6]), now="2026-10-16T10:12:30Z")
        self.assertIn("attempt 3", md)
        self.assertIn("rebuilt", md)
        self.assertIn("3, 6", md)

    def test_reports_dispatch_wait_without_calling_it_dependency_wait(self):
        self.jobs[-1].update(
            created_at="2026-10-16T10:11:01Z",
            labels=["self-hosted", "forge-quick"],
            runner_name="quick-obs-rust-123",
        )
        md = queue_report.summary(self.cur, self.jobs, (1, []), now="2026-10-16T10:12:30Z")
        self.assertIn("Job creation-to-start elapsed time", md)
        self.assertIn("| CI Gate | 59.0 | quick-obs-rust-123 | self-hosted, forge-quick |", md)
        self.assertIn("job creation to runner start", md)
        self.assertIn("may include dependency waiting", md)
        self.assertIn("cannot isolate runner dispatch latency", md)

    def test_setup_steps_report_elapsed_time_without_counting_post_or_incomplete_steps(self):
        self.jobs[1]["steps"] = [
            {"name": "Set Up soldr", "started_at": "2026-10-16T10:01:00Z", "completed_at": "2026-10-16T10:01:30Z", "conclusion": "success"},
            {"name": "Restore ccache", "started_at": "2026-10-16T10:01:30Z", "completed_at": "2026-10-16T10:01:36Z", "conclusion": "success"},
            {"name": "Post Set Up soldr", "started_at": "2026-10-16T10:02:58Z", "completed_at": "2026-10-16T10:03:00Z", "conclusion": "success"},
            {"name": "Unfinished cache", "started_at": "2026-10-16T10:02:58Z", "completed_at": None, "conclusion": None},
        ]
        md = queue_report.summary(self.cur, self.jobs, (1, []), now="2026-10-16T10:12:30Z")
        self.assertIn("| Build / Fast Gate | Set Up soldr | 30.0 |", md)
        self.assertIn("| Build / Fast Gate | Restore ccache | 6.0 |", md)
        self.assertNotIn("Post Set Up soldr", md)
        self.assertNotIn("Unfinished cache", md)
        self.assertIn("cache restores do not prove compiler reuse", md)


def job(name: str, created: str, started: str | None, completed: str | None = None,
        labels: tuple[str, ...] = ("ubuntu-latest",), conclusion: str | None = "success", **extra) -> dict:
    return {"name": name, "created_at": f"2026-12-14T{created}Z",
            "started_at": started and f"2026-12-14T{started}Z",
            "completed_at": completed and f"2026-12-14T{completed}Z",
            "conclusion": conclusion, "labels": list(labels), **extra}


QUEUE_RUN = {"id": 49197256561, "head_branch": "gh-readonly-queue/master/pr-6745-" + "c" * 40,
             "created_at": "2026-12-14T02:16:14Z"}


class RunnerWaitTest(unittest.TestCase):
    """#7249: a merge-group run warns when jobs wait for a runner.

    Run 49197256561 (Dec 14) let `Select Merge Queue Runner`, a 3-second job
    with no `needs:`, wait 21 min for a runner and nobody was told. The wait
    is measured from when the job's dependencies finished, never from a
    `needs:` dependency that was still running.
    """

    now = "2026-12-14T03:48:00Z"

    def warnings(self, jobs: list[dict]) -> list[str]:
        lines = queue_report.annotations(QUEUE_RUN, jobs, queue_report.Budgets(), self.now)
        return [line for line in lines if line.startswith("::warning title=Runner wait::")]

    def test_a_21_minute_wait_without_pending_needs_warns(self):
        jobs = [job("Select Merge Queue Runner", "02:16:15", "02:37:48", "02:37:51")]
        warnings = self.warnings(jobs)
        self.assertEqual(len(warnings), 1, warnings)
        self.assertIn("max 21.6 min (Select Merge Queue Runner)", warnings[0])
        self.assertIn("pool=hosted", warnings[0])

    def test_a_job_waiting_on_a_needs_dependency_does_not_warn(self):
        jobs = [
            job("Build / Fast Gate", "10:00:00", "10:00:05", "10:20:00"),
            job("CI Gate", "10:00:00", "10:20:10", "10:20:30", needs=["Build / Fast Gate"]),
        ]
        self.assertEqual(self.warnings(jobs), [])
        self.assertEqual(queue_report.runner_wait_seconds(jobs[1], jobs), 10.0)

    def test_a_p90_over_60_seconds_warns_even_when_no_job_waits_5_minutes(self):
        jobs = [job(f"Lane {i}", "10:00:00", "10:01:30", "10:05:00") for i in range(10)]
        warnings = self.warnings(jobs)
        self.assertEqual(len(warnings), 1, warnings)
        self.assertIn("p90 1.5 min", warnings[0])

    def test_short_waits_and_skipped_jobs_do_not_warn(self):
        jobs = [job(f"Lane {i}", "10:00:00", "10:00:20", "10:05:00") for i in range(10)]
        jobs.append(job("Skipped", "10:00:00", "10:00:00", "10:00:00", conclusion="skipped"))
        jobs.append(job("Never started", "10:00:00", None, None, conclusion=None))
        self.assertEqual(self.warnings(jobs), [])
        # A skipped job never queues for a runner: it counts as 0 s, the
        # population #7249's thresholds were measured on.
        self.assertEqual(queue_report.runner_wait_seconds(jobs[-2], jobs), 0.0)
        self.assertIsNone(queue_report.runner_wait_seconds(jobs[-1], jobs))

    def test_the_pool_names_the_dell_pool_for_self_hosted_labels(self):
        dell = job("Build / Fast Gate", "10:00:00", "10:30:00", "10:40:00",
                   labels=("self-hosted", "forge-pool", "obs-ubuntu-2604"))
        self.assertEqual(queue_report.pool(dell), "forge")
        quick = job("CI Gate", "10:00:00", None, labels=("self-hosted", "forge-quick"))
        self.assertEqual(queue_report.pool(quick), "forge-quick")
        self.assertIn("pool=forge", self.warnings([dell])[0])

    def test_summary_shows_p90_max_and_the_pool_split(self):
        jobs = [
            job("Select Merge Queue Runner", "02:16:15", "02:37:48", "02:37:51"),
            job("Build / Fast Gate", "02:48:47", "02:49:47", "03:00:03",
                labels=("self-hosted", "forge-pool", "obs-ubuntu-2604")),
        ]
        md = queue_report.summary(QUEUE_RUN, jobs, (1, []), self.now)
        self.assertIn("### Runner wait", md)
        self.assertRegex(md, r"p90[^\n]*max 21\.6 min")
        self.assertIn("| hosted | 1 |", md)
        self.assertIn("| forge | 1 |", md)


class LaneBudgetTest(unittest.TestCase):
    """#7248: a finished lane over its duration budget is an error annotation.

    From Dec 14 the Tier 2 Linux build grew by a third and no job failed,
    because `timeout-minutes` is a hang guard, not a budget.
    """

    def setUp(self):
        self.budgets = queue_report.Budgets(
            run=queue_report.Budget("whole run", 35, 24.1),
            lanes=[queue_report.Budget("*/ Rust Tier 2 Linux* (build)", 15, 12.1)],
        )

    def errors(self, jobs: list[dict], now: str = "2026-12-14T02:50:00Z") -> list[str]:
        lines = queue_report.annotations(QUEUE_RUN, jobs, self.budgets, now)
        return [line for line in lines if line.startswith("::error ")]

    def test_a_21_minute_tier2_linux_build_over_a_15_minute_budget_is_an_error(self):
        jobs = [job("Build 🧱 / Rust Tier 2 Linux 🐧 (build)", "02:20:00", "02:20:10", "02:41:28")]
        self.assertEqual(self.errors(jobs), [
            "::error title=Lane over budget::Build 🧱 / Rust Tier 2 Linux 🐧 (build) took 21.3 min, "
            "budget 15 min (baseline median 12.1)"])
        md = queue_report.summary(QUEUE_RUN, jobs, (1, []), "2026-12-14T02:50:00Z", self.budgets)
        self.assertIn("| Build 🧱 / Rust Tier 2 Linux 🐧 (build) | 21.3 | 15 | 12.1 |", md)

    def test_jobs_under_budget_and_unbudgeted_jobs_print_nothing(self):
        jobs = [
            job("Build 🧱 / Rust Tier 2 Linux 🐧 (build)", "02:20:00", "02:20:10", "02:34:10"),
            job("Build 🧱 / Some New Lane", "02:20:00", "02:20:10", "03:20:10"),
            job("Build 🧱 / Rust Tier 2 Linux 🐧 (build)", "02:20:00", "02:20:10", None, conclusion=None),
        ]
        self.assertEqual(self.errors(jobs), [])

    def test_the_whole_run_over_its_budget_is_an_error(self):
        self.assertEqual(self.errors([], now="2026-12-14T03:00:14Z"), [
            "::error title=Run over budget::whole run took 44.0 min, budget 35 min (baseline median 24.1)"])

    def test_the_shipped_budgets_cover_the_critical_path(self):
        budgets = queue_report.load_budgets(ROOT / "ci" / "lane-budgets.toml")
        self.assertIsNotNone(budgets.run)
        for name in ("Build 🧱 / Rust Tier 2 Linux 🐧 (build)", "Build 🧱 / Fast Gate ⚡",
                     "Build 🧱 / Rust Tests 🦀 (windows, wine)", "Build 🧱 / macOS Rust Artifacts 🐧",
                     "Build 🧱 / Rust Tier 2 (windows, link + wine)", "Build 🧱 / Tier 2 Link Check 🔗 (mac-arm64)"):
            with self.subTest(job=name):
                lane = budgets.lane(name)
                self.assertIsNotNone(lane, name)
                self.assertGreater(lane.minutes, lane.baseline_median)

    def test_over_budget_and_long_waits_still_exit_zero(self):
        tmp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, tmp, True)
        stubs = tmp / "stubs"
        stubs.mkdir()
        run = {**QUEUE_RUN, "workflow_id": 1}
        slow = job("Build 🧱 / Rust Tier 2 Linux 🐧 (build)", "02:20:00", "02:40:10", "04:01:28")
        replies = {"jobs": {"jobs": [slow]}, "runs": {"workflow_runs": [run]}, "run": run}
        (tmp / "replies.json").write_text(json.dumps(replies), encoding="utf-8")
        (stubs / "gh").write_text(
            f"#!{sys.executable}\nimport json, sys\n"
            f"replies = json.load(open({str(tmp / 'replies.json')!r}, encoding='utf-8'))\n"
            "path = sys.argv[-1]\n"
            "key = 'jobs' if '/jobs' in path else 'runs' if '/runs?' in path else 'run'\n"
            "print(json.dumps(replies[key]))\n", encoding="utf-8")
        (stubs / "gh").chmod(0o755)
        env = {"PATH": f"{stubs}{os.pathsep}{os.environ.get('PATH', '')}",
               "GITHUB_REPOSITORY": "obs-rust/obs-studio", "GITHUB_RUN_ID": "49197256561",
               "GITHUB_STEP_SUMMARY": str(tmp / "summary.md")}
        result = subprocess.run([sys.executable, "ci/queue_report.py"], cwd=ROOT, capture_output=True,
                                text=True, env=env, check=False)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("::error title=Lane over budget::Build 🧱 / Rust Tier 2 Linux 🐧 (build) took 81.3 min",
                      result.stdout)
        self.assertIn("::warning title=Runner wait::", result.stdout)
        self.assertIn("### Lane budgets", (tmp / "summary.md").read_text(encoding="utf-8"))


class FailureTest(unittest.TestCase):
    """The report stays informational without a workflow `continue-on-error`.

    WF-003 flags `continue-on-error` on the step, so the tolerance lives in
    `main()`: a failing `gh` (rate limit, transient 5xx, a token without
    `actions: read`) prints a warning, appends the reason to the job summary
    and exits 0 instead of failing CI Gate.
    """

    def setUp(self):
        self.tmp = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, self.tmp, True)
        stubs = Path(self.tmp, "stubs")
        stubs.mkdir()
        gh = stubs / "gh"
        gh.write_text(f"#!{sys.executable}\nimport sys\nsys.stderr.write('gh: HTTP 502\\n')\nraise SystemExit(1)\n", encoding="utf-8")
        gh.chmod(0o755)
        self.summary_path = Path(self.tmp, "summary.md")
        self.env = {
            "PATH": f"{stubs}{os.pathsep}{os.environ.get('PATH', '')}",
            "GITHUB_REPOSITORY": "obs-rust/obs-studio",
            "GITHUB_RUN_ID": "1234",
            "GITHUB_STEP_SUMMARY": str(self.summary_path),
        }

    def test_a_failing_gh_exits_zero_and_explains_itself(self):
        result = subprocess.run(
            [sys.executable, "ci/queue_report.py"],
            cwd=ROOT, capture_output=True, text=True, env=self.env, check=False,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("queue report unavailable", result.stdout + result.stderr)
        summary = self.summary_path.read_text(encoding="utf-8")
        self.assertIn("queue report unavailable", summary)
        self.assertIn("HTTP 502", summary)


class GateWaitTest(unittest.TestCase):
    """#7838: the summary shows how long a finished run waited for its gate.

    Run 51729815068: every other job was done at 05:45:28Z, and the gate, a
    14 s job, got a machine 677 s later.
    """

    now = "2026-12-14T06:00:00Z"
    reserved = ("self-hosted", "lease-5f0c0b0e8d41a9c2e7d3b1aa")
    quick = ("self-hosted", "forge-quick")

    def report(self, *jobs: dict) -> tuple[str, list[str]]:
        rows = [job("Build / Fast Gate", "05:00:00", "05:00:05", "05:45:28"), *jobs]
        lines = queue_report.annotations(QUEUE_RUN, rows, queue_report.Budgets(), self.now)
        return (queue_report.summary(QUEUE_RUN, rows, (1, []), self.now),
                [line for line in lines if line.startswith("::warning title=CI Gate wait::")])

    def test_a_long_wait_is_shown_and_flagged(self):
        md, warnings = self.report(job("CI Gate ✅", "05:45:29", "05:56:46", conclusion=None))
        self.assertIn("- CI Gate wait: 677 s for a hosted runner (over 60 s)\n", md)
        self.assertEqual(warnings, ["::warning title=CI Gate wait::CI Gate waited 677 s for a hosted runner, limit 60 s"])

    def test_the_time_of_the_reservation_counts(self):
        md, warnings = self.report(
            job("Reserve CI Gate Runner", "05:45:29", "05:45:40", "05:46:20", labels=self.quick),
            job("CI Gate ✅", "05:46:21", "05:46:31", conclusion=None, labels=self.reserved))
        self.assertIn("- CI Gate wait: 62 s for a forge runner, 52 s of it for the reservation (over 60 s)\n", md)
        self.assertEqual(len(warnings), 1)

    def test_a_minute_or_less_is_shown_without_a_flag(self):
        md, warnings = self.report(
            job("Reserve CI Gate Runner", "05:45:29", "05:45:29", "05:45:29", conclusion="skipped", labels=self.quick),
            job("CI Gate ✅", "05:45:29", "05:46:29", conclusion=None))
        self.assertIn("- CI Gate wait: 60 s for a hosted runner\n", md)
        self.assertEqual(warnings, [])

    def test_a_run_without_a_started_gate_reports_nothing(self):
        for rows in ((), (job("CI Gate ✅", "05:45:29", None, conclusion=None),)):
            md, warnings = self.report(*rows)
            self.assertNotIn("CI Gate wait", md)
            self.assertEqual(warnings, [])


class WorkflowTest(unittest.TestCase):
    def test_ci_gate_reports_on_queue_runs_without_failing(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        gate = text[text.index("  ci-gate:"):]
        m = re.search(r"- name: Report Queue Run[^\n]*\n(?:        [^\n]*\n|\n)+", gate)
        self.assertIsNotNone(m, "no Report Queue Run step in ci-gate")
        step = m.group(0)
        self.assertIn("github.event_name == 'merge_group'", step)
        # WF-003: the module tolerates its own failure, so the step needs no
        # workflow-level `continue-on-error`.
        self.assertNotIn("continue-on-error", step)
        self.assertIn("uv run --no-project ci/queue_report.py", step)
        self.assertIn("actions: read", gate)


if __name__ == "__main__":
    unittest.main()
