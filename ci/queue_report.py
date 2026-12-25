#!/usr/bin/env -S uv run --script
"""Report a merge-queue run's wall time and rebuilds in its job summary (#930 E1).

    uv run ci/queue_report.py

Run in CI Gate on merge_group runs (GITHUB_RUN_ID, GITHUB_REPOSITORY and,
for the summary, GITHUB_STEP_SUMMARY set; gh authenticated with a token
that has actions: read). Writes the run's wall time (from its creation),
the runner time its finished jobs took, the slowest jobs, and which queue
attempt this is for the PR: attempt 2 or later means master moved under the
PR (a merge ahead of it failed, or a bypass merged outside the queue) and
it was rebuilt.

Three guardrails ride on it (#7245):

- Runner wait (#7249). A job's wait for a runner is `started_at` minus the
  moment it could run: its `created_at`, or the last `needs:` dependency's
  `completed_at` when the job lists `needs`. (GitHub creates a dependent job
  when its `needs:` finish -- in run 49197256561 CI Gate was created at
  03:47:28, one second after its last dependency completed -- so `created_at`
  already excludes dependency waiting.) When the run's p90 wait is over 60 s
  or any job waited over 5 min, a `::warning title=Runner wait::` names the
  worst job and its pool (hosted, forge-quick or the forge/Dell pool).
- CI Gate wait (#7838). The gate is the last job, so its wait holds a finished
  PR and the PRs behind it. The wait runs from when the gate's last validating
  job finished to the start of the gate, the reservation of its machine included.
  Over 60 s it is flagged in the summary and in a `::warning`.
- Lane budgets (#7248). `ci/lane-budgets.toml` maps job-name patterns to
  duration budgets from the pre-regression baseline. A finished job over its
  budget (`completed_at - started_at`, so runner wait is not counted) and a
  run whose wall time is over the run budget each get an `::error` annotation.

Informational only: the step never fails CI Gate (a slow lane must not eject
a PR), and it no longer needs a workflow `continue-on-error` (WF-003) -- a
failing `gh` call is reported in the summary and exits 0. Standard library
only.
"""

from __future__ import annotations

import json
import math
import os
import subprocess
import sys
import tomllib
from dataclasses import dataclass, field
from datetime import datetime, timezone
from fnmatch import fnmatchcase
from pathlib import Path

from cancel_superseded import queue_pr
from cache_metrics import creation_to_start_seconds

BUDGETS = Path(__file__).resolve().parent / "lane-budgets.toml"
WAIT_P90_MAX_S = 60.0
WAIT_MAX_S = 5 * 60.0
GATE = "CI Gate ✅"
GATE_RESERVATION = "Reserve CI Gate Runner"
GATE_WAIT_MAX_S = 60.0


def _t(stamp: str) -> datetime:
    return datetime.fromisoformat(stamp.replace("Z", "+00:00"))


@dataclass(frozen=True)
class Budget:
    """A duration budget for the jobs whose names match `pattern` (fnmatch)."""

    pattern: str
    minutes: float
    baseline_median: float
    baseline_p90: float | None = None


@dataclass
class Budgets:
    run: Budget | None = None
    lanes: list[Budget] = field(default_factory=list)

    def lane(self, name: str) -> Budget | None:
        """The first lane budget whose pattern matches the job name."""
        return next((lane for lane in self.lanes if fnmatchcase(name, lane.pattern)), None)


def _budget(entry: dict, pattern: str | None = None) -> Budget:
    return Budget(pattern or entry["pattern"], float(entry["budget_minutes"]),
                  float(entry["baseline_median"]), entry.get("baseline_p90"))


def load_budgets(path: Path = BUDGETS) -> Budgets:
    data = tomllib.loads(path.read_text(encoding="utf-8"))
    run = data.get("run")
    return Budgets(run=_budget(run, "whole run") if run else None,
                   lanes=[_budget(entry) for entry in data.get("lane", [])])


