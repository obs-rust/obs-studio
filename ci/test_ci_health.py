#!/usr/bin/env -S uv run --script
"""The scheduled merge-queue health check (#7248, #7249).

    uv run python -m unittest ci/test_ci_health.py

From 2026-12-14 the merge queue's median wall time rose by half and the
p90 runner wait went from 3 s to 4-6 min; nobody was told until #7245 found
it by hand on Dec 18. `scheduled.yaml`'s `ci-health` job now runs every six
hours, compares the last 24 h of merge-group runs with the 14 days before,
and opens or updates one issue when the queue regressed or jobs waited for a
runner. One slow window is not enough: the breach must hold in the previous
window too, or be twice the threshold.
"""

from __future__ import annotations

import importlib.util
import re
import sys
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "ci"))
spec = importlib.util.spec_from_file_location("scheduled_steps", ROOT / "ci" / "scheduled_steps.py")
scheduled_steps = importlib.util.module_from_spec(spec)
sys.modules["scheduled_steps"] = scheduled_steps
spec.loader.exec_module(scheduled_steps)

WORKFLOWS = ROOT / ".github" / "workflows"
NOW = datetime(2026, 12, 14, 8, 17, tzinfo=timezone.utc)
SIX_HOURLY = "17 6,12,18 * * *"


def iso(when: datetime) -> str:
    return when.strftime("%Y-%m-%dT%H:%M:%SZ")


class Queue:
    """Merge-group runs once an hour, each with a few jobs."""

    def __init__(self) -> None:
        self.runs: list[dict] = []
        self.jobs: dict[int, list[dict]] = {}

    def add(self, start: datetime, end: datetime, wall_min: float, wait_s: float,
            labels: tuple[str, ...] = ("ubuntu-latest",)) -> None:
        when = start
        while when < end:
            run_id = len(self.runs) + 1
            self.runs.append({"id": run_id, "created_at": iso(when), "conclusion": "success",
                              "updated_at": iso(when + timedelta(minutes=wall_min))})
            self.jobs[run_id] = [
                {"name": f"Lane {i}", "created_at": iso(when), "conclusion": "success",
                 "started_at": iso(when + timedelta(seconds=wait_s)),
                 "completed_at": iso(when + timedelta(seconds=wait_s, minutes=5)), "labels": list(labels)}
                for i in range(4)
            ]
            when += timedelta(hours=1)

    def health(self, now: datetime = NOW, **extra):
        return scheduled_steps.ci_health(self.runs, self.jobs, now, pr_runs=extra.get("pr_runs", 12),
                                         push_runs=extra.get("push_runs", []))


def healthy_queue(until: datetime = NOW) -> Queue:
    queue = Queue()
    queue.add(until - timedelta(days=16), until, wall_min=24, wait_s=3)
    return queue


class CiHealthTest(unittest.TestCase):
    def test_a_healthy_queue_raises_no_alarm(self):
        health = healthy_queue().health()
        self.assertFalse(health.alarm, health.reasons)
        self.assertIn("p90", health.markdown)

    def test_runner_wait_over_60_s_in_two_windows_alarms_with_the_pool_split(self):
        queue = Queue()
        queue.add(NOW - timedelta(days=16), NOW - timedelta(hours=30), wall_min=24, wait_s=3)
        queue.add(NOW - timedelta(hours=30), NOW, wall_min=24, wait_s=100,
                  labels=("self-hosted", "forge-pool", "obs-ubuntu-2604"))
        health = queue.health(pr_runs=57)
        self.assertTrue(health.alarm)
        self.assertTrue(any("runner wait p90" in reason for reason in health.reasons), health.reasons)
        self.assertIn("| forge |", health.markdown)
        self.assertIn("57 pull_request runs", health.markdown)

    def test_a_mild_breach_in_one_window_only_does_not_alarm(self):
        queue = Queue()
        # 2 of 24 runs wait 90 s: 8 % of jobs over 60 s, over the 5 % share but
        # under twice it, and the window before was clean.
        queue.add(NOW - timedelta(days=16), NOW - timedelta(hours=2), wall_min=24, wait_s=3)
        queue.add(NOW - timedelta(hours=2), NOW, wall_min=24, wait_s=90)
        health = queue.health()
        self.assertFalse(health.alarm, health.reasons)
        self.assertTrue(any("over 60 s" in breach for breach in health.breaches), health.breaches)

    def test_a_breach_twice_the_threshold_alarms_on_one_window(self):
        queue = Queue()
        queue.add(NOW - timedelta(days=16), NOW - timedelta(hours=5), wall_min=24, wait_s=3)
        queue.add(NOW - timedelta(hours=5), NOW, wall_min=24, wait_s=21 * 60)
        health = queue.health()
        self.assertTrue(health.alarm)

    def test_wall_time_25_percent_over_the_14_day_baseline_alarms(self):
        queue = Queue()
        queue.add(NOW - timedelta(days=16), NOW - timedelta(hours=30), wall_min=24, wait_s=3)
        queue.add(NOW - timedelta(hours=30), NOW, wall_min=37, wait_s=3)
        health = queue.health()
        self.assertTrue(health.alarm)
        self.assertTrue(any("median wall" in reason for reason in health.reasons), health.reasons)

    def test_reports_the_master_push_completion_rate(self):
        pushes = [{"conclusion": "success", "created_at": iso(NOW - timedelta(hours=2))}] * 3 + \
                 [{"conclusion": "cancelled", "created_at": iso(NOW - timedelta(hours=3))}]
        health = healthy_queue().health(push_runs=pushes)
        self.assertIn("master push runs: 3 of 4 completed", health.markdown)


class ScheduledWorkflowTest(unittest.TestCase):
    def setUp(self):
        self.text = (WORKFLOWS / "scheduled.yaml").read_text(encoding="utf-8")
        self.jobs = dict(re.findall(r"^  ([\w-]+):\n((?:    .*\n|\n)*)", self.text, re.M))

    def test_ci_health_runs_every_six_hours_with_a_job_scoped_issues_grant(self):
        self.assertIn(f"- cron: {SIX_HOURLY}", self.text)
        self.assertIn("- cron: 17 0 * * *", self.text)
        job = self.jobs["ci-health"]
        self.assertRegex(job, r"permissions:\n(?:      [^\n]*\n)*      issues: write")
        self.assertIn("actions: read", job)
        self.assertIn("scheduled_steps.py ci-health", job)
        self.assertIn("--open-issue", job)
        # Every schedule (00:17 and the three six-hourly ones) runs it.
        self.assertNotIn(f"github.event.schedule != '{SIX_HOURLY}'", job)
        top = self.text[: self.text.index("jobs:")]
        self.assertNotIn("issues: write", top)

    def test_the_nightly_jobs_skip_the_six_hourly_schedule(self):
        for name in ("cef-support", "build-project", "analyze-project", "codeql"):
            with self.subTest(job=name):
                self.assertIn(f"github.event.schedule != '{SIX_HOURLY}'", self.jobs[name])

    def test_the_six_hourly_run_does_not_cancel_the_nightly(self):
        concurrency = self.text[self.text.index("concurrency:"): self.text.index("jobs:")]
        self.assertIn("github.event.schedule", concurrency)

    def test_no_new_workflow_file_carries_the_check(self):
        holders = [p.name for p in WORKFLOWS.glob("*.y*ml") if "ci-health" in p.read_text(encoding="utf-8")]
        self.assertEqual(holders, ["scheduled.yaml"])


if __name__ == "__main__":
    unittest.main()
