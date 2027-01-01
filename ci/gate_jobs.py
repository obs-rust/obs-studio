#!/usr/bin/env -S uv run --script
# pyright: basic, reportImplicitRelativeImport=false
"""Fail CI Gate when any job of this run did not succeed (#1793).

    uv run ci/gate_jobs.py

`needs.*.result` only sees the gate's direct needs. A job inside the
reusable build-project call can end cancelled (for example, "The job was
not acquired by Runner of type hosted even after multiple attempts") while
the call itself reports success, so the gate lists every job of the run
attempt instead. Run in CI Gate with GITHUB_RUN_ID, GITHUB_RUN_ATTEMPT and
GITHUB_REPOSITORY set and gh authenticated (actions: read).

The job list is a network call, so it is retried: a rate-limited or 5xx
response used to fail a run whose every job had passed, with nothing in the
log saying why (#3124). When every attempt fails, gh's own stderr is
printed.
Standard library only.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import re
import time
from collections.abc import Callable
from pathlib import Path
from types import SimpleNamespace
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from ci_scope import Scope

UNSUCCESSFUL = {
    "failure",
    "cancelled",
    "timed_out",
    "startup_failure",
    "action_required",
}
# Maintenance outside the gate (ci/test_merge_queue.py), and the gate itself.
EXEMPT_PREFIXES = ("CI Pre 🧹", "Cache Janitor 🧹", "CI Gate ✅")
# Queue helpers that validate nothing (#7776): two pick where jobs run (without
# an answer they run hosted), one stops outdated runs. They run on forge-quick
# with a 2 minute limit, which a slow runner exceeds after the work is done.
# Exact names, and never a job of the execution manifest.
ADVISORY_JOBS = frozenset({
    "Select Merge Queue Runner",
    "Cancel Superseded Queue Runs 🧹",
    "Reserve Event Data Runner",
})
# The jobs listing is one API call; three attempts cover a 5xx blip or a
# momentary rate-limit without holding the gate's 30 s budget.
ATTEMPTS = 3
BACKOFF_SECONDS = 2.0
SETTLE_ATTEMPTS = 6
SETTLE_DELAY_SECONDS = 4.0
SCOPE_JOB = "Build 🧱 / Event Data 🔎"
# The macOS and Windows jobs of build-project.yaml, and the Linux jobs that
# cross-build for them. They run in the nightly and the release gate only, so no
# PR or queue run expects them; release requires each one (platform_jobs).
PLATFORM_JOBS = (
    "Rust Tests 🦀 (windows, wine)",
    "Rust Tests 🦀 (windows-2025-vs2026)",
    "Rust Tier 2 (windows, link + wine)",
    "Rust Tier 2 (windows-2025-vs2026)",
    "Windows Link Check 🔗 (x86_64-pc-windows-msvc)",
    "Tier 2 Link Check 🔗 (mac-arm64)",
    "Cross Compile 🧰 (mac-arm64,win-x64)",
    "macOS Rust Artifacts 🐧 (aarch64-apple-darwin)",
    "macOS Rust Artifacts 🐧 (x86_64-apple-darwin)",
    "macOS Tier 2 Artifacts 🐧 (arm64)",
    "macOS Tier 2 Artifacts 🐧 (x86_64)",
    "macOS Tier 1 Tests 🐧 (Darling)",
    "macOS Tier 2 Fallout 🖥️ (KVM)",
    "Rust Tests & Tier 2 🦀 (macos-26)",
)


class JobListError(RuntimeError):
    """The run's job list could not be read: every attempt failed."""


def runnerless(job: dict) -> bool:
    """Explicit runner-capacity evidence, rather than missing API fields."""
    return job.get("runner_name") == "" and job.get("runner_id") == 0 and not job.get("steps")


def _passed_job(job: dict) -> bool:
    return (
        job.get("status") == "completed"
        and job.get("conclusion") == "success"
        and not runnerless(job)
    )


def _is_settling(record: dict) -> bool:
    return not runnerless(record) and (
        record.get("status") != "completed" or record.get("conclusion") is None
    )


def platform_jobs(caller: str) -> set[str]:
    """PLATFORM_JOBS as the caller of build-project.yaml names them."""
    return {f"{caller} / {name}" for name in PLATFORM_JOBS}


def _job_needs_settle(name: str, passed: set[str], by_name: dict[str, dict]) -> bool:
    if name in passed:
        return False
    record = by_name.get(name)
    return record is None or _is_settling(record)


def _exempt(name: str) -> bool:
    return name in ADVISORY_JOBS or name.startswith(EXEMPT_PREFIXES)


