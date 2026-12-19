#!/usr/bin/env -S uv run --script
"""Find the merge-queue run whose Tier 2 caches a master push publishes (#7242).

    uv run --no-project ci/queue_cache_publish.py

Runs in push.yaml on a master push (GITHUB_REPOSITORY, GITHUB_SHA,
GITHUB_OUTPUT set; gh authenticated with actions: read). The merge queue
builds the exact commit that lands, but an Actions cache saved on its
gh-readonly-queue/... ref is readable only by that ref: GitHub restores from
the current branch and the default branch, never from a sibling branch. So
the queue's Tier 2 build hands its libobs module cache and zccache over as
short-lived artifacts, and the master push of the same commit saves them
under master's keys, the one scope every PR and queue run can restore.

Publishes `run-id` only for a same-repository merge_group run of ci.yml whose
head is this push's commit and whose Tier 2 Linux build succeeded, plus one
`<name>=true` per handed-over artifact. Anything else (an admin merge, a
docs-only change, an API error) publishes nothing, and the master push's own
build stays the writer, as before. Standard library only.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys

WORKFLOW = ".github/workflows/ci.yml"
BUILD_JOB = "Build 🧱 / Rust Tier 2 Linux 🐧 (build)"
# Artifact name -> what it carries; build-project.yaml uploads them and
# push.yaml's Publish Queue Caches job saves each under the key the build
# job would have saved it under on master.
ARTIFACTS = {
    "tier2-queue-modcache": "libobs-modules-tier2-linux-<sha>",
    "tier2-queue-zccache": "zccache-tier2-linux-both-<sha>-",
}


def queue_run(runs: list[dict], repo: str, sha: str) -> dict | None:
    """The newest same-repository merge_group run of ci.yml for sha."""
    matches = [
        r for r in runs
        if r.get("event") == "merge_group"
        and r.get("head_sha") == sha
        and r.get("path", "").split("@", 1)[0] == WORKFLOW
        and (r.get("head_repository") or {}).get("full_name") == repo
        and (r.get("repository") or {}).get("full_name") == repo
    ]
    return max(matches, key=lambda r: (r["created_at"], r["id"]), default=None)


def build_succeeded(jobs: list[dict]) -> bool:
    """True when the run's (latest) Tier 2 Linux build job succeeded."""
    return any(j.get("name") == BUILD_JOB and j.get("conclusion") == "success" for j in jobs)


def handed_over(artifacts: list[dict]) -> set[str]:
    """Names of the unexpired Tier 2 cache artifacts the run uploaded."""
    return {a["name"] for a in artifacts if a.get("name") in ARTIFACTS and not a.get("expired")}


def gh_json(path: str) -> dict:
    out = subprocess.run(["gh", "api", path], check=True, capture_output=True, text=True).stdout
    return json.loads(out)


def select(repo: str, sha: str, api=gh_json) -> dict[str, str]:
    """The step outputs: run-id and one flag per artifact, or nothing."""
    runs = api(f"repos/{repo}/actions/runs?event=merge_group&head_sha={sha}&per_page=100")
    run = queue_run(runs.get("workflow_runs", []), repo, sha)
    if run is None:
        print(f"no merge_group run of {WORKFLOW} for {sha}; the master build stays the writer")
        return {}
    jobs = api(f"repos/{repo}/actions/runs/{run['id']}/jobs?filter=latest&per_page=100")
    if not build_succeeded(jobs.get("jobs", [])):
        print(f"queue run {run['id']} has no successful {BUILD_JOB!r}; nothing to publish")
        return {}
    names = handed_over(api(f"repos/{repo}/actions/runs/{run['id']}/artifacts?per_page=100").get("artifacts", []))
    if not names:
        print(f"queue run {run['id']} handed over no Tier 2 cache artifact; nothing to publish")
        return {}
    print(f"publishing {', '.join(sorted(names))} from queue run {run['id']} for {sha}")
    return {"run-id": str(run["id"]), **{name: "true" for name in sorted(names)}}


def main() -> int:
    repo, sha = os.environ["GITHUB_REPOSITORY"], os.environ["GITHUB_SHA"]
    try:
        outputs = select(repo, sha)
    except (subprocess.CalledProcessError, json.JSONDecodeError, KeyError) as exc:
        print(f"::warning::queue cache lookup failed ({exc}); the master build stays the writer")
        outputs = {}
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as fh:
        for key, value in outputs.items():
            fh.write(f"{key}={value}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