def runner_wait_seconds(job: dict, jobs: list[dict]) -> float | None:
    """Seconds the job waited for a runner once it could run, or None.

    Ready is the later of `created_at` and the last listed `needs:`
    dependency's completion. A never-started job has no wait yet; a skipped
    job never queues for a runner, so it counts as 0 s. The population is
    every job of the run, as #7249 measured its thresholds: over all jobs the
    Dec 9-10 p90 was 3 s and Dec 14 had 17-19 % over 60 s. Over only the
    jobs that ran, the healthy Dec 8-12 baseline already had a p90 of
    1.5-2.5 min (the hosted cap, when ten lanes fan out at once), so the 60 s
    thresholds would alarm every day.
    """
    if not job.get("created_at") or not job.get("started_at"):
        return None
    if job.get("conclusion") == "skipped":
        return 0.0
    ready = _t(job["created_at"])
    needs = set(job.get("needs") or ())
    for dep in jobs:
        if dep["name"] in needs and dep.get("completed_at"):
            ready = max(ready, _t(dep["completed_at"]))
    return max(0.0, (_t(job["started_at"]) - ready).total_seconds())


def pool(job: dict) -> str:
    """Which runner pool the job asked for: hosted, forge-quick or forge (Dell)."""
    labels = set(job.get("labels") or ())
    if "self-hosted" not in labels:
        return "hosted"
    return "forge-quick" if "forge-quick" in labels else "forge"


def gate_wait(jobs: list[dict]) -> tuple[float, float, str] | None:
    """(seconds from the last validating job to the gate's start, seconds of it
    that the reservation took, the gate's pool), or None before the gate starts.

    GitHub creates a job when its `needs:` have finished, and the reservation
    needs the same jobs as the gate, so the earlier `created_at` is that moment.
    """
    gate = next((job for job in jobs if job["name"] == GATE), None)
    if gate is None or not gate.get("created_at") or not gate.get("started_at"):
        return None
    ready = created = _t(gate["created_at"])
    reservation = next((job for job in jobs if job["name"] == GATE_RESERVATION), None)
    if reservation and reservation.get("conclusion") != "skipped" and reservation.get("created_at"):
        ready = min(created, _t(reservation["created_at"]))
    return (max(0.0, (_t(gate["started_at"]) - ready).total_seconds()),
            (created - ready).total_seconds(), pool(gate))


def percentile(values: list[float], q: float) -> float:
    """Nearest-rank percentile of a non-empty sample."""
    ordered = sorted(values)
    return ordered[max(0, math.ceil(len(ordered) * q) - 1)]


def runner_waits(jobs: list[dict]) -> list[tuple[float, dict]]:
    return [(wait, job) for job in jobs if (wait := runner_wait_seconds(job, jobs)) is not None]


def pool_rows(waits: list[tuple[float, dict]], over: float) -> list[str]:
    """`| pool | jobs | p90 s | max s | over |` rows for the jobs that ran."""
    ran = [(wait, job) for wait, job in waits if job.get("conclusion") != "skipped"]
    rows = []
    for name in sorted({pool(job) for _, job in ran}):
        mine = [wait for wait, job in ran if pool(job) == name]
        rows.append(f"| {name} | {len(mine)} | {percentile(mine, 0.9):.0f} | {max(mine):.0f} | "
                    f"{sum(wait > over for wait in mine)} |")
    return rows


def _escape(message: str) -> str:
    return message.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")


def _fmt(minutes: float) -> str:
    return f"{minutes:g}"


def over_budget(jobs: list[dict], budgets: Budgets) -> list[tuple[dict, float, Budget]]:
    """(job, minutes, budget) for every finished, budgeted job."""
    rows = []
    for job in jobs:
        if job.get("conclusion") in (None, "skipped") or (minutes := _minutes(job)) is None:
            continue
        if (lane := budgets.lane(job["name"])) is not None:
            rows.append((job, minutes, lane))
    return rows