def blocking(
    jobs: list[dict], *, require_scope: bool = False, expected: set[str] | None = None
) -> list[str]:
    """Names of the finished jobs that should fail the gate."""
    bad = [
        j["name"]
        for j in jobs
        if j.get("status") == "completed"
        and j.get("conclusion") in UNSUCCESSFUL
        and not _exempt(j["name"])
    ]
    required = set(expected or ())
    if require_scope:
        required.add(SCOPE_JOB)
    # A successful parent/reusable call is not proof that its matrix children ran.
    passed = {j["name"] for j in jobs if _passed_job(j)}
    bad.extend(
        name
        for name in sorted(required)
        if name not in passed and name not in bad
    )
    return bad


def jobs_argv() -> list[str]:
    """The `gh api` call that lists every job of this run attempt."""
    path = (
        f"repos/{os.environ['GITHUB_REPOSITORY']}/actions/runs/{os.environ['GITHUB_RUN_ID']}"
        f"/attempts/{os.environ.get('GITHUB_RUN_ATTEMPT', '1')}/jobs?per_page=100"
    )
    return ["gh", "api", "--paginate", path, "--jq", ".jobs[]"]


def run_jobs(
    runner: Callable | None = None,
    sleep: Callable[[float], None] | None = None,
    attempts: int = ATTEMPTS,
) -> list[dict]:
    """Every job of this run attempt, retrying the API call on a failure."""
    argv = jobs_argv()
    run = runner or subprocess.run
    wait = sleep or time.sleep
    stderr = ""
    for attempt in range(1, attempts + 1):
        finished = run(argv, capture_output=True, text=True, check=False)
        if finished.returncode == 0:
            return [
                json.loads(line)
                for line in finished.stdout.splitlines()
                if line.strip()
            ]
        stderr = (finished.stderr or "").strip()
        if attempt < attempts:
            wait(BACKOFF_SECONDS * attempt)
    raise JobListError(
        f"`{' '.join(argv)}` failed {attempts} times; gh said: {stderr or '<no stderr>'}"
    )


def _needs_settle(jobs: list[dict], required: set[str]) -> bool:
    """True when no job failed yet, but a required job is still settling in GitHub's REST API."""
    if not required:
        return False
    if any(
        j.get("status") == "completed"
        and j.get("conclusion") in UNSUCCESSFUL
        and not _exempt(j["name"])
        for j in jobs
    ):
        return False
    passed = {j["name"] for j in jobs if _passed_job(j)}
    by_name = {j["name"]: j for j in jobs}
    return any(_job_needs_settle(name, passed, by_name) for name in required)


def settle_jobs(
    expected: set[str] | None = None,
    *,
    require_scope: bool = False,
    fetch: Callable[[], list[dict]] | None = None,
    sleep: Callable[[float], None] | None = None,
    attempts: int = SETTLE_ATTEMPTS,
    delay: float = SETTLE_DELAY_SECONDS,
) -> list[dict]:
    """Poll briefly when an expected job still reports in_progress/conclusion=None (#6579)."""
    required = set(expected or ())
    if require_scope:
        required.add(SCOPE_JOB)
    get_jobs = fetch or run_jobs
    wait = sleep or time.sleep
    jobs = get_jobs()
    for _ in range(1, max(1, attempts)):
        if not _needs_settle(jobs, required):
            return jobs
        wait(delay)
        jobs = get_jobs()
    return jobs


def data_selected(files) -> bool:
    return any(path.endswith(".json") and path.startswith((
        "plugins/win-capture/data/", "plugins/rtmp-services/data/"
    )) for path in files)


def expected_jobs(selected: Scope, files: list[str] | tuple[str, ...] = ()) -> set[str]:
    """The queue execution manifest: exact job names, never proof credit.

    Keep names identical to build-project.yaml, including matrix mode/part names.
    The queue lints both cross targets; PLATFORM_JOBS are never expected here.
    """
    expected = {SCOPE_JOB, "Build 🧱 / CI Mode 🛂", "Format 🔍 / checks"}
    if not selected.docs_only:
        expected.update(("Build 🧱 / Fast Gate ⚡", "Build 🧱 / Fast Lint 🔎"))
    if selected.cross_lint:
        expected.update(f"Build 🧱 / Rust Cross Lint 🦀 ({target})" for target in (
            "x86_64-pc-windows-msvc", "aarch64-apple-darwin"))
    if selected.tier2:
        expected.add("Build 🧱 / Rust Tier 2 Linux 🐧 (build)")
        expected.update(f"Build 🧱 / Rust Tier 2 Linux 🐧 (tests {mode}{part})" for mode in ("OFF", "ON")
                        for part in ("", ", serial-1-of-2", ", serial-2-of-2"))
    if selected.qt:
        expected.add("Build 🧱 / Qt Frontend Linux 🐧")
    if any(path.endswith(".swift") for path in files):
        expected.add("Format 🔍 / swift-format")
    expected.update(("Validate Data 🕵️",) if data_selected(files) else ())
    return expected


