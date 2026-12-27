#!/usr/bin/env -S uv run --no-project --script
"""Pick the nightly whose package the hardware qualification tests (#7320).

    uv run --no-project --script ci/vcam_package_run.py windows-x64 [--build-run N]

Prints `<run id> <artifact name>`. With `--build-run`, that run must carry
the package. Otherwise this walks back over the newest successful
`scheduled.yaml` runs on master and takes the first that still has an
unexpired package: `scheduled.yaml` also runs every six hours for the
ci-health check (#7259), and those runs build nothing, so the newest run is
usually not a nightly.

The Windows package is `obs-studio-windows-x64-<sha>`. The macOS arm64 app
has been built on Linux since #7159 and is `obs-studio-macos-arm64-<sha>-app`
(the old native DMG had no suffix). Runs are taken whatever their conclusion:
the app is kept one day, and a nightly that built it but failed an unrelated
test still carries it (#8105).
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from collections.abc import Callable, Iterable

PLATFORMS = ("windows-x64", "macos-arm64")


# The artifact-name suffix after `-<sha>` each platform's package may carry.
SUFFIXES = {"windows-x64": ("",), "macos-arm64": ("-app", "")}


def package_name(artifacts: Iterable[dict], platform: str) -> str | None:
    suffixes = "|".join(re.escape(suffix) for suffix in SUFFIXES[platform])
    pattern = re.compile(rf"^obs-studio-{re.escape(platform)}-[0-9a-f]+(?:{suffixes})$")
    for artifact in artifacts:
        if not artifact.get("expired") and pattern.match(artifact["name"]):
            return artifact["name"]
    return None


def pick_run(runs: Iterable[int], artifacts_of: Callable[[int], list[dict]],
             platform: str) -> tuple[int, str] | None:
    if platform not in PLATFORMS:
        raise ValueError(f"unknown platform {platform!r}, expected one of {PLATFORMS}")
    for run in runs:
        name = package_name(artifacts_of(run), platform)
        if name:
            return run, name
    return None


def scheduled_runs(gh: Callable[..., list[dict]], repo: str, limit: int) -> list[int]:
    """The newest completed `scheduled.yaml` runs on master, red ones included."""
    return [entry["databaseId"] for entry in gh(
        "run", "list", "--repo", repo, "--workflow", "scheduled.yaml", "--branch", "master",
        "--status", "completed", "--limit", str(limit), "--json", "databaseId")]


def _gh(*args: str):
    return json.loads(subprocess.run(["gh", *args], check=True, capture_output=True, text=True).stdout)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("platform", choices=PLATFORMS)
    parser.add_argument("--build-run", default="", help="test this run's package (workflow_dispatch input)")
    parser.add_argument("--repo", default=os.environ.get("GITHUB_REPOSITORY", "obs-rust/obs-studio"))
    parser.add_argument("--limit", type=int, default=20, help="completed runs to look back over")
    arguments = parser.parse_args()

    def artifacts_of(run: int) -> list[dict]:
        return _gh("api", f"repos/{arguments.repo}/actions/runs/{run}/artifacts?per_page=100")["artifacts"]

    if arguments.build_run:
        runs = [int(arguments.build_run)]
    else:
        runs = scheduled_runs(_gh, arguments.repo, arguments.limit)
    picked = pick_run(runs, artifacts_of, arguments.platform)
    if not picked:
        where = f"run {runs[0]}" if arguments.build_run else \
            f"none of the last {len(runs)} completed scheduled.yaml runs"
        print(f"{where} has no {arguments.platform} package", file=sys.stderr)
        return 1
    print(*picked)
    return 0


if __name__ == "__main__":
    sys.exit(main())