def annotations(current: dict, jobs: list[dict], budgets: Budgets, now: str) -> list[str]:
    """Workflow commands for runner wait (warning) and budgets (error)."""
    lines = []
    waits = runner_waits(jobs)
    if waits:
        p90 = percentile([w for w, _ in waits], 0.9)
        worst, job = max(waits, key=lambda row: row[0])
        if p90 > WAIT_P90_MAX_S or worst > WAIT_MAX_S:
            lines.append("::warning title=Runner wait::" + _escape(
                f"p90 {p90 / 60:.1f} min, max {worst / 60:.1f} min ({job['name']}); pool={pool(job)}"))
    if (gate := gate_wait(jobs)) is not None and gate[0] > GATE_WAIT_MAX_S:
        lines.append("::warning title=CI Gate wait::" + _escape(
            f"CI Gate waited {gate[0]:.0f} s for a {gate[2]} runner, limit {GATE_WAIT_MAX_S:.0f} s"))
    for job, minutes, lane in over_budget(jobs, budgets):
        if minutes > lane.minutes:
            lines.append("::error title=Lane over budget::" + _escape(
                f"{job['name']} took {minutes:.1f} min, budget {_fmt(lane.minutes)} min "
                f"(baseline median {lane.baseline_median:g})"))
    wall = (_t(now) - _t(current["created_at"])).total_seconds() / 60
    if budgets.run is not None and wall > budgets.run.minutes:
        lines.append("::error title=Run over budget::" + _escape(
            f"{budgets.run.pattern} took {wall:.1f} min, budget {_fmt(budgets.run.minutes)} min "
            f"(baseline median {budgets.run.baseline_median:g})"))
    return lines


def attempt(runs: list[dict], current: dict) -> tuple[int, list[int]]:
    """(attempt number, ids of earlier queue runs) for current's PR."""
    pr = queue_pr(current["head_branch"])
    earlier = sorted(
        (r for r in runs
         if r["id"] != current["id"]
         and queue_pr(r.get("head_branch") or "") == pr
         and r["created_at"] < current["created_at"]),
        key=lambda r: r["created_at"],
    )
    return len(earlier) + 1, [r["id"] for r in earlier]


def _minutes(job: dict) -> float | None:
    if not job.get("started_at") or not job.get("completed_at"):
        return None
    return (_t(job["completed_at"]) - _t(job["started_at"])).total_seconds() / 60


def _wait_section(jobs: list[dict]) -> list[str]:
    waits = runner_waits(jobs)
    if not waits:
        return []
    seconds = [w for w, _ in waits]
    worst, worst_job = max(waits, key=lambda row: row[0])
    return ["", "### Runner wait", "",
            f"- p90 {percentile(seconds, 0.9) / 60:.1f} min, max {worst / 60:.1f} min "
            f"({worst_job['name']}); {sum(w > WAIT_P90_MAX_S for w in seconds)} of "
            f"{len(seconds)} jobs waited over {WAIT_P90_MAX_S:.0f} s (skipped jobs count as 0 s)",
            "- Wait runs from when the job could run (created, or its last `needs:` "
            "finished) to runner start. Pools of the jobs that ran:", "",
            "| Pool | jobs | p90 s | max s | over 60 s |", "|---|---:|---:|---:|---:|",
            *pool_rows(waits, WAIT_P90_MAX_S)]


def _budget_section(jobs: list[dict], budgets: Budgets | None) -> list[str]:
    budgeted = over_budget(jobs, budgets) if budgets else []
    if not budgeted:
        return []
    return ["", "### Lane budgets", "",
            "Budgets from `ci/lane-budgets.toml`; over budget is an error annotation, never a failure.", "",
            "| Job | min | budget | baseline median | |", "|---|---:|---:|---:|---|",
            *(f"| {job['name']} | {minutes:.1f} | {_fmt(lane.minutes)} | {lane.baseline_median:g} | "
              f"{'over' if minutes > lane.minutes else 'ok'} |"
              for job, minutes, lane in sorted(budgeted, key=lambda row: row[1], reverse=True))]