def pr_expected_jobs(selected: Scope, files: list[str], plan: dict) -> set[str]:
    """Require real selected PR work unless the base verifier proves its credit.

    This consumes only independently recomputed BASE output, never caller/head
    workflow outputs. Old Local-Gate/verifier output is compatible via real CI.
    """
    selected = SimpleNamespace(**vars(selected))
    selected.cross_lint = False
    expected = expected_jobs(selected, files)
    cross_lint_jobs = {f"Build 🧱 / Rust Cross Lint 🦀 ({target})" for target in (
        "x86_64-pc-windows-msvc", "aarch64-apple-darwin", "release targets"
    )}
    if not selected.docs_only:
        expected.update(cross_lint_jobs)
    if data_selected(files):
        expected.add("Validate Data 🕵️")
    valid = (plan.get("admission_version") == 1 and plan.get("queue_policy") == "heavy-v1"
             and isinstance(plan.get("gates"), dict) and isinstance(plan.get("jobs"), dict))
    if not valid:
        return expected
    names = {
        "check-format.yaml:checks": {"Format 🔍 / checks"},
        "check-format.yaml:swift-format": {"Format 🔍 / swift-format"},
        "ci.yml:validate-data": {"Validate Data 🕵️"},
        "build-project.yaml:rust-tests-linux": {"Build 🧱 / Fast Gate ⚡", "Build 🧱 / Fast Lint 🔎"},
        "build-project.yaml:rust-cross-lint": cross_lint_jobs,
    }
    heavy = expected - {SCOPE_JOB, "Build 🧱 / CI Mode 🛂"} - set().union(*names.values())
    gates = plan["gates"]
    complete = (plan.get("trusted") is True and plan.get("fast_path") is True
                and bool(plan.get("required_client_gates"))
                and all(gates.get(gate) == "valid" for gate in plan["required_client_gates"]))
    if complete:
        expected -= heavy
    for key, job_names in names.items():
        status = plan["jobs"].get(key, {})
        needed = status.get("required_gates", [])
        if (status.get("skip") is True and plan.get("trusted") is True and needed
                and all(gates.get(gate) == "valid" for gate in needed)):
            # Fast Gate owns native touched-target compilation as well as tests;
            # Fast Lint is the same admission unit.
            if key not in ("build-project.yaml:rust-tests-linux", "build-project.yaml:rust-cross-lint") or complete:
                expected -= job_names
    return expected


BASE_SCOPE_PROGRAM = r"""
import json, sys
from pathlib import Path
import ci_scope
request = json.load(sys.stdin)
ci_scope.REPO = Path.cwd()
selected = ci_scope.scope(request["files"], lambda p: Path(p).is_file(), ci_scope.read_text,
    cmocka_paths=ci_scope.repo_cmocka_source_paths(Path(".")), event="pull_request")
print(json.dumps(vars(selected)))
"""


def base_pr_scope(base: str, files: list[str]) -> Scope:
    """Import only BASE's selector/dependency; checkout files remain input data."""
    with tempfile.TemporaryDirectory(prefix="base-pr-scope-") as temp:
        for name in ("ci_scope.py", "platform_paths.py"):
            source = subprocess.run(["git", "show", f"{base}:ci/{name}"],
                                    check=True, capture_output=True, text=True).stdout
            (Path(temp) / name).write_text(source, encoding="utf-8")
        script = Path(temp) / "scope_runner.py"
        script.write_text(BASE_SCOPE_PROGRAM, encoding="utf-8")
        result = subprocess.run(["uv", "run", "--no-project", "--script", str(script)],
                                input=json.dumps({"files": files}), capture_output=True,
                                text=True, check=True, timeout=60)
        return SimpleNamespace(**json.loads(result.stdout))


def pr_changed_files(base: str, head: str) -> list[str]:
    """The PR's own changes: diff from the merge base, as admission does (#7170).

    A two-dot diff against the base tip also lists what the base gained since
    the PR forked (a .swift change there selected swift-format here while the
    Event Data step, and admission, skipped it).
    """
    files = subprocess.run(
        ["git", "diff", "--no-ext-diff", "--no-renames", "--name-only", "-z",
         f"{base}...{head}", "--"],
        check=True, capture_output=True, text=True,
    ).stdout.strip("\0").split("\0")
    return [path for path in files if path]