def summary(current: dict, jobs: list[dict], att: tuple[int, list[int]], now: str,
            budgets: Budgets | None = None) -> str:
    wall = (_t(now) - _t(current["created_at"])).total_seconds() / 60
    timed = [(m, j["name"]) for j in jobs
             if j.get("conclusion") != "skipped" and (m := _minutes(j)) is not None]
    n, earlier = att
    lines = [
        f"### Merge queue: PR #{queue_pr(current['head_branch'])}, attempt {n}",
        "",
        f"- Wall time: {wall:.1f} min (run created to CI Gate)",
        f"- Runner time: {sum(m for m, _ in timed):.1f} min across {len(timed)} finished jobs",
    ]
    if (gate := gate_wait(jobs)) is not None:
        wait, reserving, gate_pool = gate
        lines.append(f"- CI Gate wait: {wait:.0f} s for a {gate_pool} runner"
                     + (f", {reserving:.0f} s of it for the reservation" if reserving else "")
                     + (f" (over {GATE_WAIT_MAX_S:.0f} s)" if wait > GATE_WAIT_MAX_S else ""))
    if n > 1:
        lines.append(f"- rebuilt: master moved under this PR; earlier queue runs: {', '.join(map(str, earlier))}")
    lines += ["", "| Job | min |", "|---|---|"]
    lines += [f"| {name} | {m:.1f} |" for m, name in sorted(timed, reverse=True)[:8]]
    lines += _wait_section(jobs) + _budget_section(jobs, budgets)
    dispatch =[(duration, job) for job in jobs
                if (duration := creation_to_start_seconds(job)) is not None]
    if dispatch:
        lines += ["", "### Job creation-to-start elapsed time", "",
                  "Elapsed job creation to runner start; this may include dependency waiting "
                  "and cannot isolate runner dispatch latency. Missing timestamps remain unknown.", "",
                  "| Job | seconds | Runner | Requested labels |", "|---|---:|---|---|"]
        for duration, job in sorted(dispatch, key=lambda row: (row[0], row[1]["name"]), reverse=True)[:8]:
            runner = (job.get("runner_name") or "unknown").replace("|", r"\|")
            labels = (", ".join(job.get("labels") or []) or "unknown").replace("|", r"\|")
            lines.append(f"| {job['name']} | {duration:.1f} | {runner} | {labels} |")
    setup_steps = []
    for job in jobs:
        for step in job.get("steps", []):
            name = step["name"]
            if name.lower().startswith("post") or not any(word in name.lower() for word in ("cache", "set up soldr")):
                continue
            duration = _minutes(step)
            if duration is not None and step.get("conclusion") != "skipped":
                setup_steps.append((duration, job["name"], name))
    if setup_steps:
        lines += ["", "### Setup and cache steps", "",
                  "Named step durations; cache restores do not prove compiler reuse.", "",
                  "| Job | Step | seconds |", "|---|---|---:|"]
        lines += [f"| {job} | {step} | {minutes * 60:.1f} |"
                  for minutes, job, step in sorted(setup_steps, reverse=True)]
    return "\n".join(lines) + "\n"


def gh(*args: str) -> str:
    return subprocess.run(["gh", *args], check=True, capture_output=True, text=True).stdout


def _unavailable(reason: str) -> str:
    """The summary section written when the report cannot be collected."""
    return (
        "### Merge queue: queue report unavailable\n"
        "\n"
        f"- {reason}\n"
        "\n"
        "The report is informational; CI Gate is not affected.\n"
    )


def _write_summary(md: str) -> None:
    if path := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(path, "a", encoding="utf-8") as f:
            f.write(md)


def main() -> int:
    # WF-003: the workflow step carries no `continue-on-error`, so a failing
    # `gh` call (rate limit, transient 5xx, a token without `actions: read`)
    # must not fail CI Gate. Say why in the summary and exit 0 instead.
    try:
        repo = os.environ["GITHUB_REPOSITORY"]
        run_id = os.environ["GITHUB_RUN_ID"]
        current = json.loads(gh("api", f"repos/{repo}/actions/runs/{run_id}"))
        runs = json.loads(gh("api", f"repos/{repo}/actions/workflows/{current['workflow_id']}/runs?event=merge_group&per_page=100"))["workflow_runs"]
        jobs = json.loads(gh("api", f"repos/{repo}/actions/runs/{run_id}/jobs?per_page=100"))["jobs"]
        now = datetime.now(timezone.utc).isoformat()
        budgets = load_budgets()
        md = summary(current, jobs, attempt(runs, current), now, budgets)
        notes = annotations(current, jobs, budgets, now)
    except Exception as exc:  # any failure here is informational only
        reason = str(exc).strip().splitlines()[0] if str(exc).strip() else type(exc).__name__
        detail = getattr(exc, "stderr", "") or ""
        detail = detail.strip().splitlines()[0] if detail.strip() else ""
        md = _unavailable(f"queue report unavailable: {reason}" + (f" ({detail})" if detail else ""))
        print(md, file=sys.stderr)
        _write_summary(md)
        return 0
    for line in notes:
        print(line)
    print(md)
    _write_summary(md)
    return 0


if __name__ == "__main__":
    sys.exit(main())