def pr_coverage() -> set[str]:
    """Re-evaluate the immutable base verifier; API/errors grant no skip credit."""
    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())
    pr = event["pull_request"]
    base, head, number = pr["base"]["sha"], pr["head"]["sha"], event["number"]
    if (not isinstance(base, str) or not isinstance(head, str)
            or not re.fullmatch(r"[0-9a-f]{40}", base)
            or not re.fullmatch(r"[0-9a-f]{40}", head)
            or type(number) is not int or number <= 0):
        raise ValueError("pull_request requires immutable base/head SHAs and number")
    files = pr_changed_files(base, head)
    selected = base_pr_scope(base, files)
    plan = {}
    try:
        source = subprocess.run(["git", "show", f"{base}:ci/pr_attestation.py"],
                                check=True, capture_output=True, text=True).stdout
        with tempfile.TemporaryDirectory(prefix="base-pr-admission-") as temp:
            script = Path(temp) / "pr_attestation.py"
            script.write_text(source, encoding="utf-8")
            # Do not let the subprocess append conflicting step outputs.
            env = dict(os.environ)
            env.pop("GITHUB_OUTPUT", None)
            result = subprocess.run(
                ["uv", "run", "--no-project", "--script", str(script), "--base", base,
                 "--head", head, "--number", str(number)],
                env=env, check=True, capture_output=True, text=True, timeout=240,
            )
            plan = json.loads(result.stdout)
            if not isinstance(plan, dict):
                raise ValueError("verifier output is not an object")
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        print(f"Base verifier unavailable; requiring real PR checks: {error}")
        plan = {}
    return pr_expected_jobs(selected, files, plan)


def queue_coverage() -> set[str]:
    """Recompute full scope with the same checkout inputs as Event Data.

    No reusable outputs or attestations are used: nested cancellations can lose
    those outputs. CI Gate checks out the full tree so linked crates, cmocka
    sources and cross/Qt CMake rules cannot disappear in a sparse checkout.
    """
    # Queue execution grants no client trust credit. PR admission never imports
    # executable scope code from HEAD, including at this module's import time.
    from ci_scope import queue_changed_files, read_text, repo_cmocka_source_paths, scope

    files = queue_changed_files()
    selected = scope(
        files, lambda path: Path(path).is_file(), read_text,
        cmocka_paths=repo_cmocka_source_paths(Path(".")), event="merge_group",
    )
    return expected_jobs(selected, files)


def require_platform(caller: str) -> int:
    """Release: every macOS and Windows job of this run must have succeeded."""
    expected = platform_jobs(caller)
    try:
        jobs = settle_jobs(expected)
    except JobListError as error:
        print(f"::error::cannot read this run's jobs: {error}")
        return 1
    bad = blocking(jobs, expected=expected)
    for name in bad:
        print(f"::error::{name} did not succeed in this run")
    if not bad:
        print("Every macOS and Windows job succeeded for this commit.")
    return 1 if bad else 0


def cli(argv: list[str]) -> int:
    if not argv:
        return main()
    if len(argv) == 2 and argv[0] == "--require-platform":
        return require_platform(argv[1])
    print(f"::error::unknown arguments: {argv}")
    return 2


def main() -> int:
    queue = os.environ.get("GITHUB_EVENT_NAME") == "merge_group"
    scope_failed = False
    expected = set()
    pr = os.environ.get("GITHUB_EVENT_NAME") == "pull_request"
    if queue or pr:
        try:
            expected = queue_coverage() if queue else pr_coverage()
            print("Merge-group required execution manifest: " + json.dumps(sorted(expected)))
        except (OSError, ValueError, KeyError, TypeError, AttributeError, subprocess.SubprocessError) as error:
            print(
                f"::error::CI Gate could not resolve merge-group scope from GITHUB_EVENT_PATH and git diff: {error}"
            )
            scope_failed = True
    try:
        jobs = settle_jobs(expected, require_scope=queue or pr)
    except JobListError as error:
        print(f"::error::CI Gate could not read this run's jobs: {error}")
        return 1
    bad = blocking(jobs, require_scope=queue or pr, expected=expected)
    for j in jobs:
        if j["name"] in ADVISORY_JOBS and j["name"] not in bad and j.get("conclusion") in UNSUCCESSFUL:
            print(f"::warning::{j['name']} ended {j['conclusion']}; it validates nothing, so the gate ignores it")
    for name in bad:
        record = next((j for j in jobs if j["name"] == name), {})
        if runnerless(record):
            print(
                f"::error::{name}: runner capacity condition: job did not acquire a runner; validation did not run"
            )
        else:
            print(
                f"::error::{name} did not succeed (conclusion={record.get('conclusion', 'missing')})"
            )
    if not bad and not scope_failed:
        print("Every required job succeeded; only out-of-scope jobs may skip.")
    return 1 if bad or scope_failed else 0


if __name__ == "__main__":
    sys.exit(cli(sys.argv[1:]))
